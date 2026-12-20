//! Instance-wide anti-spam, on top of each server's own AutoMod and slowmode:
//!
//! - **Message rate limit**: each person can send a burst of messages, then has to wait a moment.
//! - **Repeat filter**: sending the same message over and over is blocked.
//! - **Spam cooldown**: hitting those limits again and again puts the sender on a short cooldown in
//!   every channel, everywhere on the instance.
//! - **Automatic slowmode**: when a channel suddenly floods with messages (a raid, or a few people
//!   spamming at once), slowmode turns itself on for a few minutes, then off again.
//! - **Empty voice calls**: someone alone in a call for a few minutes is disconnected, with a note
//!   only they can see.
//!
//! All of this lives in memory: it is about the last few seconds or minutes, and a restart
//! simply starts the counters over.

use crate::error::{ApiError, ApiResult};
use crate::gateway::Target;
use crate::state::AppState;
use serde_json::json;
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Default)]
struct UserWindow {
    /// When each recent message was sent.
    sent: VecDeque<Instant>,
    /// Recent messages' text (normalized) and when they were sent.
    recent: VecDeque<(Instant, u64)>,
    /// Times the person ran into a limit.
    strikes: VecDeque<Instant>,
    cooldown_until: Option<Instant>,
}

#[derive(Default)]
struct ChannelWindow {
    sent: VecDeque<Instant>,
    slowmode_until: Option<Instant>,
}

#[derive(Default)]
pub struct AntiSpam {
    users: Mutex<HashMap<u64, UserWindow>>,
    channels: Mutex<HashMap<u64, ChannelWindow>>,
    /// When each person in a call became the only one there.
    alone_since: Mutex<HashMap<u64, Instant>>,
}

fn prune(q: &mut VecDeque<Instant>, now: Instant, window: Duration) {
    while q.front().is_some_and(|t| now.duration_since(*t) > window) {
        q.pop_front();
    }
}

fn text_key(content: &str) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    let norm: String = content
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if norm.is_empty() {
        return None;
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    norm.hash(&mut h);
    Some(h.finish())
}

fn secs_left(until: Instant, now: Instant) -> u64 {
    until.saturating_duration_since(now).as_secs().max(1)
}

/// What [`AntiSpam::check_user`] decided.
#[derive(Debug, PartialEq)]
pub enum Verdict {
    Ok,
    /// Too many messages too fast; try again after this many seconds.
    TooFast(u64),
    /// The same message again.
    Repeat,
    /// On a spam cooldown for this many more seconds. `fresh` is true when it just started.
    Cooldown {
        secs: u64,
        fresh: bool,
    },
}

impl AntiSpam {
    pub fn new() -> Self {
        Self::default()
    }

    /// Check (and count) a message someone is about to send.
    pub fn check_user(
        &self,
        cfg: &crate::config::AntiSpamConfig,
        user_id: u64,
        content: &str,
        now: Instant,
    ) -> Verdict {
        let mut map = self.users.lock().unwrap();
        let w = map.entry(user_id).or_default();
        if let Some(until) = w.cooldown_until {
            if until > now {
                return Verdict::Cooldown {
                    secs: secs_left(until, now),
                    fresh: false,
                };
            }
            w.cooldown_until = None;
        }
        let window = Duration::from_secs(cfg.message_window_seconds.max(1));
        let repeat_window = Duration::from_secs(cfg.repeat_window_seconds.max(1));
        prune(&mut w.sent, now, window);
        prune(&mut w.strikes, now, Duration::from_secs(60));
        while w
            .recent
            .front()
            .is_some_and(|(t, _)| now.duration_since(*t) > repeat_window)
        {
            w.recent.pop_front();
        }

        let key = text_key(content);
        let repeats = key
            .map(|k| w.recent.iter().filter(|(_, h)| *h == k).count() as u32)
            .unwrap_or(0);
        let verdict = if w.sent.len() as u32 >= cfg.messages_per_window.max(1) {
            let oldest = *w.sent.front().unwrap();
            Verdict::TooFast(secs_left(oldest + window, now))
        } else if cfg.max_repeats > 0 && repeats >= cfg.max_repeats {
            Verdict::Repeat
        } else {
            Verdict::Ok
        };
        if verdict == Verdict::Ok {
            w.sent.push_back(now);
            if let Some(k) = key {
                w.recent.push_back((now, k));
            }
            return verdict;
        }
        w.strikes.push_back(now);
        if cfg.strikes_for_cooldown > 0 && w.strikes.len() as u32 >= cfg.strikes_for_cooldown {
            w.strikes.clear();
            let secs = cfg.cooldown_seconds.max(1);
            w.cooldown_until = Some(now + Duration::from_secs(secs));
            return Verdict::Cooldown { secs, fresh: true };
        }
        verdict
    }

