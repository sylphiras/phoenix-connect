//! Scheduled events: in a stage or voice channel, or somewhere else. Members mark themselves
//! interested, get a reminder 15 minutes before, and recurring events roll over to the next date.

use super::id;
use super::servers::member_perms;
use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::gateway::Target;
use crate::ids::{as_string, opt_string};
use crate::models::{self, channel_type, User};
use crate::perms;
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::Json;
use chrono::{DateTime, Duration, Months, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const STAGE: u8 = 1;
pub const VOICE: u8 = 2;
pub const EXTERNAL: u8 = 3;

pub const SCHEDULED: u8 = 1;
pub const ACTIVE: u8 = 2;
pub const COMPLETED: u8 = 3;
pub const CANCELED: u8 = 4;

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Event {
    #[serde(with = "as_string")]
    pub id: u64,
    #[serde(with = "as_string")]
    pub server_id: u64,
    #[serde(with = "opt_string")]
    pub channel_id: Option<u64>,
    #[serde(with = "as_string")]
    pub creator_id: u64,
    pub name: String,
    pub description: Option<String>,
    pub entity_type: u8,
    pub location: Option<String>,
    pub start_at: DateTime<Utc>,
    pub end_at: Option<DateTime<Utc>>,
    pub status: u8,
    pub recurrence: u8,
    pub user_count: i64,
    #[sqlx(skip)]
    pub creator: Option<User>,
}

const COLS: &str = "e.id, e.server_id, e.channel_id, e.creator_id, e.name, e.description, \
    e.entity_type, e.location, e.start_at, e.end_at, e.status, e.recurrence, \
    (SELECT COUNT(*) FROM scheduled_event_users u WHERE u.event_id = e.id) AS user_count";

async fn load(state: &AppState, sid: u64, eid: u64) -> ApiResult<Event> {
    let mut e: Event = sqlx::query_as(&format!(
        "SELECT {COLS} FROM scheduled_events e WHERE e.id = ? AND e.server_id = ?"
    ))
    .bind(eid)
    .bind(sid)
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::NotFound("Event"))?;
    e.creator = models::load_user(&state.db, e.creator_id).await?;
    Ok(e)
}

fn target(e: &Event) -> Target {
    match e.channel_id {
        Some(channel_id) => Target::ServerChannel {
            server_id: e.server_id,
            channel_id,
        },
        None => Target::Server(e.server_id),
    }
}

async fn can_see(state: &AppState, e: &Event, user_id: u64) -> ApiResult<bool> {
    Ok(match e.channel_id {
        Some(cid) => {
            perms::channel_perms(&state.db, cid, user_id).await? & perms::VIEW_CHANNEL != 0
        }
        None => true,
    })
}

/// The next start after `from` for a recurring event.
pub fn next_start(
    start: DateTime<Utc>,
    recurrence: u8,
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    let step = |t: DateTime<Utc>| match recurrence {
        1 => Some(t + Duration::days(1)),
        2 => Some(t + Duration::weeks(1)),
        3 => Some(t + Duration::weeks(2)),
        4 => t.checked_add_months(Months::new(1)),
        _ => None,
    };
    let mut t = step(start)?;
    while t <= now {
        t = step(t)?;
    }
    Some(t)
}

/// End an event. A recurring event goes back to Scheduled at its next date instead.
async fn finish(state: &AppState, e: &Event) -> ApiResult<()> {
    if let Some(next) = next_start(e.start_at, e.recurrence, Utc::now()) {
        let end = e.end_at.map(|end| next + (end - e.start_at));
        sqlx::query(
            "UPDATE scheduled_events SET status = ?, start_at = ?, end_at = ?, reminded = FALSE WHERE id = ?",
        )
        .bind(SCHEDULED)
        .bind(next)
        .bind(end)
        .bind(e.id)
        .execute(&state.db)
        .await?;
    } else {
        sqlx::query("UPDATE scheduled_events SET status = ? WHERE id = ?")
            .bind(COMPLETED)
            .bind(e.id)
            .execute(&state.db)
            .await?;
    }
    Ok(())
}

async fn broadcast(state: &AppState, sid: u64, eid: u64, event: &'static str) -> ApiResult<Event> {
    let e = load(state, sid, eid).await?;
    state.gateway.dispatch(target(&e), event, &e);
    Ok(e)
}

