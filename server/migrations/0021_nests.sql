-- Nests: small, persistent hangouts for close groups, inside a server or standalone with friends.
-- Each Nest has its own chat (channel type 8) and voice room (type 9). Both are private channels
-- whose members are kept in channel_recipients, like group DMs.

CREATE TABLE nests (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    name            VARCHAR(100)    NOT NULL,
    description     VARCHAR(500)    NULL,
    icon_url        VARCHAR(512)    NULL,
    -- 7 colors for the Nest's tile (index into the client's palette).
    color           TINYINT UNSIGNED NOT NULL DEFAULT 0,
    -- Set when the Nest lives inside a server (only that server's members can join).
    server_id       BIGINT UNSIGNED NULL,
    -- Server Nests only: any server member may join without being added.
    open            BOOLEAN         NOT NULL DEFAULT FALSE,
    owner_id        BIGINT UNSIGNED NOT NULL,
    chat_channel_id BIGINT UNSIGNED NOT NULL,
    voice_channel_id BIGINT UNSIGNED NOT NULL,
    -- Shared notes (Markdown), with a version number so two people editing don't overwrite each other.
    notes           MEDIUMTEXT      NULL,
    notes_version   INT UNSIGNED    NOT NULL DEFAULT 0,
    notes_updated_by BIGINT UNSIGNED NULL,
    notes_updated_at DATETIME(3)    NULL,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_nests_server (server_id),
    CONSTRAINT fk_nests_server FOREIGN KEY (server_id) REFERENCES servers(id) ON DELETE CASCADE,
    CONSTRAINT fk_nests_owner FOREIGN KEY (owner_id) REFERENCES users(id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE nest_members (
    nest_id         BIGINT UNSIGNED NOT NULL,
    user_id         BIGINT UNSIGNED NOT NULL,
    joined_at       DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    PRIMARY KEY (nest_id, user_id),
    KEY ix_nest_members_user (user_id),
    CONSTRAINT fk_nest_members_nest FOREIGN KEY (nest_id) REFERENCES nests(id) ON DELETE CASCADE,
    CONSTRAINT fk_nest_members_user FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) ENGINE=InnoDB;

-- The shared board: links, files, and plans (a plan is a to-do with an optional date).
CREATE TABLE nest_board (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    nest_id         BIGINT UNSIGNED NOT NULL,
    -- link, file, plan
    kind            VARCHAR(8)      NOT NULL,
    title           VARCHAR(200)    NOT NULL,
    url             VARCHAR(2048)   NULL,
    attachment_id   BIGINT UNSIGNED NULL,
    body            VARCHAR(2000)   NULL,
    due_at          DATETIME(3)     NULL,
    done            BOOLEAN         NOT NULL DEFAULT FALSE,
    pinned          BOOLEAN         NOT NULL DEFAULT FALSE,
    author_id       BIGINT UNSIGNED NOT NULL,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_nest_board (nest_id, id),
    CONSTRAINT fk_nest_board_nest FOREIGN KEY (nest_id) REFERENCES nests(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

ALTER TABLE channels ADD COLUMN nest_id BIGINT UNSIGNED NULL;
