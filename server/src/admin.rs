//! Admin commands behind `phoenix user`, `phoenix staff` and `phoenix badge`.
//! They run on the host itself, so whoever can run them already controls the server.

use crate::auth::{rank_level, STAFF_RANKS};
use crate::ids::IdGen;
use anyhow::{bail, Context, Result};
use sqlx::MySqlPool;

pub const STAFF_BADGES: &[&str] = &[
    "staff",
    "moderator",
    "developer",
    "support",
    "community_team",
];
pub const GRANTABLE_BADGES: &[&str] = &["bug_hunter", "translator", "partner", "supporter"];
/// Earned automatically and never handed out by hand.
pub const LOCKED_BADGES: &[&str] = &["founder", "early_phoenix", "anniversary", "plus", "flare"];

async fn find_user(db: &MySqlPool, name: &str) -> Result<(u64, String, Option<String>)> {
    let row: Option<(u64, String, Option<String>)> =
        sqlx::query_as("SELECT id, username, staff_rank FROM users WHERE username = ? OR email = ? OR CAST(id AS CHAR) = ?")
            .bind(name.to_lowercase())
            .bind(name.to_lowercase())
            .bind(name)
            .fetch_optional(db)
            .await?;
    row.with_context(|| format!("No user called {name}"))
}

async fn audit(
    db: &MySqlPool,
    ids: &IdGen,
    action: &str,
    target: u64,
    details: &str,
) -> Result<()> {
    sqlx::query("INSERT INTO staff_audit_log (id, actor_id, action, target_user_id, details) VALUES (?, NULL, ?, ?, ?)")
        .bind(ids.next())
        .bind(action)
        .bind(target)
        .bind(format!("{details} (via phoenix CLI)"))
        .execute(db)
        .await?;
    Ok(())
}

pub async fn user(db: &MySqlPool, ids: &IdGen, name: &str, action: Option<&str>) -> Result<()> {
    let (id, username, rank) = find_user(db, name).await?;
    match action {
        None | Some("info") => {
            let (email, banned, mfa, created): (String, bool, bool, chrono::DateTime<chrono::Utc>) =
                sqlx::query_as(
                    "SELECT email, banned, totp_enabled, created_at FROM users WHERE id = ?",
                )
                .bind(id)
                .fetch_one(db)
                .await?;
            let badges: Vec<(String,)> =
                sqlx::query_as("SELECT badge FROM badges WHERE user_id = ?")
                    .bind(id)
                    .fetch_all(db)
                    .await?;
            let (servers,): (i64,) =
                sqlx::query_as("SELECT COUNT(*) FROM members WHERE user_id = ?")
                    .bind(id)
                    .fetch_one(db)
                    .await?;
            println!("User:       {username} ({id})");
            println!("Email:      {email}");
            println!("Joined:     {}", created.format("%Y-%m-%d %H:%M UTC"));
            println!("Staff rank: {}", rank.as_deref().unwrap_or("none"));
            println!(
                "Badges:     {}",
                if badges.is_empty() {
                    "none".into()
                } else {
                    badges
                        .into_iter()
                        .map(|b| b.0)
                        .collect::<Vec<_>>()
                        .join(", ")
                }
            );
            println!("Servers:    {servers}");
            println!("2FA:        {}", if mfa { "on" } else { "off" });
            println!("Banned:     {}", if banned { "yes" } else { "no" });
        }
        Some("ban") => {
            if rank.as_deref() == Some("owner") {
                bail!("The Owner account can't be banned.");
            }
            sqlx::query("UPDATE users SET banned = TRUE WHERE id = ?")
                .bind(id)
                .execute(db)
                .await?;
            sqlx::query("DELETE FROM sessions WHERE user_id = ?")
                .bind(id)
                .execute(db)
                .await?;
            audit(db, ids, "user_ban", id, "Platform ban").await?;
            println!("Banned {username} and signed them out everywhere.");
        }
        Some("unban") => {
            sqlx::query("UPDATE users SET banned = FALSE WHERE id = ?")
                .bind(id)
                .execute(db)
                .await?;
            audit(db, ids, "user_unban", id, "Platform unban").await?;
            println!("Unbanned {username}.");
        }
        Some("reset-2fa") => {
            sqlx::query("UPDATE users SET totp_enabled = FALSE, totp_secret = NULL WHERE id = ?")
                .bind(id)
                .execute(db)
                .await?;
            audit(db, ids, "user_reset_2fa", id, "Two-factor reset").await?;
            println!("Turned off two-factor for {username}. They should set it up again.");
        }
        Some(other) => bail!("Unknown action {other}. Use info, ban, unban or reset-2fa."),
    }
    Ok(())
}

