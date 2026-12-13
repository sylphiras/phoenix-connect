use super::id;
use super::servers::member_perms;
use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::gateway::Target;
use crate::models::{self, channel_type};
use crate::perms;
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

/// Where events about this channel go.
pub async fn target_for(state: &AppState, ch: &models::Channel) -> ApiResult<Target> {
    Ok(match ch.server_id {
        Some(server_id) => Target::ServerChannel {
            server_id,
            channel_id: ch.id,
        },
        None => Target::Users(models::recipient_ids(&state.db, ch.id).await?),
    })
}

pub async fn list(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
) -> ApiResult<Json<Vec<models::Channel>>> {
    let sid = id(&server_id)?;
    member_perms(&state, sid, user.id).await?;
    let mut out = Vec::new();
    for ch in models::load_server_channels(&state.db, sid).await? {
        if perms::channel_perms(&state.db, ch.id, user.id).await? & perms::VIEW_CHANNEL != 0 {
            out.push(ch);
        }
    }
    Ok(Json(out))
}

fn clean_channel_name(kind: u8, name: &str) -> ApiResult<String> {
    let name = name.trim();
    let name: String = if kind == channel_type::TEXT || kind == channel_type::ANNOUNCEMENT {
        // Text channel names are lowercase with dashes, like #general-chat.
        name.to_lowercase()
            .chars()
            .map(|c| if c.is_whitespace() { '-' } else { c })
            .filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_')
            .take(100)
            .collect()
    } else {
        name.chars().take(100).collect()
    };
    if name.is_empty() {
        return Err(ApiError::bad("Channel names can't be empty."));
    }
    Ok(name)
}

#[derive(Deserialize)]
pub struct CreateChannel {
    name: String,
    #[serde(rename = "type", default)]
    kind: u8,
    topic: Option<String>,
    parent_id: Option<String>,
    position: Option<i32>,
}

pub async fn create(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
    Json(body): Json<CreateChannel>,
) -> ApiResult<Json<models::Channel>> {
    let sid = id(&server_id)?;
    perms::require(
        member_perms(&state, sid, user.id).await?,
        perms::MANAGE_CHANNELS,
        "manage channels",
    )?;
    if !channel_type::is_server_type(body.kind) {
        return Err(ApiError::bad(
            "type must be 0 (text), 2 (voice), 4 (category), 5 (announcement), 13 (stage), 15 (forum) or 16 (media).",
        ));
    }
    let parent = body.parent_id.as_deref().map(id).transpose()?;
    if let Some(p) = parent {
        let pc = models::load_channel(&state.db, p)
            .await?
            .ok_or(ApiError::NotFound("Category"))?;
        if pc.server_id != Some(sid)
            || pc.kind != channel_type::CATEGORY
            || body.kind == channel_type::CATEGORY
        {
            return Err(ApiError::bad(
                "parent_id must be a category in this server.",
            ));
        }
    }
    let name = clean_channel_name(body.kind, &body.name)?;
    let (max_pos,): (Option<i32>,) = sqlx::query_as(
        "SELECT MAX(position) FROM channels WHERE server_id = ? AND parent_id <=> ?",
    )
    .bind(sid)
    .bind(parent)
    .fetch_one(&state.db)
    .await?;
    let cid = state.id();
    sqlx::query("INSERT INTO channels (id, server_id, type, name, topic, parent_id, position) VALUES (?, ?, ?, ?, ?, ?, ?)")
        .bind(cid)
        .bind(sid)
        .bind(body.kind)
        .bind(name)
        .bind(body.topic.map(|t| t.chars().take(1024).collect::<String>()))
        .bind(parent)
        .bind(body.position.unwrap_or(max_pos.map(|p| p + 1).unwrap_or(0)))
        .execute(&state.db)
        .await?;
    let ch = models::load_channel(&state.db, cid)
        .await?
        .ok_or(ApiError::NotFound("Channel"))?;
    state.gateway.dispatch(
        Target::ServerChannel {
            server_id: sid,
            channel_id: cid,
        },
        "CHANNEL_CREATE",
        &ch,
    );
    crate::audit::log(
        &state,
        sid,
        Some(user.id),
        "channel_create",
        Some(cid),
        None,
        json!({ "name": ch.name, "type": ch.kind }),
    )
    .await;
    Ok(Json(ch))
}