#[derive(Deserialize)]
pub struct EventBody {
    name: Option<String>,
    description: Option<String>,
    entity_type: Option<u8>,
    /// Stage or voice channel id for those types.
    channel_id: Option<String>,
    location: Option<String>,
    start_at: Option<DateTime<Utc>>,
    /// Required for external events.
    end_at: Option<DateTime<Utc>>,
    recurrence: Option<u8>,
    /// Only on update: 2 start, 3 end, 4 cancel.
    status: Option<u8>,
}

struct Checked {
    entity_type: u8,
    channel_id: Option<u64>,
    location: Option<String>,
    start_at: DateTime<Utc>,
    end_at: Option<DateTime<Utc>>,
}

#[allow(clippy::too_many_arguments)]
async fn check_place(
    state: &AppState,
    sid: u64,
    user_id: u64,
    kind: u8,
    channel: Option<&str>,
    location: Option<&str>,
    start: DateTime<Utc>,
    end: Option<DateTime<Utc>>,
) -> ApiResult<Checked> {
    let (channel_id, location) = match kind {
        STAGE | VOICE => {
            let cid = id(channel.unwrap_or(""))?;
            let ch = models::load_channel(&state.db, cid)
                .await?
                .filter(|c| c.server_id == Some(sid))
                .ok_or(ApiError::bad("Pick a channel in this server."))?;
            let want = if kind == STAGE {
                channel_type::STAGE
            } else {
                channel_type::VOICE
            };
            if ch.kind != want {
                return Err(ApiError::bad(if kind == STAGE {
                    "Pick a Stage channel."
                } else {
                    "Pick a voice channel."
                }));
            }
            if perms::channel_perms(&state.db, cid, user_id).await? & perms::VIEW_CHANNEL == 0 {
                return Err(ApiError::NotFound("Channel"));
            }
            (Some(cid), None)
        }
        EXTERNAL => {
            let loc: String = location.unwrap_or("").trim().chars().take(100).collect();
            if loc.is_empty() {
                return Err(ApiError::bad("Say where the event is."));
            }
            if end.is_none() {
                return Err(ApiError::bad("Events somewhere else need an end time."));
            }
            (None, Some(loc))
        }
        _ => return Err(ApiError::bad("Unknown event type.")),
    };
    if let Some(end) = end {
        if end <= start {
            return Err(ApiError::bad("The end has to be after the start."));
        }
    }
    Ok(Checked {
        entity_type: kind,
        channel_id,
        location,
        start_at: start,
        end_at: end,
    })
}

fn clean_name(n: &str) -> ApiResult<String> {
    let n: String = n.trim().chars().take(100).collect();
    if n.is_empty() {
        return Err(ApiError::bad("Give the event a name."));
    }
    Ok(n)
}

fn clean_desc(d: Option<&str>) -> Option<String> {
    d.map(|d| d.trim().chars().take(1000).collect::<String>())
        .filter(|d| !d.is_empty())
}

/// GET /servers/{id}/events: upcoming and live events you can see, soonest first.
pub async fn list(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
) -> ApiResult<Json<Vec<Value>>> {
    let sid = id(&server_id)?;
    member_perms(&state, sid, user.id).await?;
    let rows: Vec<Event> = sqlx::query_as(&format!(
        "SELECT {COLS} FROM scheduled_events e WHERE e.server_id = ? AND e.status IN (1, 2) \
         ORDER BY e.status DESC, e.start_at LIMIT 100"
    ))
    .bind(sid)
    .fetch_all(&state.db)
    .await?;
    let mine: Vec<(u64,)> = sqlx::query_as(
        "SELECT u.event_id FROM scheduled_event_users u JOIN scheduled_events e ON e.id = u.event_id \
         WHERE e.server_id = ? AND u.user_id = ?",
    )
    .bind(sid)
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;
    let mut out = Vec::new();
    for mut e in rows {
        if !can_see(&state, &e, user.id).await? {
            continue;
        }
        e.creator = models::load_user(&state.db, e.creator_id).await?;
        let mut v = serde_json::to_value(&e).unwrap();
        v["me"] = json!(mine.iter().any(|(x,)| *x == e.id));
        out.push(v);
    }
    Ok(Json(out))
}

