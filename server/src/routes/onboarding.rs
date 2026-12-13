//! Server onboarding: questions new members answer to pick up roles, plus requirements they must
//! meet (account age, an avatar, 2FA) before they can talk.

use super::community::member_changed;
use super::id;
use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::gateway::Target;
use crate::models::{self, Server};
use crate::perms;
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::Json;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

pub const MAX_PROMPTS: usize = 15;
pub const MAX_OPTIONS: usize = 12;

#[derive(Deserialize, Serialize, Default, Clone)]
pub struct Onboarding {
    pub enabled: bool,
    #[serde(default)]
    pub requirements: Requirements,
    #[serde(default)]
    pub prompts: Vec<Prompt>,
    /// Where new members land once they finish.
    #[serde(default)]
    pub default_channel_id: Option<String>,
}

#[derive(Deserialize, Serialize, Default, Clone)]
pub struct Requirements {
    /// The account must be at least this many days old.
    #[serde(default)]
    pub account_age_days: u32,
    #[serde(default)]
    pub require_avatar: bool,
    #[serde(default)]
    pub require_2fa: bool,
}

#[derive(Deserialize, Serialize, Clone)]
pub struct Prompt {
    #[serde(default)]
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub single_select: bool,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub options: Vec<PromptOption>,
}

#[derive(Deserialize, Serialize, Clone)]
pub struct PromptOption {
    #[serde(default)]
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub emoji: Option<String>,
    #[serde(default)]
    pub role_ids: Vec<String>,
}

pub fn parse(s: &Server) -> Onboarding {
    s.onboarding
        .as_deref()
        .and_then(|t| serde_json::from_str(t).ok())
        .unwrap_or_default()
}

/// New members must finish onboarding before they can talk.
pub fn onboarding_on(s: &Server) -> bool {
    parse(s).enabled
}

fn clip(s: &str, max: usize) -> String {
    s.trim().chars().take(max).collect()
}

fn opt_clip(s: Option<String>, max: usize) -> Option<String> {
    s.map(|t| clip(&t, max)).filter(|t| !t.is_empty())
}

/// PUT /servers/{id}/onboarding
pub async fn update(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
    Json(body): Json<Onboarding>,
) -> ApiResult<Json<Value>> {
    let sid = id(&server_id)?;
    let p = perms::server_perms(&state.db, sid, user.id)
        .await?
        .ok_or(ApiError::NotFound("Server"))?;
    perms::require(p, perms::MANAGE_SERVER | perms::MANAGE_ROLES, "change onboarding")?;
    let before = models::load_server(&state.db, sid)
        .await?
        .ok_or(ApiError::NotFound("Server"))?;
    let was_on = onboarding_on(&before);

    if body.prompts.len() > MAX_PROMPTS {
        return Err(ApiError::bad(format!("Onboarding can have up to {MAX_PROMPTS} questions.")));
    }
    if body.requirements.account_age_days > 365 {
        return Err(ApiError::bad("Account age can be at most 365 days."));
    }
    let roles: HashMap<u64, models::Role> = models::load_roles(&state.db, sid)
        .await?
        .into_iter()
        .map(|r| (r.id, r))
        .collect();
    let mut prompts = Vec::with_capacity(body.prompts.len());
    for pr in body.prompts {
        let title = clip(&pr.title, 100);
        if title.is_empty() {
            return Err(ApiError::bad("Every question needs a title."));
        }
        if pr.options.is_empty() || pr.options.len() > MAX_OPTIONS {
            return Err(ApiError::bad(format!(
                "Each question needs 1 to {MAX_OPTIONS} answers."
            )));
        }
        let mut options = Vec::with_capacity(pr.options.len());
        for o in pr.options {
            let otitle = clip(&o.title, 50);
            if otitle.is_empty() {
                return Err(ApiError::bad("Every answer needs a title."));
            }
            let mut role_ids = Vec::new();
            for raw in o.role_ids {
                let rid = id(&raw)?;
                let Some(role) = roles.get(&rid) else {
                    return Err(ApiError::bad("One of those roles no longer exists."));
                };
                if rid == sid {
                    return Err(ApiError::bad("Everyone already has @everyone."));
                }
                if role.permissions & (perms::ELEVATED | perms::ADMINISTRATOR) != 0 {
                    return Err(ApiError::bad(format!(
                        "{} has moderator permissions, so onboarding can't hand it out.",
                        role.name
                    )));
                }
                if !role_ids.contains(&rid.to_string()) {
                    role_ids.push(rid.to_string());
                }
            }
            options.push(PromptOption {
                id: if o.id.is_empty() { state.id().to_string() } else { clip(&o.id, 24) },
                title: otitle,
                description: opt_clip(o.description, 100),
                emoji: opt_clip(o.emoji, 64),
                role_ids,
            });
        }
        prompts.push(Prompt {
            id: if pr.id.is_empty() { state.id().to_string() } else { clip(&pr.id, 24) },
            title,
            single_select: pr.single_select,
            required: pr.required,
            options,
        });
    }
    let default_channel_id = match body.default_channel_id.as_deref().unwrap_or("") {
        "" => None,
        raw => {
            let cid = id(raw)?;
            let ok = models::load_channel(&state.db, cid)
                .await?
                .is_some_and(|c| c.server_id == Some(sid));
            if !ok {
                return Err(ApiError::bad("Pick a channel in this server to land in."));
            }
            Some(cid.to_string())
        }
    };
    let cfg = Onboarding {
        enabled: body.enabled,
        requirements: body.requirements,
        prompts,
        default_channel_id,
    };
    let text = serde_json::to_string(&cfg).map_err(|e| ApiError::Internal(e.into()))?;
    sqlx::query("UPDATE servers SET onboarding = ? WHERE id = ?")
        .bind(&text)
        .bind(sid)
        .execute(&state.db)
        .await?;

    // Turned off: anyone stuck in onboarding gets in (if they've also accepted the rules).
    if was_on && !cfg.enabled {
        let waiting: Vec<(u64,)> = sqlx::query_as(
            "SELECT user_id FROM members WHERE server_id = ? AND NOT onboarded",
        )
        .bind(sid)
        .fetch_all(&state.db)
        .await?;
        sqlx::query(
            "UPDATE members SET onboarded = TRUE, pending = NOT rules_accepted WHERE server_id = ?",
        )
        .bind(sid)
        .execute(&state.db)
        .await?;
        for (uid,) in waiting {
            member_changed(&state, sid, uid).await;
        }
    }

    if let Some(s) = models::load_server(&state.db, sid).await? {
        state
            .gateway
            .dispatch(Target::Server(sid), "SERVER_UPDATE", &s);
    }
    crate::audit::log(
        &state,
        sid,
        Some(user.id),
        "onboarding_update",
        None,
        None,
        json!({ "enabled": cfg.enabled, "questions": cfg.prompts.len() }),
    )
    .await;
    Ok(Json(serde_json::to_value(&cfg).unwrap_or(Value::Null)))
}

