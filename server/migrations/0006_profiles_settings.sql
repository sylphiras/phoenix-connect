-- Profiles and settings: accent colors, synced user settings, and private notes about other people.

ALTER TABLE users
    ADD COLUMN accent_color INT UNSIGNED NULL,
    ADD COLUMN settings     TEXT         NULL;   -- JSON, synced across devices

CREATE TABLE user_notes (
    user_id     BIGINT UNSIGNED NOT NULL,
    target_id   BIGINT UNSIGNED NOT NULL,
    note        VARCHAR(256)    NOT NULL,
    updated_at  DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3) ON UPDATE CURRENT_TIMESTAMP(3),
    PRIMARY KEY (user_id, target_id),
    CONSTRAINT fk_notes_user FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
