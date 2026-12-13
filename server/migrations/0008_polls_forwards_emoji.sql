-- Polls, forwarded messages, and custom server emoji.

-- A snapshot of the message that was forwarded, as JSON text: it stays even if the original is deleted.
ALTER TABLE messages ADD COLUMN forward TEXT NULL;

CREATE TABLE polls (
    message_id          BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    question            VARCHAR(300)    NOT NULL,
    -- [{"id":1,"text":"…","emoji":"🔥"}] as text
    answers             TEXT            NOT NULL,
    allow_multiselect   BOOLEAN         NOT NULL DEFAULT FALSE,
    expires_at          DATETIME(3)     NOT NULL,
    CONSTRAINT fk_polls_message FOREIGN KEY (message_id) REFERENCES messages(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE poll_votes (
    message_id      BIGINT UNSIGNED  NOT NULL,
    user_id         BIGINT UNSIGNED  NOT NULL,
    answer_id       TINYINT UNSIGNED NOT NULL,
    PRIMARY KEY (message_id, user_id, answer_id),
    CONSTRAINT fk_poll_votes_poll FOREIGN KEY (message_id) REFERENCES polls(message_id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE emojis (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    server_id       BIGINT UNSIGNED NOT NULL,
    name            VARCHAR(32)     NOT NULL,
    url             VARCHAR(255)    NOT NULL,
    animated        BOOLEAN         NOT NULL DEFAULT FALSE,
    creator_id      BIGINT UNSIGNED NULL,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    UNIQUE KEY uq_emojis_name (server_id, name),
    CONSTRAINT fk_emojis_server FOREIGN KEY (server_id) REFERENCES servers(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
