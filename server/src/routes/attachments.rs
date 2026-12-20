use super::channels::visible_channel;
use super::id;
use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::models::{self, Attachment};
use crate::perms;
use crate::sign;
use crate::state::AppState;
use axum::body::Body;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::Response;
use axum::Json;
use md5::Md5;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use tokio::io::AsyncWriteExt;

/// Types the browser may show inline. Everything else is served as a download,
/// so an uploaded HTML or SVG file can never run script on this site.
const INLINE_TYPES: &[&str] = &[
    "image/png",
    "image/jpeg",
    "image/gif",
    "image/webp",
    "image/avif",
    "video/mp4",
    "video/webm",
    "audio/mpeg",
    "audio/ogg",
    "audio/wav",
    "audio/x-wav",
    "audio/webm",
];

pub fn file_path(state: &AppState, id: u64) -> PathBuf {
    PathBuf::from(&state.cfg.storage.path).join(id.to_string())
}

fn clean_filename(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("file");
    let cleaned: String = base
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| {
            if matches!(c, '"' | '<' | '>' | ':' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .take(200)
        .collect();
    let cleaned = cleaned.trim().trim_start_matches('.').to_owned();
    if cleaned.is_empty() {
        "file".into()
    } else {
        cleaned
    }
}

/// Upload one file into a channel. The client then sends a message with `attachment_ids`.
/// Multipart fields: `file` (required), `description` (optional alt text).
pub async fn upload(
    State(state): State<AppState>,
    user: AuthUser,
    Path(channel_id): Path<String>,
    form: Multipart,
) -> ApiResult<Json<Attachment>> {
    let cid = id(&channel_id)?;
    let (ch, p) = visible_channel(&state, cid, user.id).await?;
    perms::require(
        p,
        perms::ATTACH_FILES | perms::SEND_MESSAGES,
        "upload files here",
    )?;
    let (max_mb, normal_mb) = crate::payments::upload_limit_mb(&state, user.id, ch.server_id).await;
    let aid = store(&state, &user, cid, form, max_mb).await?;
    // Phoenix Plus files over the normal limit only stay for a few days.
    sqlx::query("UPDATE attachments SET expires_at = CURRENT_TIMESTAMP(3) + INTERVAL ? DAY WHERE id = ? AND size > ?")
        .bind(state.cfg.payments.plus_large_file_days.max(1))
        .bind(aid)
        .bind(normal_mb * 1024 * 1024)
        .execute(&state.db)
        .await?;
    let att = models::load_attachments_by_ids(&state, &[aid])
        .await?
        .pop()
        .ok_or(ApiError::NotFound("Attachment"))?;
    Ok(Json(att))
}

/// Profile pictures, banners, server icons, emoji, and stickers: images only, up to 8 MB, kept until replaced.
pub const MEDIA_TYPES: &[&str] = &["image/png", "image/apng", "image/jpeg", "image/gif", "image/webp"];
/// Soundboard sounds.
pub const SOUND_TYPES: &[&str] = &["audio/mpeg", "audio/ogg", "audio/wav", "audio/x-wav", "audio/webm"];

#[derive(Deserialize)]
pub struct MediaQuery {
    /// "sound" for a soundboard clip; images otherwise.
    kind: Option<String>,
}

/// POST /media: upload an image for a profile or server (or, with ?kind=sound, a soundboard clip).
/// Returns the attachment with its URL.
pub async fn upload_media(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<MediaQuery>,
    form: Multipart,
) -> ApiResult<Json<Attachment>> {
    let sound = q.kind.as_deref() == Some("sound");
    let max = state.cfg.storage.max_upload_mb.min(if sound { 1 } else { 8 });
    let aid = store(&state, &user, 0, form, max).await?;
    let att = models::load_attachments_by_ids(&state, &[aid])
        .await?
        .pop()
        .ok_or(ApiError::NotFound("Attachment"))?;
    if sound && !SOUND_TYPES.contains(&att.content_type.as_str()) {
        delete_files(&state, &[aid]).await;
        return Err(ApiError::bad("Use an MP3, OGG, or WAV sound."));
    }
    if !sound && !MEDIA_TYPES.contains(&att.content_type.as_str()) {
        delete_files(&state, &[aid]).await;
        return Err(ApiError::bad("Use a PNG, JPEG, GIF, or WebP image."));
    }
    // message_id 0 marks profile and server media, which the unused-upload cleanup leaves alone.
    sqlx::query("UPDATE attachments SET message_id = 0 WHERE id = ?")
        .bind(aid)
        .execute(&state.db)
        .await?;
    Ok(Json(att))
}

/// Save one uploaded file and record it. Returns its id.
async fn store(
    state: &AppState,
    user: &AuthUser,
    cid: u64,
    mut form: Multipart,
    max_mb: u64,
) -> ApiResult<u64> {
    let max = max_mb * 1024 * 1024;
    let aid = state.id();
    tokio::fs::create_dir_all(&state.cfg.storage.path)
        .await
        .map_err(anyhow::Error::from)?;
    let final_path = file_path(state, aid);
    let tmp_path = final_path.with_extension("part");

    let mut description: Option<String> = None;
    let mut duration: Option<f32> = None;
    let mut waveform: Option<String> = None;
    let mut saved: Option<(String, u64, Vec<u8>, Vec<u8>, Vec<u8>)> = None; // name, size, sha256, md5, head
    while let Some(mut field) = form
        .next_field()
        .await
        .map_err(|e| ApiError::bad(e.to_string()))?
    {
        match field.name() {
            Some("description") => {
                let t = field
                    .text()
                    .await
                    .map_err(|e| ApiError::bad(e.to_string()))?;
                description = Some(t.chars().take(1024).collect());
            }
            // Voice messages: length in seconds, and loudness samples (base64) for the waveform.
            Some("duration_secs") => {
                let t = field.text().await.map_err(|e| ApiError::bad(e.to_string()))?;
                duration = t.trim().parse::<f32>().ok().filter(|d| d.is_finite() && *d > 0.0 && *d < 86_400.0);
            }
            Some("waveform") => {
                let t = field.text().await.map_err(|e| ApiError::bad(e.to_string()))?;
                let ok = t.len() <= 400 && t.bytes().all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b));
                waveform = ok.then_some(t);
            }
            Some("file") if saved.is_none() => {
                let name = clean_filename(field.file_name().unwrap_or("file"));
                let mut out = tokio::fs::File::create(&tmp_path)
                    .await
                    .map_err(anyhow::Error::from)?;
                let (mut sha, mut md5) = (Sha256::new(), Md5::new());
                let mut size = 0u64;
                let mut head = Vec::with_capacity(8192);
                while let Some(chunk) = field
                    .chunk()
                    .await
                    .map_err(|e| ApiError::bad(e.to_string()))?
                {
                    size += chunk.len() as u64;
                    if size > max {
                        drop(out);
                        let _ = tokio::fs::remove_file(&tmp_path).await;
                        return Err(ApiError::bad(format!("Files can be up to {max_mb} MB.")));
                    }
                    if head.len() < 8192 {
                        let take = (8192 - head.len()).min(chunk.len());
                        head.extend_from_slice(&chunk[..take]);
                    }
                    sha.update(&chunk);
                    md5.update(&chunk);
                    out.write_all(&chunk).await.map_err(anyhow::Error::from)?;
                }
                out.flush().await.map_err(anyhow::Error::from)?;
                saved = Some((
                    name,
                    size,
                    sha.finalize().to_vec(),
                    md5.finalize().to_vec(),
                    head,
                ));
            }
            _ => {}
        }
    }
    let Some((filename, size, sha256, md5, head)) = saved else {
        return Err(ApiError::bad("Add a file in the `file` field."));
    };
    let file = Saved { aid, cid, filename, size, sha256, md5, head, description, duration, waveform };
    finish(state, user.id, file, &tmp_path, &final_path).await
}

