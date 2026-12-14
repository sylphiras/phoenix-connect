//! The App Directory: a free, searchable list of apps that developers choose to list. Anyone can
//! browse it (no sign-in needed); adding an app goes through the normal add-app page.

use super::apps::{bits_to_list, load_app, INSTALL_SERVER, INSTALL_USER};
use super::id;
use super::staff::{Perm, Staff};
use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::models;
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

pub const CATEGORIES: &[&str] = &[
    "moderation", "utility", "fun", "games", "music", "social", "education", "productivity", "art", "developer", "other",
];
const PAGE: u32 = 24;

#[derive(sqlx::FromRow)]
struct Listing {
    id: u64,
    listed: bool,
    hidden: bool,
    summary: String,
    details: Option<String>,
    category: Option<String>,
    tags: Option<String>,
    website_url: Option<String>,
    support_url: Option<String>,
    privacy_url: Option<String>,
    terms_url: Option<String>,
    listed_at: Option<chrono::DateTime<chrono::Utc>>,
    servers: i64,
    users: i64,
}

const LISTING_SELECT: &str = "SELECT a.id, a.directory_listed AS listed, a.directory_hidden AS hidden, a.directory_summary AS summary, \
     a.directory_details AS details, a.directory_category AS category, a.directory_tags AS tags, a.website_url, a.support_url, \
     a.privacy_url, a.terms_url, a.listed_at, \
     (SELECT COUNT(*) FROM app_installs i WHERE i.application_id = a.id) AS servers, \
     (SELECT COUNT(*) FROM user_app_installs u WHERE u.application_id = a.id) AS users \
     FROM applications a JOIN users b ON b.id = a.id";

impl Listing {
    fn tags(&self) -> Vec<String> {
        self.tags.as_deref().and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default()
    }
}

async fn card(state: &AppState, l: &Listing, full: bool) -> ApiResult<Option<Value>> {
    let Some(app) = load_app(state, l.id).await? else { return Ok(None) };
    let mut v = app.public_json();
    v["bot"] = serde_json::to_value(models::load_user(&state.db, app.id).await?).unwrap_or_default();
    v["summary"] = json!(l.summary);
    v["category"] = json!(l.category);
    v["tags"] = json!(l.tags());
    v["server_count"] = json!(l.servers);
    v["user_count"] = json!(l.users);
    v["can_add_to_server"] = json!(app.integration_types & INSTALL_SERVER != 0 && app.bot_public);
    v["can_add_to_account"] = json!(app.integration_types & INSTALL_USER != 0);
    v["permissions"] = json!(app.default_permissions.to_string());
    if full {
        v["details"] = json!(l.details);
        v["website_url"] = json!(l.website_url);
        v["support_url"] = json!(l.support_url);
        v["privacy_url"] = json!(l.privacy_url);
        v["terms_url"] = json!(l.terms_url);
        v["listed_at"] = json!(l.listed_at);
        let cmds: Vec<(u8, String, String, u8)> = sqlx::query_as(
            "SELECT type, name, description, integration_types FROM application_commands WHERE application_id = ? AND server_id = 0 ORDER BY type, name LIMIT 50",
        )
        .bind(app.id)
        .fetch_all(&state.db)
        .await?;
        v["commands"] = json!(cmds
            .into_iter()
            .map(|(t, n, d, it)| json!({ "type": t, "name": n, "description": d, "integration_types": bits_to_list(it) }))
            .collect::<Vec<_>>());
    }
    Ok(Some(v))
}

#[derive(Deserialize)]
pub struct ListQuery {
    q: Option<String>,
    category: Option<String>,
    /// "popular" (default) or "new".
    sort: Option<String>,
    page: Option<u32>,
}

