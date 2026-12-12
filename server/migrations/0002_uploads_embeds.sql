-- Phase 1: file uploads, link previews, and instance settings.

CREATE TABLE attachments (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    channel_id      BIGINT UNSIGNED NOT NULL,
    message_id      BIGINT UNSIGNED NULL,
    uploader_id     BIGINT UNSIGNED NOT NULL,
    filename        VARCHAR(255)    NOT NULL,
    content_type    VARCHAR(127)    NOT NULL,
    size            BIGINT UNSIGNED NOT NULL,
    width           INT UNSIGNED    NULL,
    height          INT UNSIGNED    NULL,
    description     VARCHAR(1024)   NULL,
    sha256          BINARY(32)      NOT NULL,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_attachments_message (message_id),
    KEY ix_attachments_unlinked (message_id, created_at)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

ALTER TABLE messages ADD COLUMN embeds TEXT NULL;

-- Key/value settings the server manages itself (for example the URL-signing secret).
CREATE TABLE instance_settings (
    name            VARCHAR(64)     NOT NULL PRIMARY KEY,
    value           TEXT            NOT NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
