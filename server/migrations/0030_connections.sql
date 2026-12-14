-- Connected accounts (GitHub, Twitch, Spotify, Steam, ...), shown on profiles.

CREATE TABLE user_connections (
    id               BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    user_id          BIGINT UNSIGNED NOT NULL,
    -- github, twitch, spotify, reddit, youtube, steam
    type             VARCHAR(16)     NOT NULL,
    account_id       VARCHAR(64)     NOT NULL,
    name             VARCHAR(100)    NOT NULL,
    url              VARCHAR(255)    NULL,
    -- 1: everyone can see it on your profile, 0: only you
    visibility       TINYINT UNSIGNED NOT NULL DEFAULT 1,
    -- Show what you're doing there as your activity (Spotify listening).
    show_activity    BOOLEAN         NOT NULL DEFAULT TRUE,
    -- Only kept for services Phoenix reads from after linking (Spotify).
    access_token     TEXT            NULL,
    refresh_token    TEXT            NULL,
    token_expires_at DATETIME(3)     NULL,
    created_at       DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    UNIQUE KEY uq_user_connections (user_id, type, account_id),
    KEY ix_user_connections_type (type),
    CONSTRAINT fk_user_connections_user FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