/// GET /directory/apps: listed apps, searchable. No sign-in needed.
pub async fn list(State(state): State<AppState>, Query(q): Query<ListQuery>) -> ApiResult<Json<Value>> {
    let page = q.page.unwrap_or(0).min(200);
    let mut sql = format!("{LISTING_SELECT} WHERE a.directory_listed AND NOT a.directory_hidden AND NOT b.banned");
    let term = q.q.as_deref().map(str::trim).filter(|t| !t.is_empty()).map(|t| t.chars().take(64).collect::<String>());
    if term.is_some() {
        sql.push_str(" AND (a.name LIKE ? OR a.directory_summary LIKE ? OR a.directory_tags LIKE ?)");
    }
    let category = q.category.as_deref().filter(|c| CATEGORIES.contains(c));
    if category.is_some() {
        sql.push_str(" AND a.directory_category = ?");
    }
    sql.push_str(match q.sort.as_deref() {
        Some("new") => " ORDER BY a.listed_at DESC",
        _ => " ORDER BY servers + users DESC, a.listed_at DESC",
    });
    sql.push_str(&format!(" LIMIT {} OFFSET {}", PAGE + 1, page * PAGE));
    let mut query = sqlx::query_as::<_, Listing>(&sql);
    if let Some(t) = &term {
        let like = format!("%{}%", t.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        query = query.bind(like.clone()).bind(like.clone()).bind(like);
    }
    if let Some(c) = category {
        query = query.bind(c);
    }
    let rows = query.fetch_all(&state.db).await?;
    let more = rows.len() > PAGE as usize;
    let mut apps = Vec::new();
    for l in rows.iter().take(PAGE as usize) {
        if let Some(v) = card(&state, l, false).await? {
            apps.push(v);
        }
    }
    Ok(Json(json!({ "apps": apps, "more": more, "categories": CATEGORIES })))
}

/// GET /directory/apps/{id}: one app's page.
pub async fn get(State(state): State<AppState>, Path(app_id): Path<String>) -> ApiResult<Json<Value>> {
    let l: Listing = sqlx::query_as(&format!("{LISTING_SELECT} WHERE a.id = ? AND a.directory_listed AND NOT a.directory_hidden AND NOT b.banned"))
        .bind(id(&app_id)?)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound("App"))?;
    Ok(Json(card(&state, &l, true).await?.ok_or(ApiError::NotFound("App"))?))
}

async fn own_listing(state: &AppState, user: &AuthUser, app_id: u64) -> ApiResult<Listing> {
    user.require_human()?;
    let app = load_app(state, app_id).await?.ok_or(ApiError::NotFound("Application"))?;
    if app.owner_id != user.id {
        return Err(ApiError::NotFound("Application"));
    }
    Ok(sqlx::query_as(&format!("{LISTING_SELECT} WHERE a.id = ?")).bind(app_id).fetch_one(&state.db).await?)
}

fn listing_json(l: &Listing) -> Value {
    json!({
        "listed": l.listed,
        "hidden_by_staff": l.hidden,
        "summary": l.summary,
        "details": l.details,
        "category": l.category,
        "tags": l.tags(),
        "website_url": l.website_url,
        "support_url": l.support_url,
        "privacy_url": l.privacy_url,
        "terms_url": l.terms_url,
        "listed_at": l.listed_at,
        "server_count": l.servers,
        "user_count": l.users,
        "categories": CATEGORIES,
    })
}

/// GET /applications/{id}/directory: the app's listing (owner).
pub async fn get_listing(State(state): State<AppState>, user: AuthUser, Path(app_id): Path<String>) -> ApiResult<Json<Value>> {
    Ok(Json(listing_json(&own_listing(&state, &user, id(&app_id)?).await?)))
}

#[derive(Deserialize)]
pub struct EditListing {
    listed: Option<bool>,
    summary: Option<String>,
    details: Option<String>,
    category: Option<String>,
    tags: Option<Vec<String>>,
    website_url: Option<String>,
    support_url: Option<String>,
    privacy_url: Option<String>,
    terms_url: Option<String>,
}

fn link(v: Option<String>, old: Option<String>, what: &str) -> ApiResult<Option<String>> {
    match v {
        None => Ok(old),
        Some(s) if s.trim().is_empty() => Ok(None),
        Some(s) => {
            let s = s.trim();
            if !(s.starts_with("https://") || s.starts_with("http://")) || s.len() > 512 || s.chars().any(char::is_whitespace) {
                return Err(ApiError::bad(format!("The {what} must be a full http(s) link.")));
            }
            Ok(Some(s.to_owned()))
        }
    }
}

