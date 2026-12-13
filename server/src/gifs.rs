//! GIF search for the composer's GIF picker.
//!
//! Discord searched Tenor until Google shut the Tenor API down on 30 June 2026; it now uses
//! KLIPY, which has a free, lifetime API. KLIPY is the default here, and GIPHY works too.
//! Both need a free API key, set in `[gifs]` in phoenix.toml (or `PHOENIX_GIF_API_KEY`).
//!
//! Requests go through this server so the key stays secret and the GIF service never sees
//! users' IP addresses. Preview images load through the media proxy for the same reason.

use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use axum::extract::{Query, State};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const PER_PAGE: u32 = 24;
const CACHE_TTL: Duration = Duration::from_secs(10 * 60);
const CACHE_MAX: usize = 500;
/// Searches per user per minute. The picker searches as you type (debounced), so this is generous.
const USER_LIMIT: usize = 40;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Gif {
    pub id: String,
    pub title: String,
    /// What goes in the message: a direct link to the GIF, which every client previews.
    pub url: String,
    /// A small version for the picker grid.
    pub preview: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GifPage {
    pub provider: String,
    pub results: Vec<Gif>,
    pub next_page: Option<u32>,
}

#[derive(Deserialize)]
pub struct SearchQuery {
    #[serde(default)]
    q: String,
    page: Option<u32>,
    locale: Option<String>,
}

pub fn enabled(state: &AppState) -> bool {
    let g = &state.cfg.gifs;
    matches!(g.provider.as_str(), "klipy" | "giphy") && !g.api_key.trim().is_empty()
}

/// `GET /gifs/trending` and `GET /gifs/search?q=`
pub async fn trending(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<SearchQuery>,
) -> ApiResult<Json<GifPage>> {
    run(state, user, String::new(), q).await
}

pub async fn search(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<SearchQuery>,
) -> ApiResult<Json<GifPage>> {
    let term = q.q.trim().chars().take(100).collect::<String>();
    run(state, user, term, q).await
}

async fn run(
    state: AppState,
    user: AuthUser,
    term: String,
    q: SearchQuery,
) -> ApiResult<Json<GifPage>> {
    if !enabled(&state) {
        return Err(ApiError::NotFound("GIF search"));
    }
    let page = q.page.unwrap_or(1).clamp(1, 50);
    let locale = q
        .locale
        .filter(|l| {
            l.len() <= 10
                && l.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        })
        .unwrap_or_default();
    let key = format!(
        "{}|{}|{}|{}",
        state.cfg.gifs.provider,
        term.to_lowercase(),
        page,
        locale
    );
    let mut out = match cached(&key) {
        Some(p) => p,
        None => {
            throttle(user.id)?;
            let p = fetch(&state, &term, page, &locale).await.map_err(|e| {
                tracing::warn!("GIF search failed: {e:#}");
                ApiError::bad("GIF search isn't working right now. Try again in a moment.")
            })?;
            store(key, p.clone());
            p
        }
    };
    if state.cfg.embeds.proxy_images {
        for g in out.results.iter_mut() {
            g.preview = crate::embeds::proxy_url(&state, &g.preview);
        }
    }
    Ok(Json(out))
}

fn cache() -> &'static Mutex<HashMap<String, (Instant, GifPage)>> {
    static C: OnceLock<Mutex<HashMap<String, (Instant, GifPage)>>> = OnceLock::new();
    C.get_or_init(Default::default)
}

fn cached(key: &str) -> Option<GifPage> {
    let c = cache().lock().unwrap();
    c.get(key)
        .filter(|(at, _)| at.elapsed() < CACHE_TTL)
        .map(|(_, p)| p.clone())
}

fn store(key: String, page: GifPage) {
    let mut c = cache().lock().unwrap();
    if c.len() >= CACHE_MAX {
        c.retain(|_, (at, _)| at.elapsed() < CACHE_TTL);
        if c.len() >= CACHE_MAX {
            c.clear();
        }
    }
    c.insert(key, (Instant::now(), page));
}

