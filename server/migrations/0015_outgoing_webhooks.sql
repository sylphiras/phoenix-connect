-- Phase 5: outgoing webhooks. Phoenix POSTs server events (in Discord's event format) to a URL,
-- signed with HMAC-SHA256, with retries and a delivery log.
CREATE TABLE outgoing_webhooks (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    server_id       BIGINT UNSIGNED NOT NULL,
    -- NULL: every channel the creator can see.
    channel_id      BIGINT UNSIGNED NULL,
    creator_id      BIGINT UNSIGNED NOT NULL,
    name            VARCHAR(80)     NOT NULL,
    url             VARCHAR(512)    NOT NULL,
    -- Hex HMAC key; shown to people who can manage webhooks.
    secret          CHAR(64)        NOT NULL,
    -- JSON array of event names, e.g. ["MESSAGE_CREATE"].
    events          TEXT            NOT NULL,
    enabled         BOOLEAN         NOT NULL DEFAULT TRUE,
    -- Failed deliveries in a row; the hook turns itself off at 25.
    failures        INT UNSIGNED    NOT NULL DEFAULT 0,
    disabled_reason VARCHAR(200)    NULL,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_outgoing_webhooks_server (server_id),
    CONSTRAINT fk_outgoing_webhooks_server FOREIGN KEY (server_id) REFERENCES servers (id) ON DELETE CASCADE
);

CREATE TABLE outgoing_deliveries (
    id            BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    webhook_id    BIGINT UNSIGNED NOT NULL,
    event         VARCHAR(40)     NOT NULL,
    ok            BOOLEAN         NOT NULL,
    status_code   SMALLINT UNSIGNED NULL,
    attempts      TINYINT UNSIGNED NOT NULL,
    error         VARCHAR(255)    NULL,
    duration_ms   INT UNSIGNED    NOT NULL,
    -- What was sent (cut at 16 KB) and the start of the answer.
    payload       MEDIUMTEXT      NOT NULL,
    response      VARCHAR(512)    NULL,
    created_at    DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_outgoing_deliveries_hook (webhook_id, id),
    CONSTRAINT fk_outgoing_deliveries_hook FOREIGN KEY (webhook_id) REFERENCES outgoing_webhooks (id) ON DELETE CASCADE
);
