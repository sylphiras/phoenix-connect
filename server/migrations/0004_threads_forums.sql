-- Phase 3: threads, forum channels, and media channels.
-- Threads are channels (type 11 public, 12 private) whose parent_id is the channel they live in.

CREATE TABLE threads (
    channel_id            BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    archived              BOOLEAN         NOT NULL DEFAULT FALSE,
    locked                BOOLEAN         NOT NULL DEFAULT FALSE,
    auto_archive_minutes  INT UNSIGNED    NOT NULL DEFAULT 4320,
    message_count         INT UNSIGNED    NOT NULL DEFAULT 0,
    applied_tags          TEXT            NULL,     -- JSON array of tag ids (forum and media posts)
    last_activity_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    archived_at           DATETIME(3)     NULL,
    created_at            DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_threads_active (archived, last_activity_at),
    CONSTRAINT fk_threads_channel FOREIGN KEY (channel_id) REFERENCES channels(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE thread_members (
    channel_id      BIGINT UNSIGNED NOT NULL,
    user_id         BIGINT UNSIGNED NOT NULL,
    joined_at       DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    PRIMARY KEY (channel_id, user_id),
    KEY ix_thread_members_user (user_id),
    CONSTRAINT fk_thread_members_channel FOREIGN KEY (channel_id) REFERENCES channels(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- Forum and media channels: the tags posts can use, and how posts are sorted by default.
ALTER TABLE channels
    ADD COLUMN available_tags TEXT NULL,
    ADD COLUMN default_sort TINYINT UNSIGNED NOT NULL DEFAULT 0,
    ADD KEY ix_channels_parent (parent_id);

-- Everyone can create and talk in threads by default (Discord's bits 35, 36 and 38).
UPDATE roles SET permissions = permissions | (1 << 35) | (1 << 36) | (1 << 38) WHERE id = server_id;