fn throttle(user_id: u64) -> ApiResult<()> {
    static T: OnceLock<Mutex<HashMap<u64, Vec<Instant>>>> = OnceLock::new();
    let mut t = T.get_or_init(Default::default).lock().unwrap();
    if t.len() > 10_000 {
        t.retain(|_, v| v.iter().any(|i| i.elapsed() < Duration::from_secs(60)));
    }
    let hits = t.entry(user_id).or_default();
    hits.retain(|i| i.elapsed() < Duration::from_secs(60));
    if hits.len() >= USER_LIMIT {
        return Err(ApiError::bad(
            "You're searching GIFs very fast. Wait a moment and try again.",
        ));
    }
    hits.push(Instant::now());
    Ok(())
}

fn client() -> &'static reqwest::Client {
    static C: OnceLock<reqwest::Client> = OnceLock::new();
    C.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(8))
            .user_agent(concat!("PhoenixConnect/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("http client")
    })
}

async fn fetch(state: &AppState, term: &str, page: u32, locale: &str) -> anyhow::Result<GifPage> {
    let cfg = &state.cfg.gifs;
    let key = cfg.api_key.trim();
    let filter = cfg.content_filter.as_str();
    match cfg.provider.as_str() {
        "giphy" => {
            let kind = if term.is_empty() {
                "trending"
            } else {
                "search"
            };
            let offset = ((page - 1) * PER_PAGE).to_string();
            let limit = PER_PAGE.to_string();
            let mut params = vec![
                ("api_key", key),
                ("limit", limit.as_str()),
                ("offset", offset.as_str()),
                ("rating", giphy_rating(filter)),
                ("bundle", "messaging_non_clips"),
            ];
            if !term.is_empty() {
                params.push(("q", term));
            }
            if !locale.is_empty() {
                params.push(("lang", &locale[..2.min(locale.len())]));
            }
            let body = client()
                .get(format!("https://api.giphy.com/v1/gifs/{kind}"))
                .query(&params)
                .send()
                .await?
                .error_for_status()?
                .bytes()
                .await?;
            let body: Value = serde_json::from_slice(&body)?;
            Ok(parse_giphy(&body, page))
        }
        _ => {
            let kind = if term.is_empty() {
                "trending"
            } else {
                "search"
            };
            let per_page = PER_PAGE.to_string();
            let page_s = page.to_string();
            let mut params = vec![
                ("per_page", per_page.as_str()),
                ("page", page_s.as_str()),
                ("content_filter", klipy_filter(filter)),
            ];
            if !term.is_empty() {
                params.push(("q", term));
            }
            if !locale.is_empty() {
                params.push(("locale", locale));
            }
            let url = format!(
                "https://api.klipy.com/api/v1/{}/gifs/{kind}",
                urlencode(key)
            );
            let body = client()
                .get(url)
                .query(&params)
                .send()
                .await?
                .error_for_status()?
                .bytes()
                .await?;
            let body: Value = serde_json::from_slice(&body)?;
            Ok(parse_klipy(&body, page))
        }
    }
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// KLIPY's content filter: off, low, medium or high.
fn klipy_filter(f: &str) -> &'static str {
    match f {
        "off" => "off",
        "low" => "low",
        "high" => "high",
        _ => "medium",
    }
}

fn giphy_rating(f: &str) -> &'static str {
    match f {
        "off" | "low" => "r",
        "high" => "g",
        _ => "pg-13",
    }
}

fn num(v: &Value) -> u32 {
    v.as_u64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        .unwrap_or(0) as u32
}

fn https(v: &Value) -> Option<String> {
    v.as_str()
        .filter(|u| u.starts_with("https://"))
        .map(str::to_owned)
}

