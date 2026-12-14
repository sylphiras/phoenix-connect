-- The Phoenix Shop (cosmetics) and gifting.

CREATE TABLE shop_items (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    sku             VARCHAR(64)     NOT NULL,
    name            VARCHAR(80)     NOT NULL,
    description     VARCHAR(300)    NULL,
    -- avatar_decoration, profile_effect, nameplate
    kind            VARCHAR(24)     NOT NULL,
    -- A look the web app draws itself (see web/components/Cosmetics.tsx), e.g. "ember-ring".
    style           VARCHAR(64)     NOT NULL,
    -- Or an uploaded image (an APNG, GIF or WebP overlay) for items staff add.
    asset_url       VARCHAR(512)    NULL,
    -- 0 means free for everyone.
    price_cents     INT UNSIGNED    NOT NULL DEFAULT 0,
    collection      VARCHAR(64)     NULL,
    available_from  DATETIME(3)     NULL,
    available_until DATETIME(3)     NULL,
    active          BOOLEAN         NOT NULL DEFAULT TRUE,
    sort            INT             NOT NULL DEFAULT 0,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    UNIQUE KEY uq_shop_sku (sku)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- What each person owns.
CREATE TABLE user_items (
    user_id         BIGINT UNSIGNED NOT NULL,
    item_id         BIGINT UNSIGNED NOT NULL,
    -- purchase, gift, staff
    source          VARCHAR(16)     NOT NULL,
    gift_id         BIGINT UNSIGNED NULL,
    acquired_at     DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    PRIMARY KEY (user_id, item_id),
    CONSTRAINT fk_user_items_user FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE,
    CONSTRAINT fk_user_items_item FOREIGN KEY (item_id) REFERENCES shop_items(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- A Shop item or Phoenix Plus bought for someone else. Sent straight to a person, or as a link.
CREATE TABLE gifts (
    id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    code            VARCHAR(24)     NOT NULL,
    sender_id       BIGINT UNSIGNED NOT NULL,
    -- NULL for a gift link anyone can claim once.
    recipient_id    BIGINT UNSIGNED NULL,
    -- shop_item or plus
    kind            VARCHAR(16)     NOT NULL,
    item_id         BIGINT UNSIGNED NULL,
    plus_months     INT UNSIGNED    NULL,
    note            VARCHAR(200)    NULL,
    payment_id      BIGINT UNSIGNED NOT NULL,
    -- waiting, claimed, revoked
    status          VARCHAR(16)     NOT NULL DEFAULT 'waiting',
    claimed_by      BIGINT UNSIGNED NULL,
    created_at      DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    claimed_at      DATETIME(3)     NULL,
    UNIQUE KEY uq_gifts_code (code),
    KEY ix_gifts_recipient (recipient_id, status),
    KEY ix_gifts_sender (sender_id),
    CONSTRAINT fk_gifts_sender FOREIGN KEY (sender_id) REFERENCES users(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

-- What each person is wearing (shop_items ids).
ALTER TABLE users
    ADD COLUMN avatar_decoration BIGINT UNSIGNED NULL,
    ADD COLUMN profile_effect    BIGINT UNSIGNED NULL,
    ADD COLUMN nameplate         BIGINT UNSIGNED NULL;

-- The launch collection: plenty free for everyone, a few extra styles to buy.
INSERT INTO shop_items (id, sku, name, description, kind, style, price_cents, collection, sort) VALUES
 (1001, 'deco-ember-ring',   'Ember Ring',     'A slow ring of embers around your picture.',          'avatar_decoration', 'ember-ring',   0,   'Phoenix Basics', 10),
 (1002, 'deco-frost-ring',   'Frost Ring',     'Cool blue light circling your picture.',              'avatar_decoration', 'frost-ring',   0,   'Phoenix Basics', 11),
 (1003, 'deco-sprout',       'Sprout',         'A little leafy friend on your picture.',              'avatar_decoration', 'sprout',       0,   'Phoenix Basics', 12),
 (1004, 'deco-halo',         'Halo',           'A soft golden halo.',                                 'avatar_decoration', 'halo',         0,   'Phoenix Basics', 13),
 (1005, 'deco-phoenix-wings','Phoenix Wings',  'Fiery wings that beat behind your picture.',          'avatar_decoration', 'phoenix-wings',299, 'Phoenix Rising', 20),
 (1006, 'deco-supernova',    'Supernova',      'A burst of starlight that pulses and fades.',         'avatar_decoration', 'supernova',    249, 'Phoenix Rising', 21),
 (1101, 'fx-embers',         'Drifting Embers','Embers float up across your profile.',                'profile_effect',    'embers',       0,   'Phoenix Basics', 30),
 (1102, 'fx-snowfall',       'Snowfall',       'Gentle snow over your profile.',                      'profile_effect',    'snowfall',     0,   'Phoenix Basics', 31),
 (1103, 'fx-aurora',         'Aurora',         'Northern lights ripple behind your profile.',         'profile_effect',    'aurora',       349, 'Phoenix Rising', 40),
 (1104, 'fx-fireflies',      'Fireflies',      'Fireflies blink in and out.',                         'profile_effect',    'fireflies',    299, 'Phoenix Rising', 41),
 (1201, 'plate-dusk',        'Dusk',           'A warm sunset behind your name in the member list.',  'nameplate',         'dusk',         0,   'Phoenix Basics', 50),
 (1202, 'plate-molten',      'Molten',         'Slow-moving lava behind your name.',                  'nameplate',         'molten',       199, 'Phoenix Rising', 60),
 (1203, 'plate-ocean',       'Deep Ocean',     'Light through water, behind your name.',              'nameplate',         'ocean',        199, 'Phoenix Rising', 61);
