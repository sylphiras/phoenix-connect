//! Permission bits. Values match Discord's public bit layout so that the
//! planned Discord-compatible API layer and template import can map 1:1.

use crate::error::{ApiError, ApiResult};
use sqlx::MySqlPool;

pub const CREATE_INVITE: u64 = 1 << 0;
pub const KICK_MEMBERS: u64 = 1 << 1;
#[allow(dead_code)] // used once bans land (phase 3)
pub const BAN_MEMBERS: u64 = 1 << 2;
pub const ADMINISTRATOR: u64 = 1 << 3;
pub const MANAGE_CHANNELS: u64 = 1 << 4;
pub const MANAGE_SERVER: u64 = 1 << 5;
pub const VIEW_AUDIT_LOG: u64 = 1 << 7;
pub const ADD_REACTIONS: u64 = 1 << 6;
pub const VIEW_CHANNEL: u64 = 1 << 10;
pub const SEND_MESSAGES: u64 = 1 << 11;
pub const MANAGE_MESSAGES: u64 = 1 << 13;
pub const EMBED_LINKS: u64 = 1 << 14;
pub const ATTACH_FILES: u64 = 1 << 15;
pub const READ_MESSAGE_HISTORY: u64 = 1 << 16;
pub const MENTION_EVERYONE: u64 = 1 << 17;
pub const CONNECT: u64 = 1 << 20;
pub const SPEAK: u64 = 1 << 21;
pub const MUTE_MEMBERS: u64 = 1 << 22;
pub const MOVE_MEMBERS: u64 = 1 << 24;
pub const CHANGE_NICKNAME: u64 = 1 << 26;
pub const MANAGE_NICKNAMES: u64 = 1 << 27;
pub const MANAGE_ROLES: u64 = 1 << 28;
/// Add, rename, and remove custom emoji.
pub const MANAGE_EXPRESSIONS: u64 = 1 << 30;
pub const MANAGE_WEBHOOKS: u64 = 1 << 29;
pub const USE_SOUNDBOARD: u64 = 1 << 42;
pub const MODERATE_MEMBERS: u64 = 1 << 40;
pub const MANAGE_THREADS: u64 = 1 << 34;
pub const MANAGE_EVENTS: u64 = 1 << 33;
pub const CREATE_EVENTS: u64 = 1 << 44;
pub const CREATE_PUBLIC_THREADS: u64 = 1 << 35;
pub const CREATE_PRIVATE_THREADS: u64 = 1 << 36;
pub const SEND_MESSAGES_IN_THREADS: u64 = 1 << 38;

/// Apps people added to their own account can post publicly here (otherwise only they see the answer).
pub const USE_EXTERNAL_APPS: u64 = 1 << 50;

pub const ALL: u64 = ((1 << 45) - 1) | USE_EXTERNAL_APPS;

/// Permissions that a server's "moderators need 2FA" rule takes away from people without 2FA.
pub const ELEVATED: u64 = KICK_MEMBERS
    | BAN_MEMBERS
    | ADMINISTRATOR
    | MANAGE_CHANNELS
    | MANAGE_SERVER
    | MANAGE_MESSAGES
    | MANAGE_ROLES
    | MANAGE_EXPRESSIONS
    | MANAGE_WEBHOOKS
    | MODERATE_MEMBERS
    | MANAGE_THREADS;

/// What a timed-out member keeps: they can read, but not talk, react, or join calls.
pub const TIMEOUT_ALLOWED: u64 = VIEW_CHANNEL | READ_MESSAGE_HISTORY;

/// Apply a timeout and the 2FA rule on top of computed permissions. The owner is exempt from both,
/// and administrators are exempt from timeouts.
pub fn restrict(p: u64, is_owner: bool, timed_out: bool, missing_mfa: bool) -> u64 {
    if is_owner {
        return p;
    }
    let mut p = p;
    if missing_mfa {
        p &= !ELEVATED;
    }
    if timed_out && p & ADMINISTRATOR == 0 {
        p &= TIMEOUT_ALLOWED;
    }
    p
}

/// (timed_out, missing_mfa) for a member of a server; None if they aren't a member. Members who
/// haven't accepted the rules yet count as timed out: they can read but not talk.
async fn member_flags(
    db: &MySqlPool,
    server_id: u64,
    user_id: u64,
) -> ApiResult<Option<(bool, bool)>> {
    let row: Option<(i64, i64)> = sqlx::query_as(
        "SELECT CAST(COALESCE(m.communication_disabled_until > CURRENT_TIMESTAMP(3), 0) OR m.pending AS SIGNED), \
                CAST(s.mfa_level > 0 AND NOT u.totp_enabled AS SIGNED) \
         FROM members m JOIN servers s ON s.id = m.server_id JOIN users u ON u.id = m.user_id \
         WHERE m.server_id = ? AND m.user_id = ?",
    )
    .bind(server_id)
    .bind(user_id)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|(t, m)| (t != 0, m != 0)))
}