struct Saved {
    aid: u64,
    cid: u64,
    filename: String,
    size: u64,
    sha256: Vec<u8>,
    md5: Vec<u8>,
    head: Vec<u8>,
    description: Option<String>,
    duration: Option<f32>,
    waveform: Option<String>,
}

/// Save a file that is already in memory (the Discord importer's downloads). `cid` 0 is profile
/// and server media. Returns the attachment id.
pub async fn store_bytes(
    state: &AppState,
    uploader_id: u64,
    cid: u64,
    filename: &str,
    bytes: &[u8],
    description: Option<String>,
) -> ApiResult<u64> {
    let aid = state.id();
    tokio::fs::create_dir_all(&state.cfg.storage.path)
        .await
        .map_err(anyhow::Error::from)?;
    let final_path = file_path(state, aid);
    let tmp_path = final_path.with_extension("part");
    tokio::fs::write(&tmp_path, bytes).await.map_err(anyhow::Error::from)?;
    let file = Saved {
        aid,
        cid,
        filename: clean_filename(filename),
        size: bytes.len() as u64,
        sha256: Sha256::digest(bytes).to_vec(),
        md5: Md5::digest(bytes).to_vec(),
        head: bytes[..bytes.len().min(8192)].to_vec(),
        description: description.map(|d| d.chars().take(1024).collect()),
        duration: None,
        waveform: None,
    };
    finish(state, uploader_id, file, &tmp_path, &final_path).await
}

