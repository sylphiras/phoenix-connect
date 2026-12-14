-- Phase 5: the Discord-compatible bot API counts what each bot uses, for the compatibility checker.
CREATE TABLE compat_usage (
    application_id BIGINT UNSIGNED NOT NULL,
    -- HTTP method, or GATEWAY for gateway opcodes and intents.
    method         VARCHAR(12)     NOT NULL,
    -- Discord's route with ids replaced, like /channels/{id}/messages.
    route          VARCHAR(200)    NOT NULL,
    supported      BOOLEAN         NOT NULL,
    hits           BIGINT UNSIGNED NOT NULL DEFAULT 0,
    last_used_at   DATETIME(3)     NOT NULL,
    PRIMARY KEY (application_id, method, route),
    CONSTRAINT fk_compat_usage_app FOREIGN KEY (application_id) REFERENCES applications (id) ON DELETE CASCADE
);
