//! Nests: small, persistent hangouts for close groups, inside a server or standalone with friends.
//!
//! A Nest has its own chat and voice room (private channels whose members are kept in
//! `channel_recipients`, so messages, uploads, reactions, pins and calls all work unchanged),
//! a shared board for links, files, and plans, and shared notes.

use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::gateway::Target;
use crate::models;
use crate::perms;
use crate::routes::id;
use crate::routes::users::rel;
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::Json;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const NEST_TEXT: u8 = 8;
pub const NEST_VOICE: u8 = 9;
/// Nests stay small on purpose.
pub const MAX_MEMBERS: i64 = 50;
const MAX_NESTS_PER_USER: i64 = 100;
const MAX_BOARD_ITEMS: i64 = 500;
const MAX_NOTES: usize = 50_000;

#[derive(sqlx::FromRow)]
struct NestRow {
    id: u64,
    name: String,
    description: Option<String>,
    icon_url: Option<String>,
    color: u8,
    server_id: Option<u64>,
    open: bool,
    owner_id: u64,
    chat_channel_id: u64,
    voice_channel_id: u64,
    notes_version: u32,
    created_at: DateTime<Utc>,
}

const NEST_COLS: &str = "id, name, description, icon_url, color, server_id, open, owner_id, chat_channel_id, voice_channel_id, notes_version, created_at";

async fn load_row(state: &AppState, nest_id: u64) -> ApiResult<NestRow> {
    sqlx::query_as(&format!("SELECT {NEST_COLS} FROM nests WHERE id = ?"))
        .bind(nest_id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound("Nest"))
}

