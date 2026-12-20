//! Voice and video through a self-hosted LiveKit server.
//!
//! The API hands out short-lived LiveKit access tokens for channels the user may join, and keeps
//! track of who is in which call ("voice states") so everyone can see it. Media itself flows
//! between browsers and LiveKit; it never passes through this server.

use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::gateway::Target;
use crate::models::{self, channel_type};
use crate::perms;
use crate::routes::channels::visible_channel;
use crate::routes::id;
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::Json;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::Sha256;

pub fn room_name(channel_id: u64) -> String {
    format!("phx-{channel_id}")
}

/// A LiveKit access token (a JWT signed with HS256).
pub fn livekit_token(
    key: &str,
    secret: &str,
    identity: &str,
    name: &str,
    room: &str,
    can_publish: bool,
    ttl_secs: i64,
) -> String {
    let now = chrono::Utc::now().timestamp();
    sign_jwt(
        secret,
        json!({
            "iss": key,
            "sub": identity,
            "name": name,
            "nbf": now - 10,
            "exp": now + ttl_secs,
            "video": {
                "room": room,
                "roomJoin": true,
                "canPublish": can_publish,
                "canSubscribe": true,
                "canPublishData": true,
                // Only microphone, camera and screen share; no arbitrary ingress.
                "canPublishSources": ["microphone", "camera", "screen_share", "screen_share_audio"],
            },
        }),
    )
}

fn sign_jwt(secret: &str, claims: Value) -> String {
    let header = json!({ "alg": "HS256", "typ": "JWT" });
    let enc = |v: &Value| URL_SAFE_NO_PAD.encode(serde_json::to_vec(v).unwrap());
    let signing_input = format!("{}.{}", enc(&header), enc(&claims));
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("any key length works");
    mac.update(signing_input.as_bytes());
    let sig = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
    format!("{signing_input}.{sig}")
}

/// Check that a user may connect to a channel's call. Returns (channel, may_speak, permissions).
/// On a Stage, may_speak means "may speak once brought up"; everyone joins in the audience.
pub async fn check_join(
    state: &AppState,
    channel_id: u64,
    user_id: u64,
) -> ApiResult<(models::Channel, bool, u64)> {
    let (ch, p) = visible_channel(state, channel_id, user_id).await?;
    match ch.kind {
        channel_type::VOICE | channel_type::STAGE => {
            perms::require(p, perms::CONNECT, "join this channel")?;
            Ok((ch, p & perms::SPEAK != 0, p))
        }
        // Calls in DMs and group DMs: every recipient may join and talk.
        channel_type::DM | channel_type::GROUP_DM => Ok((ch, true, perms::ALL)),
        // Nest voice rooms: every member of the Nest may join and talk.
        k if crate::nests::is_nest_voice(k) => Ok((ch, true, perms::ALL)),
        _ => Err(ApiError::bad("This channel doesn't have voice.")),
    }
}

fn voice_ready(state: &AppState) -> ApiResult<()> {
    let v = &state.cfg.voice;
    if !v.enabled || v.api_key.is_empty() {
        return Err(ApiError::bad(
            "Voice isn't set up on this server. The owner can add it by running `phoenix update`.",
        ));
    }
    Ok(())
}

