-- Phase 5: applications, bots, slash commands, and interactions.

-- Bot accounts are users with bot = TRUE. They can't log in with a password; they use a bot token.
ALTER TABLE users ADD COLUMN bot BOOLEAN NOT NULL DEFAULT FALSE;

-- An application made in the developer portal. Its id is also its bot user's id.
CREATE TABLE applications (
    id                BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    owner_id          BIGINT UNSIGNED NOT NULL,
    name              VARCHAR(32)     NOT NULL,
    description       VARCHAR(400)    NOT NULL DEFAULT '',
    icon_url          VARCHAR(255)    NULL,
    -- SHA-256 of the bot token; the token itself is shown once.
    bot_token_hash    BINARY(32)      NULL,
    -- Ed25519 key pair (hex) used to sign requests to the interactions endpoint.
    public_key        CHAR(64)        NOT NULL,
    private_key       CHAR(64)        NOT NULL,
    -- Receive interactions over HTTP instead of the gateway.
    interactions_url  VARCHAR(512)    NULL,
    -- Anyone can add the bot (FALSE: only the owner).
    bot_public        BOOLEAN         NOT NULL DEFAULT TRUE,
    -- Privileged gateway intents the developer turned on (Discord's bit values).
    flags             INT UNSIGNED    NOT NULL DEFAULT 0,
    -- Permissions asked for by default when someone adds the bot.
    default_permissions BIGINT UNSIGNED NOT NULL DEFAULT 0,
    -- OAuth2 redirect URLs (JSON array).
    redirect_uris     TEXT            NULL,
    created_at        DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_applications_owner (owner_id),
    UNIQUE KEY uq_applications_token (bot_token_hash),
    CONSTRAINT fk_applications_owner FOREIGN KEY (owner_id) REFERENCES users(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- Slash commands (type 1), user commands (2), and message commands (3).
-- server_id 0 means global (every server the app is in, and DMs if dm_permission).
CREATE TABLE application_commands (
    id                BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    application_id    BIGINT UNSIGNED NOT NULL,
    server_id         BIGINT UNSIGNED NOT NULL DEFAULT 0,
    type              TINYINT UNSIGNED NOT NULL DEFAULT 1,
    name              VARCHAR(32)     NOT NULL,
    description       VARCHAR(100)    NOT NULL DEFAULT '',
    -- JSON array of options in Discord's shape.
    options           TEXT            NULL,
    -- Members need these bits to see the command (NULL: everyone).
    default_member_permissions BIGINT UNSIGNED NULL,
    dm_permission     BOOLEAN         NOT NULL DEFAULT TRUE,
    nsfw              BOOLEAN         NOT NULL DEFAULT FALSE,
    version           BIGINT UNSIGNED NOT NULL,
    created_at        DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    UNIQUE KEY uq_commands_name (application_id, server_id, type, name),
    KEY ix_commands_server (server_id),
    CONSTRAINT fk_commands_app FOREIGN KEY (application_id) REFERENCES applications(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- Apps added to a server. The bot (if the "bot" scope was used) is also a normal member.
CREATE TABLE app_installs (
    application_id    BIGINT UNSIGNED NOT NULL,
    server_id         BIGINT UNSIGNED NOT NULL,
    added_by          BIGINT UNSIGNED NULL,
    scopes            VARCHAR(255)    NOT NULL DEFAULT '',
    created_at        DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    PRIMARY KEY (application_id, server_id),
    KEY ix_app_installs_server (server_id),
    CONSTRAINT fk_app_installs_app FOREIGN KEY (application_id) REFERENCES applications(id) ON DELETE CASCADE,
    CONSTRAINT fk_app_installs_server FOREIGN KEY (server_id) REFERENCES servers(id) ON DELETE CASCADE
) ENGINE=InnoDB;

-- A command run, button click, or form submit, kept for 15 minutes so the app can answer and follow up.
CREATE TABLE interactions (
    id                BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    application_id    BIGINT UNSIGNED NOT NULL,
    type              TINYINT UNSIGNED NOT NULL,
    token             VARCHAR(100)    NOT NULL,
    user_id           BIGINT UNSIGNED NOT NULL,
    channel_id        BIGINT UNSIGNED NOT NULL,
    server_id         BIGINT UNSIGNED NULL,
    -- The message a component was on.
    message_id        BIGINT UNSIGNED NULL,
    -- The command name, for "used /name" on the reply.
    name              VARCHAR(100)    NULL,
    -- 0 waiting, 1 answered, 2 deferred.
    state             TINYINT UNSIGNED NOT NULL DEFAULT 0,
    -- The first reply's id, and whether only the user can see it.
    original_id       BIGINT UNSIGNED NULL,
    ephemeral         BOOLEAN         NOT NULL DEFAULT FALSE,
    -- The client's nonce, echoed in INTERACTION_SUCCESS / INTERACTION_FAILURE.
    nonce             VARCHAR(64)     NULL,
    created_at        DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_interactions_created (created_at),
    CONSTRAINT fk_interactions_app FOREIGN KEY (application_id) REFERENCES applications(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- Ephemeral replies ("Only you can see this") are kept here, not in messages, and expire with the interaction.
CREATE TABLE ephemeral_messages (
    id                BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    interaction_id    BIGINT UNSIGNED NOT NULL,
    user_id           BIGINT UNSIGNED NOT NULL,
    -- The whole message JSON as sent to the client.
    body              MEDIUMTEXT      NOT NULL,
    created_at        DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_ephemeral_interaction (interaction_id),
    CONSTRAINT fk_ephemeral_interaction FOREIGN KEY (interaction_id) REFERENCES interactions(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- Buttons and menus on a message (JSON, Discord's component shape), the app that sent it, and the
-- command it answers ({ id, type, name, user_id }).
ALTER TABLE messages
    ADD COLUMN components     TEXT            NULL,
    ADD COLUMN application_id BIGINT UNSIGNED NULL,
    ADD COLUMN interaction    TEXT            NULL;

-- A role made for a bot when it's added. It goes away when the bot leaves, and can't be given to anyone else.
ALTER TABLE roles ADD COLUMN bot_id BIGINT UNSIGNED NULL;
