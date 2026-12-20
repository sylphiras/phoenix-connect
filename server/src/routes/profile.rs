//! Profiles and personal settings: the full profile view, private notes, synced settings,
//! account changes, signed-in devices, and deleting an account.

use super::id;
use super::users::rel;
use crate::auth::{hash_password, verify_password, AuthUser};
use crate::error::{ApiError, ApiResult};
use crate::gateway::Target;
use crate::models;
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Map, Value};

const SETTINGS_MAX_BYTES: usize = 16 * 1024;

async fn load_settings(state: &AppState, user_id: u64) -> ApiResult<Map<String, Value>> {
    let (raw,): (Option<String>,) = sqlx::query_as("SELECT settings FROM users WHERE id = ?")
        .bind(user_id)
        .fetch_one(&state.db)
        .await?;
    Ok(raw
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default())
}

/// Whether people who share a server with `user_id` (but aren't friends) may DM them.
pub async fn allows_server_dms(state: &AppState, user_id: u64) -> ApiResult<bool> {
    Ok(load_settings(state, user_id)
        .await?
        .get("dm_from_server_members")
        .and_then(Value::as_bool)
        .unwrap_or(true))
}

pub async fn share_server(state: &AppState, a: u64, b: u64) -> ApiResult<bool> {
    let (n,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM members m1 JOIN members m2 ON m1.server_id = m2.server_id \
         WHERE m1.user_id = ? AND m2.user_id = ?",
    )
    .bind(a)
    .bind(b)
    .fetch_one(&state.db)
    .await?;
    Ok(n > 0)
}

async fn share_friend(state: &AppState, a: u64, b: u64) -> ApiResult<bool> {
    let (n,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM relationships r1 JOIN relationships r2 ON r1.other_id = r2.other_id \
         WHERE r1.user_id = ? AND r2.user_id = ? AND r1.type = 1 AND r2.type = 1",
    )
    .bind(a)
    .bind(b)
    .fetch_one(&state.db)
    .await?;
    Ok(n > 0)
}

/// Whether `from` may send `to` a friend request, by `to`'s privacy settings.
pub async fn accepts_friend_request(state: &AppState, from: u64, to: u64) -> ApiResult<bool> {
    let s = load_settings(state, to).await?;
    let fr = s.get("friend_requests").cloned().unwrap_or(json!({}));
    let flag = |k: &str| fr.get(k).and_then(Value::as_bool).unwrap_or(true);
    if flag("everyone") {
        return Ok(true);
    }
    if flag("mutual_friends") && share_friend(state, from, to).await? {
        return Ok(true);
    }
    if flag("mutual_servers") && share_server(state, from, to).await? {
        return Ok(true);
    }
    Ok(false)
}

/// PATCH /users/@me/settings: merge top-level keys into your synced settings. `null` removes a key.
pub async fn update_settings(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let Some(patch) = body.as_object() else {
        return Err(ApiError::bad("Settings must be an object."));
    };
    let mut settings = load_settings(&state, user.id).await?;
    for (k, v) in patch {
        if k.len() > 64 {
            return Err(ApiError::bad("Setting names are up to 64 characters."));
        }
        if v.is_null() {
            settings.remove(k);
        } else {
            settings.insert(k.clone(), v.clone());
        }
    }
    let raw = serde_json::to_string(&settings).unwrap();
    if raw.len() > SETTINGS_MAX_BYTES {
        return Err(ApiError::bad("Settings are too large."));
    }
    sqlx::query("UPDATE users SET settings = ? WHERE id = ?")
        .bind(&raw)
        .bind(user.id)
        .execute(&state.db)
        .await?;
    let v = Value::Object(settings);
    state
        .gateway
        .dispatch(Target::Users(vec![user.id]), "USER_SETTINGS_UPDATE", &v);
    Ok(Json(v))
}

#[derive(Deserialize)]
pub struct AccountBody {
    /// Your current password, always required.
    password: String,
    username: Option<String>,
    email: Option<String>,
    new_password: Option<String>,
}

async fn check_password(state: &AppState, user_id: u64, password: &str) -> ApiResult<()> {
    let (hash,): (String,) = sqlx::query_as("SELECT password_hash FROM users WHERE id = ?")
        .bind(user_id)
        .fetch_one(&state.db)
        .await?;
    if !verify_password(password, &hash) {
        return Err(ApiError::bad("That password isn't right."));
    }
    Ok(())
}

