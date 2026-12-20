//! The Phoenix Shop: avatar decorations, profile effects, and nameplates. Plenty are free for
//! everyone; the Shop sells extra styles, seasonal collections, and gifts (Shop items or Plus)
//! for friends. Free items work even when payments are off.

use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::gateway::Target;
use crate::payments::{self, Payment, Purchase};
use crate::routes::id;
use crate::routes::staff::{log, Perm, Staff};
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::Json;
use chrono::{DateTime, Utc};
use rand::Rng;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const KINDS: &[&str] = &["avatar_decoration", "profile_effect", "nameplate"];

#[derive(Serialize, sqlx::FromRow, Clone)]
pub struct Item {
    #[serde(with = "crate::ids::as_string")]
    pub id: u64,
    pub sku: String,
    pub name: String,
    pub description: Option<String>,
    pub kind: String,
    pub style: String,
    pub asset_url: Option<String>,
    pub price_cents: u32,
    pub collection: Option<String>,
    pub available_from: Option<DateTime<Utc>>,
    pub available_until: Option<DateTime<Utc>>,
    pub active: bool,
    pub sort: i32,
}

const ITEM_COLS: &str =
    "id, sku, name, description, kind, style, asset_url, price_cents, collection, available_from, available_until, active, sort";

async fn load_item(state: &AppState, item_id: u64) -> ApiResult<Item> {
    sqlx::query_as(&format!("SELECT {ITEM_COLS} FROM shop_items WHERE id = ?"))
        .bind(item_id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound("Shop item"))
}

fn on_sale(i: &Item) -> bool {
    let now = Utc::now();
    i.active && i.available_from.is_none_or(|t| t <= now) && i.available_until.is_none_or(|t| t > now)
}

pub async fn grant_item(state: &AppState, user_id: u64, item_id: u64, source: &str, gift: Option<u64>) -> ApiResult<()> {
    sqlx::query("INSERT IGNORE INTO user_items (user_id, item_id, source, gift_id) VALUES (?, ?, ?, ?)")
        .bind(user_id)
        .bind(item_id)
        .bind(source)
        .bind(gift)
        .execute(&state.db)
        .await?;
    state.gateway.dispatch(
        Target::Users(vec![user_id]),
        "INVENTORY_UPDATE",
        json!({ "item_id": item_id.to_string() }),
    );
    Ok(())
}

pub async fn revoke_item(state: &AppState, user_id: u64, item_id: u64) -> ApiResult<()> {
    sqlx::query("DELETE FROM user_items WHERE user_id = ? AND item_id = ?")
        .bind(user_id)
        .bind(item_id)
        .execute(&state.db)
        .await?;
    sqlx::query(
        "UPDATE users SET avatar_decoration = NULLIF(avatar_decoration, ?), profile_effect = NULLIF(profile_effect, ?), \
         nameplate = NULLIF(nameplate, ?) WHERE id = ?",
    )
    .bind(item_id)
    .bind(item_id)
    .bind(item_id)
    .bind(user_id)
    .execute(&state.db)
    .await?;
    payments::user_changed(state, user_id).await
}

fn new_code() -> String {
    const CHARS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
    let mut r = rand::thread_rng();
    (0..16).map(|_| CHARS[r.gen_range(0..CHARS.len())] as char).collect()
}

