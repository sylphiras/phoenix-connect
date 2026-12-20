//! Server stickers and the soundboard. Both are free for everyone, and usable in any server
//! you're in (no "external sticker" or "external sound" paywall).

use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::id;
use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::gateway::Target;
use crate::perms;
use crate::state::AppState;

pub const MAX_STICKERS: i64 = 60;
pub const MAX_SOUNDS: i64 = 48;
const MAX_STICKER_BYTES: u64 = 512 * 1024;
const MAX_SOUND_BYTES: u64 = 512 * 1024;
/// Longest a soundboard clip can be, in seconds.
pub const MAX_SOUND_SECS: f32 = 5.2;

/// Sounds every server has, drawn by the client (so there are no audio files to ship).
pub const DEFAULT_SOUNDS: &[(&str, &str)] = &[
    ("default:chime", "Chime"),
    ("default:pop", "Pop"),
    ("default:whoosh", "Whoosh"),
    ("default:fanfare", "Fanfare"),
    ("default:boing", "Boing"),
    ("default:drumroll", "Drumroll"),
    ("default:sparkle", "Sparkle"),
    ("default:rise", "Phoenix rise"),
];

async fn require_member(state: &AppState, sid: u64, user: u64) -> ApiResult<u64> {
    perms::server_perms(&state.db, sid, user)
        .await?
        .ok_or(ApiError::NotFound("Server"))
}

/// The id of an upload from POST /media that belongs to `user`, with its type, size and length.
async fn own_upload(state: &AppState, url: &str, user: u64) -> ApiResult<Option<(String, u64, Option<f32>)>> {
    let Some(aid) = url
        .strip_prefix("/api/v1/attachments/")
        .and_then(|r| r.split('/').next())
        .and_then(|s| s.parse::<u64>().ok())
    else {
        return Ok(None);
    };
    Ok(sqlx::query_as(
        "SELECT content_type, size, duration_secs FROM attachments WHERE id = ? AND uploader_id = ?",
    )
    .bind(aid)
    .bind(user)
    .fetch_optional(&state.db)
    .await?)
}

fn clean_name(n: &str, min: usize, max: usize) -> Option<String> {
    let n = n.trim();
    let len = n.chars().count();
    ((min..=max).contains(&len) && !n.chars().any(char::is_control)).then(|| n.to_owned())
}

// ---------- Stickers ----------

#[derive(Serialize, sqlx::FromRow, Clone)]
pub struct Sticker {
    #[serde(with = "crate::ids::as_string")]
    pub id: u64,
    #[serde(with = "crate::ids::as_string")]
    pub server_id: u64,
    pub name: String,
    pub description: Option<String>,
    pub tags: String,
    pub url: String,
    /// 1 PNG, 2 animated PNG, 4 GIF, 5 WebP.
    pub format_type: u8,
    #[serde(with = "crate::ids::opt_string")]
    pub creator_id: Option<u64>,
}

const STICKER_COLS: &str = "id, server_id, name, description, tags, url, format AS format_type, creator_id";

pub async fn load_stickers(db: &sqlx::MySqlPool, server_id: u64) -> ApiResult<Vec<Sticker>> {
    Ok(sqlx::query_as(&format!(
        "SELECT {STICKER_COLS} FROM stickers WHERE server_id = ? ORDER BY id"
    ))
    .bind(server_id)
    .fetch_all(db)
    .await?)
}

async fn stickers_changed(state: &AppState, sid: u64) -> ApiResult<()> {
    let list = load_stickers(&state.db, sid).await?;
    state.gateway.dispatch(
        Target::Server(sid),
        "SERVER_STICKERS_UPDATE",
        json!({ "server_id": sid.to_string(), "stickers": list }),
    );
    Ok(())
}

pub async fn list_stickers(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
) -> ApiResult<Json<Vec<Sticker>>> {
    let sid = id(&server_id)?;
    require_member(&state, sid, user.id).await?;
    Ok(Json(load_stickers(&state.db, sid).await?))
}