pub const THREAD_PUBLIC: u8 = 11;
pub const THREAD_PRIVATE: u8 = 12;

/// Permissions inside a thread, from the parent channel's. In threads, "send messages" comes from
/// Send Messages in Threads. Private threads are only for their members and thread managers.
/// Locked threads only take messages from thread managers.
pub fn thread_perms(parent: u64, private: bool, is_member: bool, locked: bool) -> u64 {
    if parent & VIEW_CHANNEL == 0 {
        return 0;
    }
    let manager = parent & (MANAGE_THREADS | ADMINISTRATOR) != 0;
    if private && !is_member && !manager {
        return 0;
    }
    let mut p = parent & !SEND_MESSAGES;
    if parent & SEND_MESSAGES_IN_THREADS != 0 && (!locked || manager) {
        p |= SEND_MESSAGES;
    }
    p
}

/// Stage moderators can bring people up to speak and move them back to the audience.
pub fn is_stage_moderator(p: u64) -> bool {
    p & (ADMINISTRATOR | MANAGE_CHANNELS | MUTE_MEMBERS | MOVE_MEMBERS) != 0
}

/// What @everyone can do in a brand-new server.
pub const DEFAULT_EVERYONE: u64 = CREATE_INVITE
    | ADD_REACTIONS
    | VIEW_CHANNEL
    | SEND_MESSAGES
    | EMBED_LINKS
    | ATTACH_FILES
    | READ_MESSAGE_HISTORY
    | CONNECT
    | SPEAK
    | USE_SOUNDBOARD
    | CHANGE_NICKNAME
    | CREATE_PUBLIC_THREADS
    | CREATE_PRIVATE_THREADS
    | SEND_MESSAGES_IN_THREADS
    | USE_EXTERNAL_APPS;

#[derive(Debug, Clone, Copy)]
pub struct Overwrite {
    pub target_id: u64,
    pub target_type: u8,
    pub allow: u64,
    pub deny: u64,
}

/// Pure permission math, kept separate from the database so it can be tested.
pub fn compute(
    server_id: u64,
    owner_id: u64,
    user_id: u64,
    role_perms: &[(u64, u64)], // (role_id, permissions), including @everyone
    member_roles: &[u64],
    overwrites: &[Overwrite],
) -> u64 {
    if user_id == owner_id {
        return ALL;
    }
    let mut base = role_perms
        .iter()
        .find(|(id, _)| *id == server_id)
        .map(|r| r.1)
        .unwrap_or(0);
    for (rid, p) in role_perms {
        if member_roles.contains(rid) {
            base |= p;
        }
    }
    if base & ADMINISTRATOR != 0 {
        return ALL;
    }
    let mut perms = base;
    if let Some(ow) = overwrites
        .iter()
        .find(|o| o.target_id == server_id && o.target_type == 0)
    {
        perms = (perms & !ow.deny) | ow.allow;
    }
    let (mut allow, mut deny) = (0u64, 0u64);
    for ow in overwrites
        .iter()
        .filter(|o| o.target_type == 0 && member_roles.contains(&o.target_id))
    {
        allow |= ow.allow;
        deny |= ow.deny;
    }
    perms = (perms & !deny) | allow;
    if let Some(ow) = overwrites
        .iter()
        .find(|o| o.target_type == 1 && o.target_id == user_id)
    {
        perms = (perms & !ow.deny) | ow.allow;
    }
    // You can't do anything in a channel you can't see.
    if perms & VIEW_CHANNEL == 0 {
        return 0;
    }
    perms
}

/// Server-level permissions of a member (no channel overwrites). None if not a member.
pub async fn server_perms(db: &MySqlPool, server_id: u64, user_id: u64) -> ApiResult<Option<u64>> {
    let owner: Option<(u64,)> = sqlx::query_as("SELECT owner_id FROM servers WHERE id = ?")
        .bind(server_id)
        .fetch_optional(db)
        .await?;
    let Some((owner_id,)) = owner else {
        return Err(ApiError::NotFound("Server"));
    };
    let Some((timed_out, missing_mfa)) = member_flags(db, server_id, user_id).await? else {
        return Ok(None);
    };
    let (roles, mine) = load_roles(db, server_id, user_id).await?;
    let mut p = compute(server_id, owner_id, user_id, &roles, &mine, &[]);
    if p == 0 && user_id != owner_id {
        // compute() zeroes everything without VIEW_CHANNEL; at server level keep the raw bits.
        p = roles
            .iter()
            .filter(|(id, _)| *id == server_id || mine.contains(id))
            .fold(0, |a, r| a | r.1);
    }
    Ok(Some(restrict(
        p,
        user_id == owner_id,
        timed_out,
        missing_mfa,
    )))
}