#[derive(Serialize)]
struct Check {
    key: &'static str,
    met: bool,
    /// For account age: the number of days required.
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<u32>,
}

/// Which requirements `uid` meets.
async fn checks(state: &AppState, req: &Requirements, uid: u64) -> ApiResult<Vec<Check>> {
    let (created, avatar, totp): (chrono::DateTime<Utc>, Option<String>, bool) =
        sqlx::query_as("SELECT created_at, avatar_url, totp_enabled FROM users WHERE id = ?")
            .bind(uid)
            .fetch_one(&state.db)
            .await?;
    let mut out = Vec::new();
    if req.account_age_days > 0 {
        let age = Utc::now() - created;
        out.push(Check {
            key: "account_age",
            met: age.num_days() >= req.account_age_days as i64,
            value: Some(req.account_age_days),
        });
    }
    if req.require_avatar {
        out.push(Check {
            key: "avatar",
            met: avatar.is_some_and(|a| !a.is_empty()),
            value: None,
        });
    }
    if req.require_2fa {
        out.push(Check {
            key: "mfa",
            met: totp,
            value: None,
        });
    }
    Ok(out)
}

fn stored_answers(raw: Option<String>) -> HashMap<String, Vec<String>> {
    raw.and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// GET /servers/{id}/onboarding/@me: the questions, my answers, and which requirements I meet.
pub async fn mine(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
) -> ApiResult<Json<Value>> {
    let sid = id(&server_id)?;
    let server = models::load_server(&state.db, sid)
        .await?
        .ok_or(ApiError::NotFound("Server"))?;
    let row: Option<(bool, bool, Option<String>)> = sqlx::query_as(
        "SELECT onboarded, rules_accepted, onboarding_answers FROM members WHERE server_id = ? AND user_id = ?",
    )
    .bind(sid)
    .bind(user.id)
    .fetch_optional(&state.db)
    .await?;
    let Some((onboarded, rules_accepted, answers)) = row else {
        return Err(ApiError::NotFound("Server"));
    };
    let cfg = parse(&server);
    let requirements = checks(&state, &cfg.requirements, user.id).await?;
    Ok(Json(json!({
        "onboarding": cfg,
        "onboarded": onboarded,
        "rules_accepted": rules_accepted,
        "answers": stored_answers(answers),
        "requirements": requirements,
    })))
}

#[derive(Deserialize)]
pub struct Complete {
    #[serde(default)]
    answers: HashMap<String, Vec<String>>,
}

/// PUT /servers/{id}/members/@me/onboarding: answer the questions (first time, or again later
/// from "Channels & Roles"). Gives and takes onboarding roles to match the answers.
pub async fn complete(
    State(state): State<AppState>,
    user: AuthUser,
    Path(server_id): Path<String>,
    Json(body): Json<Complete>,
) -> ApiResult<Json<Value>> {
    let sid = id(&server_id)?;
    let server = models::load_server(&state.db, sid)
        .await?
        .ok_or(ApiError::NotFound("Server"))?;
    let onboarded: Option<(bool,)> =
        sqlx::query_as("SELECT onboarded FROM members WHERE server_id = ? AND user_id = ?")
            .bind(sid)
            .bind(user.id)
            .fetch_optional(&state.db)
            .await?;
    let Some((onboarded,)) = onboarded else {
        return Err(ApiError::NotFound("Server"));
    };
    let cfg = parse(&server);
    if !cfg.enabled && cfg.prompts.is_empty() {
        return Err(ApiError::bad("This server doesn't use onboarding."));
    }

    // Requirements only gate getting in, not changing answers later.
    if !onboarded {
        let unmet: Vec<&str> = checks(&state, &cfg.requirements, user.id)
            .await?
            .into_iter()
            .filter(|c| !c.met)
            .map(|c| match c.key {
                "account_age" => "your account isn't old enough yet",
                "avatar" => "you need a profile picture",
                _ => "you need two-factor authentication on",
            })
            .collect();
        if !unmet.is_empty() {
            return Err(ApiError::Forbidden(format!(
                "You can't join in yet: {}.",
                unmet.join(", ")
            )));
        }
    }

    let mut clean: HashMap<String, Vec<String>> = HashMap::new();
    let mut wanted: HashSet<u64> = HashSet::new();
    let mut all_roles: HashSet<u64> = HashSet::new();
    for pr in &cfg.prompts {
        for o in &pr.options {
            all_roles.extend(o.role_ids.iter().filter_map(|r| crate::ids::parse(r)));
        }
        let picked: Vec<String> = body
            .answers
            .get(&pr.id)
            .map(|v| {
                let mut seen = Vec::new();
                for a in v {
                    if pr.options.iter().any(|o| &o.id == a) && !seen.contains(a) {
                        seen.push(a.clone());
                    }
                }
                seen
            })
            .unwrap_or_default();
        if pr.required && picked.is_empty() {
            return Err(ApiError::bad(format!("Answer \"{}\" to continue.", pr.title)));
        }
        if pr.single_select && picked.len() > 1 {
            return Err(ApiError::bad(format!("Pick just one answer for \"{}\".", pr.title)));
        }
        for o in pr.options.iter().filter(|o| picked.contains(&o.id)) {
            wanted.extend(o.role_ids.iter().filter_map(|r| crate::ids::parse(r)));
        }
        if !picked.is_empty() {
            clean.insert(pr.id.clone(), picked);
        }
    }

    // Only roles that still exist and are still safe to hand out.
    let roles: HashMap<u64, u64> = models::load_roles(&state.db, sid)
        .await?
        .into_iter()
        .map(|r| (r.id, r.permissions))
        .collect();
    let safe = |r: &u64| {
        *r != sid
            && roles
                .get(r)
                .is_some_and(|p| p & (perms::ELEVATED | perms::ADMINISTRATOR) == 0)
    };
    let mut tx = state.db.begin().await?;
    for rid in all_roles.iter().filter(|r| safe(r) && !wanted.contains(r)) {
        sqlx::query("DELETE FROM member_roles WHERE server_id = ? AND user_id = ? AND role_id = ?")
            .bind(sid)
            .bind(user.id)
            .bind(rid)
            .execute(&mut *tx)
            .await?;
    }
    for rid in wanted.iter().filter(|r| safe(r)) {
        sqlx::query("INSERT IGNORE INTO member_roles (server_id, user_id, role_id) VALUES (?, ?, ?)")
            .bind(sid)
            .bind(user.id)
            .bind(rid)
            .execute(&mut *tx)
            .await?;
    }
    let answers = serde_json::to_string(&clean).map_err(|e| ApiError::Internal(e.into()))?;
    sqlx::query(
        "UPDATE members SET onboarding_answers = ?, onboarded = TRUE, pending = NOT rules_accepted \
         WHERE server_id = ? AND user_id = ?",
    )
    .bind(&answers)
    .bind(sid)
    .bind(user.id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    member_changed(&state, sid, user.id).await;
    let member = models::load_member(&state.db, sid, user.id).await?;
    Ok(Json(json!({
        "member": member,
        "answers": clean,
        "default_channel_id": cfg.default_channel_id,
    })))
}
