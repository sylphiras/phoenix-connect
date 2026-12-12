-- Phoenix Connect: initial schema (Phase 0 + Phase 1 core chat)
-- All ids are 64-bit snowflakes (see src/ids.rs). Times are UTC.

CREATE TABLE users (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    username        VARCHAR(32)  NOT NULL,
    display_name    VARCHAR(64)  NULL,
    email           VARCHAR(255) NOT NULL,
    password_hash   VARCHAR(255) NOT NULL,
    avatar_url      VARCHAR(512) NULL,
    banner_url      VARCHAR(512) NULL,
    bio             VARCHAR(512) NULL,
    pronouns        VARCHAR(40)  NULL,
    status_text     VARCHAR(128) NULL,
    staff_rank      VARCHAR(16)  NULL,
    totp_secret     VARCHAR(64)  NULL,
    totp_enabled    BOOLEAN      NOT NULL DEFAULT FALSE,
    banned          BOOLEAN      NOT NULL DEFAULT FALSE,
    created_at      DATETIME(3)  NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    UNIQUE KEY uq_users_username (username),
    UNIQUE KEY uq_users_email (email)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE sessions (
    token_hash      BINARY(32)      NOT NULL PRIMARY KEY,
    user_id         BIGINT UNSIGNED NOT NULL,
    user_agent      VARCHAR(255)    NULL,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    last_used_at    DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_sessions_user (user_id),
    CONSTRAINT fk_sessions_user FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE badges (
    user_id         BIGINT UNSIGNED NOT NULL,
    badge           VARCHAR(32)     NOT NULL,
    tier            VARCHAR(16)     NULL,
    granted_by      BIGINT UNSIGNED NULL,
    granted_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    PRIMARY KEY (user_id, badge),
    CONSTRAINT fk_badges_user FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE staff_audit_log (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    actor_id        BIGINT UNSIGNED NULL,
    action          VARCHAR(64)     NOT NULL,
    target_user_id  BIGINT UNSIGNED NULL,
    details         TEXT            NULL,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_staff_audit_target (target_user_id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE servers (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    name            VARCHAR(100)    NOT NULL,
    icon_url        VARCHAR(512)    NULL,
    description     VARCHAR(1024)   NULL,
    owner_id        BIGINT UNSIGNED NOT NULL,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    CONSTRAINT fk_servers_owner FOREIGN KEY (owner_id) REFERENCES users(id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE members (
    server_id       BIGINT UNSIGNED NOT NULL,
    user_id         BIGINT UNSIGNED NOT NULL,
    nickname        VARCHAR(64)     NULL,
    joined_at       DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    PRIMARY KEY (server_id, user_id),
    KEY ix_members_user (user_id),
    CONSTRAINT fk_members_server FOREIGN KEY (server_id) REFERENCES servers(id) ON DELETE CASCADE,
    CONSTRAINT fk_members_user FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- The @everyone role of a server has the same id as the server.
CREATE TABLE roles (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    server_id       BIGINT UNSIGNED NOT NULL,
    name            VARCHAR(100)    NOT NULL,
    color           INT UNSIGNED    NOT NULL DEFAULT 0,
    position        INT             NOT NULL DEFAULT 0,
    permissions     BIGINT UNSIGNED NOT NULL DEFAULT 0,
    hoist           BOOLEAN         NOT NULL DEFAULT FALSE,
    mentionable     BOOLEAN         NOT NULL DEFAULT FALSE,
    KEY ix_roles_server (server_id),
    CONSTRAINT fk_roles_server FOREIGN KEY (server_id) REFERENCES servers(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE member_roles (
    server_id       BIGINT UNSIGNED NOT NULL,
    user_id         BIGINT UNSIGNED NOT NULL,
    role_id         BIGINT UNSIGNED NOT NULL,
    PRIMARY KEY (server_id, user_id, role_id),
    CONSTRAINT fk_member_roles_member FOREIGN KEY (server_id, user_id) REFERENCES members(server_id, user_id) ON DELETE CASCADE,
    CONSTRAINT fk_member_roles_role FOREIGN KEY (role_id) REFERENCES roles(id) ON DELETE CASCADE
) ENGINE=InnoDB;

-- type: 0 text, 1 dm, 2 voice, 3 group dm, 4 category, 5 announcement
CREATE TABLE channels (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    server_id       BIGINT UNSIGNED NULL,
    type            TINYINT UNSIGNED NOT NULL,
    name            VARCHAR(100)    NULL,
    topic           VARCHAR(1024)   NULL,
    parent_id       BIGINT UNSIGNED NULL,
    position        INT             NOT NULL DEFAULT 0,
    slowmode_seconds INT UNSIGNED   NOT NULL DEFAULT 0,
    owner_id        BIGINT UNSIGNED NULL,
    last_message_id BIGINT UNSIGNED NULL,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_channels_server (server_id),
    CONSTRAINT fk_channels_server FOREIGN KEY (server_id) REFERENCES servers(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- target_type: 0 role, 1 member
CREATE TABLE channel_overwrites (
    channel_id      BIGINT UNSIGNED NOT NULL,
    target_id       BIGINT UNSIGNED NOT NULL,
    target_type     TINYINT UNSIGNED NOT NULL,
    allow_bits      BIGINT UNSIGNED NOT NULL DEFAULT 0,
    deny_bits       BIGINT UNSIGNED NOT NULL DEFAULT 0,
    PRIMARY KEY (channel_id, target_id),
    CONSTRAINT fk_overwrites_channel FOREIGN KEY (channel_id) REFERENCES channels(id) ON DELETE CASCADE
) ENGINE=InnoDB;

-- Members of DM and group DM channels.
CREATE TABLE channel_recipients (
    channel_id      BIGINT UNSIGNED NOT NULL,
    user_id         BIGINT UNSIGNED NOT NULL,
    PRIMARY KEY (channel_id, user_id),
    KEY ix_recipients_user (user_id),
    CONSTRAINT fk_recipients_channel FOREIGN KEY (channel_id) REFERENCES channels(id) ON DELETE CASCADE,
    CONSTRAINT fk_recipients_user FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE invites (
    code            VARCHAR(16)     NOT NULL PRIMARY KEY,
    server_id       BIGINT UNSIGNED NOT NULL,
    channel_id      BIGINT UNSIGNED NOT NULL,
    inviter_id      BIGINT UNSIGNED NOT NULL,
    max_uses        INT UNSIGNED    NOT NULL DEFAULT 0,
    uses            INT UNSIGNED    NOT NULL DEFAULT 0,
    expires_at      DATETIME(3)     NULL,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_invites_server (server_id),
    CONSTRAINT fk_invites_server FOREIGN KEY (server_id) REFERENCES servers(id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE messages (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    channel_id      BIGINT UNSIGNED NOT NULL,
    author_id       BIGINT UNSIGNED NOT NULL,
    content         TEXT            NOT NULL,
    reply_to_id     BIGINT UNSIGNED NULL,
    edited_at       DATETIME(3)     NULL,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_messages_channel (channel_id, id),
    CONSTRAINT fk_messages_channel FOREIGN KEY (channel_id) REFERENCES channels(id) ON DELETE CASCADE,
    CONSTRAINT fk_messages_author FOREIGN KEY (author_id) REFERENCES users(id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE reactions (
    message_id      BIGINT UNSIGNED NOT NULL,
    user_id         BIGINT UNSIGNED NOT NULL,
    emoji           VARCHAR(64)     NOT NULL,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    PRIMARY KEY (message_id, user_id, emoji),
    CONSTRAINT fk_reactions_message FOREIGN KEY (message_id) REFERENCES messages(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_bin; -- binary so different emoji never compare equal (read back with CONVERT)

-- type: 1 friend, 2 blocked, 3 incoming request, 4 outgoing request
CREATE TABLE relationships (
    user_id         BIGINT UNSIGNED NOT NULL,
    other_id        BIGINT UNSIGNED NOT NULL,
    type            TINYINT UNSIGNED NOT NULL,
    nickname        VARCHAR(64)     NULL,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    PRIMARY KEY (user_id, other_id),
    CONSTRAINT fk_rel_user FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE,
    CONSTRAINT fk_rel_other FOREIGN KEY (other_id) REFERENCES users(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- target_type: user, message, server
CREATE TABLE reports (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    reporter_id     BIGINT UNSIGNED NOT NULL,
    target_type     VARCHAR(16)     NOT NULL,
    target_id       BIGINT UNSIGNED NOT NULL,
    reason          VARCHAR(64)     NOT NULL,
    details         VARCHAR(2000)   NULL,
    status          VARCHAR(16)     NOT NULL DEFAULT 'open',
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_reports_status (status)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