    /// Count a message in a channel. Returns Some(seconds) when automatic slowmode is on there,
    /// and whether it just turned on.
    pub fn note_channel(
        &self,
        cfg: &crate::config::AntiSpamConfig,
        channel_id: u64,
        now: Instant,
    ) -> (Option<Instant>, bool) {
        if cfg.channel_burst == 0 {
            return (None, false);
        }
        let mut map = self.channels.lock().unwrap();
        let w = map.entry(channel_id).or_default();
        if w.slowmode_until.is_some_and(|u| u <= now) {
            w.slowmode_until = None;
        }
        prune(
            &mut w.sent,
            now,
            Duration::from_secs(cfg.channel_burst_seconds.max(1)),
        );
        w.sent.push_back(now);
        if w.slowmode_until.is_none() && w.sent.len() as u32 >= cfg.channel_burst {
            let until = now + Duration::from_secs(cfg.auto_slowmode_minutes.max(1) * 60);
            w.slowmode_until = Some(until);
            w.sent.clear();
            return (Some(until), true);
        }
        (w.slowmode_until, false)
    }

    /// When automatic slowmode in a channel ends, if it is on.
    pub fn auto_slowmode(&self, channel_id: u64, now: Instant) -> Option<Instant> {
        self.channels
            .lock()
            .unwrap()
            .get(&channel_id)
            .and_then(|w| w.slowmode_until)
            .filter(|u| *u > now)
    }

    /// Forget old entries so the maps don't grow forever.
    fn sweep(&self, now: Instant) {
        let hour = Duration::from_secs(3600);
        self.users.lock().unwrap().retain(|_, w| {
            w.cooldown_until.is_some_and(|u| u > now)
                || w.sent.back().is_some_and(|t| now.duration_since(*t) < hour)
                || w.strikes
                    .back()
                    .is_some_and(|t| now.duration_since(*t) < hour)
        });
        self.channels.lock().unwrap().retain(|_, w| {
            w.slowmode_until.is_some_and(|u| u > now)
                || w.sent.back().is_some_and(|t| now.duration_since(*t) < hour)
        });
    }
}

/// Check a message against the instance-wide limits before it is sent. People who can manage
/// messages in the channel skip the channel's automatic slowmode, but not the personal limits.
pub async fn check_message(
    state: &AppState,
    ch: &crate::models::Channel,
    user_id: u64,
    can_manage: bool,
    content: &str,
) -> ApiResult<()> {
    let cfg = &state.cfg.antispam;
    if !cfg.enabled {
        return Ok(());
    }
    let now = Instant::now();
    if !can_manage {
        if let Some(until) = state.antispam.auto_slowmode(ch.id, now) {
            let secs = cfg.auto_slowmode_seconds.max(1);
            let recent: Option<(u64,)> = sqlx::query_as(
                "SELECT id FROM messages WHERE channel_id = ? AND author_id = ? AND created_at > (CURRENT_TIMESTAMP(3) - INTERVAL ? SECOND) LIMIT 1",
            )
            .bind(ch.id)
            .bind(user_id)
            .bind(secs)
            .fetch_optional(&state.db)
            .await?;
            if recent.is_some() {
                return Err(ApiError::TooMany {
                    message: format!(
                        "Things got busy here, so slowmode turned on for a few minutes: one message every {secs} seconds."
                    ),
                    retry_after: secs.min(secs_left(until, now)),
                });
            }
        }
    }
    match state.antispam.check_user(cfg, user_id, content, now) {
        Verdict::Ok => {}
        Verdict::TooFast(secs) => {
            return Err(ApiError::TooMany {
                message:
                    "You're sending messages too quickly. Take a breath and try again in a moment."
                        .into(),
                retry_after: secs,
            })
        }
        Verdict::Repeat => {
            return Err(ApiError::TooMany {
                message: "You just sent that. Try saying something new.".into(),
                retry_after: 5,
            })
        }
        Verdict::Cooldown { secs, fresh } => {
            if fresh {
                ephemeral(
                    state,
                    user_id,
                    "spam_cooldown",
                    &format!(
                        "Whoa there! That looked like spam, so you're on a short break from sending messages for {secs} seconds. Everyone else gets a breather too."
                    ),
                );
            }
            return Err(ApiError::TooMany {
                message: format!("You're on a short spam cooldown. You can send messages again in {secs} seconds."),
                retry_after: secs,
            });
        }
    }
    if !can_manage || cfg.count_moderators {
        let (until, started) = state.antispam.note_channel(cfg, ch.id, now);
        if started {
            announce_slowmode(state, ch, until).await;
        }
    }
    Ok(())
}

