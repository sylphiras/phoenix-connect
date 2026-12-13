-- Phase 6 privacy: end-to-end encrypted DMs, device keys, and disappearing messages.

-- Each browser or app a person signs in on makes its own key pair. Only the public halves are
-- stored here; private keys never leave the device.
CREATE TABLE user_devices (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    user_id         BIGINT UNSIGNED NOT NULL,
    name            VARCHAR(64)     NOT NULL,
    -- ECDH P-256 public key (raw, base64) used to send this device message keys.
    identity_key    VARCHAR(255)    NOT NULL,
    -- ECDSA P-256 public key (raw, base64) this device signs its messages with.
    signing_key     VARCHAR(255)    NOT NULL,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    last_seen_at    DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_devices_user (user_id),
    CONSTRAINT fk_devices_user FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- DMs and group DMs: whether new messages are end-to-end encrypted.
ALTER TABLE channels ADD COLUMN e2ee BOOLEAN NOT NULL DEFAULT FALSE;
-- Messages sent while this is set disappear this many seconds after they're sent (0 = off).
ALTER TABLE channels ADD COLUMN disappear_seconds INT UNSIGNED NOT NULL DEFAULT 0;

-- The encrypted envelope (JSON) of an end-to-end encrypted message; `content` is empty for these.
ALTER TABLE messages ADD COLUMN e2ee MEDIUMTEXT NULL;
-- When a disappearing message is deleted.
ALTER TABLE messages ADD COLUMN expires_at DATETIME(3) NULL;
CREATE INDEX ix_messages_expires ON messages (expires_at);
