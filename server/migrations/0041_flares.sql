-- Flares (server boosting) and Flare Levels.

-- One row per Flare someone has to give: from a Flare subscription, the free monthly Flare that
-- comes with Phoenix Plus, or one handed out by staff.
CREATE TABLE flares (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    user_id         BIGINT UNSIGNED NOT NULL,
    -- subscription, plus, staff
    source          VARCHAR(16)     NOT NULL,
    subscription_id BIGINT UNSIGNED NULL,
    server_id       BIGINT UNSIGNED NULL,
    applied_at      DATETIME(3)     NULL,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_flares_user (user_id),
    KEY ix_flares_server (server_id),
    KEY ix_flares_sub (subscription_id),
    CONSTRAINT fk_flares_user FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE,
    CONSTRAINT fk_flares_server FOREIGN KEY (server_id) REFERENCES servers(id) ON DELETE SET NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

ALTER TABLE servers
    ADD COLUMN flare_count          INT UNSIGNED     NOT NULL DEFAULT 0,
    ADD COLUMN flare_level          TINYINT UNSIGNED NOT NULL DEFAULT 0,
    -- When the server has fewer Flares than its level needs, it keeps the level until this time.
    ADD COLUMN flare_level_drops_at DATETIME(3)      NULL,
    -- Level 2: a banner at the top of the channel list. Level 3: phoenix.example/invite/<vanity_code>.
    ADD COLUMN banner_url           VARCHAR(512)     NULL,
    ADD COLUMN vanity_code          VARCHAR(32)      NULL,
    ADD UNIQUE KEY uq_servers_vanity (vanity_code);

-- Since when this person has been giving Flares without a break (for the growing Flare badge).
ALTER TABLE users ADD COLUMN flaring_since DATETIME(3) NULL;