/// Load a channel the user can see, with their permissions in it.
pub async fn visible_channel(
    state: &AppState,
    channel_id: u64,
    user_id: u64,
) -> ApiResult<(models::Channel, u64)> {
    let ch = models::load_channel(&state.db, channel_id)
        .await?
        .ok_or(ApiError::NotFound("Channel"))?;
    let p = perms::channel_perms(&state.db, channel_id, user_id).await?;
    if p & perms::VIEW_CHANNEL == 0 {
        return Err(ApiError::NotFound("Channel"));
    }
    Ok((ch, p))
}

pub async fn get(
    State(state): State<AppState>,
    user: AuthUser,
    Path(channel_id): Path<String>,
) -> ApiResult<Json<models::Channel>> {
    Ok(Json(
        visible_channel(&state, id(&channel_id)?, user.id).await?.0,
    ))
}

#[derive(Deserialize)]
pub struct UpdateChannel {
    name: Option<String>,
    topic: Option<String>,
    position: Option<i32>,
    parent_id: Option<Option<String>>,
    slowmode_seconds: Option<u32>,
    // Forum and media channels
    available_tags: Option<Vec<models::ForumTag>>,
    default_sort: Option<u8>,
    // Threads
    archived: Option<bool>,
    locked: Option<bool>,
    auto_archive_minutes: Option<u32>,
    applied_tags: Option<Vec<String>>,
}

pub async fn update(
    State(state): State<AppState>,
    user: AuthUser,
    Path(channel_id): Path<String>,
    Json(body): Json<UpdateChannel>,
) -> ApiResult<Json<models::Channel>> {
    let cid = id(&channel_id)?;
    let (ch, p) = visible_channel(&state, cid, user.id).await?;
    if models::is_thread(ch.kind) {
        let t = super::threads::update(
            &state,
            &user,
            ch,
            p,
            super::threads::UpdateThread {
                name: body.name,
                archived: body.archived,
                locked: body.locked,
                auto_archive_minutes: body.auto_archive_minutes,
                applied_tags: body.applied_tags,
            },
        )
        .await?;
        return Ok(Json(t));
    }
    if ch.kind == channel_type::GROUP_DM {
        // Any member of a group DM can rename it.
        if let Some(n) = body.name {
            sqlx::query("UPDATE channels SET name = ? WHERE id = ?")
                .bind(n.chars().take(100).collect::<String>())
                .bind(cid)
                .execute(&state.db)
                .await?;
        }
    } else {
        let Some(sid) = ch.server_id else {
            return Err(ApiError::bad("DMs can't be edited."));
        };
        perms::require(p, perms::MANAGE_CHANNELS, "manage channels")?;
        if let Some(n) = body.name {
            sqlx::query("UPDATE channels SET name = ? WHERE id = ?")
                .bind(clean_channel_name(ch.kind, &n)?)
                .bind(cid)
                .execute(&state.db)
                .await?;
        }
        if let Some(t) = body.topic {
            let t: String = t.chars().take(1024).collect();
            sqlx::query("UPDATE channels SET topic = ? WHERE id = ?")
                .bind((!t.is_empty()).then_some(t))
                .bind(cid)
                .execute(&state.db)
                .await?;
        }
        if let Some(tags) = body.available_tags {
            if !models::has_posts(ch.kind) {
                return Err(ApiError::bad("Only forum and media channels have tags."));
            }
            let tags = super::threads::clean_forum_tags(&state, tags)?;
            sqlx::query("UPDATE channels SET available_tags = ? WHERE id = ?")
                .bind(serde_json::to_string(&tags).unwrap())
                .bind(cid)
                .execute(&state.db)
                .await?;
        }
        if let Some(s) = body.default_sort {
            sqlx::query("UPDATE channels SET default_sort = ? WHERE id = ?")
                .bind(s.min(1))
                .bind(cid)
                .execute(&state.db)
                .await?;
        }
        if let Some(pos) = body.position {
            sqlx::query("UPDATE channels SET position = ? WHERE id = ?")
                .bind(pos)
                .bind(cid)
                .execute(&state.db)
                .await?;
        }
        if let Some(s) = body.slowmode_seconds {
            sqlx::query("UPDATE channels SET slowmode_seconds = ? WHERE id = ?")
                .bind(s.min(21_600))
                .bind(cid)
                .execute(&state.db)
                .await?;
        }
        if let Some(parent) = body.parent_id {
            let parent = parent.as_deref().map(id).transpose()?;
            if let Some(pid) = parent {
                let pc = models::load_channel(&state.db, pid)
                    .await?
                    .ok_or(ApiError::NotFound("Category"))?;
                if pc.server_id != Some(sid)
                    || pc.kind != channel_type::CATEGORY
                    || ch.kind == channel_type::CATEGORY
                {
                    return Err(ApiError::bad(
                        "parent_id must be a category in this server.",
                    ));
                }
            }
            sqlx::query("UPDATE channels SET parent_id = ? WHERE id = ?")
                .bind(parent)
                .bind(cid)
                .execute(&state.db)
                .await?;
        }
    }
    let ch = models::load_channel(&state.db, cid)
        .await?
        .ok_or(ApiError::NotFound("Channel"))?;
    let target = target_for(&state, &ch).await?;
    state.gateway.dispatch(target, "CHANNEL_UPDATE", &ch);
    if let Some(sid) = ch.server_id {
        crate::audit::log(
            &state,
            sid,
            Some(user.id),
            "channel_update",
            Some(cid),
            None,
            json!({ "name": ch.name, "topic": ch.topic, "slowmode_seconds": ch.slowmode_seconds }),
        )
        .await;
    }
    Ok(Json(ch))
}

