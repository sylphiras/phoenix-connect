//! Community servers: rules screening, the welcome screen, join messages, and server discovery.

use super::id;
use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::gateway::Target;
use crate::models::{self, channel_type, Server};
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Message type for "someone joined the server".
pub const JOIN_MESSAGE_TYPE: u8 = 7;

pub const CATEGORIES: &[&str] = &[
    "gaming",
    "music",
    "education",
    "science_tech",
    "entertainment",
    "creators",
    "art",
    "anime",
    "sports",
    "other",
];

/// Community fields accepted by `PATCH /servers/{id}`.
#[derive(Deserialize, Default)]
pub struct Settings {
    pub community: Option<bool>,
    pub discoverable: Option<bool>,
    pub discovery_category: Option<String>,
    pub discovery_keywords: Option<String>,
    /// A channel id, or "" for none.
    pub rules_channel_id: Option<String>,
    pub system_channel_id: Option<String>,
    pub join_messages: Option<bool>,
    pub screening: Option<Screening>,
    pub welcome_screen: Option<WelcomeScreen>,
}

#[derive(Deserialize, Serialize, Default)]
pub struct Screening {
    pub enabled: bool,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub rules: Vec<String>,
}

#[derive(Deserialize, Serialize, Default)]
pub struct WelcomeScreen {
    pub enabled: bool,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub channels: Vec<WelcomeChannel>,
}

#[derive(Deserialize, Serialize)]
pub struct WelcomeChannel {
    pub channel_id: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub emoji: Option<String>,
}

fn parse<T: for<'a> Deserialize<'a> + Default>(raw: &Option<String>) -> T {
    raw.as_deref()
        .and_then(|t| serde_json::from_str(t).ok())
        .unwrap_or_default()
}

/// New members of this server must accept its rules before they can talk.
pub fn screening_on(s: &Server) -> bool {
    s.community && parse::<Screening>(&s.screening).enabled
}

fn clip(s: &str, max: usize) -> String {
    s.trim().chars().take(max).collect()
}

/// A text or announcement channel in this server, or None for "".
async fn text_channel(state: &AppState, sid: u64, raw: &str, what: &str) -> ApiResult<Option<u64>> {
    if raw.is_empty() {
        return Ok(None);
    }
    let cid = id(raw)?;
    let ch = models::load_channel(&state.db, cid).await?;
    if !ch.is_some_and(|c| {
        c.server_id == Some(sid)
            && (c.kind == channel_type::TEXT || c.kind == channel_type::ANNOUNCEMENT)
    }) {
        return Err(ApiError::bad(format!(
            "Pick a text channel in this server for {what}."
        )));
    }
    Ok(Some(cid))
}

