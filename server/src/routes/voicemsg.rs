//! Voice message transcripts (retry) and live captions in voice channels.

use axum::extract::{Multipart, Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde_json::Value;

use super::channels::{target_for, visible_channel};
use super::id;
use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::gateway::Target;
use crate::models;
use crate::state::AppState;
use crate::transcribe::{self, VOICE_MESSAGE};

fn ready(state: &AppState) -> ApiResult<()> {
    if !state.cfg.transcription.enabled {
        return Err(ApiError::bad("Transcription isn't set up on this server."));
    }
    Ok(())
}

/// POST /channels/{c}/messages/{m}/transcribe: transcribe a voice message again (if it failed or never ran).
pub async fn retranscribe(
    State(state): State<AppState>,
    user: AuthUser,
    Path((channel_id, message_id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    ready(&state)?;
    let (cid, mid) = (id(&channel_id)?, id(&message_id)?);
    let (ch, _) = visible_channel(&state, cid, user.id).await?;
    let msg = models::load_message(&state, cid, mid, user.id)
        .await?
        .ok_or(ApiError::NotFound("Message"))?;
    if msg.flags & VOICE_MESSAGE == 0 {
        return Err(ApiError::bad("That isn't a voice message."));
    }
    let Some(att) = msg.attachments.first() else {
        return Err(ApiError::NotFound("Recording"));
    };
    if matches!(att.transcript_status, Some(transcribe::STATUS_PENDING | transcribe::STATUS_DONE)) {
        return Ok(StatusCode::ACCEPTED);
    }
    transcribe::spawn_voice_message(state.clone(), cid, mid, att.id, target_for(&state, &ch).await?);
    Ok(StatusCode::ACCEPTED)
}

/// Longest caption clip we accept: about 15 seconds of compressed speech.
const MAX_CLIP_BYTES: usize = 512 * 1024;

/// POST /channels/{c}/voice/captions: a short clip of your own speech while you're in the
/// voice channel and someone there has captions on. The text goes to everyone in the call.
pub async fn caption(
    State(state): State<AppState>,
    user: AuthUser,
    Path(channel_id): Path<String>,
    mut form: Multipart,
) -> ApiResult<Json<Value>> {
    ready(&state)?;
    if !state.cfg.transcription.live_captions {
        return Err(ApiError::bad("Live captions are turned off on this server."));
    }
    let cid = id(&channel_id)?;
    let me = state
        .gateway
        .voice_state(user.id)
        .filter(|v| v.channel_id == cid.to_string())
        .ok_or_else(|| ApiError::bad("Join the voice channel first."))?;
    if me.self_mute || me.suppress {
        return Err(ApiError::bad("You're muted."));
    }
    let listeners: Vec<u64> = state
        .gateway
        .voice_states_in(&me.channel_id)
        .into_iter()
        .filter(|v| v.self_captions)
        .filter_map(|v| v.user_id.parse().ok())
        .collect();
    if listeners.is_empty() {
        return Err(ApiError::bad("Nobody here has captions on."));
    }
    let mut clip: Option<(Vec<u8>, String)> = None;
    while let Some(field) = form.next_field().await.map_err(|e| ApiError::bad(e.to_string()))? {
        if field.name() == Some("file") {
            let ct = field.content_type().unwrap_or("audio/webm").to_owned();
            let bytes = field.bytes().await.map_err(|e| ApiError::bad(e.to_string()))?;
            if bytes.len() > MAX_CLIP_BYTES {
                return Err(ApiError::bad("That clip is too long."));
            }
            clip = Some((bytes.to_vec(), ct));
        }
    }
    let Some((audio, ct)) = clip else {
        return Err(ApiError::bad("Add the clip in the `file` field."));
    };
    if !(ct.starts_with("audio/") || ct.starts_with("video/webm")) {
        return Err(ApiError::bad("Captions need an audio clip."));
    }
    let ext = if ct.contains("ogg") { "ogg" } else if ct.contains("mp4") || ct.contains("aac") { "m4a" } else { "webm" };
    let text = transcribe::whisper(&state, audio, &format!("clip.{ext}"), &ct)
        .await
        .map_err(|e| {
            tracing::warn!(error = %e, "live caption failed");
            ApiError::bad("Captions aren't working right now.")
        })?;
    let payload = transcribe::caption_payload(cid, user.id, &text);
    if !text.is_empty() {
        // Everyone in the call sees captions, so nobody is left out of what was said.
        let everyone: Vec<u64> = state
            .gateway
            .voice_states_in(&me.channel_id)
            .into_iter()
            .filter_map(|v| v.user_id.parse().ok())
            .collect();
        state.gateway.dispatch(Target::Users(everyone), "VOICE_CAPTION", &payload);
    }
    Ok(Json(payload))
}
