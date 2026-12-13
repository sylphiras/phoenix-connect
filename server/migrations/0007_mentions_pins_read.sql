-- Mentions, pins, and read states (unread markers and mention badges).
ALTER TABLE messages
    ADD COLUMN pinned       BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN pinned_at    DATETIME(3) NULL,
    -- {"users":[ids],"roles":[ids],"everyone":bool} as text, parsed when the message is sent.
    ADD COLUMN mentions     TEXT NULL,
    ADD INDEX idx_messages_pins (channel_id, pinned);

CREATE TABLE read_states (
    user_id         BIGINT UNSIGNED NOT NULL,
    channel_id      BIGINT UNSIGNED NOT NULL,
    last_read_id    BIGINT UNSIGNED NOT NULL DEFAULT 0,
    mention_count   INT UNSIGNED    NOT NULL DEFAULT 0,
    PRIMARY KEY (user_id, channel_id),
    KEY idx_read_states_channel (channel_id)
);

-- Nobody starts with a wall of unread channels: mark everything read up to now.
INSERT INTO read_states (user_id, channel_id, last_read_id)
SELECT m.user_id, c.id, c.last_message_id
FROM members m JOIN channels c ON c.server_id = m.server_id
WHERE c.last_message_id IS NOT NULL;

INSERT IGNORE INTO read_states (user_id, channel_id, last_read_id)
SELECT r.user_id, c.id, c.last_message_id
FROM channel_recipients r JOIN channels c ON c.id = r.channel_id
WHERE c.last_message_id IS NOT NULL;