/// Apply the community part of a server update. Runs after the other settings, so a request can
/// raise the verification level and turn on Community at once.
pub async fn update_settings(
    state: &AppState,
    sid: u64,
    b: &Settings,
    changes: &mut serde_json::Map<String, Value>,
) -> ApiResult<()> {
    let before = models::load_server(&state.db, sid)
        .await?
        .ok_or(ApiError::NotFound("Server"))?;
    let was_screening = screening_on(&before);
    let mut community = before.community;

    if let Some(c) = &b.rules_channel_id {
        let cid = text_channel(state, sid, c, "rules").await?;
        sqlx::query("UPDATE servers SET rules_channel_id = ? WHERE id = ?")
            .bind(cid)
            .bind(sid)
            .execute(&state.db)
            .await?;
        changes.insert("rules_channel_id".into(), json!(cid.map(|c| c.to_string())));
    }
    if let Some(c) = &b.system_channel_id {
        let cid = text_channel(state, sid, c, "join messages").await?;
        sqlx::query("UPDATE servers SET system_channel_id = ? WHERE id = ?")
            .bind(cid)
            .bind(sid)
            .execute(&state.db)
            .await?;
        changes.insert(
            "system_channel_id".into(),
            json!(cid.map(|c| c.to_string())),
        );
    }
    if let Some(v) = b.join_messages {
        sqlx::query("UPDATE servers SET join_messages = ? WHERE id = ?")
            .bind(v)
            .bind(sid)
            .execute(&state.db)
            .await?;
        changes.insert("join_messages".into(), json!(v));
    }
    if let Some(v) = b.community {
        if v && !before.community && before.verification_level < 1 {
            return Err(ApiError::bad(
                "Community servers need a verification level of at least Low.",
            ));
        }
        sqlx::query("UPDATE servers SET community = ? WHERE id = ?")
            .bind(v)
            .bind(sid)
            .execute(&state.db)
            .await?;
        if !v {
            sqlx::query("UPDATE servers SET discoverable = FALSE WHERE id = ?")
                .bind(sid)
                .execute(&state.db)
                .await?;
        }
        community = v;
        changes.insert("community".into(), json!(v));
    }
    let needs_community = || {
        if community {
            Ok(())
        } else {
            Err(ApiError::bad("Turn on Community for this server first."))
        }
    };
    if let Some(sc) = &b.screening {
        if sc.enabled {
            needs_community()?;
        }
        let rules: Vec<String> = sc
            .rules
            .iter()
            .map(|r| clip(r, 300))
            .filter(|r| !r.is_empty())
            .collect();
        if rules.len() > 16 {
            return Err(ApiError::bad("Up to 16 rules."));
        }
        if sc.enabled && rules.is_empty() {
            return Err(ApiError::bad(
                "Add at least one rule before turning on screening.",
            ));
        }
        let clean = Screening {
            enabled: sc.enabled,
            description: sc
                .description
                .as_deref()
                .map(|d| clip(d, 300))
                .filter(|d| !d.is_empty()),
            rules,
        };
        sqlx::query("UPDATE servers SET screening = ? WHERE id = ?")
            .bind(serde_json::to_string(&clean).unwrap())
            .bind(sid)
            .execute(&state.db)
            .await?;
        changes.insert("screening".into(), json!(clean.enabled));
    }
    if let Some(w) = &b.welcome_screen {
        if w.enabled {
            needs_community()?;
        }
        if w.channels.len() > 5 {
            return Err(ApiError::bad("Up to 5 channels on the welcome screen."));
        }
        let mut channels = Vec::new();
        for c in &w.channels {
            let cid = id(&c.channel_id)?;
            let ok = models::load_channel(&state.db, cid)
                .await?
                .is_some_and(|ch| {
                    ch.server_id == Some(sid)
                        && ch.kind != channel_type::CATEGORY
                        && !models::is_thread(ch.kind)
                });
            if !ok {
                return Err(ApiError::bad(
                    "Welcome screen channels must be in this server.",
                ));
            }
            channels.push(WelcomeChannel {
                channel_id: cid.to_string(),
                description: clip(&c.description, 50),
                emoji: c
                    .emoji
                    .as_deref()
                    .map(|e| clip(e, 8))
                    .filter(|e| !e.is_empty()),
            });
        }
        let clean = WelcomeScreen {
            enabled: w.enabled,
            description: w
                .description
                .as_deref()
                .map(|d| clip(d, 140))
                .filter(|d| !d.is_empty()),
            channels,
        };
        sqlx::query("UPDATE servers SET welcome_screen = ? WHERE id = ?")
            .bind(serde_json::to_string(&clean).unwrap())
            .bind(sid)
            .execute(&state.db)
            .await?;
        changes.insert("welcome_screen".into(), json!(clean.enabled));
    }
    if let Some(cat) = &b.discovery_category {
        let cat = (!cat.is_empty()).then(|| cat.clone());
        if cat.as_deref().is_some_and(|c| !CATEGORIES.contains(&c)) {
            return Err(ApiError::bad("Unknown discovery category."));
        }
        sqlx::query("UPDATE servers SET discovery_category = ? WHERE id = ?")
            .bind(cat)
            .bind(sid)
            .execute(&state.db)
            .await?;
    }
    if let Some(k) = &b.discovery_keywords {
        let k = clip(k, 200);
        sqlx::query("UPDATE servers SET discovery_keywords = ? WHERE id = ?")
            .bind((!k.is_empty()).then_some(k))
            .bind(sid)
            .execute(&state.db)
            .await?;
    }
    if let Some(v) = b.discoverable {
        if v {
            needs_community()?;
            let s = models::load_server(&state.db, sid)
                .await?
                .ok_or(ApiError::NotFound("Server"))?;
            if s.description.as_deref().unwrap_or("").trim().is_empty() {
                return Err(ApiError::bad(
                    "Add a server description so people know what it's about.",
                ));
            }
            if s.discovery_category.is_none() {
                return Err(ApiError::bad("Pick a category for discovery."));
            }
        }
        sqlx::query("UPDATE servers SET discoverable = ? WHERE id = ?")
            .bind(v)
            .bind(sid)
            .execute(&state.db)
            .await?;
        changes.insert("discoverable".into(), json!(v));
    }

    // Screening turned off: everyone waiting gets in.
    let after = models::load_server(&state.db, sid)
        .await?
        .ok_or(ApiError::NotFound("Server"))?;
    if was_screening && !screening_on(&after) {
        let waiting: Vec<(u64,)> =
            sqlx::query_as("SELECT user_id FROM members WHERE server_id = ? AND pending")
                .bind(sid)
                .fetch_all(&state.db)
                .await?;
        sqlx::query("UPDATE members SET rules_accepted = TRUE, pending = NOT onboarded WHERE server_id = ?")
            .bind(sid)
            .execute(&state.db)
            .await?;
        for (uid,) in waiting {
            member_changed(state, sid, uid).await;
        }
    }
    Ok(())
}

pub async fn member_changed(state: &AppState, sid: u64, uid: u64) {
    if let Ok(Some(m)) = models::load_member(&state.db, sid, uid).await {
        state
            .gateway
            .dispatch(Target::Server(sid), "MEMBER_UPDATE", &m);
    }
    crate::routes::moderation::resync(state, sid, uid).await;
}