/// POST /servers/{id}/events
pub async fn create(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
    Json(b): Json<EventBody>,
) -> ApiResult<Json<Event>> {
    let sid = id(&server_id)?;
    let p = member_perms(&state, sid, user.id).await?;
    if p & (perms::CREATE_EVENTS | perms::MANAGE_EVENTS | perms::ADMINISTRATOR) == 0 {
        return Err(ApiError::forbidden(
            "You don't have permission to create events.",
        ));
    }
    let name = clean_name(b.name.as_deref().unwrap_or(""))?;
    let start = b.start_at.ok_or(ApiError::bad("Pick a start time."))?;
    if start < Utc::now() - Duration::minutes(5) {
        return Err(ApiError::bad("The start time is in the past."));
    }
    let c = check_place(
        &state,
        sid,
        user.id,
        b.entity_type.unwrap_or(0),
        b.channel_id.as_deref(),
        b.location.as_deref(),
        start,
        b.end_at,
    )
    .await?;
    let recurrence = b.recurrence.unwrap_or(0);
    if recurrence > 4 {
        return Err(ApiError::bad("Unknown repeat setting."));
    }
    let (count,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM scheduled_events WHERE server_id = ? AND status IN (1, 2)",
    )
    .bind(sid)
    .fetch_one(&state.db)
    .await?;
    if count >= 100 {
        return Err(ApiError::bad(
            "A server can have up to 100 upcoming events.",
        ));
    }
    let eid = state.id();
    sqlx::query(
        "INSERT INTO scheduled_events (id, server_id, channel_id, creator_id, name, description, entity_type, \
         location, start_at, end_at, recurrence) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(eid)
    .bind(sid)
    .bind(c.channel_id)
    .bind(user.id)
    .bind(&name)
    .bind(clean_desc(b.description.as_deref()))
    .bind(c.entity_type)
    .bind(&c.location)
    .bind(c.start_at)
    .bind(c.end_at)
    .bind(recurrence)
    .execute(&state.db)
    .await?;
    // The creator is interested in their own event.
    sqlx::query("INSERT INTO scheduled_event_users (event_id, user_id) VALUES (?, ?)")
        .bind(eid)
        .bind(user.id)
        .execute(&state.db)
        .await?;
    let e = broadcast(&state, sid, eid, "SCHEDULED_EVENT_CREATE").await?;
    crate::audit::log(
        &state,
        sid,
        Some(user.id),
        "event_create",
        Some(eid),
        None,
        json!({ "name": name }),
    )
    .await;
    Ok(Json(e))
}

async fn check_manage(state: &AppState, e: &Event, user_id: u64) -> ApiResult<()> {
    let p = member_perms(state, e.server_id, user_id).await?;
    let own = e.creator_id == user_id && p & perms::CREATE_EVENTS != 0;
    if !own && p & (perms::MANAGE_EVENTS | perms::ADMINISTRATOR) == 0 {
        return Err(ApiError::forbidden(
            "Only the host or people with Manage Events can change this event.",
        ));
    }
    if !can_see(state, e, user_id).await? {
        return Err(ApiError::NotFound("Event"));
    }
    Ok(())
}

/// PATCH /servers/{id}/events/{event_id}
pub async fn update(
    State(state): State<AppState>,
    user: AuthUser,
    Path((server_id, event_id)): Path<(String, String)>,
    Json(b): Json<EventBody>,
) -> ApiResult<Json<Event>> {
    let (sid, eid) = (id(&server_id)?, id(&event_id)?);
    let e = load(&state, sid, eid).await?;
    check_manage(&state, &e, user.id).await?;
    if e.status == COMPLETED || e.status == CANCELED {
        return Err(ApiError::bad("This event is over."));
    }
    if let Some(n) = &b.name {
        sqlx::query("UPDATE scheduled_events SET name = ? WHERE id = ?")
            .bind(clean_name(n)?)
            .bind(eid)
            .execute(&state.db)
            .await?;
    }
    if b.description.is_some() {
        sqlx::query("UPDATE scheduled_events SET description = ? WHERE id = ?")
            .bind(clean_desc(b.description.as_deref()))
            .bind(eid)
            .execute(&state.db)
            .await?;
    }
    if let Some(r) = b.recurrence {
        if r > 4 {
            return Err(ApiError::bad("Unknown repeat setting."));
        }
        sqlx::query("UPDATE scheduled_events SET recurrence = ? WHERE id = ?")
            .bind(r)
            .bind(eid)
            .execute(&state.db)
            .await?;
    }
    let place_changed = b.entity_type.is_some()
        || b.channel_id.is_some()
        || b.location.is_some()
        || b.start_at.is_some()
        || b.end_at.is_some();
    if place_changed {
        if e.status == ACTIVE && b.start_at.is_some() {
            return Err(ApiError::bad(
                "The event has started; you can't move its start.",
            ));
        }
        let kind = b.entity_type.unwrap_or(e.entity_type);
        let channel = b.channel_id.clone().or(e.channel_id.map(|c| c.to_string()));
        let location = b.location.clone().or(e.location.clone());
        let start = b.start_at.unwrap_or(e.start_at);
        let end = b.end_at.or(e.end_at);
        let c = check_place(
            &state,
            sid,
            user.id,
            kind,
            channel.as_deref(),
            location.as_deref(),
            start,
            end,
        )
        .await?;
        sqlx::query(
            "UPDATE scheduled_events SET entity_type = ?, channel_id = ?, location = ?, start_at = ?, end_at = ?, \
             reminded = reminded AND start_at = ? WHERE id = ?",
        )
        .bind(c.entity_type)
        .bind(c.channel_id)
        .bind(&c.location)
        .bind(c.start_at)
        .bind(c.end_at)
        .bind(c.start_at)
        .bind(eid)
        .execute(&state.db)
        .await?;
    }
    if let Some(st) = b.status {
        match (e.status, st) {
            (SCHEDULED, ACTIVE) => {
                sqlx::query("UPDATE scheduled_events SET status = ? WHERE id = ?")
                    .bind(ACTIVE)
                    .bind(eid)
                    .execute(&state.db)
                    .await?;
            }
            (ACTIVE, COMPLETED) => finish(&state, &load(&state, sid, eid).await?).await?,
            (SCHEDULED, CANCELED) => {
                sqlx::query("UPDATE scheduled_events SET status = ? WHERE id = ?")
                    .bind(CANCELED)
                    .bind(eid)
                    .execute(&state.db)
                    .await?;
            }
            (a, b) if a == b => {}
            _ => return Err(ApiError::bad("The event can't move to that status.")),
        }
    }
    let after = broadcast(&state, sid, eid, "SCHEDULED_EVENT_UPDATE").await?;
    crate::audit::log(
        &state,
        sid,
        Some(user.id),
        "event_update",
        Some(eid),
        None,
        json!({ "name": after.name, "status": after.status }),
    )
    .await;
    Ok(Json(after))
}

/// DELETE /servers/{id}/events/{event_id}
pub async fn remove(
    State(state): State<AppState>,
    user: AuthUser,
    Path((server_id, event_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let (sid, eid) = (id(&server_id)?, id(&event_id)?);
    let e = load(&state, sid, eid).await?;
    check_manage(&state, &e, user.id).await?;
    sqlx::query("DELETE FROM scheduled_events WHERE id = ?")
        .bind(eid)
        .execute(&state.db)
        .await?;
    state.gateway.dispatch(
        target(&e),
        "SCHEDULED_EVENT_DELETE",
        json!({ "id": eid.to_string(), "server_id": sid.to_string() }),
    );
    crate::audit::log(
        &state,
        sid,
        Some(user.id),
        "event_delete",
        Some(eid),
        None,
        json!({ "name": e.name }),
    )
    .await;
    Ok(Json(json!({ "ok": true })))
}

/// PUT or DELETE /servers/{id}/events/{event_id}/users/@me: mark yourself interested, or not.
pub async fn interested(
    State(state): State<AppState>,
    user: AuthUser,
    method: axum::http::Method,
    Path((server_id, event_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let (sid, eid) = (id(&server_id)?, id(&event_id)?);
    member_perms(&state, sid, user.id).await?;
    let e = load(&state, sid, eid).await?;
    if !can_see(&state, &e, user.id).await? {
        return Err(ApiError::NotFound("Event"));
    }
    let on = method == axum::http::Method::PUT;
    let changed = if on {
        sqlx::query("INSERT IGNORE INTO scheduled_event_users (event_id, user_id) VALUES (?, ?)")
    } else {
        sqlx::query("DELETE FROM scheduled_event_users WHERE event_id = ? AND user_id = ?")
    }
    .bind(eid)
    .bind(user.id)
    .execute(&state.db)
    .await?
    .rows_affected();
    if changed > 0 {
        state.gateway.dispatch(
            target(&e),
            if on {
                "SCHEDULED_EVENT_USER_ADD"
            } else {
                "SCHEDULED_EVENT_USER_REMOVE"
            },
            json!({ "event_id": eid.to_string(), "server_id": sid.to_string(), "user_id": user.id.to_string() }),
        );
    }
    Ok(Json(json!({ "ok": true })))
}

/// GET /servers/{id}/events/{event_id}/users: who's interested.
pub async fn users(
    State(state): State<AppState>,
    user: AuthUser,
    Path((server_id, event_id)): Path<(String, String)>,
) -> ApiResult<Json<Vec<User>>> {
    let (sid, eid) = (id(&server_id)?, id(&event_id)?);
    member_perms(&state, sid, user.id).await?;
    let e = load(&state, sid, eid).await?;
    if !can_see(&state, &e, user.id).await? {
        return Err(ApiError::NotFound("Event"));
    }
    let ids: Vec<(u64,)> = sqlx::query_as(
        "SELECT user_id FROM scheduled_event_users WHERE event_id = ? ORDER BY created_at LIMIT 100",
    )
    .bind(eid)
    .fetch_all(&state.db)
    .await?;
    let mut out = Vec::new();
    for (uid,) in ids {
        if let Some(u) = models::load_user(&state.db, uid).await? {
            out.push(u);
        }
    }
    Ok(Json(out))
}

/// Reminders, auto-start for events elsewhere, auto-end, and clearing out events nobody started.
pub async fn events_loop(state: AppState) {
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(30));
    loop {
        tick.tick().await;
        // In a cluster only one node runs this.
        if !state.gateway.is_leader() {
            continue;
        }
        let _ = sweep(&state).await;
    }
}

async fn sweep(state: &AppState) -> ApiResult<()> {
    // Reminders, 15 minutes ahead.
    let due: Vec<(u64, u64)> = sqlx::query_as(
        "SELECT id, server_id FROM scheduled_events WHERE status = 1 AND NOT reminded \
         AND start_at <= (CURRENT_TIMESTAMP(3) + INTERVAL 15 MINUTE) LIMIT 200",
    )
    .fetch_all(&state.db)
    .await?;
    for (eid, sid) in due {
        sqlx::query("UPDATE scheduled_events SET reminded = TRUE WHERE id = ?")
            .bind(eid)
            .execute(&state.db)
            .await?;
        let e = load(state, sid, eid).await?;
        let who: Vec<(u64,)> =
            sqlx::query_as("SELECT user_id FROM scheduled_event_users WHERE event_id = ?")
                .bind(eid)
                .fetch_all(&state.db)
                .await?;
        if !who.is_empty() {
            state.gateway.dispatch(
                Target::Users(who.into_iter().map(|(u,)| u).collect()),
                "SCHEDULED_EVENT_REMINDER",
                &e,
            );
        }
    }
    // Events elsewhere start on time by themselves.
    let start: Vec<(u64, u64)> = sqlx::query_as(
        "SELECT id, server_id FROM scheduled_events WHERE status = 1 AND entity_type = 3 \
         AND start_at <= CURRENT_TIMESTAMP(3) LIMIT 200",
    )
    .fetch_all(&state.db)
    .await?;
    for (eid, sid) in start {
        sqlx::query("UPDATE scheduled_events SET status = 2 WHERE id = ?")
            .bind(eid)
            .execute(&state.db)
            .await?;
        broadcast(state, sid, eid, "SCHEDULED_EVENT_UPDATE").await?;
    }
    // Past their end time, or scheduled but never started a day later.
    let over: Vec<(u64, u64)> = sqlx::query_as(
        "SELECT id, server_id FROM scheduled_events WHERE \
         (status = 2 AND end_at IS NOT NULL AND end_at <= CURRENT_TIMESTAMP(3)) \
         OR (status = 1 AND start_at <= (CURRENT_TIMESTAMP(3) - INTERVAL 1 DAY)) LIMIT 200",
    )
    .fetch_all(&state.db)
    .await?;
    for (eid, sid) in over {
        let e = load(state, sid, eid).await?;
        finish(state, &e).await?;
        broadcast(state, sid, eid, "SCHEDULED_EVENT_UPDATE").await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn recurrence() {
        let start = Utc.with_ymd_and_hms(2026, 1, 31, 18, 0, 0).unwrap();
        let now = Utc.with_ymd_and_hms(2026, 2, 1, 0, 0, 0).unwrap();
        assert_eq!(next_start(start, 0, now), None);
        assert_eq!(
            next_start(start, 1, now),
            Some(Utc.with_ymd_and_hms(2026, 2, 1, 18, 0, 0).unwrap())
        );
        assert_eq!(
            next_start(start, 2, now),
            Some(Utc.with_ymd_and_hms(2026, 2, 7, 18, 0, 0).unwrap())
        );
        // Skips occurrences that are already past.
        let later = Utc.with_ymd_and_hms(2026, 2, 20, 0, 0, 0).unwrap();
        assert_eq!(
            next_start(start, 2, later),
            Some(Utc.with_ymd_and_hms(2026, 2, 21, 18, 0, 0).unwrap())
        );
        // Monthly from the 31st clamps to the end of the month.
        assert_eq!(
            next_start(start, 4, now),
            Some(Utc.with_ymd_and_hms(2026, 2, 28, 18, 0, 0).unwrap())
        );
    }
}