async fn announce_slowmode(state: &AppState, ch: &crate::models::Channel, until: Option<Instant>) {
    let Some(until) = until else { return };
    let secs_left = until.saturating_duration_since(Instant::now()).as_secs();
    let ends_at = chrono::Utc::now() + chrono::Duration::seconds(secs_left as i64);
    let Ok(target) = crate::routes::channels::target_for(state, ch).await else {
        return;
    };
    tracing::info!(channel = ch.id, "automatic slowmode turned on");
    state.gateway.dispatch(
        target,
        "CHANNEL_AUTO_SLOWMODE",
        json!({
            "channel_id": ch.id.to_string(),
            "server_id": ch.server_id.map(|s| s.to_string()),
            "seconds": state.cfg.antispam.auto_slowmode_seconds.max(1),
            "ends_at": ends_at.to_rfc3339(),
        }),
    );
}

/// Send someone a note only they can see. It shows in whatever chat they have open, marked
/// "Only you can see this", and goes away when dismissed or on reload.
pub fn ephemeral(state: &AppState, user_id: u64, kind: &str, content: &str) {
    state.gateway.dispatch(
        Target::Users(vec![user_id]),
        "EPHEMERAL_MESSAGE",
        json!({
            "id": state.id().to_string(),
            "kind": kind,
            "content": content,
            "created_at": chrono::Utc::now().to_rfc3339(),
        }),
    );
}

const VOICE_LINES: &[&str] = &[
    "You were the only one in {channel} for {minutes} minutes, so we hung up for you. Bandwidth doesn't grow on trees! Jump back in any time.",
    "Nobody else showed up in {channel}, so we disconnected you after {minutes} minutes alone. Servers need naps too. Rejoin whenever you like.",
    "Just you and the void in {channel} for {minutes} minutes, so we let you go. Bandwidth doesn't grow on trees, you know! Come back when the crew's around.",
];

/// Every 15 seconds: disconnect anyone who has been alone in a call for too long.
pub async fn voice_loop(state: AppState) {
    let mut tick = tokio::time::interval(Duration::from_secs(15));
    let mut sweeps = 0u32;
    loop {
        tick.tick().await;
        let now = Instant::now();
        sweeps += 1;
        if sweeps % 40 == 0 {
            state.antispam.sweep(now);
        }
        let minutes = state.cfg.antispam.voice_alone_minutes;
        if minutes == 0 {
            continue;
        }
        for (user_id, channel_id) in alone_too_long(&state, now, Duration::from_secs(minutes * 60))
        {
            crate::voice::disconnect(&state, user_id, None).await;
            let name = channel_label(&state, channel_id).await;
            let line = VOICE_LINES[(user_id as usize + channel_id as usize) % VOICE_LINES.len()]
                .replace("{channel}", &name)
                .replace("{minutes}", &minutes.to_string());
            ephemeral(&state, user_id, "voice_alone", &line);
            state.gateway.dispatch(
                Target::Users(vec![user_id]),
                "VOICE_AUTO_DISCONNECT",
                json!({ "channel_id": channel_id.to_string(), "reason": "alone" }),
            );
            tracing::info!(user_id, channel_id, "disconnected from an empty call");
        }
    }
}