async fn member_ids(state: &AppState, nest_id: u64) -> ApiResult<Vec<u64>> {
    let rows: Vec<(u64,)> = sqlx::query_as("SELECT user_id FROM nest_members WHERE nest_id = ? ORDER BY joined_at")
        .bind(nest_id)
        .fetch_all(&state.db)
        .await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

async fn payload(state: &AppState, row: &NestRow) -> ApiResult<Value> {
    let ids = member_ids(state, row.id).await?;
    let mut members = Vec::new();
    for u in &ids {
        if let Some(user) = models::load_user(&state.db, *u).await? {
            members.push(user);
        }
    }
    let chat = models::load_channel(&state.db, row.chat_channel_id).await?;
    Ok(json!({
        "id": row.id.to_string(),
        "name": row.name,
        "description": row.description,
        "icon_url": row.icon_url,
        "color": row.color,
        "server_id": row.server_id.map(|s| s.to_string()),
        "open": row.open,
        "owner_id": row.owner_id.to_string(),
        "chat_channel": chat,
        "chat_channel_id": row.chat_channel_id.to_string(),
        "voice_channel_id": row.voice_channel_id.to_string(),
        "notes_version": row.notes_version,
        "members": members,
        "created_at": row.created_at,
    }))
}

/// A Nest the user belongs to (or, for open server Nests, may see), with whether they're a member.
async fn visible(state: &AppState, nest_id: u64, user_id: u64) -> ApiResult<(NestRow, bool)> {
    let row = load_row(state, nest_id).await?;
    let member = member_ids(state, nest_id).await?.contains(&user_id);
    if member {
        return Ok((row, true));
    }
    if let (Some(sid), true) = (row.server_id, row.open) {
        if perms::server_perms(&state.db, sid, user_id).await?.is_some() {
            return Ok((row, false));
        }
    }
    Err(ApiError::NotFound("Nest"))
}

async fn require_member(state: &AppState, nest_id: u64, user_id: u64) -> ApiResult<NestRow> {
    match visible(state, nest_id, user_id).await? {
        (row, true) => Ok(row),
        _ => Err(ApiError::forbidden("Join this Nest first.")),
    }
}

/// Can this user change the Nest's settings? The owner, or server managers for server Nests.
async fn can_manage(state: &AppState, row: &NestRow, user_id: u64) -> ApiResult<bool> {
    if row.owner_id == user_id {
        return Ok(true);
    }
    if let Some(sid) = row.server_id {
        let p = perms::server_perms(&state.db, sid, user_id).await?.unwrap_or(0);
        return Ok(p & perms::MANAGE_CHANNELS != 0);
    }
    Ok(false)
}

async fn broadcast(state: &AppState, row: &NestRow, event: &'static str, extra: &[u64]) -> ApiResult<()> {
    let mut ids = member_ids(state, row.id).await?;
    ids.extend_from_slice(extra);
    let p = payload(state, row).await?;
    state.gateway.dispatch(Target::Users(ids), event, p);
    Ok(())
}

/// Who may be added: friends of the person adding them, or (server Nests) members of that server.
async fn may_add(state: &AppState, row: &NestRow, adder: u64, target: u64) -> ApiResult<()> {
    if let Some(sid) = row.server_id {
        if perms::server_perms(&state.db, sid, target).await?.is_none() {
            return Err(ApiError::bad("Only members of this server can join its Nests."));
        }
        return Ok(());
    }
    let r: Option<(u8,)> = sqlx::query_as("SELECT type FROM relationships WHERE user_id = ? AND other_id = ?")
        .bind(adder)
        .bind(target)
        .fetch_optional(&state.db)
        .await?;
    if r.map(|r| r.0) != Some(rel::FRIEND) {
        return Err(ApiError::forbidden("You can add your friends to a Nest."));
    }
    Ok(())
}

async fn add_member(state: &AppState, row: &NestRow, user_id: u64) -> ApiResult<bool> {
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM nest_members WHERE nest_id = ?")
        .bind(row.id)
        .fetch_one(&state.db)
        .await?;
    if count >= MAX_MEMBERS {
        return Err(ApiError::bad(format!("Nests can have up to {MAX_MEMBERS} people. Make a server for bigger groups.")));
    }
    let added = sqlx::query("INSERT IGNORE INTO nest_members (nest_id, user_id) VALUES (?, ?)")
        .bind(row.id)
        .bind(user_id)
        .execute(&state.db)
        .await?
        .rows_affected()
        > 0;
    for cid in [row.chat_channel_id, row.voice_channel_id] {
        sqlx::query("INSERT IGNORE INTO channel_recipients (channel_id, user_id) VALUES (?, ?)")
            .bind(cid)
            .bind(user_id)
            .execute(&state.db)
            .await?;
    }
    Ok(added)
}

async fn remove_member(state: &AppState, row: &NestRow, user_id: u64) -> ApiResult<()> {
    sqlx::query("DELETE FROM nest_members WHERE nest_id = ? AND user_id = ?")
        .bind(row.id)
        .bind(user_id)
        .execute(&state.db)
        .await?;
    sqlx::query("DELETE FROM channel_recipients WHERE channel_id IN (?, ?) AND user_id = ?")
        .bind(row.chat_channel_id)
        .bind(row.voice_channel_id)
        .bind(user_id)
        .execute(&state.db)
        .await?;
    Ok(())
}

/// The Nests a user is in, for READY.
pub async fn nests_for(state: &AppState, user_id: u64) -> ApiResult<Vec<Value>> {
    let rows: Vec<NestRow> = sqlx::query_as(&format!(
        "SELECT {} FROM nests n JOIN nest_members m ON m.nest_id = n.id WHERE m.user_id = ? ORDER BY n.id",
        NEST_COLS.split(", ").map(|c| format!("n.{c}")).collect::<Vec<_>>().join(", ")
    ))
    .bind(user_id)
    .fetch_all(&state.db)
    .await?;
    let mut out = Vec::new();
    for r in &rows {
        out.push(payload(state, r).await?);
    }
    Ok(out)
}

/// GET /users/@me/nests
pub async fn mine(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<Vec<Value>>> {
    Ok(Json(nests_for(&state, user.id).await?))
}

/// GET /servers/{id}/nests: the server's open Nests and the ones I'm in.
pub async fn for_server(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
) -> ApiResult<Json<Vec<Value>>> {
    let sid = id(&server_id)?;
    crate::routes::servers::member_perms(&state, sid, user.id).await?;
    let rows: Vec<NestRow> = sqlx::query_as(&format!(
        "SELECT {NEST_COLS} FROM nests WHERE server_id = ? AND (open OR id IN (SELECT nest_id FROM nest_members WHERE user_id = ?)) ORDER BY id"
    ))
    .bind(sid)
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;
    let mut out = Vec::new();
    for r in &rows {
        out.push(payload(&state, r).await?);
    }
    Ok(Json(out))
}

#[derive(Deserialize)]
pub struct CreateNest {
    name: String,
    description: Option<String>,
    server_id: Option<String>,
    #[serde(default)]
    member_ids: Vec<String>,
    #[serde(default)]
    open: bool,
    #[serde(default)]
    color: u8,
}

fn clean_name(n: &str) -> ApiResult<String> {
    let n: String = n.trim().chars().filter(|c| !c.is_control()).take(100).collect();
    if n.is_empty() {
        return Err(ApiError::bad("Give your Nest a name."));
    }
    Ok(n)
}

/// POST /nests
pub async fn create(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<CreateNest>,
) -> ApiResult<Json<Value>> {
    let name = clean_name(&body.name)?;
    let server_id = body.server_id.as_deref().map(id).transpose()?;
    if let Some(sid) = server_id {
        // Any server member can make a Nest for their squad, unless they can't even send messages.
        let p = crate::routes::servers::member_perms(&state, sid, user.id).await?;
        perms::require(p, perms::SEND_MESSAGES, "make Nests in this server")?;
    }
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM nests WHERE owner_id = ?")
        .bind(user.id)
        .fetch_one(&state.db)
        .await?;
    if count >= MAX_NESTS_PER_USER {
        return Err(ApiError::bad("You've made a lot of Nests. Delete one you don't use first."));
    }
    // Check everyone can be added before making anything.
    let mut invitees = Vec::new();
    for m in body.member_ids.iter().take(MAX_MEMBERS as usize - 1) {
        let uid = id(m)?;
        if uid == user.id || invitees.contains(&uid) {
            continue;
        }
        if let Some(sid) = server_id {
            if perms::server_perms(&state.db, sid, uid).await?.is_none() {
                return Err(ApiError::bad("Only members of this server can join its Nests."));
            }
        } else {
            let r: Option<(u8,)> = sqlx::query_as("SELECT type FROM relationships WHERE user_id = ? AND other_id = ?")
                .bind(user.id)
                .bind(uid)
                .fetch_optional(&state.db)
                .await?;
            if r.map(|r| r.0) != Some(rel::FRIEND) {
                return Err(ApiError::forbidden("You can add your friends to a Nest."));
            }
        }
        invitees.push(uid);
    }
    let (nid, chat, voice) = (state.id(), state.id(), state.id());
    let mut tx = state.db.begin().await?;
    for (cid, kind) in [(chat, NEST_TEXT), (voice, NEST_VOICE)] {
        sqlx::query("INSERT INTO channels (id, server_id, type, name, owner_id, nest_id) VALUES (?, NULL, ?, ?, ?, ?)")
            .bind(cid)
            .bind(kind)
            .bind(&name)
            .bind(user.id)
            .bind(nid)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("INSERT INTO nests (id, name, description, color, server_id, open, owner_id, chat_channel_id, voice_channel_id) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(nid)
        .bind(&name)
        .bind(body.description.map(|d| d.chars().take(500).collect::<String>()))
        .bind(body.color.min(7))
        .bind(server_id)
        .bind(body.open && server_id.is_some())
        .bind(user.id)
        .bind(chat)
        .bind(voice)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    let row = load_row(&state, nid).await?;
    add_member(&state, &row, user.id).await?;
    for uid in invitees {
        add_member(&state, &row, uid).await?;
    }
    broadcast(&state, &row, "NEST_CREATE", &[]).await?;
    Ok(Json(payload(&state, &row).await?))
}

/// GET /nests/{id}
pub async fn get(
    State(state): State<AppState>,
    user: AuthUser,
    Path(nest_id): Path<String>,
) -> ApiResult<Json<Value>> {
    let (row, member) = visible(&state, id(&nest_id)?, user.id).await?;
    let mut p = payload(&state, &row).await?;
    p["joined"] = json!(member);
    Ok(Json(p))
}

#[derive(Deserialize)]
pub struct UpdateNest {
    name: Option<String>,
    description: Option<String>,
    icon_url: Option<Option<String>>,
    color: Option<u8>,
    open: Option<bool>,
    owner_id: Option<String>,
}

/// PATCH /nests/{id}
pub async fn update(
    State(state): State<AppState>,
    user: AuthUser,
    Path(nest_id): Path<String>,
    Json(body): Json<UpdateNest>,
) -> ApiResult<Json<Value>> {
    let row = require_member(&state, id(&nest_id)?, user.id).await?;
    if !can_manage(&state, &row, user.id).await? {
        return Err(ApiError::forbidden("Only the Nest's owner can change it."));
    }
    if let Some(n) = &body.name {
        let n = clean_name(n)?;
        sqlx::query("UPDATE nests SET name = ? WHERE id = ?").bind(&n).bind(row.id).execute(&state.db).await?;
        sqlx::query("UPDATE channels SET name = ? WHERE id IN (?, ?)")
            .bind(&n)
            .bind(row.chat_channel_id)
            .bind(row.voice_channel_id)
            .execute(&state.db)
            .await?;
    }
    if let Some(d) = &body.description {
        let d: String = d.chars().take(500).collect();
        sqlx::query("UPDATE nests SET description = ? WHERE id = ?")
            .bind((!d.trim().is_empty()).then_some(d))
            .bind(row.id)
            .execute(&state.db)
            .await?;
    }
    if let Some(icon) = &body.icon_url {
        // Icons are uploaded through POST /media first; only accept those URLs.
        if icon.as_deref().is_some_and(|u| !u.starts_with("/api/v1/attachments/")) {
            return Err(ApiError::bad("Upload the icon first."));
        }
        sqlx::query("UPDATE nests SET icon_url = ? WHERE id = ?").bind(icon).bind(row.id).execute(&state.db).await?;
    }
    if let Some(c) = body.color {
        sqlx::query("UPDATE nests SET color = ? WHERE id = ?").bind(c.min(7)).bind(row.id).execute(&state.db).await?;
    }
    if let Some(o) = body.open {
        sqlx::query("UPDATE nests SET open = ? WHERE id = ?")
            .bind(o && row.server_id.is_some())
            .bind(row.id)
            .execute(&state.db)
            .await?;
    }
    if let Some(o) = &body.owner_id {
        let new_owner = id(o)?;
        if row.owner_id != user.id {
            return Err(ApiError::forbidden("Only the owner can hand the Nest over."));
        }
        if !member_ids(&state, row.id).await?.contains(&new_owner) {
            return Err(ApiError::bad("The new owner has to be in the Nest."));
        }
        sqlx::query("UPDATE nests SET owner_id = ? WHERE id = ?").bind(new_owner).bind(row.id).execute(&state.db).await?;
    }
    let row = load_row(&state, row.id).await?;
    broadcast(&state, &row, "NEST_UPDATE", &[]).await?;
    Ok(Json(payload(&state, &row).await?))
}

async fn delete_nest(state: &AppState, row: &NestRow) -> ApiResult<()> {
    let ids = member_ids(state, row.id).await?;
    let files: Vec<(u64,)> = sqlx::query_as(
        "SELECT a.id FROM attachments a JOIN messages m ON m.id = a.message_id WHERE m.channel_id = ? \
         UNION SELECT attachment_id FROM nest_board WHERE nest_id = ? AND attachment_id IS NOT NULL",
    )
    .bind(row.chat_channel_id)
    .bind(row.id)
    .fetch_all(&state.db)
    .await?;
    sqlx::query("DELETE FROM channels WHERE id IN (?, ?)")
        .bind(row.chat_channel_id)
        .bind(row.voice_channel_id)
        .execute(&state.db)
        .await?;
    sqlx::query("DELETE FROM nests WHERE id = ?").bind(row.id).execute(&state.db).await?;
    crate::routes::attachments::delete_files(state, &files.into_iter().map(|f| f.0).collect::<Vec<_>>()).await;
    state.gateway.dispatch(Target::Users(ids), "NEST_DELETE", json!({ "id": row.id.to_string() }));
    Ok(())
}

/// DELETE /nests/{id}: delete the Nest and everything in it.
pub async fn remove(
    State(state): State<AppState>,
    user: AuthUser,
    Path(nest_id): Path<String>,
) -> ApiResult<Json<Value>> {
    let row = load_row(&state, id(&nest_id)?).await?;
    if !can_manage(&state, &row, user.id).await? {
        return Err(ApiError::forbidden("Only the Nest's owner can delete it."));
    }
    delete_nest(&state, &row).await?;
    Ok(Json(json!({ "ok": true })))
}

/// PUT /nests/{id}/members/{user_id}: add someone, or `@me` to join an open server Nest.
pub async fn add(
    State(state): State<AppState>,
    user: AuthUser,
    Path((nest_id, user_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let nid = id(&nest_id)?;
    let (row, member) = visible(&state, nid, user.id).await?;
    let target = if user_id == "@me" { user.id } else { id(&user_id)? };
    if target == user.id {
        if member {
            return Ok(Json(payload(&state, &row).await?));
        }
        // visible() only lets non-members through for open server Nests.
    } else {
        if !member {
            return Err(ApiError::forbidden("Join this Nest first."));
        }
        may_add(&state, &row, user.id, target).await?;
    }
    if add_member(&state, &row, target).await? {
        broadcast(&state, &row, "NEST_UPDATE", &[]).await?;
        // The person added also gets the Nest itself.
        state.gateway.dispatch(Target::Users(vec![target]), "NEST_CREATE", payload(&state, &row).await?);
    }
    Ok(Json(payload(&state, &row).await?))
}

/// DELETE /nests/{id}/members/{user_id}: leave (`@me`) or, for the owner, remove someone.
pub async fn kick(
    State(state): State<AppState>,
    user: AuthUser,
    Path((nest_id, user_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let row = require_member(&state, id(&nest_id)?, user.id).await?;
    let target = if user_id == "@me" { user.id } else { id(&user_id)? };
    if target != user.id && !can_manage(&state, &row, user.id).await? {
        return Err(ApiError::forbidden("Only the Nest's owner can remove people."));
    }
    if target == row.owner_id && target != user.id {
        return Err(ApiError::forbidden("The owner can't be removed."));
    }
    remove_member(&state, &row, target).await?;
    let left = member_ids(&state, row.id).await?;
    if left.is_empty() {
        // The last person out turns off the lights.
        delete_nest(&state, &row).await?;
        state.gateway.dispatch(Target::Users(vec![target]), "NEST_DELETE", json!({ "id": row.id.to_string() }));
        return Ok(Json(json!({ "ok": true })));
    }
    if target == row.owner_id {
        sqlx::query("UPDATE nests SET owner_id = ? WHERE id = ?").bind(left[0]).bind(row.id).execute(&state.db).await?;
    }
    let row = load_row(&state, row.id).await?;
    broadcast(&state, &row, "NEST_UPDATE", &[]).await?;
    state.gateway.dispatch(Target::Users(vec![target]), "NEST_DELETE", json!({ "id": row.id.to_string() }));
    Ok(Json(json!({ "ok": true })))
}

// ---------- Board ----------

#[derive(Serialize, sqlx::FromRow)]
pub struct BoardItem {
    #[serde(with = "crate::ids::as_string")]
    id: u64,
    #[serde(with = "crate::ids::as_string")]
    nest_id: u64,
    kind: String,
    title: String,
    url: Option<String>,
    #[serde(with = "crate::ids::opt_string")]
    attachment_id: Option<u64>,
    body: Option<String>,
    due_at: Option<DateTime<Utc>>,
    done: bool,
    pinned: bool,
    #[serde(with = "crate::ids::as_string")]
    author_id: u64,
    created_at: DateTime<Utc>,
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    file: Option<models::Attachment>,
}

const BOARD_COLS: &str = "id, nest_id, kind, title, url, attachment_id, body, due_at, done, pinned, author_id, created_at";

async fn finish_items(state: &AppState, items: &mut [BoardItem]) -> ApiResult<()> {
    for it in items.iter_mut() {
        if let Some(aid) = it.attachment_id {
            it.file = models::load_attachments_by_ids(state, &[aid]).await?.pop();
        }
    }
    Ok(())
}

async fn load_item(state: &AppState, nest_id: u64, item_id: u64) -> ApiResult<BoardItem> {
    let mut it: Vec<BoardItem> = sqlx::query_as(&format!("SELECT {BOARD_COLS} FROM nest_board WHERE id = ? AND nest_id = ?"))
        .bind(item_id)
        .bind(nest_id)
        .fetch_all(&state.db)
        .await?;
    finish_items(state, &mut it).await?;
    it.pop().ok_or(ApiError::NotFound("Board item"))
}

/// GET /nests/{id}/board
pub async fn board(
    State(state): State<AppState>,
    user: AuthUser,
    Path(nest_id): Path<String>,
) -> ApiResult<Json<Vec<BoardItem>>> {
    let row = require_member(&state, id(&nest_id)?, user.id).await?;
    let mut items: Vec<BoardItem> = sqlx::query_as(&format!(
        "SELECT {BOARD_COLS} FROM nest_board WHERE nest_id = ? ORDER BY pinned DESC, done, COALESCE(due_at, '9999-12-31'), id DESC"
    ))
    .bind(row.id)
    .fetch_all(&state.db)
    .await?;
    finish_items(&state, &mut items).await?;
    Ok(Json(items))
}

#[derive(Deserialize)]
pub struct NewItem {
    kind: String,
    title: Option<String>,
    url: Option<String>,
    attachment_id: Option<String>,
    body: Option<String>,
    due_at: Option<DateTime<Utc>>,
}

fn board_event(state: &AppState, members: Vec<u64>, nest_id: u64, item: Option<&BoardItem>, deleted: Option<u64>) {
    state.gateway.dispatch(
        Target::Users(members),
        "NEST_BOARD_UPDATE",
        json!({ "nest_id": nest_id.to_string(), "item": item, "deleted_id": deleted.map(|d| d.to_string()) }),
    );
}

/// POST /nests/{id}/board: pin a link, a file (uploaded to the Nest's chat first), or a plan.
pub async fn add_item(
    State(state): State<AppState>,
    user: AuthUser,
    Path(nest_id): Path<String>,
    Json(body): Json<NewItem>,
) -> ApiResult<Json<BoardItem>> {
    let row = require_member(&state, id(&nest_id)?, user.id).await?;
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM nest_board WHERE nest_id = ?")
        .bind(row.id)
        .fetch_one(&state.db)
        .await?;
    if count >= MAX_BOARD_ITEMS {
        return Err(ApiError::bad("The board is full. Clear out some old items first."));
    }
    let title: String = body.title.unwrap_or_default().trim().chars().take(200).collect();
    let note: Option<String> = body.body.map(|b| b.chars().take(2000).collect()).filter(|b: &String| !b.trim().is_empty());
    let (url, attachment, title) = match body.kind.as_str() {
        "link" => {
            let url = body.url.unwrap_or_default().trim().to_owned();
            if !(url.starts_with("https://") || url.starts_with("http://")) || url.len() > 2048 {
                return Err(ApiError::bad("Add a web link starting with https://"));
            }
            let t = if title.is_empty() { url.clone() } else { title };
            (Some(url), None, t)
        }
        "file" => {
            let aid = id(body.attachment_id.as_deref().unwrap_or(""))?;
            // The file was uploaded to the Nest's chat channel and isn't part of a message yet.
            let ok: Option<(String,)> = sqlx::query_as(
                "SELECT filename FROM attachments WHERE id = ? AND channel_id = ? AND uploader_id = ? AND message_id IS NULL",
            )
            .bind(aid)
            .bind(row.chat_channel_id)
            .bind(user.id)
            .fetch_optional(&state.db)
            .await?;
            let Some((filename,)) = ok else {
                return Err(ApiError::bad("Upload the file again."));
            };
            // message_id 0 keeps it from being cleaned up as an unused upload.
            sqlx::query("UPDATE attachments SET message_id = 0 WHERE id = ?").bind(aid).execute(&state.db).await?;
            (None, Some(aid), if title.is_empty() { filename } else { title })
        }
        "plan" => {
            if title.is_empty() {
                return Err(ApiError::bad("What's the plan? Give it a title."));
            }
            (None, None, title)
        }
        _ => return Err(ApiError::bad("kind must be link, file, or plan.")),
    };
    let iid = state.id();
    sqlx::query("INSERT INTO nest_board (id, nest_id, kind, title, url, attachment_id, body, due_at, author_id) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(iid)
        .bind(row.id)
        .bind(&body.kind)
        .bind(&title)
        .bind(url)
        .bind(attachment)
        .bind(note)
        .bind(body.due_at.filter(|_| body.kind == "plan"))
        .bind(user.id)
        .execute(&state.db)
        .await?;
    let item = load_item(&state, row.id, iid).await?;
    board_event(&state, member_ids(&state, row.id).await?, row.id, Some(&item), None);
    Ok(Json(item))
}

#[derive(Deserialize)]
pub struct EditItem {
    title: Option<String>,
    body: Option<String>,
    due_at: Option<Option<DateTime<Utc>>>,
    done: Option<bool>,
    pinned: Option<bool>,
}

/// PATCH /nests/{id}/board/{item}: anyone in the Nest can tick off plans or edit items.
pub async fn edit_item(
    State(state): State<AppState>,
    user: AuthUser,
    Path((nest_id, item_id)): Path<(String, String)>,
    Json(body): Json<EditItem>,
) -> ApiResult<Json<BoardItem>> {
    let row = require_member(&state, id(&nest_id)?, user.id).await?;
    let iid = id(&item_id)?;
    load_item(&state, row.id, iid).await?;
    if let Some(t) = body.title {
        let t: String = t.trim().chars().take(200).collect();
        if t.is_empty() {
            return Err(ApiError::bad("Titles can't be empty."));
        }
        sqlx::query("UPDATE nest_board SET title = ? WHERE id = ?").bind(t).bind(iid).execute(&state.db).await?;
    }
    if let Some(b) = body.body {
        let b: String = b.chars().take(2000).collect();
        sqlx::query("UPDATE nest_board SET body = ? WHERE id = ?")
            .bind((!b.trim().is_empty()).then_some(b))
            .bind(iid)
            .execute(&state.db)
            .await?;
    }
    if let Some(d) = body.due_at {
        sqlx::query("UPDATE nest_board SET due_at = ? WHERE id = ?").bind(d).bind(iid).execute(&state.db).await?;
    }
    if let Some(d) = body.done {
        sqlx::query("UPDATE nest_board SET done = ? WHERE id = ?").bind(d).bind(iid).execute(&state.db).await?;
    }
    if let Some(p) = body.pinned {
        sqlx::query("UPDATE nest_board SET pinned = ? WHERE id = ?").bind(p).bind(iid).execute(&state.db).await?;
    }
    let item = load_item(&state, row.id, iid).await?;
    board_event(&state, member_ids(&state, row.id).await?, row.id, Some(&item), None);
    Ok(Json(item))
}

/// DELETE /nests/{id}/board/{item}
pub async fn delete_item(
    State(state): State<AppState>,
    user: AuthUser,
    Path((nest_id, item_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let row = require_member(&state, id(&nest_id)?, user.id).await?;
    let iid = id(&item_id)?;
    let item = load_item(&state, row.id, iid).await?;
    if item.author_id != user.id && !can_manage(&state, &row, user.id).await? {
        return Err(ApiError::forbidden("You can remove your own board items."));
    }
    sqlx::query("DELETE FROM nest_board WHERE id = ?").bind(iid).execute(&state.db).await?;
    if let Some(aid) = item.attachment_id {
        crate::routes::attachments::delete_files(&state, &[aid]).await;
    }
    board_event(&state, member_ids(&state, row.id).await?, row.id, None, Some(iid));
    Ok(Json(json!({ "ok": true })))
}

// ---------- Notes ----------

/// GET /nests/{id}/notes
pub async fn notes(
    State(state): State<AppState>,
    user: AuthUser,
    Path(nest_id): Path<String>,
) -> ApiResult<Json<Value>> {
    let row = require_member(&state, id(&nest_id)?, user.id).await?;
    notes_payload(&state, row.id).await.map(Json)
}

async fn notes_payload(state: &AppState, nest_id: u64) -> ApiResult<Value> {
    let (notes, version, by, at): (Option<String>, u32, Option<u64>, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT notes, notes_version, notes_updated_by, notes_updated_at FROM nests WHERE id = ?",
    )
    .bind(nest_id)
    .fetch_one(&state.db)
    .await?;
    Ok(json!({
        "nest_id": nest_id.to_string(),
        "content": notes.unwrap_or_default(),
        "version": version,
        "updated_by": by.map(|b| b.to_string()),
        "updated_at": at,
    }))
}

#[derive(Deserialize)]
pub struct SaveNotes {
    content: String,
    /// The version you started editing from. If someone saved since, you get 409 and their text.
    version: u32,
}

/// PUT /nests/{id}/notes
pub async fn save_notes(
    State(state): State<AppState>,
    user: AuthUser,
    Path(nest_id): Path<String>,
    Json(body): Json<SaveNotes>,
) -> ApiResult<Json<Value>> {
    let row = require_member(&state, id(&nest_id)?, user.id).await?;
    if body.content.len() > MAX_NOTES {
        return Err(ApiError::bad("Notes can be up to 50,000 characters."));
    }
    let n = sqlx::query(
        "UPDATE nests SET notes = ?, notes_version = notes_version + 1, notes_updated_by = ?, notes_updated_at = CURRENT_TIMESTAMP(3) \
         WHERE id = ? AND notes_version = ?",
    )
    .bind(&body.content)
    .bind(user.id)
    .bind(row.id)
    .bind(body.version)
    .execute(&state.db)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(ApiError::Conflict("Someone else saved the notes while you were editing. Your changes weren't saved; copy them, then reload.".into()));
    }
    let p = notes_payload(&state, row.id).await?;
    state.gateway.dispatch(Target::Users(member_ids(&state, row.id).await?), "NEST_NOTES_UPDATE", &p);
    Ok(Json(p))
}

/// GET /nests/{id}/media: photos, videos, and files shared in the Nest's chat, newest first.
pub async fn media(
    State(state): State<AppState>,
    user: AuthUser,
    Path(nest_id): Path<String>,
) -> ApiResult<Json<Vec<Value>>> {
    let row = require_member(&state, id(&nest_id)?, user.id).await?;
    let rows: Vec<(u64, u64, u64, DateTime<Utc>)> = sqlx::query_as(
        "SELECT a.id, m.id, m.author_id, m.created_at FROM attachments a JOIN messages m ON m.id = a.message_id \
         WHERE m.channel_id = ? AND m.e2ee IS NULL ORDER BY a.id DESC LIMIT 200",
    )
    .bind(row.chat_channel_id)
    .fetch_all(&state.db)
    .await?;
    let ids: Vec<u64> = rows.iter().map(|r| r.0).collect();
    let atts = models::load_attachments_by_ids(&state, &ids).await?;
    let mut out = Vec::new();
    for (aid, mid, author, at) in rows {
        if let Some(a) = atts.iter().find(|a| a.id == aid) {
            out.push(json!({ "attachment": a, "message_id": mid.to_string(), "author_id": author.to_string(), "created_at": at }));
        }
    }
    Ok(Json(out))
}

/// Nest voice rooms: every member may join and talk.
pub fn is_nest_voice(kind: u8) -> bool {
    kind == NEST_VOICE
}

/// Someone left or was removed from a server: they leave its Nests too.
pub async fn on_server_leave(state: &AppState, server_id: u64, user_id: u64) -> ApiResult<()> {
    let rows: Vec<NestRow> = sqlx::query_as(&format!(
        "SELECT {} FROM nests n JOIN nest_members m ON m.nest_id = n.id WHERE n.server_id = ? AND m.user_id = ?",
        NEST_COLS.split(", ").map(|c| format!("n.{c}")).collect::<Vec<_>>().join(", ")
    ))
    .bind(server_id)
    .bind(user_id)
    .fetch_all(&state.db)
    .await?;
    for row in rows {
        remove_member(state, &row, user_id).await?;
        state.gateway.dispatch(Target::Users(vec![user_id]), "NEST_DELETE", json!({ "id": row.id.to_string() }));
        let left = member_ids(state, row.id).await?;
        if left.is_empty() {
            delete_nest(state, &row).await?;
            continue;
        }
        if row.owner_id == user_id {
            sqlx::query("UPDATE nests SET owner_id = ? WHERE id = ?").bind(left[0]).bind(row.id).execute(&state.db).await?;
        }
        let row = load_row(state, row.id).await?;
        broadcast(state, &row, "NEST_UPDATE", &[]).await?;
    }
    Ok(())
}
