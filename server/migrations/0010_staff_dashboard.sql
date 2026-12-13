-- Owner and staff dashboard: suspensions, a report queue with owners, and a fuller staff audit log.
ALTER TABLE users
    ADD COLUMN suspended_until DATETIME(3)  NULL,
    ADD COLUMN ban_reason      VARCHAR(512) NULL;

ALTER TABLE reports
    ADD COLUMN assigned_to     BIGINT UNSIGNED NULL,
    ADD COLUMN resolved_by     BIGINT UNSIGNED NULL,
    ADD COLUMN resolved_at     DATETIME(3)     NULL,
    ADD COLUMN resolution_note VARCHAR(1000)   NULL;

ALTER TABLE staff_audit_log
    ADD COLUMN actor_rank       VARCHAR(16)     NULL,
    ADD COLUMN target_server_id BIGINT UNSIGNED NULL,
    ADD COLUMN reason           VARCHAR(512)    NULL,
    ADD COLUMN ip               VARCHAR(64)     NULL,
    ADD KEY ix_staff_audit_created (created_at);

CREATE INDEX ix_users_created ON users (created_at);
CREATE INDEX ix_messages_created ON messages (created_at);
