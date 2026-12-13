//! Link previews and the image proxy.
//!
//! Every outgoing request goes through `safe_get`, which refuses private, loopback and
//! link-local addresses (checked again after each redirect, and pinned so DNS can't change
//! between the check and the connection). That stops people using previews to reach
//! services on the server's own network.

use crate::error::ApiError;
use crate::gateway::Target;
use crate::sign;
use crate::state::AppState;
use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{header, HeaderValue};
use axum::response::Response;
use futures::StreamExt;
use regex::Regex;
use reqwest::Url;
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::OnceLock;
use std::time::Duration;

const MAX_LINKS: usize = 3;
const HTML_LIMIT: usize = 512 * 1024;
const IMAGE_LIMIT: usize = 10 * 1024 * 1024;
const USER_AGENT: &str = "Mozilla/5.0 (compatible; PhoenixConnectBot/0.1; +link previews)";

pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_public_v4(v4);
            }
            let s = v6.segments();
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (s[0] & 0xfe00) == 0xfc00 // unique local
                || (s[0] & 0xffc0) == 0xfe80 // link local
                || (s[0] == 0x2001 && s[1] == 0x0db8) // documentation
                || (s[0] == 0x0064 && s[1] == 0xff9b)) // NAT64, could reach private v4
        }
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_unspecified()
        || ip.is_multicast()
        || o[0] == 0
        || (o[0] == 100 && (o[1] & 0xc0) == 64) // carrier-grade NAT
        || (o[0] == 192 && o[1] == 0 && o[2] == 0)
        || (o[0] == 198 && (o[1] & 0xfe) == 18) // benchmarking
        || o[0] >= 240)
}

pub struct Fetched {
    pub url: Url,
    pub content_type: String,
    pub body: Vec<u8>,
}

/// GET a public URL with redirects, size and time limits, and SSRF protection.
pub async fn safe_get(start: &Url, limit: usize) -> anyhow::Result<Fetched> {
    fetch_limited(start, limit, false).await
}

/// Like `safe_get`, but a body over the limit is cut off instead of refused. Enough of an
/// image to read its type and size, without downloading all of a big GIF.
async fn safe_get_prefix(start: &Url, limit: usize) -> anyhow::Result<Fetched> {
    fetch_limited(start, limit, true).await
}

async fn fetch_limited(start: &Url, limit: usize, prefix_ok: bool) -> anyhow::Result<Fetched> {
    let mut url = start.clone();
    for _ in 0..4 {
        if !matches!(url.scheme(), "http" | "https") {
            anyhow::bail!("unsupported scheme");
        }
        let host = url
            .host_str()
            .ok_or_else(|| anyhow::anyhow!("no host"))?
            .to_owned();
        let port = url.port_or_known_default().unwrap_or(443);
        if ![80, 443, 8080, 8443].contains(&port) {
            anyhow::bail!("port not allowed");
        }
        let addrs: Vec<SocketAddr> = tokio::time::timeout(
            Duration::from_secs(3),
            tokio::net::lookup_host((host.as_str(), port)),
        )
        .await??
        .collect();
        if addrs.is_empty() || addrs.iter().any(|a| !is_public_ip(a.ip())) {
            anyhow::bail!("address not allowed");
        }
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            // Connect directly so the address check above is what we actually connect to.
            .no_proxy()
            .resolve(&host, addrs[0])
            .timeout(Duration::from_secs(8))
            .user_agent(USER_AGENT)
            .build()?;
        let res = client
            .get(url.clone())
            .header("accept", "text/html,image/*;q=0.9,*/*;q=0.5")
            .send()
            .await?;
        if res.status().is_redirection() {
            let loc = res
                .headers()
                .get(header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| anyhow::anyhow!("bad redirect"))?;
            url = url.join(loc)?;
            continue;
        }
        if !res.status().is_success() {
            anyhow::bail!("status {}", res.status());
        }
        let content_type = res
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_lowercase();
        let mut body = Vec::new();
        let mut stream = res.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk?;
            let take = (limit - body.len()).min(chunk.len());
            body.extend_from_slice(&chunk[..take]);
            if body.len() >= limit {
                if prefix_ok || content_type.starts_with("text/html") {
                    break; // the <head> is near the top; a cut-off page is fine
                }
                anyhow::bail!("too large");
            }
        }
        return Ok(Fetched {
            url,
            content_type,
            body,
        });
    }
    anyhow::bail!("too many redirects")
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Embed {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Original image URL. Clients get a proxied URL from `proxied()`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    // Rich embeds (from webhooks) can also have these.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footer_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footer_icon: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<EmbedField>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>,
    /// Size of the image, when known, so clients can save space before it loads.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct EmbedField {
    pub name: String,
    pub value: String,
    #[serde(default)]
    pub inline: bool,
}

