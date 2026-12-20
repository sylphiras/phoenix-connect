-- Servers brought over from Discord, from a template link or with a Discord bot.
-- The bot token is never stored: it lives in memory while the import runs.
CREATE TABLE server_imports (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    server_id       BIGINT UNSIGNED NOT NULL,
    user_id         BIGINT UNSIGNED NOT NULL,
    -- 'template' or 'bot'
    source          VARCHAR(16)     NOT NULL,
    -- The template code or the Discord server id.
    source_id       VARCHAR(40)     NOT NULL,
    source_name     VARCHAR(100)    NOT NULL,
    -- running, done, failed, cancelled
    status          VARCHAR(16)     NOT NULL DEFAULT 'running',
    options         TEXT            NULL,
    -- JSON: what has been copied so far, and any warnings.
    progress        TEXT            NULL,
    error           VARCHAR(512)    NULL,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    finished_at     DATETIME(3)     NULL,
    KEY ix_server_imports_server (server_id),
    CONSTRAINT fk_server_imports_server FOREIGN KEY (server_id) REFERENCES servers(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
