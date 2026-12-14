//! AutoMod: per-server rules checked on every message before it's saved.
//!
//! Rule kinds:
//! - `keyword`: words or phrases, with `*` wildcards (`*bad`, `bad*`, `*bad*`) and an allow list
//! - `regex`: up to 10 custom patterns
//! - `mention_spam`: too many mentions in one message
//! - `links`: blocked domains, an allow-list-only mode, and invite links to other servers
//! - `spam`: the same message repeated, or a flood of messages in a short time
//!
//! Actions (any combination): block the message, alert moderators in the alert channel, and time
//! the author out. People with Manage Server or Administrator are never checked.

use crate::audit;
use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::models::{self, channel_type};
use crate::perms;
use crate::routes::id;
use crate::routes::servers::member_perms;
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::Json;
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::OnceLock;

pub const KINDS: [&str; 5] = ["keyword", "regex", "mention_spam", "links", "spam"];
const MAX_RULES: i64 = 25;
/// Discord's AUTO_MODERATION_ACTION message type, used for alerts.
pub const ALERT_MESSAGE_TYPE: u8 = 24;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Actions {
    #[serde(default)]
    pub block: bool,
    #[serde(default)]
    pub alert: bool,
    /// 0 for no timeout. At most 28 days.
    #[serde(default)]
    pub timeout_seconds: u64,
    /// Shown to the author when their message is blocked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Config {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allow: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub patterns: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mention_limit: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub block_all_links: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocked_domains: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_domains: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub block_invites: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_duplicates: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_messages: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_seconds: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Rule {
    #[serde(with = "crate::ids::as_string")]
    pub id: u64,
    #[serde(with = "crate::ids::as_string")]
    pub server_id: u64,
    pub name: String,
    pub enabled: bool,
    pub kind: String,
    pub config: Config,
    pub actions: Actions,
    pub exempt_roles: Vec<String>,
    pub exempt_channels: Vec<String>,
    #[serde(with = "crate::ids::as_string")]
    pub creator_id: u64,
}

type Row = (
    u64,
    u64,
    String,
    bool,
    String,
    String,
    String,
    String,
    String,
    u64,
);

fn from_row(r: Row) -> Rule {
    Rule {
        id: r.0,
        server_id: r.1,
        name: r.2,
        enabled: r.3,
        kind: r.4,
        config: serde_json::from_str(&r.5).unwrap_or_default(),
        actions: serde_json::from_str(&r.6).unwrap_or_default(),
        exempt_roles: serde_json::from_str(&r.7).unwrap_or_default(),
        exempt_channels: serde_json::from_str(&r.8).unwrap_or_default(),
        creator_id: r.9,
    }
}

const COLS: &str = "id, server_id, name, enabled, kind, config, actions, exempt_roles, exempt_channels, creator_id";

pub async fn load_rules(state: &AppState, server_id: u64) -> ApiResult<Vec<Rule>> {
    let rows: Vec<Row> = sqlx::query_as(&format!(
        "SELECT {COLS} FROM automod_rules WHERE server_id = ? ORDER BY id"
    ))
    .bind(server_id)
    .fetch_all(&state.db)
    .await?;
    Ok(rows.into_iter().map(from_row).collect())
}

// ---------- Matching (pure, unit-tested) ----------

fn compile(pattern: &str) -> Result<Regex, regex::Error> {
    RegexBuilder::new(pattern)
        .case_insensitive(true)
        .size_limit(1 << 20)
        .dfa_size_limit(1 << 20)
        .build()
}

/// Turn a keyword with optional `*` wildcards into a regex. Without a wildcard on a side, the
/// keyword has to end at a word boundary on that side.
pub fn keyword_regex(k: &str) -> Option<Regex> {
    let k = k.trim();
    let (start_wild, rest) = match k.strip_prefix('*') {
        Some(r) => (true, r),
        None => (false, k),
    };
    let (end_wild, core) = match rest.strip_suffix('*') {
        Some(r) => (true, r),
        None => (false, rest),
    };
    if core.trim().is_empty() {
        return None;
    }
    let esc = regex::escape(core);
    let pat = format!(
        "{}{}{}",
        if start_wild { "" } else { r"(?:^|\W)" },
        esc,
        if end_wild { "" } else { r"(?:$|\W)" }
    );
    compile(&pat).ok()
}