/// POST /channels/{id}/voice: get a token to join the channel's call.
pub async fn join(
    State(state): State<AppState>,
    user: AuthUser,
    Path(channel_id): Path<String>,
) -> ApiResult<Json<Value>> {
    voice_ready(&state)?;
    let v = &state.cfg.voice;
    let cid = id(&channel_id)?;
    let (ch, may_speak, p) = check_join(&state, cid, user.id).await?;
    let stage = ch.kind == channel_type::STAGE;
    // On a Stage you start in the audience, unless you're reconnecting as a speaker.
    let can_speak = if stage {
        may_speak
            && state
                .gateway
                .voice_state(user.id)
                .is_some_and(|vs| vs.channel_id == cid.to_string() && !vs.suppress)
    } else {
        may_speak
    };
    let me = models::load_user(&state.db, user.id)
        .await?
        .ok_or(ApiError::Unauthorized)?;
    let display = me.display_name.clone().unwrap_or(me.username.clone());
    let token = livekit_token(
        &v.api_key,
        &v.api_secret,
        &user.id.to_string(),
        &display,
        &room_name(cid),
        can_speak,
        6 * 3600,
    );
    Ok(Json(json!({
        "url": v.url,
        "token": token,
        "room": room_name(cid),
        "can_speak": can_speak,
        "stage": stage,
        "moderator": stage && perms::is_stage_moderator(p),
        // Video is the same for everyone. Flares raise the server's voice audio quality.
        "limits": {
            "camera": { "width": 1280, "height": 720, "fps": 30 },
            "screen": { "width": 1920, "height": 1080, "fps": 60 },
            "audio_kbps": match ch.server_id {
                Some(sid) => crate::flares::perks_for(&state, sid).await.audio_kbps,
                None => 96,
            },
        },
    })))
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct VoiceState {
    pub user_id: String,
    pub channel_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_id: Option<String>,
    #[serde(default)]
    pub self_mute: bool,
    #[serde(default)]
    pub self_deaf: bool,
    #[serde(default)]
    pub self_video: bool,
    #[serde(default)]
    pub self_stream: bool,
    /// This person has live captions turned on (so speakers send their speech to be transcribed).
    #[serde(default)]
    pub self_captions: bool,
    /// Stage only: true while in the audience.
    #[serde(default)]
    pub suppress: bool,
    /// Stage only: when the user raised their hand.
    #[serde(default)]
    pub request_to_speak_timestamp: Option<String>,
}

#[derive(Deserialize)]
pub struct VoiceStateUpdate {
    /// null to leave.
    pub channel_id: Option<String>,
    #[serde(default)]
    pub self_mute: bool,
    #[serde(default)]
    pub self_deaf: bool,
    #[serde(default)]
    pub self_video: bool,
    #[serde(default)]
    pub self_stream: bool,
    #[serde(default)]
    pub self_captions: bool,
}

async fn target_of(state: &AppState, vs: &VoiceState) -> Option<Target> {
    let cid: u64 = vs.channel_id.parse().ok()?;
    match vs.server_id.as_deref().and_then(|s| s.parse::<u64>().ok()) {
        Some(server_id) => Some(Target::ServerChannel {
            server_id,
            channel_id: cid,
        }),
        None => models::recipient_ids(&state.db, cid)
            .await
            .ok()
            .map(Target::Users),
    }
}

/// Apply a voice state change from a user's gateway connection.
pub async fn update_state(state: &AppState, user_id: u64, upd: VoiceStateUpdate) -> ApiResult<()> {
    let target = match upd.channel_id.as_deref() {
        None => None,
        Some(c) => {
            let cid = id(c)?;
            let (ch, _, _) = check_join(state, cid, user_id).await?;
            Some((cid, ch))
        }
    };
    let (previous, next) = state.gateway.modify_voice_state(user_id, |previous| {
        let (cid, ch) = target?;
        // Staying in the same channel keeps your Stage role and raised hand.
        let same = previous.filter(|p| p.channel_id == cid.to_string());
        let suppress = match same {
            Some(p) => p.suppress,
            None => ch.kind == channel_type::STAGE,
        };
        Some(VoiceState {
            suppress,
            request_to_speak_timestamp: same.and_then(|p| p.request_to_speak_timestamp.clone()),
            // Audience members can't stream or show a camera.
            self_video: upd.self_video && !suppress,
            self_stream: upd.self_stream && !suppress,
            user_id: user_id.to_string(),
            channel_id: cid.to_string(),
            server_id: ch.server_id.map(|s| s.to_string()),
            self_mute: upd.self_mute,
            self_deaf: upd.self_deaf,
            self_captions: upd.self_captions && state.cfg.transcription.enabled && state.cfg.transcription.live_captions,
        })
    });
    // Tell the old channel the user left, if they moved.
    if let Some(prev) = &previous {
        if next.as_ref().map(|n| &n.channel_id) != Some(&prev.channel_id) {
            if let Some(t) = target_of(state, prev).await {
                let mut left = prev.clone();
                left.channel_id = String::new();
                let mut v = serde_json::to_value(&left).unwrap();
                v["channel_id"] = Value::Null;
                v["left_channel_id"] = json!(prev.channel_id);
                state.gateway.dispatch(t, "VOICE_STATE_UPDATE", v);
            }
        }
    }
    if let Some(n) = &next {
        if let Some(t) = target_of(state, n).await {
            state.gateway.dispatch(t, "VOICE_STATE_UPDATE", n);
        }
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct StageStateUpdate {
    pub suppress: Option<bool>,
    pub request_to_speak: Option<bool>,
}

/// PATCH /channels/{id}/voice-states/{user_id|@me}: raise or lower your hand, bring someone up to
/// speak, or move someone (or yourself) back to the audience.
pub async fn update_stage_state(
    State(state): State<AppState>,
    user: AuthUser,
    Path((channel_id, target)): Path<(String, String)>,
    Json(body): Json<StageStateUpdate>,
) -> ApiResult<Json<VoiceState>> {
    voice_ready(&state)?;
    let cid = id(&channel_id)?;
    let (ch, _, p) = check_join(&state, cid, user.id).await?;
    if ch.kind != channel_type::STAGE {
        return Err(ApiError::bad("That only works on Stage channels."));
    }
    let target_id = if target == "@me" {
        user.id
    } else {
        id(&target)?
    };
    let is_self = target_id == user.id;
    let moderator = perms::is_stage_moderator(p);
    let mut vs = state
        .gateway
        .voice_state(target_id)
        .filter(|v| v.channel_id == cid.to_string())
        .ok_or(ApiError::NotFound("That person on this Stage"))?;

    if let Some(raise) = body.request_to_speak {
        if !is_self {
            return Err(ApiError::forbidden(
                "You can only raise or lower your own hand.",
            ));
        }
        vs.request_to_speak_timestamp = raise.then(|| chrono::Utc::now().to_rfc3339());
    }
    if let Some(suppress) = body.suppress {
        // Anyone may step down; only moderators bring people up (themselves included).
        if !suppress && !moderator {
            return Err(ApiError::forbidden(
                "Only Stage moderators can invite people to speak.",
            ));
        }
        if suppress && !is_self && !moderator {
            return Err(ApiError::forbidden(
                "Only Stage moderators can move people to the audience.",
            ));
        }
        if !suppress {
            let (_, target_may_speak, _) = check_join(&state, cid, target_id).await?;
            if !target_may_speak {
                return Err(ApiError::forbidden(
                    "That person doesn't have permission to speak here.",
                ));
            }
        }
        if suppress != vs.suppress {
            set_can_publish(&state, cid, target_id, !suppress).await?;
        }
    }
    // Apply the change to the latest state in one step; the person may have updated it meanwhile.
    let (_, next) = state.gateway.modify_voice_state(target_id, |cur| {
        let mut n = cur.filter(|v| v.channel_id == cid.to_string())?.clone();
        if body.request_to_speak.is_some() {
            n.request_to_speak_timestamp = vs.request_to_speak_timestamp.clone();
        }
        if let Some(suppress) = body.suppress {
            n.suppress = suppress;
            if suppress {
                n.self_video = false;
                n.self_stream = false;
            } else {
                n.request_to_speak_timestamp = None;
            }
        }
        Some(n)
    });
    let vs = next.ok_or(ApiError::NotFound("That person on this Stage"))?;
    if let Some(t) = target_of(&state, &vs).await {
        state.gateway.dispatch(t, "VOICE_STATE_UPDATE", &vs);
    }
    Ok(Json(vs))
}

/// Change what someone may publish in a live LiveKit room, through LiveKit's RoomService API.
/// Taking away publishing also stops the tracks they were sending.
async fn set_can_publish(
    state: &AppState,
    channel_id: u64,
    user_id: u64,
    can: bool,
) -> ApiResult<()> {
    let room = room_name(channel_id);
    let body = json!({
        "room": room,
        "identity": user_id.to_string(),
        "permission": {
            "canSubscribe": true,
            "canPublish": can,
            "canPublishData": true,
            "canPublishSources": ["MICROPHONE", "CAMERA", "SCREEN_SHARE", "SCREEN_SHARE_AUDIO"],
        },
    });
    room_service(state, "UpdateParticipant", &room, body).await
}

/// Take someone out of their call (kicked, banned, or timed out). With `server`, only if the call
/// is in that server.
pub async fn disconnect(state: &AppState, user_id: u64, server: Option<u64>) {
    let Some(vs) = state.gateway.voice_state(user_id) else {
        return;
    };
    if server.is_some() && vs.server_id.as_deref() != server.map(|s| s.to_string()).as_deref() {
        return;
    }
    if let Ok(cid) = vs.channel_id.parse::<u64>() {
        let room = room_name(cid);
        let _ = room_service(
            state,
            "RemoveParticipant",
            &room,
            json!({ "room": room, "identity": user_id.to_string() }),
        )
        .await;
    }
    let _ = update_state(
        state,
        user_id,
        VoiceStateUpdate {
            channel_id: None,
            self_mute: false,
            self_deaf: false,
            self_video: false,
            self_stream: false,
            self_captions: false,
        },
    )
    .await;
}

/// Call LiveKit's RoomService API with a short-lived admin token for one room.
async fn room_service(state: &AppState, method: &str, room: &str, body: Value) -> ApiResult<()> {
    let v = &state.cfg.voice;
    if !v.enabled || v.api_key.is_empty() {
        return Ok(());
    }
    let now = chrono::Utc::now().timestamp();
    let admin = sign_jwt(
        &v.api_secret,
        json!({ "iss": v.api_key, "nbf": now - 10, "exp": now + 60, "video": { "room": room, "roomAdmin": true } }),
    );
    let url = format!(
        "{}/twirp/livekit.RoomService/{method}",
        v.api_url.trim_end_matches('/')
    );
    let res = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(5))
        .build()
        .map_err(|e| ApiError::Internal(e.into()))?
        .post(url)
        .bearer_auth(admin)
        .header("content-type", "application/json")
        .body(body.to_string())
        .send()
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("couldn't reach the voice server: {e}")))?;
    if !res.status().is_success() {
        let status = res.status();
        let text = res.text().await.unwrap_or_default();
        tracing::warn!(%status, %text, method, "LiveKit RoomService call failed");
        return Err(ApiError::bad(
            "The voice server didn't accept that change. Try again in a moment.",
        ));
    }
    Ok(())
}

