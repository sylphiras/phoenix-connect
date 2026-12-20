//! JSON shapes sent to clients, and the queries that load them.

use crate::error::ApiResult;
use crate::ids::{as_string, opt_string};
use crate::state::AppState;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, MySqlPool};

#[derive(Debug, Clone, Serialize)]
pub struct Badge {
    pub id: String,
    pub tier: Option<String>,
    pub granted_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct User {
    #[serde(with = "as_string")]
    pub id: u64,
    pub username: String,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub banner_url: Option<String>,
    pub bio: Option<String>,
    pub pronouns: Option<String>,
    pub status_text: Option<String>,
    pub staff_rank: Option<String>,
    pub created_at: DateTime<Utc>,
    /// Profile color, as 0xRRGGBB.
    pub accent_color: Option<u32>,
    /// Sent as `plus: true` while Phoenix Plus is active.
    #[serde(rename = "plus", serialize_with = "in_future")]
    pub plus_until: Option<DateTime<Utc>>,
    /// Shop items being worn: `{ avatar_decoration: { id, style, asset_url }, profile_effect, nameplate }`.
    #[serde(serialize_with = "raw_json")]
    pub cosmetics: Option<String>,
    #[sqlx(skip)]
    pub badges: Vec<Badge>,
    /// Bots, webhooks, and apps (not a person).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub bot: bool,
}

pub const USER_COLS: &str =
    "id, username, display_name, avatar_url, banner_url, bio, pronouns, status_text, staff_rank, created_at, accent_color, bot, \
     plus_until, (SELECT JSON_OBJECTAGG(i.kind, JSON_OBJECT('id', CAST(i.id AS CHAR), 'style', i.style, 'asset_url', i.asset_url)) \
     FROM shop_items i WHERE i.id IN (users.avatar_decoration, users.profile_effect, users.nameplate)) AS cosmetics";

fn in_future<S: serde::Serializer>(v: &Option<DateTime<Utc>>, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_bool(v.is_some_and(|t| t > Utc::now()))
}

pub async fn load_badges(db: &MySqlPool, user_id: u64) -> ApiResult<Vec<Badge>> {
    let rows: Vec<(String, Option<String>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT badge, tier, granted_at FROM badges WHERE user_id = ? ORDER BY granted_at",
    )
    .bind(user_id)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, tier, granted_at)| Badge {
            id,
            tier,
            granted_at,
        })
        .collect())
}