/// Lowercase and fold common look-alike tricks so "b.a.d" and "BAD" still match "bad".
fn normalize(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            '0' => 'o',
            '1' => 'i',
            '3' => 'e',
            '4' | '@' => 'a',
            '5' | '$' => 's',
            '7' => 't',
            _ => c,
        })
        .collect()
}

fn keyword_hit(cfg: &Config, content: &str) -> Option<String> {
    let variants = [content.to_lowercase(), normalize(content)];
    for k in &cfg.keywords {
        let Some(re) = keyword_regex(k) else { continue };
        for text in &variants {
            if let Some(m) = re.find(text) {
                // The whole word the match sits in, for the allow list ("class" vs "*ass*").
                let start = text[..m.start()]
                    .rfind(|c: char| !c.is_alphanumeric())
                    .map(|i| i + 1)
                    .unwrap_or(0);
                let end = text[m.end()..]
                    .find(|c: char| !c.is_alphanumeric())
                    .map(|i| m.end() + i)
                    .unwrap_or(text.len());
                let hit = text[start.min(m.start())..end.max(m.end())]
                    .trim_matches(|c: char| !c.is_alphanumeric());
                let allowed = cfg.allow.iter().any(|a| a.trim().eq_ignore_ascii_case(hit));
                if !allowed {
                    return Some(k.clone());
                }
            }
        }
    }
    None
}

fn regex_hit(cfg: &Config, content: &str) -> Option<String> {
    cfg.patterns
        .iter()
        .find(|p| compile(p).map(|re| re.is_match(content)).unwrap_or(false))
        .cloned()
}

pub fn count_mentions(content: &str) -> u32 {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"<@[!&]?\d+>|@everyone|@here").unwrap());
    let mut seen: Vec<&str> = re.find_iter(content).map(|m| m.as_str()).collect();
    seen.sort_unstable();
    seen.dedup();
    seen.len() as u32
}

fn hosts(content: &str) -> Vec<String> {
    crate::embeds::find_all_urls(content)
        .into_iter()
        .filter_map(|u| {
            u.host_str()
                .map(|h| h.trim_start_matches("www.").to_lowercase())
        })
        .collect()
}

fn domain_matches(host: &str, domain: &str) -> bool {
    let d = domain
        .trim()
        .trim_start_matches("*.")
        .trim_start_matches("www.")
        .to_lowercase();
    !d.is_empty() && (host == d || host.ends_with(&format!(".{d}")))
}

fn link_hit(cfg: &Config, content: &str) -> Option<String> {
    if cfg.block_invites {
        static RE: OnceLock<Regex> = OnceLock::new();
        let re = RE.get_or_init(|| {
            Regex::new(r"(?i)(discord\.gg/|discord(?:app)?\.com/invite/|/invite/[A-Za-z0-9]{4,})")
                .unwrap()
        });
        if let Some(m) = re.find(content) {
            return Some(m.as_str().to_owned());
        }
    }
    for host in hosts(content) {
        if cfg.blocked_domains.iter().any(|d| domain_matches(&host, d)) {
            return Some(host);
        }
        if cfg.block_all_links && !cfg.allowed_domains.iter().any(|d| domain_matches(&host, d)) {
            return Some(host);
        }
    }
    None
}

/// Check a message against one rule's content conditions (everything except `spam`, which needs
/// history). Returns what matched.
pub fn content_hit(kind: &str, cfg: &Config, content: &str) -> Option<String> {
    match kind {
        "keyword" => keyword_hit(cfg, content),
        "regex" => regex_hit(cfg, content),
        "mention_spam" => {
            let n = count_mentions(content);
            (n > cfg.mention_limit.unwrap_or(5)).then(|| format!("{n} mentions"))
        }
        "links" => link_hit(cfg, content),
        _ => None,
    }
}

