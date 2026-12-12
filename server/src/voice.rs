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
    let header = json!({ "alg": "HS256", "typ": "JWT" });
    let claims = json!({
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
    });
    let enc = |v: &Value| URL_SAFE_NO_PAD.encode(serde_json::to_vec(v).unwrap());
    let signing_input = format!("{}.{}", enc(&header), enc(&claims));
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("any key length works");
    mac.update(signing_input.as_bytes());
    let sig = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
    format!("{signing_input}.{sig}")
}

/// Check that a user may connect to a channel's call. Returns (channel, can_speak).
pub async fn check_join(
    state: &AppState,
    channel_id: u64,
    user_id: u64,
) -> ApiResult<(models::Channel, bool)> {
    let (ch, p) = visible_channel(state, channel_id, user_id).await?;
    match ch.kind {
        channel_type::VOICE => {
            perms::require(p, perms::CONNECT, "join this voice channel")?;
            Ok((ch, p & perms::SPEAK != 0))
        }
        // Calls in DMs and group DMs: every recipient may join and talk.
        channel_type::DM | channel_type::GROUP_DM => Ok((ch, true)),
        _ => Err(ApiError::bad("This channel doesn't have voice.")),
    }
}

/// POST /channels/{id}/voice: get a token to join the channel's call.
pub async fn join(
    State(state): State<AppState>,
    user: AuthUser,
    Path(channel_id): Path<String>,
) -> ApiResult<Json<Value>> {
    let v = &state.cfg.voice;
    if !v.enabled || v.api_key.is_empty() {
        return Err(ApiError::bad("Voice isn't set up on this server. The owner can turn it on with `phoenix voice enable`."));
    }
    let cid = id(&channel_id)?;
    let (_, can_speak) = check_join(&state, cid, user.id).await?;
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
        // Streaming limits for everyone (Phoenix Plus would raise these).
        "limits": { "camera": { "width": 1280, "height": 720, "fps": 30 }, "screen": { "width": 1280, "height": 720, "fps": 30 } },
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
    let previous = state.gateway.voice_state(user_id);
    let next = match upd.channel_id.as_deref() {
        None => None,
        Some(c) => {
            let cid = id(c)?;
            let (ch, _) = check_join(state, cid, user_id).await?;
            Some(VoiceState {
                user_id: user_id.to_string(),
                channel_id: cid.to_string(),
                server_id: ch.server_id.map(|s| s.to_string()),
                self_mute: upd.self_mute,
                self_deaf: upd.self_deaf,
                self_video: upd.self_video,
                self_stream: upd.self_stream,
            })
        }
    };
    state.gateway.set_voice_state(user_id, next.clone());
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