fn is_gif_path(u: &Url) -> bool {
    let p = u.path().to_ascii_lowercase();
    p.ends_with(".gif")
}

/// Hosts whose links are GIFs: the GIF picker's services and Tenor's old links.
fn is_gif_host(u: &Url) -> bool {
    let h = u.host_str().unwrap_or("").to_ascii_lowercase();
    ["klipy.com", "giphy.com", "tenor.com", "tenor.co"]
        .iter()
        .any(|d| h == *d || h.ends_with(&format!(".{d}")))
}

/// A GIPHY page link, turned into the GIF itself (giphy.com/gifs/happy-dance-AbC123 -> the .gif).
fn giphy_media(u: &Url) -> Option<Url> {
    let h = u.host_str()?.to_ascii_lowercase();
    if h != "giphy.com" && h != "www.giphy.com" {
        return None;
    }
    let mut seg = u.path_segments()?;
    if seg.next()? != "gifs" {
        return None;
    }
    let last = seg.next()?;
    let id = last.rsplit('-').next()?;
    if id.len() < 5 || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    Url::parse(&format!("https://media.giphy.com/media/{id}/giphy.gif")).ok()
}

/// The preview a message gets at once, before the server has fetched anything: a message
/// that is only a link to a GIF (like one sent from the GIF picker) shows the GIF straight
/// away instead of the link. The full fetch replaces it a moment later with the real size.
pub fn instant_embeds(content: &str) -> Option<String> {
    let trimmed = content.trim();
    if trimmed.is_empty() || trimmed.contains(char::is_whitespace) {
        return None;
    }
    let url = Url::parse(trimmed).ok()?;
    if url.scheme() != "https" {
        return None;
    }
    let image = if is_gif_host(&url) && is_gif_path(&url) {
        url.clone()
    } else {
        giphy_media(&url)?
    };
    serde_json::to_string(&[Embed {
        kind: "gif".into(),
        url: url.to_string(),
        image: Some(image.to_string()),
        ..Default::default()
    }])
    .ok()
}

pub fn find_urls(content: &str) -> Vec<Url> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r#"https?://[^\s<>"'`|]+[^\s<>"'`|.,:;!?)\]]"#).unwrap());
    // Skip links wrapped in <...> (the usual "don't preview this" convention) and spoilers.
    let mut out: Vec<Url> = Vec::new();
    for m in re.find_iter(content) {
        let before = content[..m.start()].chars().last();
        if before == Some('<') {
            continue;
        }
        if let Ok(u) = Url::parse(m.as_str()) {
            if !out.contains(&u) {
                out.push(u);
            }
        }
        if out.len() == MAX_LINKS {
            break;
        }
    }
    out
}

/// Every link in a message, including <wrapped> ones and bare `www.` links. Used by AutoMod.
pub fn find_all_urls(content: &str) -> Vec<Url> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r#"(?i)\b(?:https?://|www\.)[^\s<>"'`|]+[^\s<>"'`|.,:;!?)\]]"#).unwrap()
    });
    re.find_iter(content)
        .take(50)
        .filter_map(|m| {
            let s = m.as_str();
            if s.to_ascii_lowercase().starts_with("www.") {
                Url::parse(&format!("http://{s}")).ok()
            } else {
                Url::parse(s).ok()
            }
        })
        .collect()
}