pub fn validate(kind: &str, cfg: &Config, actions: &Actions) -> ApiResult<()> {
    if !KINDS.contains(&kind) {
        return Err(ApiError::bad("Unknown AutoMod rule type."));
    }
    if !actions.block && !actions.alert && actions.timeout_seconds == 0 {
        return Err(ApiError::bad(
            "Pick at least one action: block, alert, or timeout.",
        ));
    }
    if actions.timeout_seconds > 28 * 86400 {
        return Err(ApiError::bad("Timeouts can be up to 28 days."));
    }
    match kind {
        "keyword" => {
            if cfg.keywords.is_empty() || cfg.keywords.len() > 1000 {
                return Err(ApiError::bad("Add between 1 and 1000 keywords."));
            }
            if cfg.keywords.iter().any(|k| k.chars().count() > 60) {
                return Err(ApiError::bad("Keywords can be up to 60 characters."));
            }
        }
        "regex" => {
            if cfg.patterns.is_empty() || cfg.patterns.len() > 10 {
                return Err(ApiError::bad("Add between 1 and 10 patterns."));
            }
            for p in &cfg.patterns {
                if p.chars().count() > 260 {
                    return Err(ApiError::bad("Patterns can be up to 260 characters."));
                }
                compile(p).map_err(|e| ApiError::bad(format!("That pattern doesn't work: {e}")))?;
            }
        }
        "mention_spam" => {
            if !matches!(cfg.mention_limit, Some(1..=50)) {
                return Err(ApiError::bad("Set a mention limit between 1 and 50."));
            }
        }
        "links" => {
            if !cfg.block_all_links && !cfg.block_invites && cfg.blocked_domains.is_empty() {
                return Err(ApiError::bad(
                    "Block all links, block invites, or list domains to block.",
                ));
            }
        }
        "spam" => {}
        _ => unreachable!(),
    }
    Ok(())
}

// ---------- Enforcement ----------

async fn spam_hit(
    state: &AppState,
    cfg: &Config,
    server_id: u64,
    user_id: u64,
    content: &str,
) -> ApiResult<Option<String>> {
    let window = cfg.window_seconds.unwrap_or(30).clamp(5, 600);
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT m.content FROM messages m JOIN channels c ON c.id = m.channel_id \
         WHERE c.server_id = ? AND m.author_id = ? AND m.created_at > (CURRENT_TIMESTAMP(3) - INTERVAL ? SECOND) \
         ORDER BY m.id DESC LIMIT 100",
    )
    .bind(server_id)
    .bind(user_id)
    .bind(window)
    .fetch_all(&state.db)
    .await?;
    let dupes = rows
        .iter()
        .filter(|(c,)| !content.trim().is_empty() && c.trim() == content.trim())
        .count() as u32;
    if dupes + 1 >= cfg.max_duplicates.unwrap_or(3).max(2) {
        return Ok(Some(format!("same message {} times", dupes + 1)));
    }
    if rows.len() as u32 + 1 > cfg.max_messages.unwrap_or(10).max(2) {
        return Ok(Some(format!("{} messages in {window}s", rows.len() + 1)));
    }
    Ok(None)
}

