-- Phase 3: community servers, rules screening, welcome screen, discovery, join messages, scheduled events.

ALTER TABLE servers
    ADD COLUMN community          BOOLEAN          NOT NULL DEFAULT FALSE,
    ADD COLUMN discoverable       BOOLEAN          NOT NULL DEFAULT FALSE,
    ADD COLUMN discovery_category VARCHAR(32)      NULL,
    ADD COLUMN discovery_keywords VARCHAR(200)     NULL,
    ADD COLUMN rules_channel_id   BIGINT UNSIGNED  NULL,
    ADD COLUMN system_channel_id  BIGINT UNSIGNED  NULL,
    ADD COLUMN join_messages      BOOLEAN          NOT NULL DEFAULT TRUE,
    ADD COLUMN screening          TEXT             NULL,  -- JSON { enabled, description, rules: [string] }
    ADD COLUMN welcome_screen     TEXT             NULL,  -- JSON { enabled, description, channels: [{ channel_id, description, emoji }] }
    ADD KEY ix_servers_discovery (discoverable, discovery_category);

-- Members who joined while rules screening was on, and haven't accepted the rules yet.
ALTER TABLE members
    ADD COLUMN pending BOOLEAN NOT NULL DEFAULT FALSE;

-- Existing servers post join messages in their first text channel.
UPDATE servers s SET system_channel_id = (
    SELECT MIN(c.id) FROM channels c WHERE c.server_id = s.id AND c.type = 0
);

CREATE TABLE scheduled_events (
    id              BIGINT UNSIGNED  NOT NULL PRIMARY KEY,
    server_id       BIGINT UNSIGNED  NOT NULL,
    channel_id      BIGINT UNSIGNED  NULL,          -- stage or voice channel; NULL for external events
    creator_id      BIGINT UNSIGNED  NOT NULL,
    name            VARCHAR(100)     NOT NULL,
    description     VARCHAR(1000)    NULL,
    entity_type     TINYINT UNSIGNED NOT NULL,      -- 1 stage, 2 voice, 3 external
    location        VARCHAR(100)     NULL,          -- external events only
    start_at        DATETIME(3)      NOT NULL,
    end_at          DATETIME(3)      NULL,
    status          TINYINT UNSIGNED NOT NULL DEFAULT 1,  -- 1 scheduled, 2 active, 3 completed, 4 canceled
    recurrence      TINYINT UNSIGNED NOT NULL DEFAULT 0,  -- 0 none, 1 daily, 2 weekly, 3 every two weeks, 4 monthly
    reminded        BOOLEAN          NOT NULL DEFAULT FALSE,
    created_at      DATETIME(3)      NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_events_server (server_id, status, start_at),
    KEY ix_events_due (status, start_at),
    CONSTRAINT fk_events_server FOREIGN KEY (server_id) REFERENCES servers(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE scheduled_event_users (
    event_id        BIGINT UNSIGNED NOT NULL,
    user_id         BIGINT UNSIGNED NOT NULL,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    PRIMARY KEY (event_id, user_id),
    KEY ix_event_users_user (user_id),
    CONSTRAINT fk_event_users_event FOREIGN KEY (event_id) REFERENCES scheduled_events(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