/// Check a written file against the hash lists, work out its type, and record it.
async fn finish(
    state: &AppState,
    uploader_id: u64,
    f: Saved,
    tmp_path: &std::path::Path,
    final_path: &std::path::Path,
) -> ApiResult<u64> {
    let Saved { aid, cid, filename, size, sha256, md5, head, description, duration, waveform } = f;
    if size == 0 {
        let _ = tokio::fs::remove_file(tmp_path).await;
        return Err(ApiError::bad("That file is empty."));
    }

    // Safety check against known abuse-material hash lists.
    if state.blocked_hashes.contains(&sha256) || state.blocked_hashes.contains(&md5) {
        let _ = tokio::fs::remove_file(tmp_path).await;
        tracing::warn!(
            user = uploader_id,
            "upload blocked: matched a known abuse-material hash"
        );
        sqlx::query("INSERT INTO reports (id, reporter_id, target_type, target_id, reason, details) VALUES (?, 0, 'user', ?, 'csam', ?)")
            .bind(state.id())
            .bind(uploader_id)
            .bind(format!("Automatic: upload matched hash list (sha256 {})", hex::encode(&sha256)))
            .execute(&state.db)
            .await?;
        return Err(ApiError::bad("This file can't be uploaded."));
    }

    // Trust the file's bytes, not the name or the browser's claim.
    let content_type = infer::get(&head)
        .map(|t| t.mime_type().to_owned())
        .unwrap_or_else(|| {
            if std::str::from_utf8(&head).is_ok() {
                "text/plain".into()
            } else {
                "application/octet-stream".into()
            }
        });
    let (width, height) = if content_type.starts_with("image/") {
        imagesize::blob_size(&head)
            .map(|s| (Some(s.width as u32), Some(s.height as u32)))
            .unwrap_or((None, None))
    } else {
        (None, None)
    };
    let audio = content_type.starts_with("audio/") || content_type == "video/webm" || content_type == "video/mp4";
    let (duration, waveform) = if audio { (duration, waveform) } else { (None, None) };
    tokio::fs::rename(tmp_path, final_path)
        .await
        .map_err(anyhow::Error::from)?;
    sqlx::query(
        "INSERT INTO attachments (id, channel_id, uploader_id, filename, content_type, size, width, height, description, sha256, duration_secs, waveform) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(aid)
    .bind(cid)
    .bind(uploader_id)
    .bind(&filename)
    .bind(&content_type)
    .bind(size)
    .bind(width)
    .bind(height)
    .bind(description.filter(|d| !d.trim().is_empty()))
    .bind(&sha256)
    .bind(duration)
    .bind(waveform)
    .execute(&state.db)
    .await?;
    Ok(aid)
}

#[derive(Deserialize)]
pub struct SigQuery {
    sig: String,
    #[serde(default)]
    download: Option<String>,
}

/// Serve a file. The signed URL comes from the message the attachment is in.
pub async fn serve(
    State(state): State<AppState>,
    Path((attachment_id, _name)): Path<(String, String)>,
    Query(q): Query<SigQuery>,
) -> Result<Response, ApiError> {
    let aid = id(&attachment_id)?;
    if !sign::verify(&state.secret, &format!("att:{aid}"), &q.sig) {
        return Err(ApiError::NotFound("File"));
    }
    let row: Option<(String, String, u64)> =
        sqlx::query_as("SELECT filename, content_type, size FROM attachments WHERE id = ?")
            .bind(aid)
            .fetch_optional(&state.db)
            .await?;
    let Some((filename, content_type, size)) = row else {
        return Err(ApiError::NotFound("File"));
    };
    let file = tokio::fs::File::open(file_path(&state, aid))
        .await
        .map_err(|_| ApiError::NotFound("File"))?;
    let inline = INLINE_TYPES.contains(&content_type.as_str()) && q.download.is_none();
    let disposition = format!(
        "{}; filename*=UTF-8''{}",
        if inline { "inline" } else { "attachment" },
        urlencode(&filename)
    );
    let mut res = Response::new(Body::from_stream(tokio_util::io::ReaderStream::new(file)));
    let h = res.headers_mut();
    let ct = if inline {
        content_type.as_str()
    } else {
        "application/octet-stream"
    };
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(ct).unwrap_or(HeaderValue::from_static("application/octet-stream")),
    );
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(size));
    h.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&disposition).unwrap_or(HeaderValue::from_static("attachment")),
    );
    h.insert(
        header::CACHE_CONTROL,
        // The URL is signed and never changes, so a CDN may keep it.
        HeaderValue::from_static(if state.cfg.cdn.url.is_empty() {
            "private, max-age=31536000, immutable"
        } else {
            "public, max-age=31536000, immutable"
        }),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; media-src 'self'; img-src 'self'; sandbox"),
    );
    *res.status_mut() = StatusCode::OK;
    Ok(res)
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Delete attachments (rows and files).
pub async fn delete_files(state: &AppState, ids: &[u64]) {
    for aid in ids {
        let _ = sqlx::query("DELETE FROM attachments WHERE id = ?")
            .bind(aid)
            .execute(&state.db)
            .await;
        let _ = tokio::fs::remove_file(file_path(state, *aid)).await;
    }
}

