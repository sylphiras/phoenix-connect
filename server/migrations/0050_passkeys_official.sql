-- Passkeys (WebAuthn) for signing in without a password, and the instance's official account.

CREATE TABLE passkeys (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    user_id         BIGINT UNSIGNED NOT NULL,
    -- The authenticator's credential id (raw bytes, up to 1023 by spec; real ones are far shorter).
    credential_id   VARBINARY(1023) NOT NULL,
    -- The COSE public key exactly as the authenticator sent it.
    public_key      BLOB            NOT NULL,
    alg             INT             NOT NULL,
    sign_count      BIGINT UNSIGNED NOT NULL DEFAULT 0,
    name            VARCHAR(64)     NOT NULL,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    last_used_at    DATETIME(3)     NULL,
    UNIQUE KEY uq_passkeys_credential (credential_id),
    KEY ix_passkeys_user (user_id),
    CONSTRAINT fk_passkeys_user FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) ENGINE=InnoDB;

-- The official account posts announcements from the owner and staff into people's DMs.
-- Nobody can log in as it or message it.
ALTER TABLE users ADD COLUMN official BOOLEAN NOT NULL DEFAULT FALSE;

-- What staff sent as the official account, for the dashboard's history.
CREATE TABLE official_messages (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    sender_id       BIGINT UNSIGNED NULL,
    -- NULL means everyone.
    recipient_id    BIGINT UNSIGNED NULL,
    content         TEXT            NOT NULL,
    delivered       INT UNSIGNED    NOT NULL DEFAULT 0,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_official_created (created_at)
) ENGINE=InnoDB;
