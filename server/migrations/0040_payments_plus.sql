-- Payments (one processor for everything that costs money), Phoenix Plus, and donations.

-- Every charge: a Plus month, a Flare, a Shop item, a donation, a gift, or a creator or app sale.
CREATE TABLE payments (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    user_id         BIGINT UNSIGNED NOT NULL,
    -- plus, flares, donation, shop_item, gift_plus, listing, creator_*
    kind            VARCHAR(32)     NOT NULL,
    -- What was bought (a shop item, a listing, a subscription renewal's subscription id, ...).
    ref_id          BIGINT UNSIGNED NULL,
    quantity        INT UNSIGNED    NOT NULL DEFAULT 1,
    amount_cents    INT UNSIGNED    NOT NULL,
    currency        CHAR(3)         NOT NULL,
    -- "month" or "year" for subscriptions; NULL for one-time purchases.
    recurring       VARCHAR(8)      NULL,
    title           VARCHAR(200)    NOT NULL,
    -- pending, paid, refunded, failed, expired
    status          VARCHAR(16)     NOT NULL DEFAULT 'pending',
    provider        VARCHAR(16)     NOT NULL,
    -- The provider's checkout session (Stripe cs_...).
    provider_ref    VARCHAR(255)    NULL,
    -- The provider's charge (Stripe pi_... or in_...), used to match refunds.
    provider_charge VARCHAR(255)    NULL,
    -- JSON: gift recipient and note, and anything else the kind needs.
    metadata        TEXT            NULL,
    -- For renewals: the subscription this payment renewed.
    subscription_id BIGINT UNSIGNED NULL,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    paid_at         DATETIME(3)     NULL,
    KEY ix_payments_user (user_id, created_at),
    KEY ix_payments_status (status, created_at),
    KEY ix_payments_ref (provider_ref),
    KEY ix_payments_charge (provider_charge),
    CONSTRAINT fk_payments_user FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- Anything that renews: Phoenix Plus, Flares, monthly donations, creator and app subscriptions.
CREATE TABLE billing_subscriptions (
    id                   BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    user_id              BIGINT UNSIGNED NOT NULL,
    kind                 VARCHAR(32)     NOT NULL,
    ref_id               BIGINT UNSIGNED NULL,
    quantity             INT UNSIGNED    NOT NULL DEFAULT 1,
    amount_cents         INT UNSIGNED    NOT NULL,
    currency             CHAR(3)         NOT NULL,
    `interval`           VARCHAR(8)      NOT NULL,
    title                VARCHAR(200)    NOT NULL,
    -- active, ended
    status               VARCHAR(16)     NOT NULL DEFAULT 'active',
    cancel_at_period_end BOOLEAN         NOT NULL DEFAULT FALSE,
    current_period_end   DATETIME(3)     NOT NULL,
    provider             VARCHAR(16)     NOT NULL,
    -- The provider's subscription (Stripe sub_...).
    provider_ref         VARCHAR(255)    NULL,
    payment_id           BIGINT UNSIGNED NOT NULL,
    created_at           DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    ended_at             DATETIME(3)     NULL,
    KEY ix_subs_user (user_id, status),
    KEY ix_subs_due (status, current_period_end),
    KEY ix_subs_ref (provider_ref),
    CONSTRAINT fk_subs_user FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- Where a seller's earnings are paid out (a Stripe Connect account).
CREATE TABLE payout_accounts (
    user_id         BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    provider        VARCHAR(16)     NOT NULL,
    account_id      VARCHAR(255)    NOT NULL,
    -- The provider says payouts can be sent.
    ready           BOOLEAN         NOT NULL DEFAULT FALSE,
    updated_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3) ON UPDATE CURRENT_TIMESTAMP(3),
    CONSTRAINT fk_payout_accounts_user FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- Phoenix Plus runs until this time (from a subscription, a gift, or staff).
ALTER TABLE users ADD COLUMN plus_until DATETIME(3) NULL;

-- Plus uploads bigger than the normal limit are deleted after a few days.
ALTER TABLE attachments ADD COLUMN expires_at DATETIME(3) NULL,
    ADD KEY ix_attachments_expires (expires_at);
