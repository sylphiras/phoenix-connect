use super::channels::{target_for, visible_channel};
use super::id;
use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::models::{self, channel_type};
use crate::perms;
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
pub struct ListQuery {
    before: Option<String>,
    after: Option<String>,
    /// Load messages on both sides of this one (for jumping to a message).
    around: Option<String>,
    limit: Option<u32>,
}

pub async fn list(
    State(state): State<AppState>,
    user: AuthUser,
    Path(channel_id): Path<String>,
    Query(q): Query<ListQuery>,
) -> ApiResult<Json<Vec<models::Message>>> {
    let cid = id(&channel_id)?;
    let (_, p) = visible_channel(&state, cid, user.id).await?;
    perms::require(p, perms::READ_MESSAGE_HISTORY, "read message history")?;
    let limit = q.limit.unwrap_or(50).clamp(1, 100);
    let cols = models::MESSAGE_COLS;
    let mut msgs: Vec<models::Message> = if let Some(around) = q.around.as_deref() {
        let mid = id(around)?;
        let half = (limit / 2).max(1);
        let mut older: Vec<models::Message> = sqlx::query_as(&format!(
            "SELECT {cols} FROM messages WHERE channel_id = ? AND id <= ? ORDER BY id DESC LIMIT ?"
        ))
        .bind(cid)
        .bind(mid)
        .bind(half + 1)
        .fetch_all(&state.db)
        .await?;
        older.reverse();
        let newer: Vec<models::Message> = sqlx::query_as(&format!(
            "SELECT {cols} FROM messages WHERE channel_id = ? AND id > ? ORDER BY id ASC LIMIT ?"
        ))
        .bind(cid)
        .bind(mid)
        .bind(half)
        .fetch_all(&state.db)
        .await?;
        older.extend(newer);
        older
    } else if let Some(after) = q.after.as_deref() {
        sqlx::query_as(&format!(
            "SELECT {cols} FROM messages WHERE channel_id = ? AND id > ? ORDER BY id ASC LIMIT ?"
        ))
        .bind(cid)
        .bind(id(after)?)
        .bind(limit)
        .fetch_all(&state.db)
        .await?
    } else {
        let before = q.before.as_deref().map(id).transpose()?.unwrap_or(u64::MAX);
        let mut v: Vec<models::Message> = sqlx::query_as(&format!(
            "SELECT {cols} FROM messages WHERE channel_id = ? AND id < ? ORDER BY id DESC LIMIT ?"
        ))
        .bind(cid)
        .bind(before)
        .bind(limit)
        .fetch_all(&state.db)
        .await?;
        v.reverse();
        v
    };
    models::hydrate_messages(&state, &mut msgs, user.id).await?;
    redact_for(&state, &user, &mut msgs).await;
    Ok(Json(msgs))
}

