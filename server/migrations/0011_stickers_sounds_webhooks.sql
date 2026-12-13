-- Stickers, the soundboard, and channel webhooks.

CREATE TABLE stickers (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    server_id       BIGINT UNSIGNED NOT NULL,
    name            VARCHAR(30)     NOT NULL,
    description     VARCHAR(100)    NULL,
    -- An emoji people can search the sticker by (Discord calls these "tags").
    tags            VARCHAR(64)     NOT NULL DEFAULT '',
    url             VARCHAR(255)    NOT NULL,
    -- 1 PNG, 2 animated PNG, 4 GIF, 5 WebP (Discord's format numbers where they exist)
    format          TINYINT UNSIGNED NOT NULL DEFAULT 1,
    creator_id      BIGINT UNSIGNED NULL,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    UNIQUE KEY uq_stickers_name (server_id, name),
    CONSTRAINT fk_stickers_server FOREIGN KEY (server_id) REFERENCES servers(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- The sticker sent with a message, as JSON text ({ id, name, format, url }), so it still shows if the sticker is removed later.
ALTER TABLE messages ADD COLUMN sticker TEXT NULL;

CREATE TABLE soundboard_sounds (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    server_id       BIGINT UNSIGNED NOT NULL,
    name            VARCHAR(32)     NOT NULL,
    emoji           VARCHAR(64)     NULL,
    -- 0.0 to 1.0
    volume          FLOAT           NOT NULL DEFAULT 1,
    url             VARCHAR(255)    NOT NULL,
    creator_id      BIGINT UNSIGNED NULL,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    UNIQUE KEY uq_sounds_name (server_id, name),
    CONSTRAINT fk_sounds_server FOREIGN KEY (server_id) REFERENCES servers(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE webhooks (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    server_id       BIGINT UNSIGNED NOT NULL,
    channel_id      BIGINT UNSIGNED NOT NULL,
    name            VARCHAR(80)     NOT NULL,
    avatar_url      VARCHAR(255)    NULL,
    token           VARCHAR(80)     NOT NULL,
    creator_id      BIGINT UNSIGNED NOT NULL,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_webhooks_channel (channel_id),
    CONSTRAINT fk_webhooks_server FOREIGN KEY (server_id) REFERENCES servers(id) ON DELETE CASCADE,
    CONSTRAINT fk_webhooks_channel FOREIGN KEY (channel_id) REFERENCES channels(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- Messages a webhook posted: which webhook, and the name and avatar it posted with (JSON text).
ALTER TABLE messages
    ADD COLUMN webhook_id BIGINT UNSIGNED NULL,
    ADD COLUMN webhook_author TEXT NULL;

-- Everyone can use the soundboard by default (bit 42), in servers that already exist too.
UPDATE roles SET permissions = permissions | (1 << 42) WHERE id = server_id;