/// Voice states the user may see, for READY.
pub async fn visible_states(state: &AppState, user_id: u64) -> Vec<VoiceState> {
    let mut out = Vec::new();
    for vs in state.gateway.all_voice_states() {
        let Ok(cid) = vs.channel_id.parse::<u64>() else {
            continue;
        };
        if perms::channel_perms(&state.db, cid, user_id)
            .await
            .map(|p| p & perms::VIEW_CHANNEL != 0)
            .unwrap_or(false)
        {
            out.push(vs);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn token_shape() {
        let t = super::livekit_token("key", "secret", "42", "Ash", "phx-1", true, 60);
        let parts: Vec<&str> = t.split('.').collect();
        assert_eq!(parts.len(), 3);
        use base64::Engine;
        let claims: serde_json::Value = serde_json::from_slice(
            &base64::engine::general_purpose::URL_SAFE_NO_PAD
                .decode(parts[1])
                .unwrap(),
        )
        .unwrap();
        assert_eq!(claims["iss"], "key");
        assert_eq!(claims["sub"], "42");
        assert_eq!(claims["video"]["room"], "phx-1");
        assert_eq!(claims["video"]["roomJoin"], true);
    }
}

#[cfg(test)]
mod stage_tests {
    use crate::perms::*;

    #[test]
    fn stage_moderators() {
        assert!(!is_stage_moderator(DEFAULT_EVERYONE));
        assert!(is_stage_moderator(MUTE_MEMBERS));
        assert!(is_stage_moderator(MOVE_MEMBERS));
        assert!(is_stage_moderator(MANAGE_CHANNELS));
        assert!(is_stage_moderator(ADMINISTRATOR));
    }
}