/// KLIPY: `{ result, data: { data: [ { id, slug, title, type, file: { hd|md|sm|xs: { gif|webp: { url, width, height } } } } ], has_next } }`
pub fn parse_klipy(body: &Value, page: u32) -> GifPage {
    let data = &body["data"];
    let results = data["data"]
        .as_array()
        .map(|items| {
            items
                .iter()
                // Ads come mixed in with type "ad"; we don't show those.
                .filter(|i| i["type"].as_str().unwrap_or("gif") == "gif")
                .filter_map(|i| {
                    let f = &i["file"];
                    let full = ["md", "hd", "sm"]
                        .iter()
                        .map(|s| &f[*s]["gif"])
                        .find(|r| https(&r["url"]).is_some())?;
                    let small = ["sm", "xs", "md"]
                        .iter()
                        .flat_map(|s| [&f[*s]["webp"], &f[*s]["gif"]])
                        .find(|r| https(&r["url"]).is_some())
                        .unwrap_or(full);
                    Some(Gif {
                        id: i["slug"]
                            .as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| i["id"].to_string()),
                        title: i["title"]
                            .as_str()
                            .unwrap_or("")
                            .chars()
                            .take(200)
                            .collect(),
                        url: https(&full["url"])?,
                        preview: https(&small["url"])?,
                        width: num(&full["width"]),
                        height: num(&full["height"]),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    GifPage {
        provider: "klipy".into(),
        results,
        next_page: data["has_next"]
            .as_bool()
            .unwrap_or(false)
            .then_some(page + 1),
    }
}

/// GIPHY: `{ data: [ { id, title, images: { original, downsized_medium, fixed_width: { url, webp, width, height } } } ], pagination }`
pub fn parse_giphy(body: &Value, page: u32) -> GifPage {
    let results: Vec<Gif> = body["data"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|i| {
                    let im = &i["images"];
                    let full = ["downsized_medium", "original"]
                        .iter()
                        .map(|k| &im[*k])
                        .find(|r| https(&r["url"]).is_some())?;
                    let small = &im["fixed_width"];
                    let preview = https(&small["webp"])
                        .or_else(|| https(&small["url"]))
                        .or_else(|| https(&full["url"]))?;
                    Some(Gif {
                        id: i["id"].as_str()?.to_owned(),
                        title: i["title"]
                            .as_str()
                            .unwrap_or("")
                            .chars()
                            .take(200)
                            .collect(),
                        url: https(&full["url"])?,
                        preview,
                        width: num(&full["width"]),
                        height: num(&full["height"]),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let p = &body["pagination"];
    let more = num(&p["offset"]) + num(&p["count"]) < num(&p["total_count"]);
    GifPage {
        provider: "giphy".into(),
        next_page: (more && !results.is_empty()).then_some(page + 1),
        results,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_klipy() {
        let body = json!({ "result": true, "data": { "has_next": true, "current_page": 1, "data": [
            { "id": 1, "slug": "cat-wave", "title": "Cat wave", "type": "gif", "file": {
                "hd": { "gif": { "url": "https://static.klipy.com/hd.gif", "width": 498, "height": 280 } },
                "md": { "gif": { "url": "https://static.klipy.com/md.gif", "width": 320, "height": 180 } },
                "sm": { "gif": { "url": "https://static.klipy.com/sm.gif", "width": 220, "height": 124 },
                        "webp": { "url": "https://static.klipy.com/sm.webp", "width": 220, "height": 124 } } } },
            { "id": 2, "type": "ad", "content": "<div>" }
        ] } });
        let p = parse_klipy(&body, 1);
        assert_eq!(p.next_page, Some(2));
        assert_eq!(p.results.len(), 1);
        let g = &p.results[0];
        assert_eq!(g.id, "cat-wave");
        assert_eq!(g.url, "https://static.klipy.com/md.gif");
        assert_eq!(g.preview, "https://static.klipy.com/sm.webp");
        assert_eq!((g.width, g.height), (320, 180));
    }

    #[test]
    fn reads_giphy() {
        let body = json!({ "data": [ { "id": "abc", "title": "Dance", "images": {
            "original": { "url": "https://media1.giphy.com/media/abc/giphy.gif", "width": "480", "height": "270" },
            "downsized_medium": { "url": "https://media1.giphy.com/media/abc/giphy-downsized-medium.gif", "width": "400", "height": "225" },
            "fixed_width": { "url": "https://media1.giphy.com/media/abc/200w.gif", "webp": "https://media1.giphy.com/media/abc/200w.webp" } } } ],
            "pagination": { "total_count": 100, "count": 1, "offset": 0 } });
        let p = parse_giphy(&body, 1);
        assert_eq!(p.next_page, Some(2));
        assert_eq!(
            p.results[0].url,
            "https://media1.giphy.com/media/abc/giphy-downsized-medium.gif"
        );
        assert_eq!(
            p.results[0].preview,
            "https://media1.giphy.com/media/abc/200w.webp"
        );
        assert_eq!(p.results[0].width, 400);
    }

    #[test]
    fn ignores_garbage() {
        assert!(parse_klipy(&json!({ "error": "bad key" }), 1)
            .results
            .is_empty());
        assert!(parse_giphy(&json!(null), 1).results.is_empty());
    }
}