pub async fn staff_add(db: &MySqlPool, ids: &IdGen, name: &str, rank: &str) -> Result<()> {
    let rank = rank.to_lowercase();
    if rank_level(&rank).is_none() {
        bail!("Unknown rank {rank}. Ranks: {}", STAFF_RANKS.join(", "));
    }
    let (id, username, _) = find_user(db, name).await?;
    if rank == "owner" {
        let (owners,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM users WHERE staff_rank = 'owner' AND id <> ?")
                .bind(id)
                .fetch_one(db)
                .await?;
        if owners > 0 {
            bail!("There is already an Owner. Each instance has exactly one.");
        }
    }
    sqlx::query("UPDATE users SET staff_rank = ? WHERE id = ?")
        .bind(&rank)
        .bind(id)
        .execute(db)
        .await?;
    audit(db, ids, "staff_add", id, &format!("Rank set to {rank}")).await?;
    println!("{username} is now {rank}.");
    Ok(())
}

pub async fn staff_remove(db: &MySqlPool, ids: &IdGen, name: &str) -> Result<()> {
    let (id, username, rank) = find_user(db, name).await?;
    if rank.as_deref() == Some("owner") {
        bail!("The Owner rank can't be removed.");
    }
    sqlx::query("UPDATE users SET staff_rank = NULL WHERE id = ?")
        .bind(id)
        .execute(db)
        .await?;
    let staff_badges = STAFF_BADGES
        .iter()
        .map(|b| format!("'{b}'"))
        .collect::<Vec<_>>()
        .join(",");
    sqlx::query(&format!(
        "DELETE FROM badges WHERE user_id = ? AND badge IN ({staff_badges})"
    ))
    .bind(id)
    .execute(db)
    .await?;
    audit(
        db,
        ids,
        "staff_remove",
        id,
        "Staff rank and staff badges removed",
    )
    .await?;
    println!("Removed staff rank from {username}.");
    Ok(())
}

pub async fn staff_list(db: &MySqlPool) -> Result<()> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT username, staff_rank FROM users WHERE staff_rank IS NOT NULL ORDER BY username",
    )
    .fetch_all(db)
    .await?;
    let mut rows = rows;
    rows.sort_by_key(|(_, r)| std::cmp::Reverse(rank_level(r).unwrap_or(0)));
    for (u, r) in rows {
        println!("{r:<12} {u}");
    }
    Ok(())
}

pub async fn badge_give(
    db: &MySqlPool,
    ids: &IdGen,
    name: &str,
    badge: &str,
    tier: Option<&str>,
) -> Result<()> {
    let badge = badge.to_lowercase().replace('-', "_");
    let (id, username, rank) = find_user(db, name).await?;
    if LOCKED_BADGES.contains(&badge.as_str()) {
        bail!("{badge} is earned automatically and can't be given by hand.");
    }
    if STAFF_BADGES.contains(&badge.as_str()) {
        if rank.is_none() {
            bail!("Staff badges only go to staff accounts. Run `phoenix staff add {username} <rank>` first.");
        }
    } else if !GRANTABLE_BADGES.contains(&badge.as_str()) {
        bail!(
            "Unknown badge {badge}. You can give: {}, {}",
            GRANTABLE_BADGES.join(", "),
            STAFF_BADGES.join(", ")
        );
    }
    if badge == "bug_hunter" {
        if let Some(t) = tier {
            if !["bronze", "silver", "gold"].contains(&t) {
                bail!("Bug Hunter tiers are bronze, silver and gold.");
            }
        }
    }
    sqlx::query("INSERT INTO badges (user_id, badge, tier) VALUES (?, ?, ?) ON DUPLICATE KEY UPDATE tier = VALUES(tier)")
        .bind(id)
        .bind(&badge)
        .bind(tier)
        .execute(db)
        .await?;
    audit(
        db,
        ids,
        "badge_give",
        id,
        &format!(
            "{badge}{}",
            tier.map(|t| format!(" ({t})")).unwrap_or_default()
        ),
    )
    .await?;
    println!("Gave {badge} to {username}.");
    Ok(())
}

pub async fn badge_remove(db: &MySqlPool, ids: &IdGen, name: &str, badge: &str) -> Result<()> {
    let badge = badge.to_lowercase().replace('-', "_");
    if badge == "founder" {
        bail!("The Founder badge can't be removed.");
    }
    let (id, username, _) = find_user(db, name).await?;
    sqlx::query("DELETE FROM badges WHERE user_id = ? AND badge = ?")
        .bind(id)
        .bind(&badge)
        .execute(db)
        .await?;
    audit(db, ids, "badge_remove", id, &badge).await?;
    println!("Removed {badge} from {username}.");
    Ok(())
}