/// Bots without the Message Content intent get messages without their text (see apps::redact_for_bot).
pub async fn redact_for(state: &AppState, user: &AuthUser, msgs: &mut [models::Message]) {
    if !user.bot || super::apps::has_message_content(state, user.id).await {
        return;
    }
    for m in msgs.iter_mut() {
        let dm = m.server_id.is_none() && sqlx::query_as::<_, (Option<u64>,)>("SELECT server_id FROM channels WHERE id = ?")
            .bind(m.channel_id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten()
            .is_some_and(|(s,)| s.is_none());
        if m.author_id == user.id || dm || m.mentions.iter().any(|u| *u == user.id.to_string()) {
            continue;
        }
        m.content.clear();
        m.embeds.clear();
        m.attachments.clear();
        m.components = None;
        m.poll = None;
    }
}

pub async fn get(
    State(state): State<AppState>,
    user: AuthUser,
    Path((channel_id, message_id)): Path<(String, String)>,
) -> ApiResult<Json<models::Message>> {
    let (cid, mid) = (id(&channel_id)?, id(&message_id)?);
    let (_, p) = visible_channel(&state, cid, user.id).await?;
    perms::require(p, perms::READ_MESSAGE_HISTORY, "read message history")?;
    let mut m = [models::load_message(&state, cid, mid, user.id)
        .await?
        .ok_or(ApiError::NotFound("Message"))?];
    redact_for(&state, &user, &mut m).await;
    let [m] = m;
    Ok(Json(m))
}

#[derive(Deserialize)]
pub struct CreateMessage {
    #[serde(default)]
    content: String,
    /// Ids from POST /channels/{id}/attachments, up to 10.
    #[serde(default)]
    attachment_ids: Vec<String>,
    reply_to_id: Option<String>,
    /// Whether replying pings the person you reply to (default true).
    mention_reply: Option<bool>,
    /// Client-generated value echoed back so the sender can match its optimistic message.
    nonce: Option<String>,
    /// Attach a poll to the message.
    poll: Option<super::expression::PollInput>,
    /// Forward another message you can read.
    forward: Option<super::expression::ForwardInput>,
    /// 8192 sends a voice message: one audio attachment and no text.
    #[serde(default)]
    flags: u32,
    /// Send a sticker (one per message) from any server you're in.
    #[serde(default)]
    sticker_ids: Vec<String>,
    /// Bots only: rich embeds (Discord's shape).
    embeds: Option<Vec<super::webhooks::InEmbed>>,
    /// Bots only: buttons and select menus (Discord's shape).
    components: Option<Value>,
}

pub async fn create(
    State(state): State<AppState>,
    user: AuthUser,
    Path(channel_id): Path<String>,
    Json(body): Json<CreateMessage>,
) -> ApiResult<Json<Value>> {
    let cid = id(&channel_id)?;
    let (ch, p) = visible_channel(&state, cid, user.id).await?;
    perms::require(p, perms::SEND_MESSAGES, "send messages here")?;
    if matches!(
        ch.kind,
        channel_type::CATEGORY | channel_type::VOICE | channel_type::STAGE
    ) {
        return Err(ApiError::bad(
            "You can't send messages in this kind of channel yet.",
        ));
    }
    if models::has_posts(ch.kind) {
        return Err(ApiError::bad("Start a new post, or reply inside one."));
    }
    let content = body.content.trim_end().to_owned();
    if body.attachment_ids.len() > 10 {
        return Err(ApiError::bad("Up to 10 files per message."));
    }
    let attachment_ids: Vec<u64> = body
        .attachment_ids
        .iter()
        .map(|s| id(s))
        .collect::<Result<_, _>>()?;
    let poll = body.poll.map(super::expression::check_poll).transpose()?;
    let forward = match &body.forward {
        Some(f) => Some(super::expression::forward_snapshot(&state, user.id, f).await?),
        None => None,
    };
    if body.sticker_ids.len() > 1 {
        return Err(ApiError::bad("One sticker per message."));
    }
    let sticker = match body.sticker_ids.first() {
        Some(s) => Some(super::stickers::sticker_snapshot(&state, user.id, s).await?),
        None => None,
    };
    let flags = body.flags & crate::transcribe::VOICE_MESSAGE;
    if flags != 0 {
        if !content.trim().is_empty() || attachment_ids.len() != 1 || poll.is_some() || forward.is_some() || sticker.is_some() {
            return Err(ApiError::bad("A voice message is one recording and nothing else."));
        }
        let audio: Option<(String, Option<f32>)> = sqlx::query_as(
            "SELECT content_type, duration_secs FROM attachments WHERE id = ? AND uploader_id = ?",
        )
        .bind(attachment_ids[0])
        .bind(user.id)
        .fetch_optional(&state.db)
        .await?;
        match audio {
            Some((ct, Some(_))) if ct.starts_with("audio/") || ct == "video/webm" || ct == "video/mp4" => {}
            _ => return Err(ApiError::bad("Record the voice message again: the audio is missing its length.")),
        }
    }
    if (body.embeds.as_ref().is_some_and(|e| !e.is_empty()) || body.components.as_ref().is_some_and(|c| !c.is_null())) && !user.bot {
        return Err(ApiError::bad("Only bots can send embeds and components."));
    }
    let bot_parts = if user.bot {
        let c = super::interactions::clean_app_message(
            &state,
            super::interactions::AppMessage { content: None, embeds: body.embeds, components: body.components, flags: 0, allowed_mentions: None },
            false,
        )?;
        (c.embeds.flatten(), c.components.flatten())
    } else {
        (None, None)
    };
    if content.trim().is_empty() && attachment_ids.is_empty() && poll.is_none() && forward.is_none() && sticker.is_none() && bot_parts.0.is_none() && bot_parts.1.is_none() {
        return Err(ApiError::bad("Messages can't be empty."));
    }
    for aid in &attachment_ids {
        let ok: Option<(u64,)> = sqlx::query_as(
            "SELECT id FROM attachments WHERE id = ? AND channel_id = ? AND uploader_id = ? AND message_id IS NULL",
        )
        .bind(aid)
        .bind(cid)
        .bind(user.id)
        .fetch_optional(&state.db)
        .await?;
        if ok.is_none() {
            return Err(ApiError::bad(
                "One of the files is missing or already used. Upload it again.",
            ));
        }
    }
    let max = crate::payments::message_length(&state, user.id).await;
    if content.chars().count() > max {
        return Err(ApiError::bad(format!(
            "Messages can be up to {max} characters."
        )));
    }
    if ch.kind == channel_type::DM {
        // Either side blocking the other stops new DMs.
        let blocked: Option<(u64,)> = sqlx::query_as(
            "SELECT c.user_id FROM channel_recipients c JOIN relationships r \
             ON r.type = 2 AND ((r.user_id = c.user_id AND r.other_id = ?) OR (r.user_id = ? AND r.other_id = c.user_id)) \
             WHERE c.channel_id = ? AND c.user_id <> ? LIMIT 1",
        )
        .bind(user.id)
        .bind(user.id)
        .bind(cid)
        .bind(user.id)
        .fetch_optional(&state.db)
        .await?;
        if blocked.is_some() {
            return Err(ApiError::forbidden("You can't message this person."));
        }
    }
    if ch.slowmode_seconds > 0 && p & perms::MANAGE_MESSAGES == 0 {
        let recent: Option<(u64,)> = sqlx::query_as(
            "SELECT id FROM messages WHERE channel_id = ? AND author_id = ? AND created_at > (CURRENT_TIMESTAMP(3) - INTERVAL ? SECOND) LIMIT 1",
        )
        .bind(cid)
        .bind(user.id)
        .bind(ch.slowmode_seconds)
        .fetch_optional(&state.db)
        .await?;
        if recent.is_some() {
            return Err(ApiError::bad(format!(
                "Slowmode is on: one message every {} seconds.",
                ch.slowmode_seconds
            )));
        }
    }
    if let Some(sid) = ch.server_id {
        crate::routes::moderation::check_can_talk(&state, sid, user.id).await?;
    }
    crate::automod::check(&state, &ch, user.id, &content).await?;
    let reply_to = body.reply_to_id.as_deref().map(id).transpose()?;
    let mut reply_author = None;
    if let Some(r) = reply_to {
        let Some(replied) = models::load_message(&state, cid, r, user.id).await? else {
            return Err(ApiError::bad(
                "The message you're replying to doesn't exist.",
            ));
        };
        if body.mention_reply.unwrap_or(true) {
            reply_author = Some(replied.author_id);
        }
    }
    let mentions =
        super::reading::parse(&state, &ch, p, user.id, &content, reply_author).await?;
    let mentions_json =
        (!super::reading::is_empty(&mentions)).then(|| serde_json::to_string(&mentions).unwrap());
    let mid = state.id();
    // A message that's only a GIF link shows the GIF right away (see embeds::instant_embeds).
    let has_rich = bot_parts.0.is_some();
    let instant = if has_rich {
        bot_parts.0.clone()
    } else if state.cfg.embeds.enabled {
        crate::embeds::instant_embeds(&content)
    } else {
        None
    };
    sqlx::query("INSERT INTO messages (id, channel_id, author_id, content, reply_to_id, mentions, forward, flags, embeds, sticker, components, application_id) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(mid)
        .bind(cid)
        .bind(user.id)
        .bind(&content)
        .bind(reply_to)
        .bind(mentions_json)
        .bind(forward)
        .bind(flags)
        .bind(instant)
        .bind(sticker)
        .bind(&bot_parts.1)
        .bind(user.bot.then_some(user.id))
        .execute(&state.db)
        .await?;
    if let Some(p) = &poll {
        super::expression::store_poll(&state, mid, p).await?;
    }
    for aid in &attachment_ids {
        sqlx::query("UPDATE attachments SET message_id = ? WHERE id = ?")
            .bind(mid)
            .bind(aid)
            .execute(&state.db)
            .await?;
    }
    sqlx::query("UPDATE channels SET last_message_id = ? WHERE id = ?")
        .bind(mid)
        .bind(cid)
        .execute(&state.db)
        .await?;
    if models::is_thread(ch.kind) {
        super::threads::on_message(&state, &ch, user.id).await?;
    }
    let mut msg = models::load_message(&state, cid, mid, user.id)
        .await?
        .ok_or(ApiError::NotFound("Message"))?;
    msg.server_id = ch.server_id.map(|s| s.to_string());
    let mut payload = serde_json::to_value(&msg).unwrap();
    payload["nonce"] = json!(body.nonce);
    let target = target_for(&state, &ch).await?;
    state
        .gateway
        .dispatch(target.clone(), "MESSAGE_CREATE", &payload);
    if flags != 0 {
        crate::transcribe::spawn_voice_message(state.clone(), cid, mid, attachment_ids[0], target.clone());
    }
    if !has_rich {
        crate::embeds::spawn_for_message(state.clone(), cid, mid, content, target);
    }
    super::reading::after_send(state.clone(), ch, mid, user.id, mentions);
    Ok(Json(payload))
}

#[derive(Deserialize)]
pub struct EditMessage {
    #[serde(default)]
    content: Option<String>,
    /// Bots only.
    embeds: Option<Vec<super::webhooks::InEmbed>>,
    /// Bots only.
    components: Option<Value>,
}

pub async fn edit(
    State(state): State<AppState>,
    user: AuthUser,
    Path((channel_id, message_id)): Path<(String, String)>,
    Json(body): Json<EditMessage>,
) -> ApiResult<Json<models::Message>> {
    let (cid, mid) = (id(&channel_id)?, id(&message_id)?);
    let (ch, p) = visible_channel(&state, cid, user.id).await?;
    let msg = models::load_message(&state, cid, mid, user.id)
        .await?
        .ok_or(ApiError::NotFound("Message"))?;
    if msg.author_id != user.id {
        return Err(ApiError::forbidden("You can only edit your own messages."));
    }
    if msg.flags & crate::transcribe::VOICE_MESSAGE != 0 {
        return Err(ApiError::bad("Voice messages can't be edited."));
    }
    perms::require(p, perms::SEND_MESSAGES, "edit messages here")?;
    if (body.embeds.is_some() || body.components.is_some()) && !user.bot {
        return Err(ApiError::bad("Only bots can send embeds and components."));
    }
    let bot_parts = if user.bot {
        let c = super::interactions::clean_app_message(
            &state,
            super::interactions::AppMessage { content: None, embeds: body.embeds, components: body.components, flags: 0, allowed_mentions: None },
            false,
        )?;
        Some((c.embeds, c.components))
    } else {
        None
    };
    let content = body.content.as_deref().map(|c| c.trim_end().to_owned()).unwrap_or_else(|| msg.content.clone());
    let keeps_rich = bot_parts.as_ref().is_some_and(|(e, c)| {
        e.as_ref().map_or(msg.embeds_json.is_some(), Option::is_some) || c.as_ref().map_or(msg.components_json.is_some(), Option::is_some)
    });
    if content.trim().is_empty() && msg.attachments.is_empty() && !keeps_rich {
        return Err(ApiError::bad(
            "Messages can't be empty. Delete the message instead.",
        ));
    }
    let max = crate::payments::message_length(&state, user.id).await;
    if content.chars().count() > max {
        return Err(ApiError::bad(format!("Messages can be up to {max} characters.")));
    }
    crate::automod::check(&state, &ch, user.id, &content).await?;
    // Edits update who's mentioned (for highlights and search) but don't notify anyone again.
    let mut mentions = super::reading::parse(&state, &ch, p, user.id, &content, None).await?;
    if let Some(old) = msg.mentions_json.as_deref().and_then(|j| serde_json::from_str::<models::Mentions>(j).ok()) {
        if let Some(r) = msg.reply_to_id {
            // Keep the reply ping if the original had one.
            if let Ok(Some(replied)) = models::load_message(&state, cid, r, user.id).await {
                if old.users.contains(&replied.author_id) && !mentions.users.contains(&replied.author_id) {
                    mentions.users.push(replied.author_id);
                }
            }
        }
    }
    let mentions_json =
        (!super::reading::is_empty(&mentions)).then(|| serde_json::to_string(&mentions).unwrap());
    // A bot's own embeds and components stay unless it sends new ones; link previews are redone.
    let (embeds, components, rich) = match &bot_parts {
        Some((e, c)) => {
            let e = e.clone().unwrap_or(msg.embeds_json.clone().filter(|_| msg.embeds.iter().any(|x| x.kind == "rich")));
            let c = c.clone().unwrap_or(msg.components_json.clone());
            let rich = e.is_some();
            (e, c, rich)
        }
        None => (None, None, false),
    };
    sqlx::query("UPDATE messages SET content = ?, mentions = ?, embeds = ?, components = ?, edited_at = CURRENT_TIMESTAMP(3) WHERE id = ?")
        .bind(&content)
        .bind(mentions_json)
        .bind(embeds)
        .bind(components)
        .bind(mid)
        .execute(&state.db)
        .await?;
    let mut msg = models::load_message(&state, cid, mid, user.id)
        .await?
        .ok_or(ApiError::NotFound("Message"))?;
    msg.server_id = ch.server_id.map(|s| s.to_string());
    let target = target_for(&state, &ch).await?;
    state
        .gateway
        .dispatch(target.clone(), "MESSAGE_UPDATE", &msg);
    if !rich {
        crate::embeds::spawn_for_message(state.clone(), cid, mid, content, target);
    }
    Ok(Json(msg))
}

pub async fn remove(
    State(state): State<AppState>,
    user: AuthUser,
    Path((channel_id, message_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let (cid, mid) = (id(&channel_id)?, id(&message_id)?);
    let (ch, p) = visible_channel(&state, cid, user.id).await?;
    let msg = models::load_message(&state, cid, mid, user.id)
        .await?
        .ok_or(ApiError::NotFound("Message"))?;
    if msg.author_id != user.id {
        perms::require(p, perms::MANAGE_MESSAGES, "delete other people's messages")?;
    }
    sqlx::query("DELETE FROM messages WHERE id = ?")
        .bind(mid)
        .execute(&state.db)
        .await?;
    let files: Vec<u64> = msg.attachments.iter().map(|a| a.id).collect();
    super::attachments::delete_files(&state, &files).await;
    state.gateway.dispatch(
        target_for(&state, &ch).await?,
        "MESSAGE_DELETE",
        json!({ "id": mid.to_string(), "channel_id": cid.to_string(), "server_id": ch.server_id.map(|s| s.to_string()) }),
    );
    if msg.author_id != user.id {
        if let Some(sid) = ch.server_id {
            crate::audit::log(
                &state,
                sid,
                Some(user.id),
                "message_delete",
                Some(msg.author_id),
                None,
                json!({ "channel_id": cid.to_string() }),
            )
            .await;
        }
    }
    Ok(Json(json!({ "ok": true })))
}

fn valid_emoji(e: &str) -> bool {
    // Unicode emoji (short, no spaces) or a custom emoji written as name:id.
    !e.is_empty()
        && e.chars().count() <= 64
        && !e.chars().any(|c| c.is_whitespace() || c.is_control())
}

async fn reaction_change(
    state: &AppState,
    user: &AuthUser,
    channel_id: &str,
    message_id: &str,
    emoji: &str,
    add: bool,
) -> ApiResult<Json<Value>> {
    let (cid, mid) = (id(channel_id)?, id(message_id)?);
    let (ch, p) = visible_channel(state, cid, user.id).await?;
    perms::require(
        p,
        perms::ADD_REACTIONS | perms::READ_MESSAGE_HISTORY,
        "add reactions",
    )?;
    // Axum already percent-decoded the path segment.
    let emoji = emoji.to_owned();
    if !valid_emoji(&emoji) || (add && !super::expression::custom_emoji_exists(state, &emoji).await?) {
        return Err(ApiError::bad("Bad emoji."));
    }
    models::load_message(&state, cid, mid, user.id)
        .await?
        .ok_or(ApiError::NotFound("Message"))?;
    let changed = if add {
        sqlx::query("INSERT IGNORE INTO reactions (message_id, user_id, emoji) VALUES (?, ?, ?)")
    } else {
        sqlx::query("DELETE FROM reactions WHERE message_id = ? AND user_id = ? AND emoji = ?")
    }
    .bind(mid)
    .bind(user.id)
    .bind(&emoji)
    .execute(&state.db)
    .await?
    .rows_affected();
    if changed > 0 {
        state.gateway.dispatch(
            target_for(state, &ch).await?,
            if add {
                "REACTION_ADD"
            } else {
                "REACTION_REMOVE"
            },
            json!({
                "message_id": mid.to_string(),
                "channel_id": cid.to_string(),
                "server_id": ch.server_id.map(|s| s.to_string()),
                "user_id": user.id.to_string(),
                "emoji": emoji,
            }),
        );
    }
    Ok(Json(json!({ "ok": true })))
}

pub async fn react(
    State(state): State<AppState>,
    user: AuthUser,
    Path((channel_id, message_id, emoji)): Path<(String, String, String)>,
) -> ApiResult<Json<Value>> {
    reaction_change(&state, &user, &channel_id, &message_id, &emoji, true).await
}

pub async fn unreact(
    State(state): State<AppState>,
    user: AuthUser,
    Path((channel_id, message_id, emoji)): Path<(String, String, String)>,
) -> ApiResult<Json<Value>> {
    reaction_change(&state, &user, &channel_id, &message_id, &emoji, false).await
}