/// Check a message about to be sent or edited. Runs alerts and timeouts, and returns an error if
/// any matching rule blocks it.
pub async fn check(
    state: &AppState,
    ch: &models::Channel,
    user_id: u64,
    content: &str,
) -> ApiResult<()> {
    let Some(server_id) = ch.server_id else {
        return Ok(());
    };
    // Apps someone added to their own account post in servers they aren't members of: AutoMod
    // still applies to them, with no permissions.
    let p = member_perms(state, server_id, user_id).await.unwrap_or(0);
    if p & (perms::MANAGE_SERVER | perms::ADMINISTRATOR) != 0 {
        return Ok(());
    }
    let rules = load_rules(state, server_id).await?;
    if rules.iter().all(|r| !r.enabled) {
        return Ok(());
    }
    let member = models::load_member(&state.db, server_id, user_id).await?;
    let my_roles = member.map(|m| m.roles).unwrap_or_default();
    let mut blocked: Option<String> = None;
    for rule in rules.iter().filter(|r| r.enabled) {
        if rule.exempt_channels.contains(&ch.id.to_string())
            || ch
                .parent_id
                .is_some_and(|p| rule.exempt_channels.contains(&p.to_string()))
            || rule.exempt_roles.iter().any(|r| my_roles.contains(r))
        {
            continue;
        }
        let hit = if rule.kind == "spam" {
            spam_hit(state, &rule.config, server_id, user_id, content).await?
        } else {
            content_hit(&rule.kind, &rule.config, content)
        };
        let Some(hit) = hit else { continue };
        let a = &rule.actions;
        let details = json!({ "rule_id": rule.id.to_string(), "rule_name": rule.name, "channel_id": ch.id.to_string(), "matched": hit });
        if a.alert {
            alert(state, server_id, user_id, content, details.clone()).await;
        }
        if a.timeout_seconds > 0 {
            let until = chrono::Utc::now() + chrono::Duration::seconds(a.timeout_seconds as i64);
            let _ =
                crate::routes::moderation::apply_timeout(state, server_id, user_id, Some(until))
                    .await;
            audit::log(
                state,
                server_id,
                None,
                "automod_timeout",
                Some(user_id),
                Some(&rule.name),
                details.clone(),
            )
            .await;
        }
        if a.block {
            audit::log(
                state,
                server_id,
                None,
                "automod_block",
                Some(user_id),
                Some(&rule.name),
                details,
            )
            .await;
            if blocked.is_none() {
                blocked = Some(
                    a.message
                        .clone()
                        .filter(|m| !m.trim().is_empty())
                        .unwrap_or_else(|| {
                            format!("AutoMod blocked your message (rule: {}).", rule.name)
                        }),
                );
            }
        } else if a.alert {
            audit::log(
                state,
                server_id,
                None,
                "automod_alert",
                Some(user_id),
                Some(&rule.name),
                details,
            )
            .await;
        }
    }
    match blocked {
        Some(msg) => Err(ApiError::forbidden(msg)),
        None => Ok(()),
    }
}