pub async fn remove(
    State(state): State<AppState>,
    user: AuthUser,
    Path(channel_id): Path<String>,
) -> ApiResult<Json<Value>> {
    let cid = id(&channel_id)?;
    let (ch, p) = visible_channel(&state, cid, user.id).await?;
    let payload =
        json!({ "id": cid.to_string(), "server_id": ch.server_id.map(|s| s.to_string()) });
    if models::is_thread(ch.kind) {
        let sid = ch.server_id.ok_or(ApiError::NotFound("Thread"))?;
        if p & (perms::MANAGE_THREADS | perms::ADMINISTRATOR) == 0 {
            return Err(ApiError::forbidden("Only moderators can delete threads."));
        }
        let mut payload = payload.clone();
        payload["parent_id"] = json!(ch.parent_id.map(|p| p.to_string()));
        state
            .gateway
            .dispatch(Target::Server(sid), "THREAD_DELETE", &payload);
        let files: Vec<(u64,)> = sqlx::query_as("SELECT id FROM attachments WHERE channel_id = ?")
            .bind(cid)
            .fetch_all(&state.db)
            .await?;
        sqlx::query("DELETE FROM channels WHERE id = ?")
            .bind(cid)
            .execute(&state.db)
            .await?;
        super::attachments::delete_files(
            &state,
            &files.into_iter().map(|f| f.0).collect::<Vec<_>>(),
        )
        .await;
        crate::audit::log(
            &state,
            sid,
            Some(user.id),
            "thread_delete",
            Some(cid),
            None,
            json!({ "name": ch.name }),
        )
        .await;
        return Ok(Json(json!({ "ok": true })));
    }
    if ch.nest_id.is_some() {
        return Err(ApiError::bad("Leave or delete the Nest instead."));
    }
    match ch.server_id {
        Some(sid) => {
            perms::require(p, perms::MANAGE_CHANNELS, "manage channels")?;
            // Whole server: the channel is gone by the time per-channel checks would run.
            state
                .gateway
                .dispatch(Target::Server(sid), "CHANNEL_DELETE", &payload);
            // Children of a deleted category move to the top level.
            sqlx::query("UPDATE channels SET parent_id = NULL WHERE parent_id = ?")
                .bind(cid)
                .execute(&state.db)
                .await?;
            sqlx::query("DELETE FROM channels WHERE id = ?")
                .bind(cid)
                .execute(&state.db)
                .await?;
        }
        None => {
            // Closing a DM just leaves it (group DMs) or hides it for now (1:1 DMs keep history).
            if ch.kind == channel_type::GROUP_DM {
                sqlx::query("DELETE FROM channel_recipients WHERE channel_id = ? AND user_id = ?")
                    .bind(cid)
                    .bind(user.id)
                    .execute(&state.db)
                    .await?;
            }
            state
                .gateway
                .dispatch(Target::Users(vec![user.id]), "CHANNEL_DELETE", &payload);
        }
    }
    if let Some(sid) = ch.server_id {
        crate::audit::log(
            &state,
            sid,
            Some(user.id),
            "channel_delete",
            Some(cid),
            None,
            json!({ "name": ch.name }),
        )
        .await;
    }
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct OverwriteBody {
    /// 0 = role, 1 = member
    #[serde(rename = "type")]
    kind: u8,
    allow: Option<String>,
    deny: Option<String>,
}

pub async fn put_overwrite(
    State(state): State<AppState>,
    user: AuthUser,
    Path((channel_id, target_id)): Path<(String, String)>,
    Json(body): Json<OverwriteBody>,
) -> ApiResult<Json<models::Channel>> {
    let (cid, tid) = (id(&channel_id)?, id(&target_id)?);
    let (ch, p) = visible_channel(&state, cid, user.id).await?;
    let Some(sid) = ch.server_id else {
        return Err(ApiError::bad("DMs have no permission overwrites."));
    };
    perms::require(
        p,
        perms::MANAGE_ROLES | perms::MANAGE_CHANNELS,
        "edit channel permissions",
    )?;
    if body.kind > 1 {
        return Err(ApiError::bad("type must be 0 (role) or 1 (member)."));
    }
    let parse = |s: &Option<String>| -> ApiResult<u64> {
        Ok(s.as_deref()
            .map(str::parse::<u64>)
            .transpose()
            .map_err(|_| ApiError::bad("allow/deny must be number strings."))?
            .unwrap_or(0)
            & perms::ALL)
    };
    let (allow, deny) = (parse(&body.allow)?, parse(&body.deny)?);
    let server_p = member_perms(&state, sid, user.id).await?;
    if server_p & perms::ADMINISTRATOR == 0 && (allow | deny) & !server_p != 0 {
        return Err(ApiError::forbidden(
            "You can't change permissions you don't have.",
        ));
    }
    sqlx::query(
        "INSERT INTO channel_overwrites (channel_id, target_id, target_type, allow_bits, deny_bits) VALUES (?, ?, ?, ?, ?) \
         ON DUPLICATE KEY UPDATE target_type = VALUES(target_type), allow_bits = VALUES(allow_bits), deny_bits = VALUES(deny_bits)",
    )
    .bind(cid)
    .bind(tid)
    .bind(body.kind)
    .bind(allow)
    .bind(deny)
    .execute(&state.db)
    .await?;
    let ch = models::load_channel(&state.db, cid)
        .await?
        .ok_or(ApiError::NotFound("Channel"))?;
    // Send to the whole server: people who just lost access need to know too.
    state
        .gateway
        .dispatch(Target::Server(sid), "CHANNEL_UPDATE", &ch);
    if let Some(sid) = ch.server_id {
        crate::audit::log(
            &state,
            sid,
            Some(user.id),
            "channel_overwrite_update",
            Some(cid),
            None,
            json!({ "channel": ch.name }),
        )
        .await;
    }
    Ok(Json(ch))
}

pub async fn delete_overwrite(
    State(state): State<AppState>,
    user: AuthUser,
    Path((channel_id, target_id)): Path<(String, String)>,
) -> ApiResult<Json<models::Channel>> {
    let (cid, tid) = (id(&channel_id)?, id(&target_id)?);
    let (ch, p) = visible_channel(&state, cid, user.id).await?;
    let Some(sid) = ch.server_id else {
        return Err(ApiError::bad("DMs have no permission overwrites."));
    };
    perms::require(
        p,
        perms::MANAGE_ROLES | perms::MANAGE_CHANNELS,
        "edit channel permissions",
    )?;
    sqlx::query("DELETE FROM channel_overwrites WHERE channel_id = ? AND target_id = ?")
        .bind(cid)
        .bind(tid)
        .execute(&state.db)
        .await?;
    let ch = models::load_channel(&state.db, cid)
        .await?
        .ok_or(ApiError::NotFound("Channel"))?;
    state
        .gateway
        .dispatch(Target::Server(sid), "CHANNEL_UPDATE", &ch);
    if let Some(sid) = ch.server_id {
        crate::audit::log(
            &state,
            sid,
            Some(user.id),
            "channel_overwrite_delete",
            Some(cid),
            None,
            json!({ "channel": ch.name }),
        )
        .await;
    }
    Ok(Json(ch))
}

pub async fn typing(
    State(state): State<AppState>,
    user: AuthUser,
    Path(channel_id): Path<String>,
) -> ApiResult<Json<Value>> {
    let cid = id(&channel_id)?;
    let (ch, p) = visible_channel(&state, cid, user.id).await?;
    perms::require(p, perms::SEND_MESSAGES, "send messages here")?;
    let target = target_for(&state, &ch).await?;
    state.gateway.dispatch(
        target,
        "TYPING_START",
        json!({
            "channel_id": cid.to_string(),
            "server_id": ch.server_id.map(|s| s.to_string()),
            "user_id": user.id.to_string(),
            "username": user.username,
            "timestamp": chrono::Utc::now().timestamp(),
        }),
    );
    Ok(Json(json!({ "ok": true })))
}