/// Uploads that never got attached to a message are removed after an hour.
pub async fn cleanup_loop(state: AppState) {
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(30 * 60));
    loop {
        tick.tick().await;
        // In a cluster only one node runs this.
        if !state.gateway.is_leader() {
            continue;
        }
        let stale: Result<Vec<(u64,)>, _> = sqlx::query_as(
            "SELECT id FROM attachments WHERE message_id IS NULL AND created_at < CURRENT_TIMESTAMP(3) - INTERVAL 1 HOUR",
        )
        .fetch_all(&state.db)
        .await;
        if let Ok(rows) = stale {
            let ids: Vec<u64> = rows.into_iter().map(|r| r.0).collect();
            if !ids.is_empty() {
                tracing::info!("removing {} unused uploads", ids.len());
                delete_files(&state, &ids).await;
            }
        }
        let expired: Result<Vec<(u64,)>, _> = sqlx::query_as(
            "SELECT id FROM attachments WHERE expires_at IS NOT NULL AND expires_at < CURRENT_TIMESTAMP(3)",
        )
        .fetch_all(&state.db)
        .await;
        if let Ok(rows) = expired {
            let ids: Vec<u64> = rows.into_iter().map(|r| r.0).collect();
            if !ids.is_empty() {
                tracing::info!("removing {} expired large uploads", ids.len());
                delete_files(&state, &ids).await;
            }
        }
    }
}

/// Load hash lists named in [safety] hash_lists. Lines are hex SHA-256 (64 chars) or MD5 (32 chars).
pub fn load_hash_lists(paths: &[String]) -> anyhow::Result<std::collections::HashSet<Vec<u8>>> {
    let mut set = std::collections::HashSet::new();
    for p in paths {
        let text = std::fs::read_to_string(p).map_err(|e| anyhow::anyhow!("hash list {p}: {e}"))?;
        for line in text.lines() {
            let h = line.split([',', ' ', '\t']).next().unwrap_or("").trim();
            if (h.len() == 64 || h.len() == 32) && h.chars().all(|c| c.is_ascii_hexdigit()) {
                set.insert(hex::decode(h.to_lowercase())?);
            }
        }
    }
    Ok(set)
}

#[cfg(test)]
mod tests {
    use super::clean_filename;

    #[test]
    fn filenames() {
        assert_eq!(clean_filename("../../etc/passwd"), "passwd");
        assert_eq!(clean_filename("C:\\x\\cat.png"), "cat.png");
        assert_eq!(clean_filename(".htaccess"), "htaccess");
        assert_eq!(clean_filename(""), "file");
        assert_eq!(clean_filename("a<b>.txt"), "a_b_.txt");
    }
}