pub async fn load_user(db: &MySqlPool, id: u64) -> ApiResult<Option<User>> {
    let user: Option<User> = sqlx::query_as(&format!("SELECT {USER_COLS} FROM users WHERE id = ?"))
        .bind(id)
        .fetch_optional(db)
        .await?;
    match user {
        Some(mut u) => {
            u.badges = load_badges(db, id).await?;
            Ok(Some(u))
        }
        None => Ok(None),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Me {
    #[serde(flatten)]
    pub user: User,
    pub email: String,
    pub mfa_enabled: bool,
    /// Settings synced across devices (theme, privacy, notifications, and so on).
    pub settings: serde_json::Value,
}

pub async fn load_me(db: &MySqlPool, id: u64) -> ApiResult<Me> {
    let user = load_user(db, id)
        .await?
        .ok_or(crate::error::ApiError::NotFound("User"))?;
    let (email, mfa_enabled, settings): (String, bool, Option<String>) =
        sqlx::query_as("SELECT email, totp_enabled, settings FROM users WHERE id = ?")
            .bind(id)
            .fetch_one(db)
            .await?;
    Ok(Me {
        user,
        email,
        mfa_enabled,
        settings: settings
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| serde_json::json!({})),
    })
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct Server {
    #[serde(with = "as_string")]
    pub id: u64,
    pub name: String,
    pub icon_url: Option<String>,
    pub description: Option<String>,
    #[serde(with = "as_string")]
    pub owner_id: u64,
    pub created_at: DateTime<Utc>,
    /// 0 none, 1 account older than 5 minutes, 2 also a member for 10 minutes before talking,
    /// 3 also 2FA on their account.
    pub verification_level: u8,
    /// 1: moderator permissions only work for people with 2FA on.
    pub mfa_level: u8,
    pub raid_protection: bool,
    #[serde(with = "opt_string")]
    pub alert_channel_id: Option<u64>,
    pub joins_paused_until: Option<DateTime<Utc>>,
    /// Community servers get rules screening, a welcome screen, and discovery.
    pub community: bool,
    pub discoverable: bool,
    pub discovery_category: Option<String>,
    pub discovery_keywords: Option<String>,
    #[serde(with = "opt_string")]
    pub rules_channel_id: Option<u64>,
    /// Where join messages go.
    #[serde(with = "opt_string")]
    pub system_channel_id: Option<u64>,
    pub join_messages: bool,
    /// `{ enabled, description, rules: [string] }`
    #[serde(serialize_with = "raw_json")]
    pub screening: Option<String>,
    /// `{ enabled, description, channels: [{ channel_id, description, emoji }] }`
    #[serde(serialize_with = "raw_json")]
    pub welcome_screen: Option<String>,
    /// Flares given to this server, and the Flare Level they add up to.
    pub flare_count: u32,
    pub flare_level: u8,
    pub banner_url: Option<String>,
    pub vanity_code: Option<String>,
}

pub const SERVER_COLS: &str = "id, name, icon_url, description, owner_id, created_at, \
    verification_level, mfa_level, raid_protection, alert_channel_id, \
    IF(joins_paused_until > CURRENT_TIMESTAMP(3), joins_paused_until, NULL) AS joins_paused_until, \
    community, discoverable, discovery_category, discovery_keywords, rules_channel_id, \
    system_channel_id, join_messages, screening, welcome_screen, flare_count, flare_level, banner_url, vanity_code";

/// Serialize a JSON column stored as text as the JSON it holds (or null).
fn raw_json<S: serde::Serializer>(v: &Option<String>, s: S) -> Result<S::Ok, S::Error> {
    let parsed = v
        .as_deref()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(t).ok())
        .unwrap_or(serde_json::Value::Null);
    parsed.serialize(s)
}

pub async fn load_server(db: &MySqlPool, id: u64) -> ApiResult<Option<Server>> {
    Ok(
        sqlx::query_as(&format!("SELECT {SERVER_COLS} FROM servers WHERE id = ?"))
            .bind(id)
            .fetch_optional(db)
            .await?,
    )
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct Channel {
    #[serde(with = "as_string")]
    pub id: u64,
    #[serde(with = "opt_string")]
    pub server_id: Option<u64>,
    #[sqlx(rename = "type")]
    #[serde(rename = "type")]
    pub kind: u8,
    pub name: Option<String>,
    pub topic: Option<String>,
    #[serde(with = "opt_string")]
    pub parent_id: Option<u64>,
    pub position: i32,
    pub slowmode_seconds: u32,
    #[serde(with = "opt_string")]
    pub owner_id: Option<u64>,
    #[serde(with = "opt_string")]
    pub last_message_id: Option<u64>,
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recipients: Option<Vec<User>>,
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub permission_overwrites: Vec<OverwriteJson>,
    #[serde(skip)]
    #[sqlx(rename = "available_tags")]
    pub available_tags_json: Option<String>,
    /// Forum and media channels: tags posts can use.
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub available_tags: Option<Vec<ForumTag>>,
    /// Forum and media channels: 0 latest activity, 1 newest posts.
    pub default_sort: u8,
    /// Threads only.
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread_metadata: Option<ThreadMeta>,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct ForumTag {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emoji: Option<String>,
    /// Only people with Manage Threads can apply it.
    #[serde(default)]
    pub moderated: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ThreadMeta {
    pub archived: bool,
    pub locked: bool,
    pub auto_archive_minutes: u32,
    pub message_count: u32,
    pub applied_tags: Vec<String>,
    pub last_activity_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
}

pub fn is_thread(kind: u8) -> bool {
    kind == channel_type::THREAD_PUBLIC || kind == channel_type::THREAD_PRIVATE
}

pub fn has_posts(kind: u8) -> bool {
    kind == channel_type::FORUM || kind == channel_type::MEDIA
}

pub async fn load_thread_meta(db: &MySqlPool, channel_id: u64) -> ApiResult<Option<ThreadMeta>> {
    type Row = (
        bool,
        bool,
        u32,
        u32,
        Option<String>,
        DateTime<Utc>,
        DateTime<Utc>,
    );
    let row: Option<Row> = sqlx::query_as(
        "SELECT archived, locked, auto_archive_minutes, message_count, applied_tags, last_activity_at, created_at FROM threads WHERE channel_id = ?",
    )
    .bind(channel_id)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|r| ThreadMeta {
        archived: r.0,
        locked: r.1,
        auto_archive_minutes: r.2,
        message_count: r.3,
        applied_tags: r
            .4
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default(),
        last_activity_at: r.5,
        created_at: r.6,
    }))
}

/// Fill in the parts of a channel that live outside its row.
async fn finish_channel(db: &MySqlPool, ch: &mut Channel) -> ApiResult<()> {
    if has_posts(ch.kind) {
        ch.available_tags = Some(
            ch.available_tags_json
                .as_deref()
                .and_then(|t| serde_json::from_str(t).ok())
                .unwrap_or_default(),
        );
    }
    if is_thread(ch.kind) {
        ch.thread_metadata = load_thread_meta(db, ch.id).await?;
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
pub struct OverwriteJson {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: u8,
    pub allow: String,
    pub deny: String,
}

pub const CHANNEL_COLS: &str =
    "id, server_id, type, name, topic, parent_id, position, slowmode_seconds, owner_id, last_message_id, available_tags, default_sort";

pub mod channel_type {
    pub const TEXT: u8 = 0;
    pub const DM: u8 = 1;
    pub const VOICE: u8 = 2;
    pub const GROUP_DM: u8 = 3;
    pub const CATEGORY: u8 = 4;
    pub const ANNOUNCEMENT: u8 = 5;
    pub const THREAD_PUBLIC: u8 = 11;
    pub const THREAD_PRIVATE: u8 = 12;
    pub const STAGE: u8 = 13;
    pub const FORUM: u8 = 15;
    pub const MEDIA: u8 = 16;

    /// Types that can be created as server channels (threads are made through /threads).
    pub fn is_server_type(t: u8) -> bool {
        matches!(
            t,
            TEXT | VOICE | CATEGORY | ANNOUNCEMENT | STAGE | FORUM | MEDIA
        )
    }
}

async fn attach_overwrites(db: &MySqlPool, ch: &mut Channel) -> ApiResult<()> {
    let rows: Vec<(u64, u8, u64, u64)> = sqlx::query_as(
        "SELECT target_id, target_type, allow_bits, deny_bits FROM channel_overwrites WHERE channel_id = ?",
    )
    .bind(ch.id)
    .fetch_all(db)
    .await?;
    ch.permission_overwrites = rows
        .into_iter()
        .map(|(id, kind, a, d)| OverwriteJson {
            id: id.to_string(),
            kind,
            allow: a.to_string(),
            deny: d.to_string(),
        })
        .collect();
    Ok(())
}

pub async fn load_channel(db: &MySqlPool, id: u64) -> ApiResult<Option<Channel>> {
    let ch: Option<Channel> =
        sqlx::query_as(&format!("SELECT {CHANNEL_COLS} FROM channels WHERE id = ?"))
            .bind(id)
            .fetch_optional(db)
            .await?;
    let Some(mut ch) = ch else { return Ok(None) };
    if ch.server_id.is_none() {
        ch.recipients = Some(load_recipients(db, ch.id).await?);
    } else {
        attach_overwrites(db, &mut ch).await?;
    }
    finish_channel(db, &mut ch).await?;
    Ok(Some(ch))
}

pub async fn load_server_channels(db: &MySqlPool, server_id: u64) -> ApiResult<Vec<Channel>> {
    let mut chans: Vec<Channel> = sqlx::query_as(&format!(
        "SELECT {CHANNEL_COLS} FROM channels WHERE server_id = ? AND type NOT IN (11, 12) ORDER BY position, id"
    ))
    .bind(server_id)
    .fetch_all(db)
    .await?;
    for ch in chans.iter_mut() {
        attach_overwrites(db, ch).await?;
        finish_channel(db, ch).await?;
    }
    Ok(chans)
}

/// Active (not archived) threads in a server, newest activity first.
pub async fn load_active_threads(db: &MySqlPool, server_id: u64) -> ApiResult<Vec<Channel>> {
    let mut chans: Vec<Channel> = sqlx::query_as(&format!(
        "SELECT {} FROM channels c JOIN threads t ON t.channel_id = c.id \
         WHERE c.server_id = ? AND t.archived = FALSE ORDER BY t.last_activity_at DESC LIMIT 500",
        CHANNEL_COLS
            .split(", ")
            .map(|c| format!("c.{c}"))
            .collect::<Vec<_>>()
            .join(", ")
    ))
    .bind(server_id)
    .fetch_all(db)
    .await?;
    for ch in chans.iter_mut() {
        finish_channel(db, ch).await?;
    }
    Ok(chans)
}

pub async fn load_recipients(db: &MySqlPool, channel_id: u64) -> ApiResult<Vec<User>> {
    let ids: Vec<(u64,)> =
        sqlx::query_as("SELECT user_id FROM channel_recipients WHERE channel_id = ?")
            .bind(channel_id)
            .fetch_all(db)
            .await?;
    let mut out = Vec::new();
    for (id,) in ids {
        if let Some(u) = load_user(db, id).await? {
            out.push(u);
        }
    }
    Ok(out)
}

pub async fn recipient_ids(db: &MySqlPool, channel_id: u64) -> ApiResult<Vec<u64>> {
    let ids: Vec<(u64,)> =
        sqlx::query_as("SELECT user_id FROM channel_recipients WHERE channel_id = ?")
            .bind(channel_id)
            .fetch_all(db)
            .await?;
    Ok(ids.into_iter().map(|r| r.0).collect())
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct Role {
    #[serde(with = "as_string")]
    pub id: u64,
    #[serde(with = "as_string")]
    pub server_id: u64,
    pub name: String,
    pub color: u32,
    pub position: i32,
    #[serde(serialize_with = "u64_str")]
    pub permissions: u64,
    pub hoist: bool,
    pub mentionable: bool,
    /// Set on the role made for a bot when it was added. Nobody else can be given it.
    #[serde(with = "opt_string", skip_serializing_if = "Option::is_none")]
    pub bot_id: Option<u64>,
}

fn u64_str<S: serde::Serializer>(v: &u64, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&v.to_string())
}

pub const ROLE_COLS: &str = "id, server_id, name, color, position, permissions, hoist, mentionable, bot_id";

pub async fn load_roles(db: &MySqlPool, server_id: u64) -> ApiResult<Vec<Role>> {
    Ok(sqlx::query_as(&format!(
        "SELECT {ROLE_COLS} FROM roles WHERE server_id = ? ORDER BY position, id"
    ))
    .bind(server_id)
    .fetch_all(db)
    .await?)
}

#[derive(Debug, Clone, Serialize)]
pub struct Member {
    pub user: User,
    #[serde(with = "as_string")]
    pub server_id: u64,
    pub nickname: Option<String>,
    pub roles: Vec<String>,
    pub joined_at: DateTime<Utc>,
    /// Set while the member is timed out.
    pub communication_disabled_until: Option<DateTime<Utc>>,
    /// True until they accept the server's rules (rules screening).
    pub pending: bool,
}

pub async fn load_member(
    db: &MySqlPool,
    server_id: u64,
    user_id: u64,
) -> ApiResult<Option<Member>> {
    type Row = (Option<String>, DateTime<Utc>, Option<DateTime<Utc>>, bool);
    let row: Option<Row> = sqlx::query_as(
        "SELECT nickname, joined_at, \
         IF(communication_disabled_until > CURRENT_TIMESTAMP(3), communication_disabled_until, NULL), pending \
         FROM members WHERE server_id = ? AND user_id = ?",
    )
    .bind(server_id)
    .bind(user_id)
    .fetch_optional(db)
    .await?;
    let Some((nickname, joined_at, communication_disabled_until, pending)) = row else {
        return Ok(None);
    };
    let Some(user) = load_user(db, user_id).await? else {
        return Ok(None);
    };
    let roles: Vec<(u64,)> =
        sqlx::query_as("SELECT role_id FROM member_roles WHERE server_id = ? AND user_id = ?")
            .bind(server_id)
            .bind(user_id)
            .fetch_all(db)
            .await?;
    Ok(Some(Member {
        user,
        server_id,
        nickname,
        roles: roles.into_iter().map(|r| r.0.to_string()).collect(),
        joined_at,
        communication_disabled_until,
        pending,
    }))
}

#[derive(Debug, Clone, Serialize)]
pub struct Reaction {
    pub emoji: String,
    pub count: i64,
    pub me: bool,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct Message {
    #[serde(with = "as_string")]
    pub id: u64,
    #[serde(with = "as_string")]
    pub channel_id: u64,
    #[serde(skip)]
    pub author_id: u64,
    pub content: String,
    /// 0 for normal messages, 24 for AutoMod and safety alerts.
    #[sqlx(rename = "type")]
    #[serde(rename = "type")]
    pub kind: u8,
    #[serde(with = "opt_string")]
    pub reply_to_id: Option<u64>,
    pub edited_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    #[sqlx(skip)]
    pub author: Option<User>,
    #[sqlx(skip)]
    pub reactions: Vec<Reaction>,
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_id: Option<String>,
    /// Link previews as stored (JSON); clients get `embeds`.
    #[serde(skip)]
    #[sqlx(rename = "embeds")]
    pub embeds_json: Option<String>,
    #[sqlx(skip)]
    pub embeds: Vec<crate::embeds::Embed>,
    #[sqlx(skip)]
    pub attachments: Vec<Attachment>,
    /// The thread started from this message, if any.
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread: Option<serde_json::Value>,
    pub pinned: bool,
    /// Mentions as stored (JSON); clients get `mentions`, `mention_roles`, and `mention_everyone`.
    #[serde(skip)]
    #[sqlx(rename = "mentions")]
    pub mentions_json: Option<String>,
    #[sqlx(skip)]
    pub mentions: Vec<String>,
    #[sqlx(skip)]
    pub mention_roles: Vec<String>,
    #[sqlx(skip)]
    pub mention_everyone: bool,
    /// Snapshot of a forwarded message, as stored (JSON); clients get `forwarded`.
    #[serde(skip)]
    #[sqlx(rename = "forward")]
    pub forward_json: Option<String>,
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forwarded: Option<serde_json::Value>,
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub poll: Option<serde_json::Value>,
    /// Bit flags: 8192 is a voice message.
    pub flags: u32,
    /// The sticker sent with the message, as stored (JSON); clients get `sticker_items`.
    #[serde(skip)]
    #[sqlx(rename = "sticker")]
    pub sticker_json: Option<String>,
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sticker_items: Vec<serde_json::Value>,
    /// Set when a webhook posted the message.
    #[serde(with = "opt_string", skip_serializing_if = "Option::is_none")]
    pub webhook_id: Option<u64>,
    /// The name and avatar the webhook posted with (JSON).
    #[serde(skip)]
    #[sqlx(rename = "webhook_author")]
    pub webhook_author_json: Option<String>,
    /// Copied from Discord by the server importer (shown with an "Imported" tag instead of "App").
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub imported: bool,
    /// Buttons and select menus, as stored (JSON); clients get `components`.
    #[serde(skip)]
    #[sqlx(rename = "components")]
    pub components_json: Option<String>,
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub components: Option<serde_json::Value>,
    /// The app that sent the message.
    #[serde(with = "opt_string", skip_serializing_if = "Option::is_none")]
    pub application_id: Option<u64>,
    /// The command this message answers, as stored (JSON); clients get `interaction_metadata`.
    #[serde(skip)]
    #[sqlx(rename = "interaction")]
    pub interaction_json: Option<String>,
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interaction_metadata: Option<serde_json::Value>,
}

pub const MESSAGE_COLS: &str =
    "id, channel_id, author_id, content, type, reply_to_id, edited_at, created_at, embeds, pinned, mentions, forward, flags, sticker, webhook_id, webhook_author, components, application_id, interaction";

/// Who a message mentions, as stored in `messages.mentions`.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Mentions {
    #[serde(default)]
    pub users: Vec<u64>,
    #[serde(default)]
    pub roles: Vec<u64>,
    #[serde(default)]
    pub everyone: bool,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct Attachment {
    #[serde(with = "as_string")]
    pub id: u64,
    pub filename: String,
    pub content_type: String,
    pub size: u64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_secs: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waveform: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transcript: Option<String>,
    /// "pending", "done", or "failed" while a transcript exists or is being made.
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "transcript_state")]
    pub transcript_status: Option<u8>,
    /// Big Phoenix Plus uploads are deleted at this time.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<DateTime<Utc>>,
    #[sqlx(skip)]
    pub url: String,
}

fn transcript_state<S: serde::Serializer>(v: &Option<u8>, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(match v {
        Some(1) => "pending",
        Some(2) => "done",
        Some(3) => "failed",
        _ => "none",
    })
}

const ATTACHMENT_COLS: &str = "id, filename, content_type, size, width, height, description, duration_secs, waveform, transcript, NULLIF(transcript_status, 0) AS transcript_status, expires_at";

/// True for a link to a file uploaded to this server (directly or through the CDN).
pub fn is_own_attachment(state: &AppState, url: &str) -> bool {
    let cdn = state.cfg.cdn.url.as_str();
    let path = if cdn.is_empty() { url } else { url.strip_prefix(cdn).unwrap_or(url) };
    path.starts_with("/api/v1/attachments/")
}

fn attachment_url(state: &AppState, a: &Attachment) -> String {
    let sig = crate::sign::sign(&state.secret, &format!("att:{}", a.id));
    let name: String = a
        .filename
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect();
    format!("{}/api/v1/attachments/{}/{name}?sig={sig}", state.cfg.cdn.url, a.id)
}

pub async fn load_attachments_by_ids(state: &AppState, ids: &[u64]) -> ApiResult<Vec<Attachment>> {
    let mut out = Vec::new();
    for id in ids {
        let a: Option<Attachment> = sqlx::query_as(&format!(
            "SELECT {ATTACHMENT_COLS} FROM attachments WHERE id = ?"
        ))
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
        if let Some(mut a) = a {
            a.url = attachment_url(state, &a);
            out.push(a);
        }
    }
    Ok(out)
}

/// Fill in authors and reactions for a batch of messages.
pub async fn hydrate_messages(
    state: &AppState,
    msgs: &mut [Message],
    viewer: u64,
) -> ApiResult<()> {
    let db = &state.db;
    let mut cache: std::collections::HashMap<u64, Option<User>> = Default::default();
    for m in msgs.iter_mut() {
        if !cache.contains_key(&m.author_id) {
            cache.insert(m.author_id, load_user(db, m.author_id).await?);
        }
        m.author = cache.get(&m.author_id).cloned().flatten();
        if let (Some(wid), Some(raw)) = (m.webhook_id, m.webhook_author_json.as_deref()) {
            // Webhook posts show the webhook's name and picture, marked as an app.
            let w: serde_json::Value = serde_json::from_str(raw).unwrap_or_default();
            m.imported = w["imported"].as_bool().unwrap_or(false);
            m.author = Some(User {
                id: wid,
                username: w["name"].as_str().unwrap_or("Webhook").to_owned(),
                display_name: None,
                avatar_url: w["avatar_url"].as_str().map(str::to_owned),
                banner_url: None,
                bio: None,
                pronouns: None,
                status_text: None,
                staff_rank: None,
                created_at: m.created_at,
                accent_color: None,
                plus_until: None,
                cosmetics: None,
                badges: Vec::new(),
                bot: true,
            });
        }
        if let Some(raw) = &m.sticker_json {
            if let Ok(mut st) = serde_json::from_str::<serde_json::Value>(raw) {
                st["url"] = serde_json::json!(format!("/api/v1/stickers/{}", st["id"].as_str().unwrap_or("0")));
                m.sticker_items = vec![st];
            }
        }
        m.components = m.components_json.as_deref().and_then(|c| serde_json::from_str(c).ok());
        if let Some(raw) = m.interaction_json.as_deref() {
            if let Ok(mut meta) = serde_json::from_str::<serde_json::Value>(raw) {
                let uid = meta["user_id"].as_str().and_then(crate::ids::parse).unwrap_or(0);
                if !cache.contains_key(&uid) {
                    cache.insert(uid, load_user(db, uid).await?);
                }
                meta["user"] = serde_json::to_value(cache.get(&uid).cloned().flatten()).unwrap_or_default();
                m.interaction_metadata = Some(meta);
            }
        }
        let rows: Vec<(String, i64, i64)> = sqlx::query_as(
            "SELECT CONVERT(emoji USING utf8mb4), COUNT(*), CAST(SUM(user_id = ?) AS SIGNED) FROM reactions WHERE message_id = ? GROUP BY emoji ORDER BY MIN(created_at)",
        )
        .bind(viewer)
        .bind(m.id)
        .fetch_all(db)
        .await?;
        m.reactions = rows
            .into_iter()
            .map(|(emoji, count, me)| Reaction {
                emoji,
                count,
                me: me > 0,
            })
            .collect();
        let mut atts: Vec<Attachment> = sqlx::query_as(&format!(
            "SELECT {ATTACHMENT_COLS} FROM attachments WHERE message_id = ? ORDER BY id"
        ))
        .bind(m.id)
        .fetch_all(db)
        .await?;
        for a in atts.iter_mut() {
            a.url = attachment_url(state, a);
        }
        m.attachments = atts;
        m.embeds = crate::embeds::for_client(state, &m.embeds_json);
        if let Some(raw) = &m.mentions_json {
            let parsed: Mentions = serde_json::from_str(raw).unwrap_or_default();
            m.mentions = parsed.users.iter().map(u64::to_string).collect();
            m.mention_roles = parsed.roles.iter().map(u64::to_string).collect();
            m.mention_everyone = parsed.everyone;
        }
        m.forwarded = m
            .forward_json
            .as_deref()
            .and_then(|f| serde_json::from_str(f).ok());
        m.poll = crate::routes::expression::poll_payload(state, m.id, viewer).await?;
        let thread: Option<(String, u32, bool)> = sqlx::query_as(
            "SELECT c.name, t.message_count, t.archived FROM channels c JOIN threads t ON t.channel_id = c.id \
             WHERE c.id = ? AND c.type = 11",
        )
        .bind(m.id)
        .fetch_optional(db)
        .await?;
        m.thread = thread.map(|(name, count, archived)| {
            serde_json::json!({ "id": m.id.to_string(), "name": name, "message_count": count, "archived": archived })
        });
    }
    Ok(())
}

pub async fn load_message(
    state: &AppState,
    channel_id: u64,
    id: u64,
    viewer: u64,
) -> ApiResult<Option<Message>> {
    let m: Option<Message> = sqlx::query_as(&format!(
        "SELECT {MESSAGE_COLS} FROM messages WHERE id = ? AND channel_id = ?"
    ))
    .bind(id)
    .bind(channel_id)
    .fetch_optional(&state.db)
    .await?;
    let Some(m) = m else { return Ok(None) };
    let mut v = [m];
    hydrate_messages(state, &mut v, viewer).await?;
    let [m] = v;
    Ok(Some(m))
}

/// User ids that should see presence changes of `user_id`: friends and people in shared servers.
pub async fn presence_audience(db: &MySqlPool, user_id: u64) -> ApiResult<Vec<u64>> {
    let rows: Vec<(u64,)> = sqlx::query_as(
        "SELECT DISTINCT m2.user_id FROM members m1 JOIN members m2 ON m1.server_id = m2.server_id WHERE m1.user_id = ? \
         UNION SELECT other_id FROM relationships WHERE user_id = ? AND type = 1",
    )
    .bind(user_id)
    .bind(user_id)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

/// Tells a missing field (`None`) from an explicit `null` (`Some(None)`).
pub fn double_option<'de, T, D>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    T: serde::Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    serde::Deserialize::deserialize(d).map(Some)
}
