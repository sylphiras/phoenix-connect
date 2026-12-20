use super::id;
use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::gateway::{server_payload, Target};
use crate::models::{self, channel_type};
use crate::perms;
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

/// Server-level permissions, or 404 if the user isn't a member.
pub async fn member_perms(state: &AppState, server_id: u64, user_id: u64) -> ApiResult<u64> {
    perms::server_perms(&state.db, server_id, user_id)
        .await?
        .ok_or(ApiError::NotFound("Server"))
}

pub async fn owner_of(state: &AppState, server_id: u64) -> ApiResult<u64> {
    let s = models::load_server(&state.db, server_id)
        .await?
        .ok_or(ApiError::NotFound("Server"))?;
    Ok(s.owner_id)
}

/// Highest role position a member holds (the owner outranks everything).
pub async fn top_position(state: &AppState, server_id: u64, user_id: u64) -> ApiResult<i32> {
    if owner_of(state, server_id).await? == user_id {
        return Ok(i32::MAX);
    }
    let r: Option<(Option<i32>,)> = sqlx::query_as(
        "SELECT MAX(r.position) FROM member_roles mr JOIN roles r ON r.id = mr.role_id WHERE mr.server_id = ? AND mr.user_id = ?",
    )
    .bind(server_id)
    .bind(user_id)
    .fetch_optional(&state.db)
    .await?;
    Ok(r.and_then(|r| r.0).unwrap_or(0))
}

#[derive(Deserialize)]
pub struct CreateServer {
    name: String,
    description: Option<String>,
    icon_url: Option<String>,
}

