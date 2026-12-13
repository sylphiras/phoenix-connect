use super::id;
use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::gateway::{server_payload, Target};
use crate::models::{self, channel_type};
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

pub mod rel {
    pub const FRIEND: u8 = 1;
    pub const BLOCKED: u8 = 2;
    pub const INCOMING: u8 = 3;
    pub const OUTGOING: u8 = 4;
}

pub async fn me(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<models::Me>> {
    Ok(Json(models::load_me(&state.db, user.id).await?))
}

#[derive(Deserialize)]
pub struct UpdateMe {
    display_name: Option<String>,
    avatar_url: Option<String>,
    banner_url: Option<String>,
    bio: Option<String>,
    pronouns: Option<String>,
    status_text: Option<String>,
    #[serde(default, deserialize_with = "crate::models::double_option")]
    accent_color: Option<Option<u32>>,
    /// Built-in cosmetics: an id from COSMETICS, or "" / null to clear.
    #[serde(default, deserialize_with = "crate::models::double_option")]
    avatar_decoration: Option<Option<String>>,
    #[serde(default, deserialize_with = "crate::models::double_option")]
    profile_effect: Option<Option<String>>,
    #[serde(default, deserialize_with = "crate::models::double_option")]
    nameplate: Option<Option<String>>,
    #[serde(default, deserialize_with = "crate::models::double_option")]
    theme_primary: Option<Option<u32>>,
    #[serde(default, deserialize_with = "crate::models::double_option")]
    theme_accent: Option<Option<u32>>,
}

/// Phoenix's own cosmetics. All free; the client draws them. Keep in step with web/lib/cosmetics.ts.
pub const DECORATIONS: &[&str] = &["ember_ring", "flame_crown", "phoenix_wings", "halo", "starfield", "frost", "leafy", "neon", "rainbow", "crescent"];
pub const EFFECTS: &[&str] = &["embers", "snowfall", "sparkles", "aurora", "hearts", "confetti", "rain", "fireflies"];
pub const NAMEPLATES: &[&str] = &["sunset", "ocean", "forest", "midnight", "candy", "lava", "aurora", "gold"];

fn clean(v: Option<String>, max: usize) -> Option<Option<String>> {
    v.map(|s| {
        let s: String = s.trim().chars().take(max).collect();
        (!s.is_empty()).then_some(s)
    })
}

pub async fn update_me(
    State(state): State<AppState>,
    user: AuthUser,
    Json(b): Json<UpdateMe>,
) -> ApiResult<Json<models::Me>> {
    for url in [&b.avatar_url, &b.banner_url].into_iter().flatten() {
        let url = url.trim();
        if !url.is_empty() && !url.starts_with("/api/v1/attachments/") {
            return Err(ApiError::bad("Upload the picture to this server first."));
        }
    }
    let fields = [
        ("display_name", clean(b.display_name, 64)),
        ("avatar_url", clean(b.avatar_url, 512)),
        ("banner_url", clean(b.banner_url, 512)),
        ("bio", clean(b.bio, 512)),
        ("pronouns", clean(b.pronouns, 40)),
        ("status_text", clean(b.status_text, 128)),
    ];
    for (col, val) in fields {
        if let Some(val) = val {
            // Column names come from the fixed list above, never from input.
            sqlx::query(&format!("UPDATE users SET {col} = ? WHERE id = ?"))
                .bind(val)
                .bind(user.id)
                .execute(&state.db)
                .await?;
        }
    }
    if let Some(color) = b.accent_color {
        if color.is_some_and(|c| c > 0xFF_FFFF) {
            return Err(ApiError::bad("accent_color must be a 24-bit color"));
        }
        sqlx::query("UPDATE users SET accent_color = ? WHERE id = ?")
            .bind(color)
            .bind(user.id)
            .execute(&state.db)
            .await?;
    }
    for (col, val, allowed) in [
        ("avatar_decoration", b.avatar_decoration, DECORATIONS),
        ("profile_effect", b.profile_effect, EFFECTS),
        ("nameplate", b.nameplate, NAMEPLATES),
    ] {
        let Some(val) = val else { continue };
        let val = val.filter(|v| !v.is_empty());
        if val.as_deref().is_some_and(|v| !allowed.contains(&v)) {
            return Err(ApiError::bad(format!("Unknown {}.", col.replace('_', " "))));
        }
        sqlx::query(&format!("UPDATE users SET {col} = ? WHERE id = ?"))
            .bind(val)
            .bind(user.id)
            .execute(&state.db)
            .await?;
    }
    for (col, val) in [("theme_primary", b.theme_primary), ("theme_accent", b.theme_accent)] {
        let Some(val) = val else { continue };
        if val.is_some_and(|c| c > 0xFF_FFFF) {
            return Err(ApiError::bad("Theme colors must be 24-bit colors."));
        }
        sqlx::query(&format!("UPDATE users SET {col} = ? WHERE id = ?"))
            .bind(val)
            .bind(user.id)
            .execute(&state.db)
            .await?;
    }
    let me = models::load_me(&state.db, user.id).await?;
    let audience = models::presence_audience(&state.db, user.id).await?;
    state
        .gateway
        .dispatch(Target::Users(audience), "USER_UPDATE", &me.user);
    Ok(Json(me))
}

pub async fn get_user(
    State(state): State<AppState>,
    _user: AuthUser,
    Path(user_id): Path<String>,
) -> ApiResult<Json<models::User>> {
    let u = models::load_user(&state.db, id(&user_id)?)
        .await?
        .ok_or(ApiError::NotFound("User"))?;
    Ok(Json(u))
}

pub async fn my_servers(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<Vec<Value>>> {
    let ids: Vec<(u64,)> =
        sqlx::query_as("SELECT server_id FROM members WHERE user_id = ? ORDER BY joined_at")
            .bind(user.id)
            .fetch_all(&state.db)
            .await?;
    let mut out = Vec::new();
    for (sid,) in ids {
        if let Some(v) = server_payload(&state, sid, user.id).await? {
            out.push(v);
        }
    }
    Ok(Json(out))
}

pub async fn my_dms(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<Vec<models::Channel>>> {
    let ids: Vec<(u64,)> = sqlx::query_as(
        "SELECT channel_id FROM channel_recipients WHERE user_id = ? ORDER BY channel_id DESC",
    )
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;
    let mut out = Vec::new();
    for (cid,) in ids {
        if let Some(c) = models::load_channel(&state.db, cid).await? {
            out.push(c);
        }
    }
    Ok(Json(out))
}

#[derive(Deserialize)]
pub struct OpenDm {
    recipient_ids: Vec<String>,
    name: Option<String>,
}

async fn relationship(state: &AppState, a: u64, b: u64) -> ApiResult<Option<u8>> {
    let r: Option<(u8,)> =
        sqlx::query_as("SELECT type FROM relationships WHERE user_id = ? AND other_id = ?")
            .bind(a)
            .bind(b)
            .fetch_optional(&state.db)
            .await?;
    Ok(r.map(|r| r.0))
}

/// Open (or reuse) a DM with one person, or create a group DM with up to 9 friends.
pub async fn open_dm(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<OpenDm>,
) -> ApiResult<Json<models::Channel>> {
    let mut others: Vec<u64> = body
        .recipient_ids
        .iter()
        .map(|s| id(s))
        .collect::<Result<_, _>>()?;
    others.sort_unstable();
    others.dedup();
    others.retain(|x| *x != user.id);
    if others.is_empty() || others.len() > 9 {
        return Err(ApiError::bad("Pick 1 to 9 people."));
    }
    for o in &others {
        if models::load_user(&state.db, *o).await?.is_none() {
            return Err(ApiError::NotFound("User"));
        }
        if relationship(&state, *o, user.id).await? == Some(rel::BLOCKED)
            || relationship(&state, user.id, *o).await? == Some(rel::BLOCKED)
        {
            return Err(ApiError::forbidden("You can't message this person."));
        }
        if others.len() > 1 && relationship(&state, user.id, *o).await? != Some(rel::FRIEND) {
            return Err(ApiError::forbidden(
                "Group DMs can only include your friends.",
            ));
        }
        if others.len() == 1
            && relationship(&state, user.id, *o).await? != Some(rel::FRIEND)
            && !(super::profile::share_server(&state, user.id, *o).await?
                && super::profile::allows_server_dms(&state, *o).await?)
        {
            return Err(ApiError::forbidden(
                "This person only accepts messages from friends.",
            ));
        }
    }
    if others.len() == 1 {
        let existing: Option<(u64,)> = sqlx::query_as(
            "SELECT c.id FROM channels c \
             JOIN channel_recipients a ON a.channel_id = c.id AND a.user_id = ? \
             JOIN channel_recipients b ON b.channel_id = c.id AND b.user_id = ? \
             WHERE c.type = ? LIMIT 1",
        )
        .bind(user.id)
        .bind(others[0])
        .bind(channel_type::DM)
        .fetch_optional(&state.db)
        .await?;
        if let Some((cid,)) = existing {
            return Ok(Json(
                models::load_channel(&state.db, cid)
                    .await?
                    .ok_or(ApiError::NotFound("Channel"))?,
            ));
        }
    }
    let cid = state.id();
    let kind = if others.len() == 1 {
        channel_type::DM
    } else {
        channel_type::GROUP_DM
    };
    let mut tx = state.db.begin().await?;
    sqlx::query(
        "INSERT INTO channels (id, server_id, type, name, owner_id) VALUES (?, NULL, ?, ?, ?)",
    )
    .bind(cid)
    .bind(kind)
    .bind(
        body.name
            .filter(|_| kind == channel_type::GROUP_DM)
            .map(|n| n.chars().take(100).collect::<String>()),
    )
    .bind((kind == channel_type::GROUP_DM).then_some(user.id))
    .execute(&mut *tx)
    .await?;
    let mut everyone = others.clone();
    everyone.push(user.id);
    for u in &everyone {
        sqlx::query("INSERT INTO channel_recipients (channel_id, user_id) VALUES (?, ?)")
            .bind(cid)
            .bind(u)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    let ch = models::load_channel(&state.db, cid)
        .await?
        .ok_or(ApiError::NotFound("Channel"))?;
    state
        .gateway
        .dispatch(Target::Users(everyone), "CHANNEL_CREATE", &ch);
    Ok(Json(ch))
}

pub async fn relationships_json(state: &AppState, user_id: u64) -> ApiResult<Vec<Value>> {
    let rows: Vec<(u64, u8, Option<String>)> = sqlx::query_as(
        "SELECT other_id, type, nickname FROM relationships WHERE user_id = ? ORDER BY created_at",
    )
    .bind(user_id)
    .fetch_all(&state.db)
    .await?;
    let mut out = Vec::new();
    for (other, kind, nickname) in rows {
        if let Some(u) = models::load_user(&state.db, other).await? {
            out.push(
                json!({ "id": other.to_string(), "type": kind, "nickname": nickname, "user": u }),
            );
        }
    }
    Ok(out)
}

pub async fn relationships(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<Vec<Value>>> {
    Ok(Json(relationships_json(&state, user.id).await?))
}

async fn set_rel(state: &AppState, a: u64, b: u64, kind: u8) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO relationships (user_id, other_id, type) VALUES (?, ?, ?) ON DUPLICATE KEY UPDATE type = VALUES(type)",
    )
    .bind(a)
    .bind(b)
    .bind(kind)
    .execute(&state.db)
    .await?;
    Ok(())
}

async fn clear_rel(state: &AppState, a: u64, b: u64) -> ApiResult<()> {
    sqlx::query("DELETE FROM relationships WHERE user_id = ? AND other_id = ?")
        .bind(a)
        .bind(b)
        .execute(&state.db)
        .await?;
    Ok(())
}

async fn notify_rel(state: &AppState, a: u64, b: u64) -> ApiResult<()> {
    for (me, other) in [(a, b), (b, a)] {
        let kind = relationship(state, me, other).await?;
        let user = models::load_user(&state.db, other).await?;
        match kind {
            Some(k) => state.gateway.dispatch(
                Target::Users(vec![me]),
                "RELATIONSHIP_ADD",
                json!({ "id": other.to_string(), "type": k, "user": user }),
            ),
            None => state.gateway.dispatch(
                Target::Users(vec![me]),
                "RELATIONSHIP_REMOVE",
                json!({ "id": other.to_string() }),
            ),
        }
    }
    Ok(())
}

/// Send a friend request (or accept one) by username.
#[derive(Deserialize)]
pub struct FriendRequest {
    username: String,
}

pub async fn send_friend_request(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<FriendRequest>,
) -> ApiResult<Json<Value>> {
    let target: Option<(u64,)> = sqlx::query_as("SELECT id FROM users WHERE username = ?")
        .bind(body.username.trim().to_lowercase())
        .fetch_optional(&state.db)
        .await?;
    let Some((other,)) = target else {
        return Err(ApiError::NotFound("User"));
    };
    befriend(&state, user.id, other).await
}

async fn befriend(state: &AppState, me: u64, other: u64) -> ApiResult<Json<Value>> {
    if other == me {
        return Err(ApiError::bad("You can't add yourself."));
    }
    if relationship(state, other, me).await? == Some(rel::BLOCKED) {
        // Don't reveal the block; just pretend it went through.
        return Ok(Json(json!({ "type": rel::OUTGOING })));
    }
    let kind = match relationship(state, me, other).await? {
        Some(rel::FRIEND) => return Ok(Json(json!({ "type": rel::FRIEND }))),
        Some(rel::INCOMING) => {
            set_rel(state, me, other, rel::FRIEND).await?;
            set_rel(state, other, me, rel::FRIEND).await?;
            rel::FRIEND
        }
        _ => {
            if !super::profile::accepts_friend_request(state, me, other).await? {
                return Err(ApiError::forbidden(
                    "This person isn't accepting friend requests from you.",
                ));
            }
            set_rel(state, me, other, rel::OUTGOING).await?;
            set_rel(state, other, me, rel::INCOMING).await?;
            rel::OUTGOING
        }
    };
    notify_rel(state, me, other).await?;
    Ok(Json(json!({ "type": kind })))
}

#[derive(Deserialize)]
pub struct PutRelationship {
    /// 1 = accept/send friend request, 2 = block.
    #[serde(rename = "type", default = "one")]
    kind: u8,
    nickname: Option<String>,
}

fn one() -> u8 {
    1
}

pub async fn put_relationship(
    State(state): State<AppState>,
    user: AuthUser,
    Path(other): Path<String>,
    Json(body): Json<PutRelationship>,
) -> ApiResult<Json<Value>> {
    let other = id(&other)?;
    if models::load_user(&state.db, other).await?.is_none() {
        return Err(ApiError::NotFound("User"));
    }
    if let Some(nick) = body.nickname {
        let nick: String = nick.trim().chars().take(64).collect();
        sqlx::query("UPDATE relationships SET nickname = ? WHERE user_id = ? AND other_id = ?")
            .bind((!nick.is_empty()).then_some(nick))
            .bind(user.id)
            .bind(other)
            .execute(&state.db)
            .await?;
    }
    match body.kind {
        rel::FRIEND => befriend(&state, user.id, other).await,
        rel::BLOCKED => {
            set_rel(&state, user.id, other, rel::BLOCKED).await?;
            if relationship(&state, other, user.id).await? != Some(rel::BLOCKED) {
                clear_rel(&state, other, user.id).await?;
            }
            notify_rel(&state, user.id, other).await?;
            Ok(Json(json!({ "type": rel::BLOCKED })))
        }
        _ => Err(ApiError::bad("type must be 1 (friend) or 2 (block).")),
    }
}

/// Unfriend, cancel or decline a request, or unblock.
pub async fn delete_relationship(
    State(state): State<AppState>,
    user: AuthUser,
    Path(other): Path<String>,
) -> ApiResult<Json<Value>> {
    let other = id(&other)?;
    let mine = relationship(&state, user.id, other).await?;
    clear_rel(&state, user.id, other).await?;
    if mine != Some(rel::BLOCKED)
        && relationship(&state, other, user.id).await? != Some(rel::BLOCKED)
    {
        clear_rel(&state, other, user.id).await?;
    }
    notify_rel(&state, user.id, other).await?;
    Ok(Json(json!({ "ok": true })))
}