/// PATCH /applications/{id}/directory: edit the listing, and list or unlist the app.
pub async fn edit_listing(
    State(state): State<AppState>,
    user: AuthUser,
    Path(app_id): Path<String>,
    Json(b): Json<EditListing>,
) -> ApiResult<Json<Value>> {
    let aid = id(&app_id)?;
    let old = own_listing(&state, &user, aid).await?;
    let app = load_app(&state, aid).await?.ok_or(ApiError::NotFound("Application"))?;
    let summary = b.summary.map(|s| s.trim().chars().take(120).collect::<String>()).unwrap_or(old.summary.clone());
    let details = match b.details {
        Some(d) if d.trim().is_empty() => None,
        Some(d) => Some(d.trim().chars().take(4000).collect::<String>()),
        None => old.details.clone(),
    };
    let category = match b.category {
        Some(c) if c.is_empty() => None,
        Some(c) if CATEGORIES.contains(&c.as_str()) => Some(c),
        Some(_) => return Err(ApiError::bad("Pick one of the categories.")),
        None => old.category.clone(),
    };
    let tags = match b.tags {
        Some(list) => {
            let cleaned: Vec<String> = list
                .iter()
                .map(|t| t.trim().to_lowercase().chars().take(20).collect::<String>())
                .filter(|t| !t.is_empty())
                .take(5)
                .collect();
            (!cleaned.is_empty()).then(|| serde_json::to_string(&cleaned).unwrap())
        }
        None => old.tags.clone(),
    };
    let website = link(b.website_url, old.website_url.clone(), "website")?;
    let support = link(b.support_url, old.support_url.clone(), "support link")?;
    let privacy = link(b.privacy_url, old.privacy_url.clone(), "privacy policy link")?;
    let terms = link(b.terms_url, old.terms_url.clone(), "terms link")?;
    let listed = b.listed.unwrap_or(old.listed);
    if listed {
        // What a listing needs, so the directory stays useful.
        if summary.chars().count() < 10 {
            return Err(ApiError::bad("Write a short summary (at least 10 characters) before listing the app."));
        }
        if category.is_none() {
            return Err(ApiError::bad("Pick a category before listing the app."));
        }
        let can_server = app.integration_types & INSTALL_SERVER != 0 && app.bot_public;
        let can_user = app.integration_types & INSTALL_USER != 0;
        if !can_server && !can_user {
            return Err(ApiError::bad("Make the bot public, or let people add the app to their account, before listing it."));
        }
        let (cmds,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM application_commands WHERE application_id = ?").bind(aid).fetch_one(&state.db).await?;
        if !app.has_token && app.interactions_url.is_none() && cmds == 0 {
            return Err(ApiError::bad("Set the app up first: it needs a bot token, commands, or an interactions endpoint."));
        }
    }
    sqlx::query(
        "UPDATE applications SET directory_listed = ?, directory_summary = ?, directory_details = ?, directory_category = ?, directory_tags = ?, \
         website_url = ?, support_url = ?, privacy_url = ?, terms_url = ?, listed_at = IF(?, COALESCE(listed_at, CURRENT_TIMESTAMP(3)), NULL) WHERE id = ?",
    )
    .bind(listed)
    .bind(&summary)
    .bind(&details)
    .bind(&category)
    .bind(&tags)
    .bind(&website)
    .bind(&support)
    .bind(&privacy)
    .bind(&terms)
    .bind(listed)
    .bind(aid)
    .execute(&state.db)
    .await?;
    Ok(Json(listing_json(&own_listing(&state, &user, aid).await?)))
}

#[derive(Deserialize)]
pub struct StaffHide {
    hidden: bool,
    reason: Option<String>,
}

/// PATCH /staff/directory/{id}: take a listing down (or put it back). The app keeps working.
pub async fn staff_hide(
    State(state): State<AppState>,
    staff: Staff,
    Path(app_id): Path<String>,
    Json(b): Json<StaffHide>,
) -> ApiResult<Json<Value>> {
    staff.require(Perm::ManageDiscovery)?;
    let aid = id(&app_id)?;
    let app = load_app(&state, aid).await?.ok_or(ApiError::NotFound("Application"))?;
    sqlx::query("UPDATE applications SET directory_hidden = ? WHERE id = ?").bind(b.hidden).bind(aid).execute(&state.db).await?;
    super::staff::log(
        &state,
        &staff,
        if b.hidden { "directory_hide" } else { "directory_show" },
        Some(app.owner_id),
        None,
        format!("app {} ({})", app.name, app.id),
        b.reason.as_deref(),
    )
    .await?;
    Ok(Json(json!({ "ok": true, "hidden": b.hidden })))
}
