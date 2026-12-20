-- The creator and app marketplace: listings, what buyers get, sellers' earnings (after the
-- platform cut), and payouts.

CREATE TABLE listings (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    seller_id       BIGINT UNSIGNED NOT NULL,
    -- Sold in a server (a paid role, a server pack) ...
    server_id       BIGINT UNSIGNED NULL,
    -- ... or by an app (premium bot features, a game, an Activity).
    app_id          BIGINT UNSIGNED NULL,
    -- digital, paid_role, app_premium
    kind            VARCHAR(24)     NOT NULL,
    name            VARCHAR(100)    NOT NULL,
    description     VARCHAR(1000)   NULL,
    image_url       VARCHAR(512)    NULL,
    price_cents     INT UNSIGNED    NOT NULL,
    -- "month" for subscriptions, NULL for one-time purchases.
    `interval`      VARCHAR(8)      NULL,
    -- paid_role: the role buyers get.
    role_id         BIGINT UNSIGNED NULL,
    -- digital: what buyers see once they've paid (a download link, a code, a message).
    unlock_text     TEXT            NULL,
    active          BOOLEAN         NOT NULL DEFAULT TRUE,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_listings_seller (seller_id),
    KEY ix_listings_server (server_id, active),
    KEY ix_listings_app (app_id, active),
    CONSTRAINT fk_listings_seller FOREIGN KEY (seller_id) REFERENCES users(id) ON DELETE CASCADE,
    CONSTRAINT fk_listings_server FOREIGN KEY (server_id) REFERENCES servers(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- What a buyer has (apps and bots check these, like Discord's entitlements).
CREATE TABLE entitlements (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    user_id         BIGINT UNSIGNED NOT NULL,
    listing_id      BIGINT UNSIGNED NOT NULL,
    payment_id      BIGINT UNSIGNED NOT NULL,
    starts_at       DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    -- NULL for one-time purchases (forever).
    ends_at         DATETIME(3)     NULL,
    revoked         BOOLEAN         NOT NULL DEFAULT FALSE,
    UNIQUE KEY uq_entitlements (user_id, listing_id),
    KEY ix_entitlements_listing (listing_id),
    CONSTRAINT fk_entitlements_user FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE,
    CONSTRAINT fk_entitlements_listing FOREIGN KEY (listing_id) REFERENCES listings(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- Every sale (and refund) a seller makes, split into the platform's cut and the seller's share.
CREATE TABLE seller_earnings (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    seller_id       BIGINT UNSIGNED NOT NULL,
    server_id       BIGINT UNSIGNED NULL,
    listing_id      BIGINT UNSIGNED NULL,
    payment_id      BIGINT UNSIGNED NOT NULL,
    -- sale or refund
    kind            VARCHAR(16)     NOT NULL,
    description     VARCHAR(200)    NOT NULL,
    gross_cents     INT             NOT NULL,
    fee_cents       INT             NOT NULL,
    net_cents       INT             NOT NULL,
    -- Can be paid out after this (the hold covers refunds and chargebacks).
    available_at    DATETIME(3)     NOT NULL,
    payout_id       BIGINT UNSIGNED NULL,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_earnings_seller (seller_id, created_at),
    KEY ix_earnings_payout (payout_id),
    CONSTRAINT fk_earnings_seller FOREIGN KEY (seller_id) REFERENCES users(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE seller_payouts (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    seller_id       BIGINT UNSIGNED NOT NULL,
    amount_cents    INT UNSIGNED    NOT NULL,
    currency        CHAR(3)         NOT NULL,
    -- requested, paid, rejected, failed
    status          VARCHAR(16)     NOT NULL DEFAULT 'requested',
    provider_ref    VARCHAR(255)    NULL,
    note            VARCHAR(300)    NULL,
    decided_by      BIGINT UNSIGNED NULL,
    requested_at    DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    decided_at      DATETIME(3)     NULL,
    KEY ix_payouts_seller (seller_id, requested_at),
    KEY ix_payouts_status (status),
    CONSTRAINT fk_payouts_seller FOREIGN KEY (seller_id) REFERENCES users(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
