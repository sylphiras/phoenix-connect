-- Phase 5: the App Directory, user-installable apps, and OAuth2 sign-in for apps.

-- integration_types: bit 0 = can be added to servers, bit 1 = people can add it to their own account.
ALTER TABLE applications
    ADD COLUMN integration_types   TINYINT UNSIGNED NOT NULL DEFAULT 1,
    -- SHA-256 of the OAuth2 client secret (shown once in the portal).
    ADD COLUMN client_secret_hash  BINARY(32)       NULL,
    -- App Directory listing.
    ADD COLUMN directory_listed    BOOLEAN          NOT NULL DEFAULT FALSE,
    -- Staff took the listing down (the app keeps working).
    ADD COLUMN directory_hidden    BOOLEAN          NOT NULL DEFAULT FALSE,
    ADD COLUMN directory_summary   VARCHAR(120)     NOT NULL DEFAULT '',
    ADD COLUMN directory_details   TEXT             NULL,
    ADD COLUMN directory_category  VARCHAR(24)      NULL,
    -- JSON array of up to 5 short tags.
    ADD COLUMN directory_tags      VARCHAR(255)     NULL,
    ADD COLUMN website_url         VARCHAR(512)     NULL,
    ADD COLUMN support_url         VARCHAR(512)     NULL,
    ADD COLUMN privacy_url         VARCHAR(512)     NULL,
    ADD COLUMN terms_url           VARCHAR(512)     NULL,
    ADD COLUMN listed_at           DATETIME(3)      NULL,
    ADD KEY ix_applications_directory (directory_listed, directory_hidden);

-- Where a command can be used. integration_types as above. contexts: bit 0 = servers,
-- bit 1 = DMs with the app's bot, bit 2 = other DMs and group DMs.
ALTER TABLE application_commands
    ADD COLUMN integration_types   TINYINT UNSIGNED NOT NULL DEFAULT 1,
    ADD COLUMN contexts            TINYINT UNSIGNED NOT NULL DEFAULT 7;
UPDATE application_commands SET contexts = 1 WHERE dm_permission = FALSE;

-- Apps people added to their own account: their commands work for them everywhere.
CREATE TABLE user_app_installs (
    application_id  BIGINT UNSIGNED NOT NULL,
    user_id         BIGINT UNSIGNED NOT NULL,
    scopes          VARCHAR(255)    NOT NULL DEFAULT '',
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    PRIMARY KEY (application_id, user_id),
    KEY ix_user_app_installs_user (user_id),
    CONSTRAINT fk_user_installs_app FOREIGN KEY (application_id) REFERENCES applications(id) ON DELETE CASCADE,
    CONSTRAINT fk_user_installs_user FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) ENGINE=InnoDB;

-- An interaction that came through a user install (not the server's).
ALTER TABLE interactions ADD COLUMN via_user BOOLEAN NOT NULL DEFAULT FALSE;

-- OAuth2 authorization codes (10 minutes, used once) and access tokens. Only hashes are stored.
CREATE TABLE oauth_codes (
    code_hash       BINARY(32)      NOT NULL PRIMARY KEY,
    application_id  BIGINT UNSIGNED NOT NULL,
    user_id         BIGINT UNSIGNED NOT NULL,
    redirect_uri    VARCHAR(512)    NOT NULL,
    scopes          VARCHAR(255)    NOT NULL,
    -- PKCE (S256 only).
    code_challenge  VARCHAR(128)    NULL,
    expires_at      DATETIME(3)     NOT NULL,
    CONSTRAINT fk_oauth_codes_app FOREIGN KEY (application_id) REFERENCES applications(id) ON DELETE CASCADE,
    CONSTRAINT fk_oauth_codes_user FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE oauth_tokens (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    access_hash     BINARY(32)      NOT NULL,
    refresh_hash    BINARY(32)      NOT NULL,
    application_id  BIGINT UNSIGNED NOT NULL,
    user_id         BIGINT UNSIGNED NOT NULL,
    scopes          VARCHAR(255)    NOT NULL,
    expires_at      DATETIME(3)     NOT NULL,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    UNIQUE KEY uq_oauth_access (access_hash),
    UNIQUE KEY uq_oauth_refresh (refresh_hash),
    KEY ix_oauth_tokens_user (user_id),
    CONSTRAINT fk_oauth_tokens_app FOREIGN KEY (application_id) REFERENCES applications(id) ON DELETE CASCADE,
    CONSTRAINT fk_oauth_tokens_user FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) ENGINE=InnoDB;

-- Use External Apps (Discord's bit 50): without it, apps someone added to their own account
-- only answer them privately in this server. Everyone has it by default.
UPDATE roles SET permissions = permissions | (1 << 50) WHERE id = server_id;