async fn load_roles(
    db: &MySqlPool,
    server_id: u64,
    user_id: u64,
) -> ApiResult<(Vec<(u64, u64)>, Vec<u64>)> {
    let roles: Vec<(u64, u64)> =
        sqlx::query_as("SELECT id, permissions FROM roles WHERE server_id = ?")
            .bind(server_id)
            .fetch_all(db)
            .await?;
    let mine: Vec<(u64,)> =
        sqlx::query_as("SELECT role_id FROM member_roles WHERE server_id = ? AND user_id = ?")
            .bind(server_id)
            .bind(user_id)
            .fetch_all(db)
            .await?;
    Ok((roles, mine.into_iter().map(|r| r.0).collect()))
}

/// Channel permissions for a user. DMs: recipients get a fixed set.
/// Returns 0 when the user can't see the channel at all.
pub async fn channel_perms(db: &MySqlPool, channel_id: u64, user_id: u64) -> ApiResult<u64> {
    let ch: Option<(Option<u64>, u8, Option<u64>)> =
        sqlx::query_as("SELECT server_id, type, parent_id FROM channels WHERE id = ?")
            .bind(channel_id)
            .fetch_optional(db)
            .await?;
    let Some((server_id, kind, parent_id)) = ch else {
        return Err(ApiError::NotFound("Channel"));
    };
    if kind == THREAD_PUBLIC || kind == THREAD_PRIVATE {
        let Some(parent) = parent_id else {
            return Ok(0);
        };
        // A thread takes its permissions from the channel it lives in.
        let p = Box::pin(channel_perms(db, parent, user_id)).await?;
        let member: Option<(u64,)> = sqlx::query_as(
            "SELECT user_id FROM thread_members WHERE channel_id = ? AND user_id = ?",
        )
        .bind(channel_id)
        .bind(user_id)
        .fetch_optional(db)
        .await?;
        let state: Option<(bool, bool)> =
            sqlx::query_as("SELECT archived, locked FROM threads WHERE channel_id = ?")
                .bind(channel_id)
                .fetch_optional(db)
                .await?;
        let (_, locked) = state.unwrap_or((false, false));
        return Ok(thread_perms(
            p,
            kind == THREAD_PRIVATE,
            member.is_some(),
            locked,
        ));
    }
    let Some(server_id) = server_id else {
        let r: Option<(u64,)> = sqlx::query_as(
            "SELECT user_id FROM channel_recipients WHERE channel_id = ? AND user_id = ?",
        )
        .bind(channel_id)
        .bind(user_id)
        .fetch_optional(db)
        .await?;
        return Ok(if r.is_some() {
            VIEW_CHANNEL
                | SEND_MESSAGES
                | READ_MESSAGE_HISTORY
                | ADD_REACTIONS
                | EMBED_LINKS
                | ATTACH_FILES
        } else {
            0
        });
    };
    let owner: (u64,) = sqlx::query_as("SELECT owner_id FROM servers WHERE id = ?")
        .bind(server_id)
        .fetch_one(db)
        .await?;
    let Some((timed_out, missing_mfa)) = member_flags(db, server_id, user_id).await? else {
        return Ok(0);
    };
    let (roles, mine) = load_roles(db, server_id, user_id).await?;
    // Overwrites set on the channel itself (category sync comes later).
    let rows: Vec<(u64, u8, u64, u64)> = sqlx::query_as(
        "SELECT target_id, target_type, allow_bits, deny_bits FROM channel_overwrites WHERE channel_id = ?",
    )
    .bind(channel_id)
    .fetch_all(db)
    .await?;
    let overwrites: Vec<Overwrite> = rows
        .into_iter()
        .map(|(target_id, target_type, allow, deny)| Overwrite {
            target_id,
            target_type,
            allow,
            deny,
        })
        .collect();
    let p = compute(server_id, owner.0, user_id, &roles, &mine, &overwrites);
    Ok(restrict(p, user_id == owner.0, timed_out, missing_mfa))
}