#[derive(Deserialize)]
pub struct NewSticker {
    name: String,
    #[serde(default)]
    description: Option<String>,
    /// An emoji that describes the sticker, for search.
    #[serde(default)]
    tags: String,
    /// A URL from POST /media.
    url: String,
}

fn sticker_fields(name: &str, description: Option<&str>, tags: &str) -> ApiResult<(String, Option<String>, String)> {
    let name = clean_name(name, 2, 30).ok_or_else(|| ApiError::bad("Sticker names are 2 to 30 characters."))?;
    let description = description.map(str::trim).filter(|d| !d.is_empty()).map(str::to_owned);
    if description.as_ref().is_some_and(|d| d.chars().count() > 100) {
        return Err(ApiError::bad("Sticker descriptions can be up to 100 characters."));
    }
    let tags = tags.trim().to_owned();
    if tags.chars().count() > 64 {
        return Err(ApiError::bad("Sticker tags can be up to 64 characters."));
    }
    Ok((name, description, tags))
}

pub async fn create_sticker(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
    Json(body): Json<NewSticker>,
) -> ApiResult<Json<Sticker>> {
    let sid = id(&server_id)?;
    let p = require_member(&state, sid, user.id).await?;
    perms::require(p, perms::MANAGE_EXPRESSIONS, "manage stickers")?;
    let (name, description, tags) = sticker_fields(&body.name, body.description.as_deref(), &body.tags)?;
    let Some((content_type, size, _)) = own_upload(&state, &body.url, user.id).await? else {
        return Err(ApiError::bad("Upload the sticker image first."));
    };
    let format = match content_type.as_str() {
        "image/png" => 1,
        "image/apng" => 2,
        "image/gif" => 4,
        "image/webp" => 5,
        _ => return Err(ApiError::bad("Stickers must be PNG, animated PNG, GIF, or WebP.")),
    };
    if size > MAX_STICKER_BYTES {
        return Err(ApiError::bad("Stickers can be up to 512 KB."));
    }
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM stickers WHERE server_id = ?")
        .bind(sid)
        .fetch_one(&state.db)
        .await?;
    let max = crate::flares::perks_for(&state, sid).await.stickers.min(MAX_STICKERS);
    if count >= max {
        return Err(ApiError::bad(format!(
            "This server can have up to {max} stickers. Flares unlock more (up to {MAX_STICKERS})."
        )));
    }
    let stid = state.id();
    sqlx::query("INSERT INTO stickers (id, server_id, name, description, tags, url, format, creator_id) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(stid)
        .bind(sid)
        .bind(&name)
        .bind(&description)
        .bind(&tags)
        .bind(&body.url)
        .bind(format)
        .bind(user.id)
        .execute(&state.db)
        .await
        .map_err(|_| ApiError::bad(format!("There's already a sticker called {name}.")))?;
    crate::audit::log(&state, sid, Some(user.id), "sticker_create", Some(stid), None, json!({ "name": name })).await;
    stickers_changed(&state, sid).await?;
    Ok(Json(Sticker {
        id: stid,
        server_id: sid,
        name,
        description,
        tags,
        url: body.url,
        format_type: format,
        creator_id: Some(user.id),
    }))
}

#[derive(Deserialize)]
pub struct EditSticker {
    name: Option<String>,
    description: Option<String>,
    tags: Option<String>,
}

pub async fn edit_sticker(
    State(state): State<AppState>,
    user: AuthUser,
    Path((server_id, sticker_id)): Path<(String, String)>,
    Json(body): Json<EditSticker>,
) -> ApiResult<Json<Value>> {
    let (sid, stid) = (id(&server_id)?, id(&sticker_id)?);
    let p = require_member(&state, sid, user.id).await?;
    perms::require(p, perms::MANAGE_EXPRESSIONS, "manage stickers")?;
    let cur: Option<(String, Option<String>, String)> =
        sqlx::query_as("SELECT name, description, tags FROM stickers WHERE id = ? AND server_id = ?")
            .bind(stid)
            .bind(sid)
            .fetch_optional(&state.db)
            .await?;
    let Some((name, description, tags)) = cur else {
        return Err(ApiError::NotFound("Sticker"));
    };
    let (name, description, tags) = sticker_fields(
        body.name.as_deref().unwrap_or(&name),
        body.description.as_deref().or(description.as_deref()),
        body.tags.as_deref().unwrap_or(&tags),
    )?;
    sqlx::query("UPDATE stickers SET name = ?, description = ?, tags = ? WHERE id = ?")
        .bind(&name)
        .bind(&description)
        .bind(&tags)
        .bind(stid)
        .execute(&state.db)
        .await
        .map_err(|_| ApiError::bad(format!("There's already a sticker called {name}.")))?;
    crate::audit::log(&state, sid, Some(user.id), "sticker_update", Some(stid), None, json!({ "name": name })).await;
    stickers_changed(&state, sid).await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn delete_sticker(
    State(state): State<AppState>,
    user: AuthUser,
    Path((server_id, sticker_id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    let (sid, stid) = (id(&server_id)?, id(&sticker_id)?);
    let p = require_member(&state, sid, user.id).await?;
    perms::require(p, perms::MANAGE_EXPRESSIONS, "manage stickers")?;
    let gone = sqlx::query("DELETE FROM stickers WHERE id = ? AND server_id = ?")
        .bind(stid)
        .bind(sid)
        .execute(&state.db)
        .await?
        .rows_affected();
    if gone == 0 {
        return Err(ApiError::NotFound("Sticker"));
    }
    crate::audit::log(&state, sid, Some(user.id), "sticker_delete", Some(stid), None, Value::Null).await;
    stickers_changed(&state, sid).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// GET /stickers/{id}: the sticker image. Public, like emoji, so stickers show anywhere they're sent.
pub async fn sticker_image(State(state): State<AppState>, Path(sticker_id): Path<String>) -> ApiResult<Response> {
    let stid = id(sticker_id.split('.').next().unwrap_or(""))?;
    let row: Option<(String,)> = sqlx::query_as("SELECT url FROM stickers WHERE id = ?")
        .bind(stid)
        .fetch_optional(&state.db)
        .await?;
    let Some((url,)) = row else {
        return Err(ApiError::NotFound("Sticker"));
    };
    Ok((
        StatusCode::FOUND,
        [(header::LOCATION, url), (header::CACHE_CONTROL, "public, max-age=3600".to_owned())],
    )
        .into_response())
}

/// Check you can send this sticker (it's in a server you're in) and snapshot it for the message.
pub async fn sticker_snapshot(state: &AppState, user: u64, sticker_id: &str) -> ApiResult<String> {
    let stid = id(sticker_id)?;
    let s: Option<Sticker> = sqlx::query_as(&format!(
        "SELECT {STICKER_COLS} FROM stickers WHERE id = ? AND server_id IN (SELECT server_id FROM members WHERE user_id = ?)"
    ))
    .bind(stid)
    .bind(user)
    .fetch_optional(&state.db)
    .await?;
    let s = s.ok_or_else(|| ApiError::bad("That sticker isn't available. You need to be in its server."))?;
    Ok(json!({ "id": s.id.to_string(), "name": s.name, "format_type": s.format_type }).to_string())
}

// ---------- Soundboard ----------

#[derive(Serialize, sqlx::FromRow, Clone)]
pub struct Sound {
    #[serde(rename = "sound_id", with = "crate::ids::as_string")]
    pub id: u64,
    #[serde(rename = "guild_id", with = "crate::ids::as_string")]
    pub server_id: u64,
    pub name: String,
    pub emoji: Option<String>,
    pub volume: f32,
    pub url: String,
    #[serde(rename = "user_id", with = "crate::ids::opt_string")]
    pub creator_id: Option<u64>,
}

const SOUND_COLS: &str = "id, server_id, name, emoji, volume, url, creator_id";

pub async fn load_sounds(db: &sqlx::MySqlPool, server_id: u64) -> ApiResult<Vec<Sound>> {
    Ok(sqlx::query_as(&format!(
        "SELECT {SOUND_COLS} FROM soundboard_sounds WHERE server_id = ? ORDER BY id"
    ))
    .bind(server_id)
    .fetch_all(db)
    .await?)
}

async fn sounds_changed(state: &AppState, sid: u64) -> ApiResult<()> {
    let list = load_sounds(&state.db, sid).await?;
    state.gateway.dispatch(
        Target::Server(sid),
        "SOUNDBOARD_SOUNDS_UPDATE",
        json!({ "server_id": sid.to_string(), "sounds": list }),
    );
    Ok(())
}

pub async fn list_sounds(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
) -> ApiResult<Json<Vec<Sound>>> {
    let sid = id(&server_id)?;
    require_member(&state, sid, user.id).await?;
    Ok(Json(load_sounds(&state.db, sid).await?))
}

/// GET /soundboard-default-sounds: the built-in sounds every server has.
pub async fn default_sounds() -> Json<Value> {
    Json(json!(DEFAULT_SOUNDS
        .iter()
        .map(|(id, name)| json!({ "sound_id": id, "name": name, "volume": 1.0 }))
        .collect::<Vec<_>>()))
}

#[derive(Deserialize)]
pub struct NewSound {
    name: String,
    emoji: Option<String>,
    volume: Option<f32>,
    /// A URL from POST /media?kind=sound.
    url: String,
}

fn sound_fields(name: &str, emoji: Option<&str>, volume: Option<f32>) -> ApiResult<(String, Option<String>, f32)> {
    let name = clean_name(name, 2, 32).ok_or_else(|| ApiError::bad("Sound names are 2 to 32 characters."))?;
    let emoji = emoji.map(str::trim).filter(|e| !e.is_empty()).map(str::to_owned);
    if emoji.as_ref().is_some_and(|e| e.chars().count() > 64) {
        return Err(ApiError::bad("Bad emoji."));
    }
    let volume = volume.unwrap_or(1.0);
    if !(0.0..=1.0).contains(&volume) {
        return Err(ApiError::bad("Volume goes from 0 to 1."));
    }
    Ok((name, emoji, volume))
}

pub async fn create_sound(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
    Json(body): Json<NewSound>,
) -> ApiResult<Json<Sound>> {
    let sid = id(&server_id)?;
    let p = require_member(&state, sid, user.id).await?;
    perms::require(p, perms::MANAGE_EXPRESSIONS, "manage the soundboard")?;
    let (name, emoji, volume) = sound_fields(&body.name, body.emoji.as_deref(), body.volume)?;
    let Some((content_type, size, duration)) = own_upload(&state, &body.url, user.id).await? else {
        return Err(ApiError::bad("Upload the sound first."));
    };
    if !super::attachments::SOUND_TYPES.contains(&content_type.as_str()) {
        return Err(ApiError::bad("Sounds must be MP3, OGG, or WAV."));
    }
    if size > MAX_SOUND_BYTES {
        return Err(ApiError::bad("Sounds can be up to 512 KB."));
    }
    if duration.is_some_and(|d| d > MAX_SOUND_SECS) {
        return Err(ApiError::bad("Sounds can be up to 5 seconds long."));
    }
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM soundboard_sounds WHERE server_id = ?")
        .bind(sid)
        .fetch_one(&state.db)
        .await?;
    let max = crate::flares::perks_for(&state, sid).await.sounds.min(MAX_SOUNDS);
    if count >= max {
        return Err(ApiError::bad(format!(
            "This server can have up to {max} sounds. Flares unlock more (up to {MAX_SOUNDS})."
        )));
    }
    let sound_id = state.id();
    sqlx::query("INSERT INTO soundboard_sounds (id, server_id, name, emoji, volume, url, creator_id) VALUES (?, ?, ?, ?, ?, ?, ?)")
        .bind(sound_id)
        .bind(sid)
        .bind(&name)
        .bind(&emoji)
        .bind(volume)
        .bind(&body.url)
        .bind(user.id)
        .execute(&state.db)
        .await
        .map_err(|_| ApiError::bad(format!("There's already a sound called {name}.")))?;
    crate::audit::log(&state, sid, Some(user.id), "sound_create", Some(sound_id), None, json!({ "name": name })).await;
    sounds_changed(&state, sid).await?;
    Ok(Json(Sound { id: sound_id, server_id: sid, name, emoji, volume, url: body.url, creator_id: Some(user.id) }))
}

#[derive(Deserialize)]
pub struct EditSound {
    name: Option<String>,
    emoji: Option<String>,
    volume: Option<f32>,
}

pub async fn edit_sound(
    State(state): State<AppState>,
    user: AuthUser,
    Path((server_id, sound_id)): Path<(String, String)>,
    Json(body): Json<EditSound>,
) -> ApiResult<Json<Value>> {
    let (sid, snd) = (id(&server_id)?, id(&sound_id)?);
    let p = require_member(&state, sid, user.id).await?;
    perms::require(p, perms::MANAGE_EXPRESSIONS, "manage the soundboard")?;
    let cur: Option<(String, Option<String>, f32)> =
        sqlx::query_as("SELECT name, emoji, volume FROM soundboard_sounds WHERE id = ? AND server_id = ?")
            .bind(snd)
            .bind(sid)
            .fetch_optional(&state.db)
            .await?;
    let Some((name, emoji, volume)) = cur else {
        return Err(ApiError::NotFound("Sound"));
    };
    let (name, emoji, volume) = sound_fields(
        body.name.as_deref().unwrap_or(&name),
        body.emoji.as_deref().or(emoji.as_deref()),
        Some(body.volume.unwrap_or(volume)),
    )?;
    sqlx::query("UPDATE soundboard_sounds SET name = ?, emoji = ?, volume = ? WHERE id = ?")
        .bind(&name)
        .bind(&emoji)
        .bind(volume)
        .bind(snd)
        .execute(&state.db)
        .await
        .map_err(|_| ApiError::bad(format!("There's already a sound called {name}.")))?;
    crate::audit::log(&state, sid, Some(user.id), "sound_update", Some(snd), None, json!({ "name": name })).await;
    sounds_changed(&state, sid).await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn delete_sound(
    State(state): State<AppState>,
    user: AuthUser,
    Path((server_id, sound_id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    let (sid, snd) = (id(&server_id)?, id(&sound_id)?);
    let p = require_member(&state, sid, user.id).await?;
    perms::require(p, perms::MANAGE_EXPRESSIONS, "manage the soundboard")?;
    let gone = sqlx::query("DELETE FROM soundboard_sounds WHERE id = ? AND server_id = ?")
        .bind(snd)
        .bind(sid)
        .execute(&state.db)
        .await?
        .rows_affected();
    if gone == 0 {
        return Err(ApiError::NotFound("Sound"));
    }
    crate::audit::log(&state, sid, Some(user.id), "sound_delete", Some(snd), None, Value::Null).await;
    sounds_changed(&state, sid).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// GET /soundboard-sounds/{id}: the sound file. Public, so everyone in the call can play it.
pub async fn sound_file(State(state): State<AppState>, Path(sound_id): Path<String>) -> ApiResult<Response> {
    let snd = id(&sound_id)?;
    let row: Option<(String,)> = sqlx::query_as("SELECT url FROM soundboard_sounds WHERE id = ?")
        .bind(snd)
        .fetch_optional(&state.db)
        .await?;
    let Some((url,)) = row else {
        return Err(ApiError::NotFound("Sound"));
    };
    Ok((
        StatusCode::FOUND,
        [(header::LOCATION, url), (header::CACHE_CONTROL, "public, max-age=3600".to_owned())],
    )
        .into_response())
}

#[derive(Deserialize)]
pub struct PlaySound {
    sound_id: String,
    /// The server the sound comes from, when it isn't this channel's server.
    #[allow(dead_code)]
    source_guild_id: Option<String>,
    /// True when this is your entrance sound, played as you join.
    #[serde(default)]
    entrance: bool,
}

/// Plays are limited to one every 1.5 seconds per person, so nobody can spam a call.
fn rate_ok(user: u64) -> bool {
    static LAST: OnceLock<Mutex<HashMap<u64, Instant>>> = OnceLock::new();
    let mut map = LAST.get_or_init(Default::default).lock().unwrap();
    let now = Instant::now();
    if map.get(&user).is_some_and(|t| now.duration_since(*t) < Duration::from_millis(1500)) {
        return false;
    }
    if map.len() > 10_000 {
        map.retain(|_, t| now.duration_since(*t) < Duration::from_secs(5));
    }
    map.insert(user, now);
    true
}

/// POST /channels/{c}/send-soundboard-sound: play a sound to everyone in the voice channel you're in.
pub async fn play_sound(
    State(state): State<AppState>,
    user: AuthUser,
    Path(channel_id): Path<String>,
    Json(body): Json<PlaySound>,
) -> ApiResult<StatusCode> {
    let cid = id(&channel_id)?;
    let vs = state
        .gateway
        .voice_state(user.id)
        .filter(|v| v.channel_id == cid.to_string())
        .ok_or_else(|| ApiError::bad("Join the voice channel to use the soundboard."))?;
    if (vs.self_mute && !body.entrance) || vs.self_deaf || vs.suppress {
        return Err(ApiError::bad("Unmute yourself to use the soundboard."));
    }
    let (ch, p) = super::channels::visible_channel(&state, cid, user.id).await?;
    if ch.server_id.is_some() {
        perms::require(p, perms::SPEAK | perms::USE_SOUNDBOARD, "use the soundboard here")?;
    }
    let (sound_id, volume, url, emoji, name) = if let Some((sid, name)) =
        DEFAULT_SOUNDS.iter().find(|(s, _)| *s == body.sound_id)
    {
        (sid.to_string(), 1.0, None, None, name.to_string())
    } else {
        let snd = id(&body.sound_id)?;
        // Any sound from a server you're in works anywhere: no paywall on outside sounds.
        let row: Option<(f32, Option<String>, String)> = sqlx::query_as(
            "SELECT volume, emoji, name FROM soundboard_sounds WHERE id = ? AND server_id IN (SELECT server_id FROM members WHERE user_id = ?)",
        )
        .bind(snd)
        .bind(user.id)
        .fetch_optional(&state.db)
        .await?;
        let (volume, emoji, name) = row.ok_or(ApiError::NotFound("Sound"))?;
        (snd.to_string(), volume, Some(format!("/api/v1/soundboard-sounds/{snd}")), emoji, name)
    };
    if !rate_ok(user.id) {
        return Err(ApiError::bad("Slow down a little before playing another sound."));
    }
    let listeners: Vec<u64> = state
        .gateway
        .voice_states_in(&cid.to_string())
        .iter()
        .filter_map(|v| v.user_id.parse().ok())
        .collect();
    state.gateway.dispatch(
        Target::Users(listeners),
        "VOICE_CHANNEL_EFFECT_SEND",
        json!({
            "channel_id": cid.to_string(),
            "guild_id": ch.server_id.map(|s| s.to_string()),
            "user_id": user.id.to_string(),
            "sound_id": sound_id,
            "sound_volume": volume,
            "sound_url": url,
            "sound_name": name,
            "emoji": emoji,
            "entrance": body.entrance,
        }),
    );
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_fields() {
        assert!(sticker_fields("ok", None, "").is_ok());
        assert!(sticker_fields("x", None, "").is_err());
        assert!(sticker_fields(&"a".repeat(31), None, "").is_err());
        assert_eq!(sticker_fields("  wave  ", Some("  "), "👋").unwrap().1, None);
        assert!(sound_fields("airhorn", None, Some(1.5)).is_err());
        assert!(sound_fields("airhorn", Some("📯"), Some(0.5)).is_ok());
        assert!(rate_ok(42) && !rate_ok(42));
        assert!(DEFAULT_SOUNDS.iter().all(|(id, _)| id.starts_with("default:")));
    }
}