/// PATCH /users/@me/account: change username, email, or password.
pub async fn update_account(
    State(state): State<AppState>,
    user: AuthUser,
    Json(b): Json<AccountBody>,
) -> ApiResult<Json<models::Me>> {
    check_password(&state, user.id, &b.password).await?;
    if let Some(u) = &b.username {
        let u = u.trim().to_lowercase();
        if !crate::routes::auth::valid_username(&u) {
            return Err(ApiError::bad(
                "Usernames are 2 to 32 characters: lowercase letters, numbers, _ and . only.",
            ));
        }
        if crate::official::reserved_username(&u) {
            return Err(ApiError::Conflict(
                "That username is reserved. Try another one.".into(),
            ));
        }
        let taken: Option<(u64,)> =
            sqlx::query_as("SELECT id FROM users WHERE username = ? AND id <> ?")
                .bind(&u)
                .bind(user.id)
                .fetch_optional(&state.db)
                .await?;
        if taken.is_some() {
            return Err(ApiError::bad("That username is taken."));
        }
        sqlx::query("UPDATE users SET username = ? WHERE id = ?")
            .bind(&u)
            .bind(user.id)
            .execute(&state.db)
            .await?;
    }
    if let Some(e) = &b.email {
        let e = e.trim().to_lowercase();
        if !e.contains('@') || e.len() > 255 {
            return Err(ApiError::bad("Enter a valid email address."));
        }
        let taken: Option<(u64,)> =
            sqlx::query_as("SELECT id FROM users WHERE email = ? AND id <> ?")
                .bind(&e)
                .bind(user.id)
                .fetch_optional(&state.db)
                .await?;
        if taken.is_some() {
            return Err(ApiError::bad("That email is already in use."));
        }
        sqlx::query("UPDATE users SET email = ? WHERE id = ?")
            .bind(&e)
            .bind(user.id)
            .execute(&state.db)
            .await?;
    }
    if let Some(p) = &b.new_password {
        if p.len() < 8 {
            return Err(ApiError::bad("Passwords need at least 8 characters."));
        }
        sqlx::query("UPDATE users SET password_hash = ? WHERE id = ?")
            .bind(hash_password(p)?)
            .bind(user.id)
            .execute(&state.db)
            .await?;
        // Sign out everywhere else.
        sqlx::query("DELETE FROM sessions WHERE user_id = ? AND token_hash <> ?")
            .bind(user.id)
            .bind(&user.token_hash)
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

#[derive(Deserialize)]
pub struct DeleteBody {
    password: String,
}

/// DELETE /users/@me: delete your account. Your messages stay, shown as from a deleted user.
pub async fn delete_account(
    State(state): State<AppState>,
    user: AuthUser,
    Json(b): Json<DeleteBody>,
) -> ApiResult<Json<Value>> {
    check_password(&state, user.id, &b.password).await?;
    let (owned,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM servers WHERE owner_id = ?")
        .bind(user.id)
        .fetch_one(&state.db)
        .await?;
    if owned > 0 {
        return Err(ApiError::bad(
            "You own servers. Transfer or delete them first.",
        ));
    }
    let servers: Vec<(u64,)> = sqlx::query_as("SELECT server_id FROM members WHERE user_id = ?")
        .bind(user.id)
        .fetch_all(&state.db)
        .await?;
    let mut tx = state.db.begin().await?;
    for sql in [
        "DELETE FROM member_roles WHERE user_id = ?",
        "DELETE FROM members WHERE user_id = ?",
        "DELETE FROM relationships WHERE user_id = ? OR other_id = ?",
        "DELETE FROM thread_members WHERE user_id = ?",
        "DELETE FROM scheduled_event_users WHERE user_id = ?",
        "DELETE FROM user_notes WHERE user_id = ? OR target_id = ?",
        "DELETE FROM sessions WHERE user_id = ?",
    ] {
        let mut q = sqlx::query(sql).bind(user.id);
        if sql.contains(" OR ") {
            q = q.bind(user.id);
        }
        q.execute(&mut *tx).await?;
    }
    sqlx::query(
        "UPDATE users SET username = ?, display_name = 'Deleted User', email = ?, password_hash = '!', \
         avatar_url = NULL, banner_url = NULL, bio = NULL, pronouns = NULL, status_text = NULL, \
         accent_color = NULL, settings = NULL, totp_enabled = FALSE, totp_secret = NULL WHERE id = ?",
    )
    .bind(format!("deleted_{}", user.id))
    .bind(format!("deleted+{}@deleted.invalid", user.id))
    .bind(user.id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    for (sid,) in servers {
        state.gateway.dispatch(
            Target::Server(sid),
            "MEMBER_REMOVE",
            json!({ "server_id": sid.to_string(), "user": { "id": user.id.to_string() } }),
        );
    }
    Ok(Json(json!({ "ok": true })))
}

/// GET /users/@me/sessions: where you're signed in.
type SessionRow = (
    Vec<u8>,
    Option<String>,
    chrono::DateTime<chrono::Utc>,
    chrono::DateTime<chrono::Utc>,
);

pub async fn sessions(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<Vec<Value>>> {
    let rows: Vec<SessionRow> =
        sqlx::query_as(
            "SELECT token_hash, user_agent, created_at, last_used_at FROM sessions WHERE user_id = ? ORDER BY last_used_at DESC",
        )
        .bind(user.id)
        .fetch_all(&state.db)
        .await?;
    Ok(Json(
        rows.into_iter()
            .map(|(h, ua, created, used)| {
                json!({
                    "id": hex::encode(&h[..8]),
                    "user_agent": ua,
                    "created_at": created,
                    "last_used_at": used,
                    "current": h == user.token_hash,
                })
            })
            .collect(),
    ))
}

/// DELETE /users/@me/sessions/{id}: sign out a device.
pub async fn revoke_session(
    State(state): State<AppState>,
    user: AuthUser,
    Path(sid): Path<String>,
) -> ApiResult<Json<Value>> {
    if sid.len() != 16 || !sid.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(ApiError::NotFound("Session"));
    }
    let n = sqlx::query(
        "DELETE FROM sessions WHERE user_id = ? AND LOWER(LEFT(HEX(token_hash), 16)) = ?",
    )
    .bind(user.id)
    .bind(sid.to_lowercase())
    .execute(&state.db)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(ApiError::NotFound("Session"));
    }
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct NoteBody {
    note: String,
}

/// PUT /users/@me/notes/{user_id}: a private note about someone. Empty removes it.
pub async fn put_note(
    State(state): State<AppState>,
    user: AuthUser,
    Path(target): Path<String>,
    Json(b): Json<NoteBody>,
) -> ApiResult<Json<Value>> {
    let target = id(&target)?;
    let note: String = b.note.trim().chars().take(256).collect();
    if note.is_empty() {
        sqlx::query("DELETE FROM user_notes WHERE user_id = ? AND target_id = ?")
            .bind(user.id)
            .bind(target)
            .execute(&state.db)
            .await?;
    } else {
        sqlx::query(
            "INSERT INTO user_notes (user_id, target_id, note) VALUES (?, ?, ?) \
             ON DUPLICATE KEY UPDATE note = VALUES(note)",
        )
        .bind(user.id)
        .bind(target)
        .bind(&note)
        .execute(&state.db)
        .await?;
    }
    Ok(Json(json!({ "note": note })))
}

#[derive(Deserialize)]
pub struct ProfileQuery {
    server_id: Option<String>,
}

/// GET /users/{id}/profile: the full profile, with what you have in common.
pub async fn profile(
    State(state): State<AppState>,
    user: AuthUser,
    Path(target): Path<String>,
    Query(q): Query<ProfileQuery>,
) -> ApiResult<Json<Value>> {
    let target = if target == "@me" {
        user.id
    } else {
        id(&target)?
    };
    let u = models::load_user(&state.db, target)
        .await?
        .ok_or(ApiError::NotFound("User"))?;
    let mutual_servers: Vec<(u64, String, Option<String>, Option<String>)> = if target == user.id {
        vec![]
    } else {
        sqlx::query_as(
            "SELECT s.id, s.name, s.icon_url, m2.nickname FROM members m1 \
             JOIN members m2 ON m2.server_id = m1.server_id AND m2.user_id = ? \
             JOIN servers s ON s.id = m1.server_id WHERE m1.user_id = ? ORDER BY s.name LIMIT 100",
        )
        .bind(target)
        .bind(user.id)
        .fetch_all(&state.db)
        .await?
    };
    let friend_ids: Vec<(u64,)> = if target == user.id {
        vec![]
    } else {
        sqlx::query_as(
            "SELECT r1.other_id FROM relationships r1 JOIN relationships r2 ON r2.other_id = r1.other_id \
             WHERE r1.user_id = ? AND r2.user_id = ? AND r1.type = 1 AND r2.type = 1 LIMIT 100",
        )
        .bind(user.id)
        .bind(target)
        .fetch_all(&state.db)
        .await?
    };
    let mut mutual_friends = Vec::new();
    for (fid,) in friend_ids {
        if let Some(f) = models::load_user(&state.db, fid).await? {
            mutual_friends.push(f);
        }
    }
    let note: Option<(String,)> =
        sqlx::query_as("SELECT note FROM user_notes WHERE user_id = ? AND target_id = ?")
            .bind(user.id)
            .bind(target)
            .fetch_optional(&state.db)
            .await?;
    let relationship: Option<(u8,)> =
        sqlx::query_as("SELECT type FROM relationships WHERE user_id = ? AND other_id = ?")
            .bind(user.id)
            .bind(target)
            .fetch_optional(&state.db)
            .await?;
    let member = match q.server_id.as_deref().map(id).transpose()? {
        Some(sid)
            if models::load_member(&state.db, sid, user.id)
                .await?
                .is_some() =>
        {
            models::load_member(&state.db, sid, target).await?
        }
        _ => None,
    };
    Ok(Json(json!({
        "user": u,
        "mutual_servers": mutual_servers.into_iter().map(|(id, name, icon, nick)| json!({
            "id": id.to_string(), "name": name, "icon_url": icon, "nickname": nick,
        })).collect::<Vec<_>>(),
        "mutual_friends": mutual_friends,
        "note": note.map(|n| n.0),
        "relationship": relationship.map(|r| r.0),
        "member": member,
        "status": state.gateway.status_of(target),
        "activities": state.gateway.activities_of(target),
        "connections": crate::connections::public_for(&state, target).await.unwrap_or_default(),
        "is_friend": relationship.is_some_and(|r| r.0 == rel::FRIEND),
    })))
}