/// Update who is alone in a call, and return the people who have been alone for `limit`.
fn alone_too_long(state: &AppState, now: Instant, limit: Duration) -> Vec<(u64, u64)> {
    let mut by_channel: HashMap<String, Vec<u64>> = HashMap::new();
    for vs in state.gateway.all_voice_states() {
        if let Ok(uid) = vs.user_id.parse::<u64>() {
            by_channel.entry(vs.channel_id).or_default().push(uid);
        }
    }
    let mut alone = state.antispam.alone_since.lock().unwrap();
    let mut still_alone = HashMap::new();
    let mut out = Vec::new();
    for (cid, users) in by_channel {
        let [uid] = users[..] else { continue };
        let since = alone.get(&uid).copied().unwrap_or(now);
        if now.duration_since(since) >= limit {
            if let Ok(cid) = cid.parse() {
                out.push((uid, cid));
            }
        } else {
            still_alone.insert(uid, since);
        }
    }
    *alone = still_alone;
    out
}

async fn channel_label(state: &AppState, channel_id: u64) -> String {
    let row: Option<(Option<String>,)> = sqlx::query_as("SELECT name FROM channels WHERE id = ?")
        .bind(channel_id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten();
    match row.and_then(|(n,)| n) {
        Some(n) => format!("🔊 {n}"),
        None => "the call".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AntiSpamConfig;

    fn cfg() -> AntiSpamConfig {
        AntiSpamConfig {
            messages_per_window: 3,
            message_window_seconds: 5,
            max_repeats: 2,
            strikes_for_cooldown: 3,
            cooldown_seconds: 30,
            channel_burst: 4,
            ..AntiSpamConfig::default()
        }
    }

    #[test]
    fn rate_limit_and_cooldown() {
        let a = AntiSpam::new();
        let c = cfg();
        let t = Instant::now();
        assert_eq!(a.check_user(&c, 1, "a", t), Verdict::Ok);
        assert_eq!(a.check_user(&c, 1, "b", t), Verdict::Ok);
        assert_eq!(a.check_user(&c, 1, "c", t), Verdict::Ok);
        assert!(matches!(a.check_user(&c, 1, "d", t), Verdict::TooFast(_)));
        // Someone else isn't affected.
        assert_eq!(a.check_user(&c, 2, "d", t), Verdict::Ok);
        // After the window passes, it's fine again.
        let later = t + Duration::from_secs(6);
        assert_eq!(a.check_user(&c, 1, "e", later), Verdict::Ok);
        // Three strikes within a minute start a cooldown (one strike so far).
        assert_eq!(a.check_user(&c, 1, "f", later), Verdict::Ok);
        assert_eq!(a.check_user(&c, 1, "g", later), Verdict::Ok);
        assert!(matches!(
            a.check_user(&c, 1, "h", later),
            Verdict::TooFast(_)
        ));
        assert!(matches!(
            a.check_user(&c, 1, "y", later),
            Verdict::Cooldown { fresh: true, .. }
        ));
        assert!(matches!(
            a.check_user(&c, 1, "z", later + Duration::from_secs(10)),
            Verdict::Cooldown { fresh: false, .. }
        ));
        assert_eq!(
            a.check_user(&c, 1, "z", later + Duration::from_secs(31)),
            Verdict::Ok
        );
    }

    #[test]
    fn repeats() {
        let a = AntiSpam::new();
        let c = AntiSpamConfig {
            messages_per_window: 100,
            ..cfg()
        };
        let t = Instant::now();
        assert_eq!(a.check_user(&c, 1, "buy  NOW", t), Verdict::Ok);
        assert_eq!(a.check_user(&c, 1, "buy now", t), Verdict::Ok);
        assert_eq!(a.check_user(&c, 1, "Buy now", t), Verdict::Repeat);
        assert_eq!(a.check_user(&c, 1, "something else", t), Verdict::Ok);
    }

    #[test]
    fn channel_burst_turns_on_slowmode() {
        let a = AntiSpam::new();
        let c = cfg();
        let t = Instant::now();
        for _ in 0..3 {
            assert!(!a.note_channel(&c, 9, t).1);
        }
        let (until, started) = a.note_channel(&c, 9, t);
        assert!(started && until.is_some());
        assert!(a.auto_slowmode(9, t + Duration::from_secs(60)).is_some());
        assert!(a
            .auto_slowmode(9, t + Duration::from_secs(c.auto_slowmode_minutes * 60 + 1))
            .is_none());
        assert!(a.auto_slowmode(10, t).is_none());
    }
}
