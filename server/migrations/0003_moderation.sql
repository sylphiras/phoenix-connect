-- Phase 3: moderation. Bans, timeouts, the server audit log, AutoMod, raid protection, mod notes.

ALTER TABLE servers
    ADD COLUMN verification_level TINYINT UNSIGNED NOT NULL DEFAULT 0,
    ADD COLUMN mfa_level          TINYINT UNSIGNED NOT NULL DEFAULT 0,
    ADD COLUMN raid_protection    BOOLEAN          NOT NULL DEFAULT TRUE,
    ADD COLUMN alert_channel_id   BIGINT UNSIGNED  NULL,
    ADD COLUMN joins_paused_until DATETIME(3)      NULL;

ALTER TABLE members
    ADD COLUMN communication_disabled_until DATETIME(3) NULL;

CREATE TABLE bans (
    server_id       BIGINT UNSIGNED NOT NULL,
    user_id         BIGINT UNSIGNED NOT NULL,
    reason          VARCHAR(512)    NULL,
    moderator_id    BIGINT UNSIGNED NOT NULL,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    PRIMARY KEY (server_id, user_id),
    CONSTRAINT fk_bans_server FOREIGN KEY (server_id) REFERENCES servers(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE audit_log (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    server_id       BIGINT UNSIGNED NOT NULL,
    actor_id        BIGINT UNSIGNED NULL,          -- NULL for AutoMod and raid protection
    action          VARCHAR(48)     NOT NULL,
    target_id       BIGINT UNSIGNED NULL,
    reason          VARCHAR(512)    NULL,
    changes         TEXT            NULL,          -- JSON
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_audit_server (server_id, id),
    KEY ix_audit_target (server_id, target_id),
    CONSTRAINT fk_audit_server FOREIGN KEY (server_id) REFERENCES servers(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE automod_rules (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    server_id       BIGINT UNSIGNED NOT NULL,
    name            VARCHAR(100)    NOT NULL,
    enabled         BOOLEAN         NOT NULL DEFAULT TRUE,
    kind            VARCHAR(16)     NOT NULL,      -- keyword, regex, mention_spam, links, spam
    config          TEXT            NOT NULL,      -- JSON, depends on kind
    actions         TEXT            NOT NULL,      -- JSON: { block, alert, timeout_seconds, message }
    exempt_roles    TEXT            NOT NULL,      -- JSON array of role ids
    exempt_channels TEXT            NOT NULL,      -- JSON array of channel ids
    creator_id      BIGINT UNSIGNED NOT NULL,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_automod_server (server_id),
    CONSTRAINT fk_automod_server FOREIGN KEY (server_id) REFERENCES servers(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE member_notes (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    server_id       BIGINT UNSIGNED NOT NULL,
    user_id         BIGINT UNSIGNED NOT NULL,
    author_id       BIGINT UNSIGNED NOT NULL,
    content         VARCHAR(1000)   NOT NULL,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_notes_member (server_id, user_id),
    CONSTRAINT fk_notes_server FOREIGN KEY (server_id) REFERENCES servers(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- 0 = normal message, 24 = AutoMod / safety alert (same numbers as Discord's message types).
ALTER TABLE messages ADD COLUMN type TINYINT UNSIGNED NOT NULL DEFAULT 0;