/// A paid gift: make the gift and tell the recipient (if it was sent to someone).
pub async fn create_gift(state: &AppState, p: &Payment, meta: &Value) -> ApiResult<()> {
    let recipient = meta["gift_to"].as_str().and_then(|s| s.parse::<u64>().ok());
    let note = meta["note"].as_str().map(|n| n.chars().take(200).collect::<String>());
    let (kind, item, months) = if p.kind == "gift_plus" {
        ("plus", None, Some(meta["months"].as_u64().unwrap_or(1) as u32))
    } else {
        ("shop_item", p.ref_id, None)
    };
    let gid = state.id();
    let code = new_code();
    sqlx::query(
        "INSERT INTO gifts (id, code, sender_id, recipient_id, kind, item_id, plus_months, note, payment_id) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(gid)
    .bind(&code)
    .bind(p.user_id)
    .bind(recipient)
    .bind(kind)
    .bind(item)
    .bind(months)
    .bind(&note)
    .bind(p.id)
    .execute(&state.db)
    .await?;
    if let Some(r) = recipient {
        let g = gift_json(state, gid).await?;
        state.gateway.dispatch(Target::Users(vec![r]), "GIFT_CREATE", &g);
    }
    Ok(())
}

async fn gift_json(state: &AppState, gid: u64) -> ApiResult<Value> {
    let row: Option<(u64, String, u64, Option<u64>, String, Option<u64>, Option<u32>, Option<String>, String, DateTime<Utc>)> =
        sqlx::query_as(
            "SELECT id, code, sender_id, recipient_id, kind, item_id, plus_months, note, status, created_at FROM gifts WHERE id = ?",
        )
        .bind(gid)
        .fetch_optional(&state.db)
        .await?;
    let (id, code, sender, recipient, kind, item, months, note, status, created) = row.ok_or(ApiError::NotFound("Gift"))?;
    let item = match item {
        Some(i) => Some(load_item(state, i).await?),
        None => None,
    };
    let sender = crate::models::load_user(&state.db, sender).await?;
    Ok(json!({
        "id": id.to_string(),
        "code": code,
        "sender": sender,
        "recipient_id": recipient.map(|r| r.to_string()),
        "kind": kind,
        "item": item,
        "plus_months": months,
        "note": note,
        "status": status,
        "created_at": created,
    }))
}

// ---------- API ----------

/// GET /shop — the catalog, what I own, and what I'm wearing.
pub async fn catalog(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<Value>> {
    let paid_ok = payments::enabled(&state);
    let items: Vec<Item> = sqlx::query_as(&format!("SELECT {ITEM_COLS} FROM shop_items ORDER BY sort, id"))
        .fetch_all(&state.db)
        .await?;
    let owned: Vec<(u64,)> = sqlx::query_as("SELECT item_id FROM user_items WHERE user_id = ?")
        .bind(user.id)
        .fetch_all(&state.db)
        .await?;
    let owned: std::collections::HashSet<u64> = owned.into_iter().map(|r| r.0).collect();
    // Show what's on sale (paid items only when payments are on), plus anything already owned.
    let items: Vec<Value> = items
        .into_iter()
        .filter(|i| owned.contains(&i.id) || (on_sale(i) && (i.price_cents == 0 || paid_ok)))
        .map(|i| {
            let mut v = serde_json::to_value(&i).unwrap_or_default();
            v["owned"] = json!(i.price_cents == 0 || owned.contains(&i.id));
            v["on_sale"] = json!(on_sale(&i));
            v
        })
        .collect();
    let equipped: (Option<u64>, Option<u64>, Option<u64>) =
        sqlx::query_as("SELECT avatar_decoration, profile_effect, nameplate FROM users WHERE id = ?")
            .bind(user.id)
            .fetch_one(&state.db)
            .await?;
    Ok(Json(json!({
        "items": items,
        "equipped": {
            "avatar_decoration": equipped.0.map(|i| i.to_string()),
            "profile_effect": equipped.1.map(|i| i.to_string()),
            "nameplate": equipped.2.map(|i| i.to_string()),
        },
        "payments_enabled": paid_ok,
        "currency": state.cfg.payments.currency,
    })))
}

#[derive(Deserialize)]
pub struct BuyBody {
    /// Buy it for someone else.
    #[serde(default, with = "crate::ids::opt_string")]
    gift_to: Option<u64>,
    /// Make a gift link instead of sending it to someone.
    #[serde(default)]
    gift_link: bool,
    note: Option<String>,
}

async fn check_recipient(state: &AppState, me: u64, to: u64) -> ApiResult<()> {
    if to == me {
        return Err(ApiError::bad("That's you! Buy it for yourself instead."));
    }
    let exists: Option<(u64,)> = sqlx::query_as("SELECT id FROM users WHERE id = ?")
        .bind(to)
        .fetch_optional(&state.db)
        .await?;
    if exists.is_none() {
        return Err(ApiError::NotFound("User"));
    }
    Ok(())
}

/// POST /shop/items/{item_id}/purchase — buy (or claim, if free) an item, for yourself or as a gift.
pub async fn buy(
    State(state): State<AppState>,
    user: AuthUser,
    Path(item_id): Path<String>,
    Json(b): Json<BuyBody>,
) -> ApiResult<Json<Value>> {
    let item = load_item(&state, id(&item_id)?).await?;
    if !on_sale(&item) {
        return Err(ApiError::bad("That item isn't in the Shop right now."));
    }
    let gift = b.gift_to.is_some() || b.gift_link;
    if let Some(to) = b.gift_to {
        check_recipient(&state, user.id, to).await?;
    }
    if item.price_cents == 0 {
        if gift {
            return Err(ApiError::bad("Free items are already free for everyone."));
        }
        return Ok(Json(json!({ "completed": true })));
    }
    if !gift {
        let owned: Option<(u64,)> = sqlx::query_as("SELECT item_id FROM user_items WHERE user_id = ? AND item_id = ?")
            .bind(user.id)
            .bind(item.id)
            .fetch_optional(&state.db)
            .await?;
        if owned.is_some() {
            return Err(ApiError::Conflict("You already own that.".into()));
        }
    }
    let mut p = Purchase::one_time("shop_item", Some(item.id), item.price_cents, &item.name);
    if gift {
        p.title = format!("Gift: {}", item.name);
        p.metadata = json!({ "gift_to": b.gift_to.map(|g| g.to_string()), "note": b.note, "link": b.gift_link });
        if b.gift_to.is_none() {
            p.metadata["gift_to"] = Value::Null;
        }
    }
    let c = payments::checkout(&state, user.id, p).await?;
    Ok(Json(serde_json::to_value(c).unwrap_or_default()))
}

#[derive(Deserialize)]
pub struct EquipBody {
    kind: String,
    /// The item to wear, or null to take it off.
    #[serde(default, with = "crate::ids::opt_string")]
    item_id: Option<u64>,
}

/// PUT /users/@me/cosmetics — wear an item you own (or a free one), or take it off.
pub async fn equip(State(state): State<AppState>, user: AuthUser, Json(b): Json<EquipBody>) -> ApiResult<Json<Value>> {
    if !KINDS.contains(&b.kind.as_str()) {
        return Err(ApiError::bad("kind must be avatar_decoration, profile_effect or nameplate."));
    }
    if let Some(iid) = b.item_id {
        let item = load_item(&state, iid).await?;
        if item.kind != b.kind {
            return Err(ApiError::bad("That item doesn't go there."));
        }
        let owned: Option<(u64,)> = sqlx::query_as("SELECT item_id FROM user_items WHERE user_id = ? AND item_id = ?")
            .bind(user.id)
            .bind(iid)
            .fetch_optional(&state.db)
            .await?;
        if owned.is_none() && !(item.price_cents == 0 && item.active) {
            return Err(ApiError::forbidden("You don't own that item."));
        }
    }
    // kind is one of three fixed column names, checked above.
    sqlx::query(&format!("UPDATE users SET {} = ? WHERE id = ?", b.kind))
        .bind(b.item_id)
        .bind(user.id)
        .execute(&state.db)
        .await?;
    payments::user_changed(&state, user.id).await?;
    Ok(Json(json!({ "ok": true })))
}

/// GET /users/@me/gifts — gifts waiting for me, and gifts I've sent.
pub async fn my_gifts(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<Value>> {
    let rows: Vec<(u64,)> = sqlx::query_as(
        "SELECT id FROM gifts WHERE (recipient_id = ? AND status = 'waiting') OR sender_id = ? ORDER BY created_at DESC LIMIT 100",
    )
    .bind(user.id)
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;
    let mut received = Vec::new();
    let mut sent = Vec::new();
    for (gid,) in rows {
        let g = gift_json(&state, gid).await?;
        if g["recipient_id"] == json!(user.id.to_string()) && g["status"] == "waiting" {
            received.push(g);
        } else {
            sent.push(g);
        }
    }
    Ok(Json(json!({ "received": received, "sent": sent })))
}

/// GET /gifts/{code} — what a gift link holds.
pub async fn preview(State(state): State<AppState>, _user: AuthUser, Path(code): Path<String>) -> ApiResult<Json<Value>> {
    let row: Option<(u64,)> = sqlx::query_as("SELECT id FROM gifts WHERE code = ?")
        .bind(&code)
        .fetch_optional(&state.db)
        .await?;
    let (gid,) = row.ok_or(ApiError::NotFound("Gift"))?;
    let mut g = gift_json(&state, gid).await?;
    g.as_object_mut().map(|o| o.remove("code"));
    Ok(Json(g))
}

/// POST /gifts/{code}/claim
pub async fn claim(State(state): State<AppState>, user: AuthUser, Path(code): Path<String>) -> ApiResult<Json<Value>> {
    let row: Option<(u64, u64, Option<u64>, String, Option<u64>, Option<u32>, String)> = sqlx::query_as(
        "SELECT id, sender_id, recipient_id, kind, item_id, plus_months, status FROM gifts WHERE code = ?",
    )
    .bind(&code)
    .fetch_optional(&state.db)
    .await?;
    let (gid, sender, recipient, kind, item, months, status) = row.ok_or(ApiError::NotFound("Gift"))?;
    if status != "waiting" {
        return Err(ApiError::bad("That gift has already been claimed."));
    }
    if recipient.is_some_and(|r| r != user.id) {
        return Err(ApiError::forbidden("That gift is for someone else."));
    }
    if recipient.is_none() && sender == user.id {
        return Err(ApiError::bad("Send the link to a friend so they can claim it."));
    }
    if kind == "shop_item" {
        if let Some(i) = item {
            let owned: Option<(u64,)> = sqlx::query_as("SELECT item_id FROM user_items WHERE user_id = ? AND item_id = ?")
                .bind(user.id)
                .bind(i)
                .fetch_optional(&state.db)
                .await?;
            if owned.is_some() {
                return Err(ApiError::Conflict("You already own that item.".into()));
            }
        }
    }
    let taken = sqlx::query(
        "UPDATE gifts SET status = 'claimed', claimed_by = ?, claimed_at = CURRENT_TIMESTAMP(3) WHERE id = ? AND status = 'waiting'",
    )
    .bind(user.id)
    .bind(gid)
    .execute(&state.db)
    .await?;
    if taken.rows_affected() == 0 {
        return Err(ApiError::bad("That gift has already been claimed."));
    }
    match (kind.as_str(), item, months) {
        ("shop_item", Some(i), _) => grant_item(&state, user.id, i, "gift", Some(gid)).await?,
        ("plus", _, Some(m)) => payments::add_plus_months(&state, user.id, m).await?,
        _ => {}
    }
    state.gateway.dispatch(
        Target::Users(vec![sender]),
        "GIFT_UPDATE",
        json!({ "id": gid.to_string(), "status": "claimed" }),
    );
    gift_json(&state, gid).await.map(Json)
}

// ---------- Staff: the catalog ----------

/// GET /staff/shop/items
pub async fn staff_items(State(state): State<AppState>, staff: Staff) -> ApiResult<Json<Value>> {
    staff.require(Perm::ViewRevenue)?;
    let items: Vec<Item> = sqlx::query_as(&format!("SELECT {ITEM_COLS} FROM shop_items ORDER BY sort, id"))
        .fetch_all(&state.db)
        .await?;
    let sold: Vec<(u64, i64)> = sqlx::query_as("SELECT item_id, COUNT(*) FROM user_items GROUP BY item_id")
        .fetch_all(&state.db)
        .await?;
    let sold: std::collections::HashMap<u64, i64> = sold.into_iter().collect();
    let items: Vec<Value> = items
        .into_iter()
        .map(|i| {
            let mut v = serde_json::to_value(&i).unwrap_or_default();
            v["owners"] = json!(sold.get(&i.id).copied().unwrap_or(0));
            v
        })
        .collect();
    Ok(Json(json!({ "items": items })))
}

#[derive(Deserialize)]
pub struct ItemBody {
    sku: Option<String>,
    name: Option<String>,
    description: Option<String>,
    kind: Option<String>,
    style: Option<String>,
    asset_url: Option<String>,
    price_cents: Option<u32>,
    collection: Option<String>,
    available_from: Option<DateTime<Utc>>,
    available_until: Option<DateTime<Utc>>,
    active: Option<bool>,
    sort: Option<i32>,
}

fn clean(s: Option<String>, max: usize) -> Option<String> {
    s.map(|s| s.trim().chars().take(max).collect::<String>()).filter(|s| !s.is_empty())
}

/// POST /staff/shop/items
pub async fn staff_create(State(state): State<AppState>, staff: Staff, Json(b): Json<ItemBody>) -> ApiResult<Json<Item>> {
    staff.require(Perm::ManageRevenue)?;
    let name = clean(b.name, 80).ok_or_else(|| ApiError::bad("Give the item a name."))?;
    let kind = b.kind.unwrap_or_default();
    if !KINDS.contains(&kind.as_str()) {
        return Err(ApiError::bad("kind must be avatar_decoration, profile_effect or nameplate."));
    }
    let style = clean(b.style, 64).unwrap_or_else(|| "image".into());
    if style == "image" && b.asset_url.is_none() {
        return Err(ApiError::bad("Upload an image for the item, or pick a built-in style."));
    }
    let iid = state.id();
    let sku = clean(b.sku, 64).unwrap_or_else(|| format!("item-{iid}"));
    sqlx::query(
        "INSERT INTO shop_items (id, sku, name, description, kind, style, asset_url, price_cents, collection, available_from, available_until, active, sort) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(iid)
    .bind(&sku)
    .bind(&name)
    .bind(clean(b.description, 300))
    .bind(&kind)
    .bind(&style)
    .bind(clean(b.asset_url, 512))
    .bind(b.price_cents.unwrap_or(0))
    .bind(clean(b.collection, 64))
    .bind(b.available_from)
    .bind(b.available_until)
    .bind(b.active.unwrap_or(true))
    .bind(b.sort.unwrap_or(100))
    .execute(&state.db)
    .await
    .map_err(|e| match e {
        sqlx::Error::Database(d) if d.message().contains("Duplicate") => ApiError::Conflict("That SKU is taken.".into()),
        e => e.into(),
    })?;
    log(&state, &staff, "shop_item_create", None, None, format!("{name} ({sku})"), None).await?;
    Ok(Json(load_item(&state, iid).await?))
}

/// PATCH /staff/shop/items/{item_id}
pub async fn staff_update(
    State(state): State<AppState>,
    staff: Staff,
    Path(item_id): Path<String>,
    Json(b): Json<ItemBody>,
) -> ApiResult<Json<Item>> {
    staff.require(Perm::ManageRevenue)?;
    let iid = id(&item_id)?;
    let mut i = load_item(&state, iid).await?;
    if let Some(n) = clean(b.name, 80) {
        i.name = n;
    }
    if b.description.is_some() {
        i.description = clean(b.description, 300);
    }
    if let Some(s) = clean(b.style, 64) {
        i.style = s;
    }
    if b.asset_url.is_some() {
        i.asset_url = clean(b.asset_url, 512);
    }
    if let Some(p) = b.price_cents {
        i.price_cents = p;
    }
    if b.collection.is_some() {
        i.collection = clean(b.collection, 64);
    }
    if b.available_from.is_some() {
        i.available_from = b.available_from;
    }
    if b.available_until.is_some() {
        i.available_until = b.available_until;
    }
    if let Some(a) = b.active {
        i.active = a;
    }
    if let Some(s) = b.sort {
        i.sort = s;
    }
    sqlx::query(
        "UPDATE shop_items SET name = ?, description = ?, style = ?, asset_url = ?, price_cents = ?, collection = ?, \
         available_from = ?, available_until = ?, active = ?, sort = ? WHERE id = ?",
    )
    .bind(&i.name)
    .bind(&i.description)
    .bind(&i.style)
    .bind(&i.asset_url)
    .bind(i.price_cents)
    .bind(&i.collection)
    .bind(i.available_from)
    .bind(i.available_until)
    .bind(i.active)
    .bind(i.sort)
    .bind(iid)
    .execute(&state.db)
    .await?;
    log(&state, &staff, "shop_item_update", None, None, format!("{} ({})", i.name, i.sku), None).await?;
    Ok(Json(i))
}