/// Post "X joined the server" in the system channel, if the server wants that.
pub async fn join_message(state: &AppState, server: &Server, user_id: u64) {
    if !server.join_messages {
        return;
    }
    let Some(cid) = server.system_channel_id else {
        return;
    };
    let Ok(Some(ch)) = models::load_channel(&state.db, cid).await else {
        return;
    };
    if ch.server_id != Some(server.id) {
        return;
    }
    let mid = state.id();
    let ok = sqlx::query(
        "INSERT INTO messages (id, channel_id, author_id, content, type) VALUES (?, ?, ?, '', ?)",
    )
    .bind(mid)
    .bind(cid)
    .bind(user_id)
    .bind(JOIN_MESSAGE_TYPE)
    .execute(&state.db)
    .await
    .is_ok();
    if !ok {
        return;
    }
    if let Ok(Some(mut msg)) = models::load_message(state, cid, mid, user_id).await {
        msg.server_id = Some(server.id.to_string());
        if let Ok(t) = crate::routes::channels::target_for(state, &ch).await {
            state.gateway.dispatch(t, "MESSAGE_CREATE", &msg);
        }
    }
}

/// PUT /servers/{id}/members/@me/screening: accept the rules.
pub async fn accept_screening(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
) -> ApiResult<Json<Value>> {
    let sid = id(&server_id)?;
    let changed = sqlx::query(
        "UPDATE members SET rules_accepted = TRUE, pending = NOT onboarded WHERE server_id = ? AND user_id = ? AND NOT rules_accepted",
    )
    .bind(sid)
    .bind(user.id)
    .execute(&state.db)
    .await?
    .rows_affected();
    if models::load_member(&state.db, sid, user.id)
        .await?
        .is_none()
    {
        return Err(ApiError::NotFound("Server"));
    }
    if changed > 0 {
        member_changed(&state, sid, user.id).await;
    }
    Ok(Json(json!({ "ok": true })))
}

// ---------- Discovery ----------

#[derive(Deserialize)]
pub struct DiscoveryQuery {
    q: Option<String>,
    category: Option<String>,
    offset: Option<u32>,
    limit: Option<u32>,
}

#[derive(sqlx::FromRow)]
struct Listing {
    id: u64,
    name: String,
    icon_url: Option<String>,
    description: Option<String>,
    discovery_category: Option<String>,
    discovery_keywords: Option<String>,
    member_count: i64,
    joined: i64,
}

/// GET /discovery: community servers that chose to be listed, biggest first.
pub async fn list(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<DiscoveryQuery>,
) -> ApiResult<Json<Value>> {
    let limit = q.limit.unwrap_or(24).clamp(1, 50);
    let offset = q.offset.unwrap_or(0).min(10_000);
    let mut sql = String::from(
        "SELECT s.id, s.name, s.icon_url, s.description, s.discovery_category, s.discovery_keywords, \
         (SELECT COUNT(*) FROM members m WHERE m.server_id = s.id) AS member_count, \
         EXISTS(SELECT 1 FROM members m WHERE m.server_id = s.id AND m.user_id = ?) AS joined \
         FROM servers s WHERE s.discoverable AND s.community",
    );
    let category = q.category.filter(|c| !c.is_empty());
    if category.is_some() {
        sql.push_str(" AND s.discovery_category = ?");
    }
    let term =
        q.q.map(|t| clip(&t, 100))
            .filter(|t| !t.is_empty())
            .map(|t| {
                let escaped = t
                    .replace('\\', "\\\\")
                    .replace('%', "\\%")
                    .replace('_', "\\_");
                format!("%{escaped}%")
            });
    if term.is_some() {
        sql.push_str(" AND (s.name LIKE ? OR s.description LIKE ? OR s.discovery_keywords LIKE ?)");
    }
    sql.push_str(" ORDER BY member_count DESC, s.id LIMIT ? OFFSET ?");
    let mut query = sqlx::query_as::<_, Listing>(&sql).bind(user.id);
    if let Some(c) = &category {
        query = query.bind(c);
    }
    if let Some(t) = &term {
        query = query.bind(t).bind(t).bind(t);
    }
    let rows = query
        .bind(limit + 1)
        .bind(offset)
        .fetch_all(state.read_db())
        .await?;
    let has_more = rows.len() > limit as usize;
    let servers: Vec<Value> = rows
        .into_iter()
        .take(limit as usize)
        .map(|r| {
            json!({
                "id": r.id.to_string(),
                "name": r.name,
                "icon_url": r.icon_url,
                "description": r.description,
                "category": r.discovery_category,
                "keywords": r.discovery_keywords
                    .map(|k| k.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect::<Vec<_>>())
                    .unwrap_or_default(),
                "member_count": r.member_count,
                "online_count": 0,
                "joined": r.joined != 0,
            })
        })
        .collect();
    Ok(Json(
        json!({ "servers": servers, "has_more": has_more, "categories": CATEGORIES }),
    ))
}

/// POST /discovery/{server_id}/join
pub async fn join(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
) -> ApiResult<Json<Value>> {
    let sid = id(&server_id)?;
    let s = models::load_server(&state.db, sid)
        .await?
        .filter(|s| s.discoverable && s.community)
        .ok_or(ApiError::NotFound("Server"))?;
    Ok(Json(
        crate::routes::invites::join(&state, s.id, user.id, None).await?,
    ))
}
