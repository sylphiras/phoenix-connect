//! Speech to text with a local whisper.cpp server (`whisper-server`), for voice message
//! transcripts and live captions in voice channels. Audio never leaves your machine.

use std::sync::OnceLock;
use std::time::Duration;

use serde_json::json;
use tokio::sync::Semaphore;

use crate::gateway::Target;
use crate::models;
use crate::state::AppState;

/// Message flag for voice messages.
pub const VOICE_MESSAGE: u32 = 1 << 13;

pub const STATUS_PENDING: u8 = 1;
pub const STATUS_DONE: u8 = 2;
pub const STATUS_FAILED: u8 = 3;

fn limiter(state: &AppState) -> &'static Semaphore {
    static SEM: OnceLock<Semaphore> = OnceLock::new();
    SEM.get_or_init(|| Semaphore::new(state.cfg.transcription.workers.max(1)))
}

fn client() -> &'static reqwest::Client {
    static C: OnceLock<reqwest::Client> = OnceLock::new();
    C.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(300))
            .build()
            .expect("http client")
    })
}

/// Clean up whisper's output: drop timestamps, the blank-audio marker, and extra spaces.
pub fn clean(raw: &str) -> String {
    let mut out = String::new();
    for line in raw.lines() {
        let mut l = line.trim();
        // "[00:00:00.000 --> 00:00:02.000]  text"
        if l.starts_with('[') {
            if let Some(end) = l.find(']') {
                if l[..end].contains("-->") {
                    l = l[end + 1..].trim();
                }
            }
        }
        for marker in ["[BLANK_AUDIO]", "[ Silence ]", "[silence]", "(silence)", "[MUSIC]", "[Music]"] {
            if l == marker {
                l = "";
            }
        }
        if !l.is_empty() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(l);
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Send audio to whisper and return the text.
pub async fn whisper(state: &AppState, audio: Vec<u8>, filename: &str, content_type: &str) -> anyhow::Result<String> {
    let cfg = &state.cfg.transcription;
    let _permit = limiter(state).acquire().await?;
    let part = reqwest::multipart::Part::bytes(audio)
        .file_name(filename.to_owned())
        .mime_str(content_type)?;
    let form = reqwest::multipart::Form::new()
        .part("file", part)
        .text("response_format", "json")
        .text("temperature", "0.0")
        .text("language", cfg.language.clone());
    let res = client().post(&cfg.url).multipart(form).send().await?;
    if !res.status().is_success() {
        anyhow::bail!("whisper answered {}", res.status());
    }
    let v: serde_json::Value = serde_json::from_slice(&res.bytes().await?)?;
    Ok(clean(v["text"].as_str().unwrap_or_default()))
}

/// Transcribe a voice message's audio in the background, then update the message for everyone.
pub fn spawn_voice_message(state: AppState, channel_id: u64, message_id: u64, attachment_id: u64, target: Target) {
    if !state.cfg.transcription.enabled {
        return;
    }
    tokio::spawn(async move {
        if let Err(e) = run(&state, channel_id, message_id, attachment_id, target).await {
            tracing::warn!(error = %e, message_id, "voice message transcription failed");
        }
    });
}

async fn run(state: &AppState, channel_id: u64, message_id: u64, attachment_id: u64, target: Target) -> anyhow::Result<()> {
    let row: Option<(String, String, Option<f32>)> =
        sqlx::query_as("SELECT filename, content_type, duration_secs FROM attachments WHERE id = ?")
            .bind(attachment_id)
            .fetch_optional(&state.db)
            .await?;
    let Some((filename, content_type, duration)) = row else {
        return Ok(());
    };
    if duration.unwrap_or(0.0) > state.cfg.transcription.max_seconds {
        return Ok(());
    }
    set_status(state, attachment_id, STATUS_PENDING, None).await?;
    let audio = tokio::fs::read(crate::routes::attachments::file_path(state, attachment_id)).await?;
    let result = whisper(state, audio, &filename, &content_type).await;
    let (status, text) = match &result {
        Ok(t) => (STATUS_DONE, Some(t.clone())),
        Err(_) => (STATUS_FAILED, None),
    };
    set_status(state, attachment_id, status, text).await?;
    // Everyone gets the transcript, or learns that it failed.
    if let Some(mut msg) = models::load_message(state, channel_id, message_id, 0).await? {
        let sid: Option<(Option<u64>,)> = sqlx::query_as("SELECT server_id FROM channels WHERE id = ?")
            .bind(channel_id)
            .fetch_optional(&state.db)
            .await?;
        msg.server_id = sid.and_then(|s| s.0).map(|s| s.to_string());
        let mut payload = serde_json::to_value(&msg)?;
        // Reactions are per viewer; clients keep their own.
        payload.as_object_mut().map(|o| o.remove("reactions"));
        state.gateway.dispatch(target, "MESSAGE_UPDATE", &payload);
    }
    result.map(|_| ())
}

async fn set_status(state: &AppState, attachment_id: u64, status: u8, text: Option<String>) -> anyhow::Result<()> {
    sqlx::query("UPDATE attachments SET transcript_status = ?, transcript = COALESCE(?, transcript) WHERE id = ?")
        .bind(status)
        .bind(text)
        .bind(attachment_id)
        .execute(&state.db)
        .await?;
    Ok(())
}

/// A finished line of live captions, sent to everyone in the voice channel.
pub fn caption_payload(channel_id: u64, user_id: u64, text: &str) -> serde_json::Value {
    json!({
        "channel_id": channel_id.to_string(),
        "user_id": user_id.to_string(),
        "text": text,
        "at": chrono::Utc::now(),
    })
}

#[cfg(test)]
mod tests {
    use super::clean;

    #[test]
    fn cleans_whisper_output() {
        assert_eq!(clean(" Hello there.\n"), "Hello there.");
        assert_eq!(clean("[00:00:00.000 --> 00:00:02.000]  Hi\n[00:00:02.000 --> 00:00:04.000]  you"), "Hi you");
        assert_eq!(clean("[BLANK_AUDIO]"), "");
        assert_eq!(clean("  lots   of   space "), "lots of space");
    }
}
