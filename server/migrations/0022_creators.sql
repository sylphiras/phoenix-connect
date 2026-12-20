-- Phase 6 creator tools: server subscriptions (tiers), tip jars, and content drops.
-- Money itself (charges, the 15% platform cut, balances, and payouts) lives in the payments
-- and marketplace tables (Phase 8); these tables only track what was bought.

CREATE TABLE creator_settings (
    server_id       BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    tips_enabled    BOOLEAN         NOT NULL DEFAULT FALSE,
    -- Smallest tip, in cents.
    tip_min_cents   INT UNSIGNED    NOT NULL DEFAULT 100,
    -- A short thank-you shown on the support page.
    about           VARCHAR(1000)   NULL,
    CONSTRAINT fk_creator_settings_server FOREIGN KEY (server_id) REFERENCES servers(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE creator_tiers (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    server_id       BIGINT UNSIGNED NOT NULL,
    name            VARCHAR(64)     NOT NULL,
    description     VARCHAR(1000)   NULL,
    -- Monthly price in cents.
    price_cents     INT UNSIGNED    NOT NULL,
    -- Subscribers get this role (and through it, exclusive channels and perks).
    role_id         BIGINT UNSIGNED NULL,
    position        INT             NOT NULL DEFAULT 0,
    -- Retired tiers keep their subscribers but can't be joined.
    active          BOOLEAN         NOT NULL DEFAULT TRUE,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_tiers_server (server_id),
    CONSTRAINT fk_creator_tiers_server FOREIGN KEY (server_id) REFERENCES servers(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE creator_subscriptions (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    server_id       BIGINT UNSIGNED NOT NULL,
    tier_id         BIGINT UNSIGNED NOT NULL,
    user_id         BIGINT UNSIGNED NOT NULL,
    -- active, canceled (runs until the period ends), ended
    status          VARCHAR(10)     NOT NULL DEFAULT 'active',
    started_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    current_period_end DATETIME(3)  NULL,
    ended_at        DATETIME(3)     NULL,
    UNIQUE KEY uq_sub (server_id, user_id),
    KEY ix_subs_tier (tier_id),
    CONSTRAINT fk_creator_subs_server FOREIGN KEY (server_id) REFERENCES servers(id) ON DELETE CASCADE,
    CONSTRAINT fk_creator_subs_tier FOREIGN KEY (tier_id) REFERENCES creator_tiers(id) ON DELETE CASCADE,
    CONSTRAINT fk_creator_subs_user FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE creator_tips (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    server_id       BIGINT UNSIGNED NOT NULL,
    user_id         BIGINT UNSIGNED NOT NULL,
    amount_cents    INT UNSIGNED    NOT NULL,
    message         VARCHAR(300)    NULL,
    payment_id      BIGINT UNSIGNED NULL,
    -- Set once the money arrives; unpaid tips are cleaned up after a day.
    paid            BOOLEAN         NOT NULL DEFAULT FALSE,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_tips_server (server_id, created_at),
    CONSTRAINT fk_creator_tips_server FOREIGN KEY (server_id) REFERENCES servers(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- Content drops: scheduled posts, optionally shown early in a subscriber channel.
CREATE TABLE content_drops (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    server_id       BIGINT UNSIGNED NOT NULL,
    author_id       BIGINT UNSIGNED NOT NULL,
    title           VARCHAR(200)    NOT NULL,
    content         TEXT            NOT NULL,
    -- Where and when everyone sees it.
    channel_id      BIGINT UNSIGNED NOT NULL,
    publish_at      DATETIME(3)     NOT NULL,
    -- Early access: posted here this many hours before publish_at.
    early_channel_id BIGINT UNSIGNED NULL,
    early_hours     INT UNSIGNED    NOT NULL DEFAULT 0,
    -- 0 scheduled, 1 early access posted, 2 published
    status          TINYINT UNSIGNED NOT NULL DEFAULT 0,
    early_message_id BIGINT UNSIGNED NULL,
    message_id      BIGINT UNSIGNED NULL,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_drops_server (server_id),
    KEY ix_drops_due (status, publish_at),
    CONSTRAINT fk_creator_drops_server FOREIGN KEY (server_id) REFERENCES servers(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