pub async fn create(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<CreateServer>,
) -> ApiResult<Json<Value>> {
    let name: String = body.name.trim().chars().take(100).collect();
    if name.len() < 2 {
        return Err(ApiError::bad("Server names need at least 2 characters."));
    }
    let (joined,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM members WHERE user_id = ?")
        .bind(user.id)
        .fetch_one(&state.db)
        .await?;
    let max = crate::payments::max_servers(&state, user.id).await;
    if joined >= max {
        return Err(ApiError::forbidden(format!("You can be in up to {max} servers.")));
    }
    if body
        .icon_url
        .as_deref()
        .is_some_and(|i| !i.is_empty() && !crate::models::is_own_attachment(&state, i))
    {
        return Err(ApiError::bad("Upload the icon to this server first."));
    }
    let sid = state.id();
    let mut tx = state.db.begin().await?;
    sqlx::query(
        "INSERT INTO servers (id, name, description, icon_url, owner_id) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(sid)
    .bind(&name)
    .bind(
        body.description
            .map(|d| d.chars().take(1024).collect::<String>()),
    )
    .bind(body.icon_url.filter(|i| !i.is_empty()))
    .bind(user.id)
    .execute(&mut *tx)
    .await?;
    sqlx::query("INSERT INTO roles (id, server_id, name, position, permissions) VALUES (?, ?, '@everyone', 0, ?)")
        .bind(sid)
        .bind(sid)
        .bind(perms::DEFAULT_EVERYONE)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO members (server_id, user_id) VALUES (?, ?)")
        .bind(sid)
        .bind(user.id)
        .execute(&mut *tx)
        .await?;
    // Starter layout: two categories with a text and a voice channel.
    let text_cat = state.id();
    let voice_cat = state.id();
    let general = state.id();
    let layout: [(u64, u8, &str, Option<u64>, i32); 4] = [
        (text_cat, channel_type::CATEGORY, "Text Channels", None, 0),
        (general, channel_type::TEXT, "general", Some(text_cat), 0),
        (voice_cat, channel_type::CATEGORY, "Voice Channels", None, 1),
        (
            state.id(),
            channel_type::VOICE,
            "General",
            Some(voice_cat),
            0,
        ),
    ];
    for (cid, kind, cname, parent, pos) in layout {
        sqlx::query("INSERT INTO channels (id, server_id, type, name, parent_id, position) VALUES (?, ?, ?, ?, ?, ?)")
            .bind(cid)
            .bind(sid)
            .bind(kind)
            .bind(cname)
            .bind(parent)
            .bind(pos)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("UPDATE servers SET system_channel_id = ? WHERE id = ?")
        .bind(general)
        .bind(sid)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    let payload = server_payload(&state, sid, user.id)
        .await?
        .ok_or(ApiError::NotFound("Server"))?;
    state
        .gateway
        .dispatch(Target::Users(vec![user.id]), "SERVER_CREATE", &payload);
    Ok(Json(payload))
}

pub async fn get(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
) -> ApiResult<Json<Value>> {
    let sid = id(&server_id)?;
    member_perms(&state, sid, user.id).await?;
    Ok(Json(
        server_payload(&state, sid, user.id)
            .await?
            .ok_or(ApiError::NotFound("Server"))?,
    ))
}

#[derive(Deserialize)]
pub struct UpdateServer {
    name: Option<String>,
    description: Option<String>,
    icon_url: Option<String>,
    /// Flare Level 2 (animated at level 3).
    banner_url: Option<String>,
    /// Flare Level 3: a custom invite link. Empty to remove it.
    vanity_code: Option<String>,
    /// Transfer ownership (owner only).
    owner_id: Option<String>,
    verification_level: Option<u8>,
    /// 1 = moderators need 2FA (owner only, and the owner needs 2FA on to turn it on).
    mfa_level: Option<u8>,
    raid_protection: Option<bool>,
    /// A text channel id, or "" for none.
    alert_channel_id: Option<String>,
    /// Pause joins through invites for this many minutes (0 resumes).
    pause_joins_minutes: Option<u32>,
    #[serde(flatten)]
    community: crate::routes::community::Settings,
}

pub async fn update(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
    Json(body): Json<UpdateServer>,
) -> ApiResult<Json<models::Server>> {
    let sid = id(&server_id)?;
    perms::require(
        member_perms(&state, sid, user.id).await?,
        perms::MANAGE_SERVER,
        "manage this server",
    )?;
    if let Some(name) = body.name {
        let name: String = name.trim().chars().take(100).collect();
        if name.len() < 2 {
            return Err(ApiError::bad("Server names need at least 2 characters."));
        }
        sqlx::query("UPDATE servers SET name = ? WHERE id = ?")
            .bind(name)
            .bind(sid)
            .execute(&state.db)
            .await?;
    }
    if let Some(d) = body.description {
        let d: String = d.chars().take(1024).collect();
        sqlx::query("UPDATE servers SET description = ? WHERE id = ?")
            .bind((!d.is_empty()).then_some(d))
            .bind(sid)
            .execute(&state.db)
            .await?;
    }
    if let Some(icon) = body.icon_url {
        if !icon.is_empty() && !crate::models::is_own_attachment(&state, &icon) {
            return Err(ApiError::bad("Upload the icon to this server first."));
        }
        if !icon.is_empty()
            && !crate::flares::perks_for(&state, sid).await.animated_icon
            && is_animated_upload(&state, &icon).await?
        {
            return Err(crate::flares::needs_level(1, "An animated server icon"));
        }
        sqlx::query("UPDATE servers SET icon_url = ? WHERE id = ?")
            .bind((!icon.is_empty()).then_some(icon))
            .bind(sid)
            .execute(&state.db)
            .await?;
    }
    if let Some(banner) = body.banner_url {
        let perks = crate::flares::perks_for(&state, sid).await;
        if !banner.is_empty() {
            if !perks.banner {
                return Err(crate::flares::needs_level(2, "A server banner"));
            }
            if !banner.starts_with("/api/v1/attachments/") {
                return Err(ApiError::bad("Upload the banner to this server first."));
            }
            if !perks.animated_banner && is_animated_upload(&state, &banner).await? {
                return Err(crate::flares::needs_level(3, "An animated banner"));
            }
        }
        sqlx::query("UPDATE servers SET banner_url = ? WHERE id = ?")
            .bind((!banner.is_empty()).then_some(banner))
            .bind(sid)
            .execute(&state.db)
            .await?;
    }
    if let Some(code) = body.vanity_code {
        let code = code.trim().to_lowercase();
        if !code.is_empty() {
            if !crate::flares::perks_for(&state, sid).await.vanity_url {
                return Err(crate::flares::needs_level(3, "A custom invite link"));
            }
            if !(3..=32).contains(&code.len()) || !code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
                return Err(ApiError::bad("Custom invite links use 3 to 32 letters, numbers and dashes."));
            }
            let taken: Option<(u64,)> = sqlx::query_as("SELECT server_id FROM invites WHERE code = ?")
                .bind(&code)
                .fetch_optional(&state.db)
                .await?;
            if taken.is_some() {
                return Err(ApiError::Conflict("That invite link is taken.".into()));
            }
        }
        sqlx::query("UPDATE servers SET vanity_code = ? WHERE id = ?")
            .bind((!code.is_empty()).then_some(code))
            .bind(sid)
            .execute(&state.db)
            .await
            .map_err(|e| match e {
                sqlx::Error::Database(d) if d.message().contains("Duplicate") => {
                    ApiError::Conflict("That invite link is taken.".into())
                }
                e => e.into(),
            })?;
    }
    let mut changes = serde_json::Map::new();
    if let Some(v) = body.verification_level {
        if v > 3 {
            return Err(ApiError::bad("Verification level goes from 0 to 3."));
        }
        sqlx::query("UPDATE servers SET verification_level = ? WHERE id = ?")
            .bind(v)
            .bind(sid)
            .execute(&state.db)
            .await?;
        changes.insert("verification_level".into(), json!(v));
    }
    if let Some(v) = body.mfa_level {
        if owner_of(&state, sid).await? != user.id {
            return Err(ApiError::forbidden(
                "Only the owner can change the 2FA requirement.",
            ));
        }
        let me = models::load_me(&state.db, user.id).await?;
        if v > 0 && !me.mfa_enabled {
            return Err(ApiError::bad("Turn on 2FA for your own account first."));
        }
        sqlx::query("UPDATE servers SET mfa_level = ? WHERE id = ?")
            .bind(v.min(1))
            .bind(sid)
            .execute(&state.db)
            .await?;
        changes.insert("mfa_level".into(), json!(v.min(1)));
        // Moderators without 2FA just gained or lost permissions.
        let ids: Vec<(u64,)> = sqlx::query_as("SELECT user_id FROM members WHERE server_id = ?")
            .bind(sid)
            .fetch_all(&state.db)
            .await?;
        for (uid,) in ids {
            crate::routes::moderation::resync(&state, sid, uid).await;
        }
    }
    if let Some(v) = body.raid_protection {
        sqlx::query("UPDATE servers SET raid_protection = ? WHERE id = ?")
            .bind(v)
            .bind(sid)
            .execute(&state.db)
            .await?;
        changes.insert("raid_protection".into(), json!(v));
    }
    if let Some(c) = body.alert_channel_id {
        let cid = if c.is_empty() { None } else { Some(id(&c)?) };
        if let Some(cid) = cid {
            let ch = models::load_channel(&state.db, cid).await?;
            if !ch.is_some_and(|ch| ch.server_id == Some(sid) && ch.kind == channel_type::TEXT) {
                return Err(ApiError::bad(
                    "Pick a text channel in this server for alerts.",
                ));
            }
        }
        sqlx::query("UPDATE servers SET alert_channel_id = ? WHERE id = ?")
            .bind(cid)
            .bind(sid)
            .execute(&state.db)
            .await?;
        changes.insert("alert_channel_id".into(), json!(cid.map(|c| c.to_string())));
    }
    if let Some(m) = body.pause_joins_minutes {
        let until = (m > 0)
            .then(|| chrono::Utc::now() + chrono::Duration::minutes(m.min(7 * 24 * 60) as i64));
        sqlx::query("UPDATE servers SET joins_paused_until = ? WHERE id = ?")
            .bind(until)
            .bind(sid)
            .execute(&state.db)
            .await?;
        changes.insert("joins_paused_until".into(), json!(until));
    }
    crate::routes::community::update_settings(&state, sid, &body.community, &mut changes).await?;
    if let Some(new_owner) = body.owner_id {
        let new_owner = id(&new_owner)?;
        if owner_of(&state, sid).await? != user.id {
            return Err(ApiError::forbidden(
                "Only the owner can transfer the server.",
            ));
        }
        if models::load_member(&state.db, sid, new_owner)
            .await?
            .is_none()
        {
            return Err(ApiError::bad("The new owner must be a member."));
        }
        sqlx::query("UPDATE servers SET owner_id = ? WHERE id = ?")
            .bind(new_owner)
            .bind(sid)
            .execute(&state.db)
            .await?;
    }
    let s = models::load_server(&state.db, sid)
        .await?
        .ok_or(ApiError::NotFound("Server"))?;
    state
        .gateway
        .dispatch(Target::Server(sid), "SERVER_UPDATE", &s);
    changes.insert("name".into(), json!(s.name));
    crate::audit::log(
        &state,
        sid,
        Some(user.id),
        "server_update",
        None,
        None,
        Value::Object(changes),
    )
    .await;
    Ok(Json(s))
}

pub async fn remove(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
) -> ApiResult<Json<Value>> {
    let sid = id(&server_id)?;
    if owner_of(&state, sid).await? != user.id {
        return Err(ApiError::forbidden("Only the owner can delete the server."));
    }
    // Tell members before the rows disappear.
    state.gateway.dispatch(
        Target::Server(sid),
        "SERVER_DELETE",
        json!({ "id": sid.to_string() }),
    );
    sqlx::query("DELETE FROM servers WHERE id = ?")
        .bind(sid)
        .execute(&state.db)
        .await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct Page {
    limit: Option<u32>,
    after: Option<String>,
}

pub async fn members(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
    Query(page): Query<Page>,
) -> ApiResult<Json<Vec<Value>>> {
    let sid = id(&server_id)?;
    member_perms(&state, sid, user.id).await?;
    let limit = page.limit.unwrap_or(100).clamp(1, 1000);
    let after = page.after.as_deref().map(id).transpose()?.unwrap_or(0);
    let ids: Vec<(u64,)> = sqlx::query_as(
        "SELECT user_id FROM members WHERE server_id = ? AND user_id > ? ORDER BY user_id LIMIT ?",
    )
    .bind(sid)
    .bind(after)
    .bind(limit)
    .fetch_all(&state.db)
    .await?;
    let mut out = Vec::new();
    for (uid,) in ids {
        if let Some(m) = models::load_member(&state.db, sid, uid).await? {
            let mut v = serde_json::to_value(m).unwrap();
            v["status"] = json!(state.gateway.status_of(uid));
            v["activities"] = json!(state.gateway.activities_of(uid));
            out.push(v);
        }
    }
    Ok(Json(out))
}

/// Kick a member, or leave with `@me`.
pub async fn kick(
    State(state): State<AppState>,
    user: AuthUser,
    crate::audit::Reason(reason): crate::audit::Reason,
    Path((server_id, target)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let sid = id(&server_id)?;
    let target = if target == "@me" {
        user.id
    } else {
        id(&target)?
    };
    let owner = owner_of(&state, sid).await?;
    if target == owner {
        return Err(ApiError::bad(
            "The owner can't leave or be kicked. Transfer the server first.",
        ));
    }
    if target != user.id {
        perms::require(
            member_perms(&state, sid, user.id).await?,
            perms::KICK_MEMBERS,
            "kick members",
        )?;
        if top_position(&state, sid, target).await? >= top_position(&state, sid, user.id).await? {
            return Err(ApiError::forbidden(
                "You can only kick members below your highest role.",
            ));
        }
    }
    models::load_member(&state.db, sid, target)
        .await?
        .ok_or(ApiError::NotFound("Member"))?;
    crate::routes::moderation::remove_member(&state, sid, target).await?;
    if target != user.id {
        crate::audit::log(
            &state,
            sid,
            Some(user.id),
            "member_kick",
            Some(target),
            reason.as_deref(),
            Value::Null,
        )
        .await;
    }
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct UpdateMember {
    nickname: Option<String>,
    /// Your per-server profile (only for yourself). Empty clears a field.
    avatar_url: Option<String>,
    banner_url: Option<String>,
    bio: Option<String>,
    pronouns: Option<String>,
}

pub async fn update_member(
    State(state): State<AppState>,
    user: AuthUser,
    Path((server_id, target)): Path<(String, String)>,
    Json(body): Json<UpdateMember>,
) -> ApiResult<Json<models::Member>> {
    let sid = id(&server_id)?;
    let target = if target == "@me" {
        user.id
    } else {
        id(&target)?
    };
    let p = member_perms(&state, sid, user.id).await?;
    let profile = [
        ("avatar_url", &body.avatar_url, 512),
        ("banner_url", &body.banner_url, 512),
        ("bio", &body.bio, 512),
        ("pronouns", &body.pronouns, 40),
    ];
    if profile.iter().any(|(_, v, _)| v.is_some()) {
        if target != user.id {
            return Err(ApiError::forbidden("You can only change your own server profile."));
        }
        for (col, val, max) in profile {
            let Some(val) = val else { continue };
            let v: String = val.trim().chars().take(max).collect();
            if col.ends_with("_url") && !v.is_empty() && !v.starts_with("/api/v1/attachments/") {
                return Err(ApiError::bad("Upload the picture to this server first."));
            }
            // Column names come from the fixed list above, never from input.
            sqlx::query(&format!("UPDATE members SET {col} = ? WHERE server_id = ? AND user_id = ?"))
                .bind((!v.is_empty()).then_some(v))
                .bind(sid)
                .bind(target)
                .execute(&state.db)
                .await?;
        }
    }
    if body.nickname.is_none() {
        // Profile-only change.
    } else if target == user.id {
        perms::require(p, perms::CHANGE_NICKNAME, "change your nickname")?;
    } else {
        perms::require(
            p,
            perms::MANAGE_NICKNAMES,
            "change other members' nicknames",
        )?;
    }
    if let Some(n) = body.nickname {
        let n: String = n.trim().chars().take(64).collect();
        sqlx::query("UPDATE members SET nickname = ? WHERE server_id = ? AND user_id = ?")
            .bind((!n.is_empty()).then_some(n))
            .bind(sid)
            .bind(target)
            .execute(&state.db)
            .await?;
    }
    let m = models::load_member(&state.db, sid, target)
        .await?
        .ok_or(ApiError::NotFound("Member"))?;
    state
        .gateway
        .dispatch(Target::Server(sid), "MEMBER_UPDATE", &m);
    if target != user.id {
        crate::audit::log(
            &state,
            sid,
            Some(user.id),
            "member_update",
            Some(target),
            None,
            json!({ "nickname": m.nickname }),
        )
        .await;
    }
    Ok(Json(m))
}

pub async fn roles(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
) -> ApiResult<Json<Vec<models::Role>>> {
    let sid = id(&server_id)?;
    member_perms(&state, sid, user.id).await?;
    Ok(Json(models::load_roles(&state.db, sid).await?))
}

#[derive(Deserialize)]
pub struct RoleBody {
    name: Option<String>,
    color: Option<u32>,
    permissions: Option<String>,
    position: Option<i32>,
    hoist: Option<bool>,
    mentionable: Option<bool>,
}

pub(crate) async fn check_role_edit(
    state: &AppState,
    sid: u64,
    user: &AuthUser,
    position: i32,
    new_perms: Option<u64>,
) -> ApiResult<()> {
    let p = member_perms(state, sid, user.id).await?;
    perms::require(p, perms::MANAGE_ROLES, "manage roles")?;
    if position >= top_position(state, sid, user.id).await? {
        return Err(ApiError::forbidden(
            "You can only manage roles below your highest role.",
        ));
    }
    if let Some(np) = new_perms {
        if np & !p != 0 {
            return Err(ApiError::forbidden(
                "You can't grant permissions you don't have.",
            ));
        }
    }
    Ok(())
}

fn parse_perms(s: &Option<String>) -> ApiResult<Option<u64>> {
    s.as_deref()
        .map(|v| {
            v.parse::<u64>()
                .map(|n| n & perms::ALL)
                .map_err(|_| ApiError::bad("permissions must be a number string."))
        })
        .transpose()
}

pub async fn create_role(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
    Json(body): Json<RoleBody>,
) -> ApiResult<Json<models::Role>> {
    let sid = id(&server_id)?;
    let new_perms = parse_perms(&body.permissions)?;
    let (max_pos,): (Option<i32>,) =
        sqlx::query_as("SELECT MAX(position) FROM roles WHERE server_id = ?")
            .bind(sid)
            .fetch_one(&state.db)
            .await?;
    let position = body.position.unwrap_or(max_pos.unwrap_or(0) + 1).max(1);
    check_role_edit(&state, sid, &user, position, new_perms).await?;
    let rid = state.id();
    sqlx::query("INSERT INTO roles (id, server_id, name, color, position, permissions, hoist, mentionable) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(rid)
        .bind(sid)
        .bind(body.name.map(|n| n.chars().take(100).collect::<String>()).unwrap_or_else(|| "new role".into()))
        .bind(body.color.unwrap_or(0) & 0xFF_FFFF)
        .bind(position)
        .bind(new_perms.unwrap_or(0))
        .bind(body.hoist.unwrap_or(false))
        .bind(body.mentionable.unwrap_or(false))
        .execute(&state.db)
        .await?;
    let role = load_role(&state, sid, rid).await?;
    state
        .gateway
        .dispatch(Target::Server(sid), "ROLE_CREATE", &role);
    crate::audit::log(
        &state,
        sid,
        Some(user.id),
        "role_create",
        Some(role.id),
        None,
        json!({ "name": role.name }),
    )
    .await;
    Ok(Json(role))
}

pub(crate) async fn load_role(state: &AppState, sid: u64, rid: u64) -> ApiResult<models::Role> {
    let r: Option<models::Role> = sqlx::query_as(&format!(
        "SELECT {} FROM roles WHERE id = ? AND server_id = ?",
        models::ROLE_COLS
    ))
    .bind(rid)
    .bind(sid)
    .fetch_optional(&state.db)
    .await?;
    r.ok_or(ApiError::NotFound("Role"))
}

pub async fn update_role(
    State(state): State<AppState>,
    user: AuthUser,
    Path((server_id, role_id)): Path<(String, String)>,
    Json(body): Json<RoleBody>,
) -> ApiResult<Json<models::Role>> {
    let (sid, rid) = (id(&server_id)?, id(&role_id)?);
    let role = load_role(&state, sid, rid).await?;
    let new_perms = parse_perms(&body.permissions)?;
    check_role_edit(
        &state,
        sid,
        &user,
        if rid == sid { -1 } else { role.position },
        new_perms,
    )
    .await?;
    if let Some(n) = body.name.filter(|_| rid != sid) {
        sqlx::query("UPDATE roles SET name = ? WHERE id = ?")
            .bind(n.chars().take(100).collect::<String>())
            .bind(rid)
            .execute(&state.db)
            .await?;
    }
    if let Some(c) = body.color {
        sqlx::query("UPDATE roles SET color = ? WHERE id = ?")
            .bind(c & 0xFF_FFFF)
            .bind(rid)
            .execute(&state.db)
            .await?;
    }
    if let Some(p) = new_perms {
        sqlx::query("UPDATE roles SET permissions = ? WHERE id = ?")
            .bind(p)
            .bind(rid)
            .execute(&state.db)
            .await?;
    }
    if let Some(pos) = body.position.filter(|_| rid != sid) {
        check_role_edit(&state, sid, &user, pos.max(1), None).await?;
        sqlx::query("UPDATE roles SET position = ? WHERE id = ?")
            .bind(pos.max(1))
            .bind(rid)
            .execute(&state.db)
            .await?;
    }
    if let Some(h) = body.hoist {
        sqlx::query("UPDATE roles SET hoist = ? WHERE id = ?")
            .bind(h)
            .bind(rid)
            .execute(&state.db)
            .await?;
    }
    if let Some(m) = body.mentionable {
        sqlx::query("UPDATE roles SET mentionable = ? WHERE id = ?")
            .bind(m)
            .bind(rid)
            .execute(&state.db)
            .await?;
    }
    let role = load_role(&state, sid, rid).await?;
    state
        .gateway
        .dispatch(Target::Server(sid), "ROLE_UPDATE", &role);
    crate::audit::log(
        &state,
        sid,
        Some(user.id),
        "role_update",
        Some(role.id),
        None,
        json!({ "name": role.name, "permissions": role.permissions.to_string() }),
    )
    .await;
    Ok(Json(role))
}

pub async fn delete_role(
    State(state): State<AppState>,
    user: AuthUser,
    Path((server_id, role_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let (sid, rid) = (id(&server_id)?, id(&role_id)?);
    if rid == sid {
        return Err(ApiError::bad("The @everyone role can't be deleted."));
    }
    let role = load_role(&state, sid, rid).await?;
    check_role_edit(&state, sid, &user, role.position, None).await?;
    sqlx::query("DELETE FROM roles WHERE id = ?")
        .bind(rid)
        .execute(&state.db)
        .await?;
    state.gateway.dispatch(
        Target::Server(sid),
        "ROLE_DELETE",
        json!({ "server_id": sid.to_string(), "role_id": rid.to_string() }),
    );
    crate::audit::log(
        &state,
        sid,
        Some(user.id),
        "role_delete",
        Some(rid),
        None,
        json!({ "name": role.name }),
    )
    .await;
    Ok(Json(json!({ "ok": true })))
}

async fn member_role_change(
    state: &AppState,
    user: &AuthUser,
    sid: u64,
    target: u64,
    rid: u64,
    add: bool,
) -> ApiResult<Json<models::Member>> {
    if rid == sid {
        return Err(ApiError::bad("Everyone has the @everyone role."));
    }
    let role = load_role(state, sid, rid).await?;
    check_role_edit(state, sid, user, role.position, None).await?;
    models::load_member(&state.db, sid, target)
        .await?
        .ok_or(ApiError::NotFound("Member"))?;
    let q = if add {
        "INSERT IGNORE INTO member_roles (server_id, user_id, role_id) VALUES (?, ?, ?)"
    } else {
        "DELETE FROM member_roles WHERE server_id = ? AND user_id = ? AND role_id = ?"
    };
    sqlx::query(q)
        .bind(sid)
        .bind(target)
        .bind(rid)
        .execute(&state.db)
        .await?;
    let m = models::load_member(&state.db, sid, target)
        .await?
        .ok_or(ApiError::NotFound("Member"))?;
    state
        .gateway
        .dispatch(Target::Server(sid), "MEMBER_UPDATE", &m);
    crate::audit::log(
        state,
        sid,
        Some(user.id),
        if add {
            "member_role_add"
        } else {
            "member_role_remove"
        },
        Some(target),
        None,
        json!({ "role_id": rid.to_string(), "role_name": role.name }),
    )
    .await;
    crate::routes::moderation::resync(state, sid, target).await;
    Ok(Json(m))
}

pub async fn add_member_role(
    State(state): State<AppState>,
    user: AuthUser,
    Path((server_id, target, role_id)): Path<(String, String, String)>,
) -> ApiResult<Json<models::Member>> {
    member_role_change(
        &state,
        &user,
        id(&server_id)?,
        id(&target)?,
        id(&role_id)?,
        true,
    )
    .await
}

pub async fn remove_member_role(
    State(state): State<AppState>,
    user: AuthUser,
    Path((server_id, target, role_id)): Path<(String, String, String)>,
) -> ApiResult<Json<models::Member>> {
    member_role_change(
        &state,
        &user,
        id(&server_id)?,
        id(&target)?,
        id(&role_id)?,
        false,
    )
    .await
}

/// Is this upload a GIF or animated PNG?
async fn is_animated_upload(state: &AppState, url: &str) -> ApiResult<bool> {
    let Some(aid) = url
        .strip_prefix("/api/v1/attachments/")
        .and_then(|r| r.split('/').next())
        .and_then(|s| s.parse::<u64>().ok())
    else {
        return Ok(false);
    };
    let t: Option<(String,)> = sqlx::query_as("SELECT content_type FROM attachments WHERE id = ?")
        .bind(aid)
        .fetch_optional(&state.db)
        .await?;
    Ok(t.is_some_and(|t| t.0 == "image/gif" || t.0 == "image/apng"))
}