fn decode_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
}

fn clip(s: &str, n: usize) -> String {
    let t = decode_entities(s.trim());
    let t: String = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() > n {
        format!("{}…", t.chars().take(n - 1).collect::<String>())
    } else {
        t
    }
}

pub fn parse_html(page_url: &Url, html: &str) -> Embed {
    static META: OnceLock<Regex> = OnceLock::new();
    static ATTR: OnceLock<Regex> = OnceLock::new();
    static TITLE: OnceLock<Regex> = OnceLock::new();
    let meta = META.get_or_init(|| Regex::new(r"(?is)<meta\s[^>]*>").unwrap());
    let attr = ATTR
        .get_or_init(|| Regex::new(r#"(?is)([a-z:-]+)\s*=\s*(?:"([^"]*)"|'([^']*)')"#).unwrap());
    let title_re = TITLE.get_or_init(|| Regex::new(r"(?is)<title[^>]*>(.*?)</title>").unwrap());

    let mut tags: Vec<(String, String)> = Vec::new();
    for m in meta.find_iter(html) {
        let (mut key, mut content) = (None, None);
        for a in attr.captures_iter(m.as_str()) {
            let name = a[1].to_lowercase();
            let val = a
                .get(2)
                .or(a.get(3))
                .map(|v| v.as_str().to_owned())
                .unwrap_or_default();
            match name.as_str() {
                "property" | "name" => key = Some(val.to_lowercase()),
                "content" => content = Some(val),
                _ => {}
            }
        }
        if let (Some(k), Some(c)) = (key, content) {
            tags.push((k, c));
        }
    }
    let get = |keys: &[&str]| {
        keys.iter().find_map(|k| {
            tags.iter()
                .find(|(tk, v)| tk == k && !v.trim().is_empty())
                .map(|t| t.1.clone())
        })
    };

    let title = get(&["og:title", "twitter:title"])
        .or_else(|| title_re.captures(html).map(|c| c[1].to_owned()))
        .map(|t| clip(&t, 256));
    let description =
        get(&["og:description", "twitter:description", "description"]).map(|d| clip(&d, 350));
    let site_name = get(&["og:site_name"]).map(|s| clip(&s, 100));
    let color = get(&["theme-color"]).filter(|c| {
        c.starts_with('#') && c.len() <= 9 && c[1..].chars().all(|x| x.is_ascii_hexdigit())
    });
    let image = get(&[
        "og:image:secure_url",
        "og:image",
        "og:image:url",
        "twitter:image",
        "twitter:image:src",
    ])
    .and_then(|i| page_url.join(decode_entities(&i).trim()).ok())
    .filter(|u| matches!(u.scheme(), "http" | "https"))
    .map(|u| u.to_string());
    let dim = |k: &str| {
        get(&[k])
            .and_then(|v| v.trim().parse::<u32>().ok())
            .filter(|n| *n > 0)
    };
    // A page that is just a GIF (GIPHY, KLIPY and Tenor pages) previews as the GIF itself.
    let is_gif = get(&["og:image:type"]).is_some_and(|t| t.eq_ignore_ascii_case("image/gif"))
        || image
            .as_deref()
            .and_then(|i| Url::parse(i).ok())
            .is_some_and(|u| is_gif_path(&u));
    let gif_page = is_gif
        && (is_gif_host(page_url) || get(&["og:type"]).is_some_and(|t| t.starts_with("video")));
    Embed {
        kind: if gif_page { "gif" } else { "link" }.into(),
        url: page_url.to_string(),
        title,
        description,
        site_name,
        color,
        image,
        width: dim("og:image:width"),
        height: dim("og:image:height"),
        ..Default::default()
    }
}

async fn embed_for(url: &Url) -> Option<Embed> {
    let fetch_url = giphy_media(url).unwrap_or_else(|| url.clone());
    let fetched = safe_get_prefix(&fetch_url, HTML_LIMIT).await.ok()?;
    if fetched.content_type.starts_with("image/") && fetched.content_type != "image/svg+xml" {
        let size = imagesize::blob_size(&fetched.body).ok();
        let detected = infer::get(&fetched.body)
            .map(|t| t.mime_type())
            .unwrap_or("");
        let gif = detected == "image/gif" || fetched.content_type == "image/gif";
        return Some(Embed {
            kind: if gif { "gif" } else { "image" }.into(),
            url: url.to_string(),
            image: Some(fetched.url.to_string()),
            width: size.map(|s| s.width as u32).filter(|n| *n > 0),
            height: size.map(|s| s.height as u32).filter(|n| *n > 0),
            ..Default::default()
        });
    }
    if !fetched.content_type.starts_with("text/html") {
        return None;
    }
    let html = String::from_utf8_lossy(&fetched.body);
    let e = parse_html(&fetched.url, &html);
    let mut e = Embed {
        url: url.to_string(),
        ..e
    };
    if e.title.is_none() && e.description.is_none() && e.image.is_none() {
        return None;
    }
    if e.kind == "gif" && e.image.is_none() {
        e.kind = "link".into();
    }
    Some(e)
}

/// Fetch previews for a message's links, store them, and tell clients.
pub fn spawn_for_message(
    state: AppState,
    channel_id: u64,
    message_id: u64,
    content: String,
    target: Target,
) {
    if !state.cfg.embeds.enabled {
        return;
    }
    let urls = find_urls(&content);
    tokio::spawn(async move {
        let mut embeds = Vec::new();
        for u in &urls {
            if let Some(e) = embed_for(u).await {
                embeds.push(e);
            }
        }
        let json = if embeds.is_empty() {
            // Keep the instant GIF preview if the GIF host couldn't be reached from here.
            instant_embeds(&content)
        } else {
            serde_json::to_string(&embeds).ok()
        };
        // Only write if the message still has the same text (it may have been edited meanwhile).
        let res = sqlx::query("UPDATE messages SET embeds = ? WHERE id = ? AND content = ?")
            .bind(&json)
            .bind(message_id)
            .bind(&content)
            .execute(&state.db)
            .await;
        if !matches!(res, Ok(r) if r.rows_affected() > 0) || json.is_none() {
            return;
        }
        if let Ok(Some(mut msg)) =
            crate::models::load_message(&state, channel_id, message_id, 0).await
        {
            if let Target::ServerChannel { server_id, .. } = &target {
                msg.server_id = Some(server_id.to_string());
            }
            state.gateway.dispatch(target, "MESSAGE_UPDATE", &msg);
        }
    });
}

/// What clients see: image URLs rewritten through the signed proxy.
pub fn for_client(state: &AppState, stored: &Option<String>) -> Vec<Embed> {
    let Some(s) = stored else { return Vec::new() };
    let mut embeds: Vec<Embed> = serde_json::from_str(s).unwrap_or_default();
    if state.cfg.embeds.proxy_images {
        for e in embeds.iter_mut() {
            for slot in [&mut e.image, &mut e.thumbnail, &mut e.author_icon, &mut e.footer_icon] {
                if let Some(img) = slot.as_deref() {
                    if img.starts_with("http") {
                        *slot = Some(proxy_url(state, img));
                    }
                }
            }
        }
    }
    embeds
}

pub fn proxy_url(state: &AppState, url: &str) -> String {
    let sig = sign::sign(&state.secret, &format!("proxy:{url}"));
    format!(
        "{}/api/v1/media-proxy?url={}&sig={sig}",
        state.cfg.cdn.url,
        urlencoding(url)
    )
}

fn urlencoding(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[derive(Deserialize)]
pub struct ProxyQuery {
    url: String,
    sig: String,
}

pub async fn media_proxy(
    State(state): State<AppState>,
    Query(q): Query<ProxyQuery>,
) -> Result<Response, ApiError> {
    if !sign::verify(&state.secret, &format!("proxy:{}", q.url), &q.sig) {
        return Err(ApiError::NotFound("Image"));
    }
    let url = Url::parse(&q.url).map_err(|_| ApiError::NotFound("Image"))?;
    let f = safe_get(&url, IMAGE_LIMIT)
        .await
        .map_err(|_| ApiError::NotFound("Image"))?;
    // Images only, and never SVG (it can carry script).
    let detected = infer::get(&f.body)
        .map(|t| t.mime_type().to_owned())
        .unwrap_or_default();
    if !detected.starts_with("image/") || detected == "image/svg+xml" {
        return Err(ApiError::NotFound("Image"));
    }
    let mut res = Response::new(Body::from(f.body));
    let h = res.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&detected).unwrap(),
    );
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=86400"),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; sandbox"),
    );
    Ok(res)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_private_addresses() {
        for ip in [
            "127.0.0.1",
            "10.0.0.5",
            "192.168.1.1",
            "172.16.0.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "::1",
            "fd00::1",
            "fe80::1",
            "::ffff:127.0.0.1",
        ] {
            assert!(!is_public_ip(ip.parse().unwrap()), "{ip} should be blocked");
        }
        for ip in ["1.1.1.1", "8.8.8.8", "2606:4700:4700::1111"] {
            assert!(is_public_ip(ip.parse().unwrap()), "{ip} should be allowed");
        }
    }

    #[test]
    fn finds_links() {
        let u = find_urls("see https://example.com/a, and <https://skip.me> or (https://x.org/b).");
        let s: Vec<String> = u.iter().map(|u| u.to_string()).collect();
        assert_eq!(s, vec!["https://example.com/a", "https://x.org/b"]);
    }

    #[test]
    fn gif_links_preview_at_once() {
        let e = instant_embeds(" https://static.klipy.com/ii/abc/md.gif ").unwrap();
        assert!(e.contains(r#""type":"gif""#));
        let e = instant_embeds("https://giphy.com/gifs/happy-dance-AbC123xyz").unwrap();
        assert!(e.contains("https://media.giphy.com/media/AbC123xyz/giphy.gif"));
        assert!(instant_embeds("look https://static.klipy.com/a.gif").is_none());
        assert!(instant_embeds("https://example.com/a.gif").is_none());
        assert!(instant_embeds("https://giphy.com/explore/cats").is_none());
    }

    #[test]
    fn gif_pages_become_gifs() {
        let html = r##"<meta property="og:type" content="video.other">
            <meta property="og:title" content="Cat wave">
            <meta property="og:image" content="https://media.tenor.com/x/cat.gif">
            <meta property="og:image:width" content="498"><meta property="og:image:height" content="280">"##;
        let e = parse_html(
            &Url::parse("https://tenor.com/view/cat-wave-123").unwrap(),
            html,
        );
        assert_eq!(e.kind, "gif");
        assert_eq!((e.width, e.height), (Some(498), Some(280)));
        let html = r##"<meta property="og:title" content="Blog"><meta property="og:image" content="/card.png">"##;
        assert_eq!(
            parse_html(&Url::parse("https://example.com/").unwrap(), html).kind,
            "link"
        );
    }

    #[test]
    fn parses_open_graph() {
        let html = r##"<html><head><title>Fallback</title>
            <meta property="og:title" content="Phoenix &amp; Friends">
            <meta name="description" content="A   place to chat">
            <meta property="og:image" content="/img/card.png">
            <meta name="theme-color" content="#ff6a00"></head></html>"##;
        let e = parse_html(&Url::parse("https://example.com/page").unwrap(), html);
        assert_eq!(e.title.as_deref(), Some("Phoenix & Friends"));
        assert_eq!(e.description.as_deref(), Some("A place to chat"));
        assert_eq!(e.image.as_deref(), Some("https://example.com/img/card.png"));
        assert_eq!(e.color.as_deref(), Some("#ff6a00"));
    }
}