/// Post a safety alert into the server's alert channel, if it has one. Alerts are messages of a
/// special type, authored by the person the alert is about, like Discord's AutoMod alerts.
pub async fn alert(
    state: &AppState,
    server_id: u64,
    about_user: u64,
    content: &str,
    details: Value,
) {
    let channel: Option<(Option<u64>,)> =
        sqlx::query_as("SELECT alert_channel_id FROM servers WHERE id = ?")
            .bind(server_id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten();
    let Some((Some(cid),)) = channel else { return };
    let Ok(Some(ch)) = models::load_channel(&state.db, cid).await else {
        return;
    };
    if ch.server_id != Some(server_id) || ch.kind != channel_type::TEXT {
        return;
    }
    let mid = state.id();
    let content: String = content.chars().take(2000).collect();
    let embeds =
        json!([{ "type": "automod", "url": "", "description": details.to_string() }]).to_string();
    let ok = sqlx::query(
        "INSERT INTO messages (id, channel_id, author_id, content, type, embeds) VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(mid)
    .bind(cid)
    .bind(about_user)
    .bind(&content)
    .bind(ALERT_MESSAGE_TYPE)
    .bind(&embeds)
    .execute(&state.db)
    .await
    .is_ok();
    if !ok {
        return;
    }
    if let Ok(Some(mut msg)) = models::load_message(state, cid, mid, about_user).await {
        msg.server_id = Some(server_id.to_string());
        let mut v = serde_json::to_value(&msg).unwrap();
        v["automod"] = details;
        if let Ok(t) = crate::routes::channels::target_for(state, &ch).await {
            state.gateway.dispatch(t, "MESSAGE_CREATE", v);
        }
    }
}

// ---------- Routes ----------

#[derive(Deserialize)]
pub struct RuleBody {
    name: Option<String>,
    enabled: Option<bool>,
    kind: Option<String>,
    config: Option<Config>,
    actions: Option<Actions>,
    exempt_roles: Option<Vec<String>>,
    exempt_channels: Option<Vec<String>>,
}

async fn require_manage(state: &AppState, user: &AuthUser, server_id: &str) -> ApiResult<u64> {
    let sid = id(server_id)?;
    perms::require(
        member_perms(state, sid, user.id).await?,
        perms::MANAGE_SERVER,
        "manage AutoMod",
    )?;
    Ok(sid)
}

fn clean_ids(list: Vec<String>) -> ApiResult<Vec<String>> {
    list.iter()
        .take(50)
        .map(|s| id(s).map(|v| v.to_string()))
        .collect()
}

pub async fn list(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
) -> ApiResult<Json<Vec<Rule>>> {
    let sid = require_manage(&state, &user, &server_id).await?;
    Ok(Json(load_rules(&state, sid).await?))
}

pub async fn create(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
    Json(b): Json<RuleBody>,
) -> ApiResult<Json<Rule>> {
    let sid = require_manage(&state, &user, &server_id).await?;
    let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM automod_rules WHERE server_id = ?")
        .bind(sid)
        .fetch_one(&state.db)
        .await?;
    if n >= MAX_RULES {
        return Err(ApiError::bad(format!(
            "A server can have up to {MAX_RULES} AutoMod rules."
        )));
    }
    let name: String = b
        .name
        .unwrap_or_default()
        .trim()
        .chars()
        .take(100)
        .collect();
    if name.is_empty() {
        return Err(ApiError::bad("Give the rule a name."));
    }
    let kind = b.kind.unwrap_or_default();
    let config = b.config.unwrap_or_default();
    let actions = b.actions.unwrap_or(Actions {
        block: true,
        ..Default::default()
    });
    validate(&kind, &config, &actions)?;
    let rid = state.id();
    sqlx::query(
        "INSERT INTO automod_rules (id, server_id, name, enabled, kind, config, actions, exempt_roles, exempt_channels, creator_id) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(rid)
    .bind(sid)
    .bind(&name)
    .bind(b.enabled.unwrap_or(true))
    .bind(&kind)
    .bind(serde_json::to_string(&config).unwrap())
    .bind(serde_json::to_string(&actions).unwrap())
    .bind(serde_json::to_string(&clean_ids(b.exempt_roles.unwrap_or_default())?).unwrap())
    .bind(serde_json::to_string(&clean_ids(b.exempt_channels.unwrap_or_default())?).unwrap())
    .bind(user.id)
    .execute(&state.db)
    .await?;
    audit::log(
        &state,
        sid,
        Some(user.id),
        "automod_rule_create",
        None,
        None,
        json!({ "rule_id": rid.to_string(), "name": name, "kind": kind }),
    )
    .await;
    let rule = load_rules(&state, sid)
        .await?
        .into_iter()
        .find(|r| r.id == rid)
        .unwrap();
    Ok(Json(rule))
}

pub async fn update(
    State(state): State<AppState>,
    user: AuthUser,
    Path((server_id, rule_id)): Path<(String, String)>,
    Json(b): Json<RuleBody>,
) -> ApiResult<Json<Rule>> {
    let sid = require_manage(&state, &user, &server_id).await?;
    let rid = id(&rule_id)?;
    let mut rule = load_rules(&state, sid)
        .await?
        .into_iter()
        .find(|r| r.id == rid)
        .ok_or(ApiError::NotFound("AutoMod rule"))?;
    if let Some(n) = b.name {
        let n: String = n.trim().chars().take(100).collect();
        if !n.is_empty() {
            rule.name = n;
        }
    }
    if let Some(e) = b.enabled {
        rule.enabled = e;
    }
    if let Some(c) = b.config {
        rule.config = c;
    }
    if let Some(a) = b.actions {
        rule.actions = a;
    }
    if let Some(r) = b.exempt_roles {
        rule.exempt_roles = clean_ids(r)?;
    }
    if let Some(c) = b.exempt_channels {
        rule.exempt_channels = clean_ids(c)?;
    }
    validate(&rule.kind, &rule.config, &rule.actions)?;
    sqlx::query(
        "UPDATE automod_rules SET name = ?, enabled = ?, config = ?, actions = ?, exempt_roles = ?, exempt_channels = ? WHERE id = ?",
    )
    .bind(&rule.name)
    .bind(rule.enabled)
    .bind(serde_json::to_string(&rule.config).unwrap())
    .bind(serde_json::to_string(&rule.actions).unwrap())
    .bind(serde_json::to_string(&rule.exempt_roles).unwrap())
    .bind(serde_json::to_string(&rule.exempt_channels).unwrap())
    .bind(rid)
    .execute(&state.db)
    .await?;
    audit::log(
        &state,
        sid,
        Some(user.id),
        "automod_rule_update",
        None,
        None,
        json!({ "rule_id": rid.to_string(), "name": rule.name, "enabled": rule.enabled }),
    )
    .await;
    Ok(Json(rule))
}

pub async fn remove(
    State(state): State<AppState>,
    user: AuthUser,
    Path((server_id, rule_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let sid = require_manage(&state, &user, &server_id).await?;
    let rid = id(&rule_id)?;
    let name: Option<(String,)> =
        sqlx::query_as("SELECT name FROM automod_rules WHERE id = ? AND server_id = ?")
            .bind(rid)
            .bind(sid)
            .fetch_optional(&state.db)
            .await?;
    let (name,) = name.ok_or(ApiError::NotFound("AutoMod rule"))?;
    sqlx::query("DELETE FROM automod_rules WHERE id = ?")
        .bind(rid)
        .execute(&state.db)
        .await?;
    audit::log(
        &state,
        sid,
        Some(user.id),
        "automod_rule_delete",
        None,
        None,
        json!({ "rule_id": rid.to_string(), "name": name }),
    )
    .await;
    Ok(Json(json!({ "ok": true })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kw(words: &[&str]) -> Config {
        Config {
            keywords: words.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn keywords_match_whole_words() {
        let c = kw(&["darn"]);
        assert!(content_hit("keyword", &c, "well DARN it").is_some());
        assert!(content_hit("keyword", &c, "darn").is_some());
        assert!(content_hit("keyword", &c, "darnation").is_none());
        assert!(
            content_hit("keyword", &c, "d4rn!").is_some(),
            "look-alike characters"
        );
    }

    #[test]
    fn keyword_wildcards_and_allow_list() {
        let c = kw(&["heck*"]);
        assert!(content_hit("keyword", &c, "heckin cute").is_some());
        let c = kw(&["*ass*"]);
        let mut c2 = c.clone();
        c2.allow = vec!["class".into()];
        assert!(content_hit("keyword", &c, "first class").is_some());
        assert!(content_hit("keyword", &c2, "first class").is_none());
    }

    #[test]
    fn mention_spam() {
        let c = Config {
            mention_limit: Some(3),
            ..Default::default()
        };
        assert!(content_hit("mention_spam", &c, "<@1> <@2> <@3>").is_none());
        assert!(content_hit("mention_spam", &c, "<@1> <@2> <@3> <@&4>").is_some());
        // The same mention repeated counts once.
        assert!(content_hit("mention_spam", &c, "<@1> <@1> <@1> <@1>").is_none());
    }

    #[test]
    fn links() {
        let c = Config {
            blocked_domains: vec!["evil.example".into()],
            ..Default::default()
        };
        assert!(content_hit("links", &c, "see https://login.evil.example/x").is_some());
        assert!(content_hit("links", &c, "see https://good.example/x").is_none());
        let c = Config {
            block_all_links: true,
            allowed_domains: vec!["github.com".into()],
            ..Default::default()
        };
        assert!(content_hit("links", &c, "https://github.com/a/b").is_none());
        assert!(content_hit("links", &c, "https://gist.github.com/a").is_none());
        assert!(content_hit("links", &c, "https://elsewhere.net").is_some());
        let c = Config {
            block_invites: true,
            ..Default::default()
        };
        assert!(content_hit("links", &c, "join discord.gg/abc").is_some());
    }

    #[test]
    fn regex_rules_and_validation() {
        let c = Config {
            patterns: vec![r"\bfree\s+nitro\b".into()],
            ..Default::default()
        };
        assert!(content_hit("regex", &c, "FREE   nitro here").is_some());
        let block = Actions {
            block: true,
            ..Default::default()
        };
        assert!(validate("regex", &c, &block).is_ok());
        let bad = Config {
            patterns: vec!["(".into()],
            ..Default::default()
        };
        assert!(validate("regex", &bad, &block).is_err());
        assert!(
            validate("regex", &c, &Actions::default()).is_err(),
            "needs an action"
        );
        assert!(validate("nope", &c, &block).is_err());
    }
}