pub fn require(perms: u64, needed: u64, what: &str) -> ApiResult<()> {
    if perms & needed == needed {
        Ok(())
    } else {
        Err(ApiError::forbidden(format!(
            "You don't have permission to {what}."
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SERVER: u64 = 100;
    const OWNER: u64 = 1;
    const USER: u64 = 2;
    const MOD_ROLE: u64 = 200;

    #[test]
    fn owner_has_everything() {
        assert_eq!(compute(SERVER, OWNER, OWNER, &[(SERVER, 0)], &[], &[]), ALL);
    }

    #[test]
    fn everyone_role_applies() {
        let p = compute(SERVER, OWNER, USER, &[(SERVER, DEFAULT_EVERYONE)], &[], &[]);
        assert!(p & SEND_MESSAGES != 0);
        assert!(p & MANAGE_MESSAGES == 0);
    }

    #[test]
    fn admin_role_grants_all() {
        let roles = [(SERVER, DEFAULT_EVERYONE), (MOD_ROLE, ADMINISTRATOR)];
        assert_eq!(compute(SERVER, OWNER, USER, &roles, &[MOD_ROLE], &[]), ALL);
    }

    #[test]
    fn overwrites_hide_and_reveal() {
        let roles = [(SERVER, DEFAULT_EVERYONE), (MOD_ROLE, 0)];
        let hide = Overwrite {
            target_id: SERVER,
            target_type: 0,
            allow: 0,
            deny: VIEW_CHANNEL,
        };
        let reveal = Overwrite {
            target_id: MOD_ROLE,
            target_type: 0,
            allow: VIEW_CHANNEL,
            deny: 0,
        };
        assert_eq!(compute(SERVER, OWNER, USER, &roles, &[], &[hide]), 0);
        assert!(
            compute(SERVER, OWNER, USER, &roles, &[MOD_ROLE], &[hide, reveal]) & VIEW_CHANNEL != 0
        );
    }

    #[test]
    fn timeouts_and_mfa() {
        let roles = [(SERVER, DEFAULT_EVERYONE | KICK_MEMBERS)];
        let p = compute(SERVER, OWNER, USER, &roles, &[], &[]);
        assert_eq!(
            restrict(p, false, true, false),
            VIEW_CHANNEL | READ_MESSAGE_HISTORY
        );
        assert_eq!(restrict(p, false, false, true) & KICK_MEMBERS, 0);
        assert!(restrict(p, false, false, true) & SEND_MESSAGES != 0);
        assert_eq!(restrict(ALL, true, true, true), ALL);
        // Admins aren't timed out, but do lose admin without 2FA.
        assert_eq!(restrict(ALL, false, true, false), ALL);
        assert_eq!(restrict(ALL, false, false, true) & ADMINISTRATOR, 0);
    }

    #[test]
    fn threads() {
        let everyone =
            VIEW_CHANNEL | SEND_MESSAGES | SEND_MESSAGES_IN_THREADS | READ_MESSAGE_HISTORY;
        assert!(thread_perms(everyone, false, false, false) & SEND_MESSAGES != 0);
        assert_eq!(
            thread_perms(everyone & !SEND_MESSAGES_IN_THREADS, false, false, false) & SEND_MESSAGES,
            0
        );
        // Announcement-style: no Send Messages in the channel, but threads allowed.
        assert!(thread_perms(everyone & !SEND_MESSAGES, false, false, false) & SEND_MESSAGES != 0);
        assert_eq!(
            thread_perms(everyone, true, false, false),
            0,
            "private threads hide from non-members"
        );
        assert!(thread_perms(everyone, true, true, false) & VIEW_CHANNEL != 0);
        assert!(thread_perms(everyone | MANAGE_THREADS, true, false, false) & VIEW_CHANNEL != 0);
        assert_eq!(
            thread_perms(everyone, false, true, true) & SEND_MESSAGES,
            0,
            "locked"
        );
        assert!(thread_perms(everyone | MANAGE_THREADS, false, true, true) & SEND_MESSAGES != 0);
        assert_eq!(thread_perms(0, false, true, false), 0);
    }

    #[test]
    fn member_overwrite_wins() {
        let roles = [(SERVER, DEFAULT_EVERYONE)];
        let mute = Overwrite {
            target_id: USER,
            target_type: 1,
            allow: 0,
            deny: SEND_MESSAGES,
        };
        assert_eq!(
            compute(SERVER, OWNER, USER, &roles, &[], &[mute]) & SEND_MESSAGES,
            0
        );
    }
}
