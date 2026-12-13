-- Super reactions, server onboarding, per-server profiles, profile cosmetics, and announcement following.

-- Super reactions: the same emoji can be a normal and a super reaction from the same person.
ALTER TABLE reactions ADD COLUMN burst BOOLEAN NOT NULL DEFAULT FALSE;
ALTER TABLE reactions DROP PRIMARY KEY, ADD PRIMARY KEY (message_id, user_id, emoji, burst);

-- Onboarding: { enabled, requirements: {...}, prompts: [...] } as JSON text.
ALTER TABLE servers ADD COLUMN onboarding TEXT NULL;

-- A member can talk once they've accepted the rules and finished onboarding. `pending` stays the
-- single "can't talk yet" flag; these record which steps are left.
ALTER TABLE members
    ADD COLUMN rules_accepted BOOLEAN NOT NULL DEFAULT TRUE,
    ADD COLUMN onboarded BOOLEAN NOT NULL DEFAULT TRUE,
    -- { prompt_id: [option_id, ...] } as JSON text
    ADD COLUMN onboarding_answers TEXT NULL,
    -- Per-server profile
    ADD COLUMN avatar_url VARCHAR(512) NULL,
    ADD COLUMN banner_url VARCHAR(512) NULL,
    ADD COLUMN bio VARCHAR(512) NULL,
    ADD COLUMN pronouns VARCHAR(40) NULL;
UPDATE members SET rules_accepted = FALSE WHERE pending;

-- Profile cosmetics, free for everyone. Ids name built-in Phoenix designs.
ALTER TABLE users
    ADD COLUMN avatar_decoration VARCHAR(32) NULL,
    ADD COLUMN profile_effect VARCHAR(32) NULL,
    ADD COLUMN nameplate VARCHAR(32) NULL,
    -- Profile theme: two colors as 0xRRGGBB
    ADD COLUMN theme_primary INT UNSIGNED NULL,
    ADD COLUMN theme_accent INT UNSIGNED NULL;

-- Announcement following: a webhook in the follower's channel that copies published posts.
ALTER TABLE webhooks ADD COLUMN source_channel_id BIGINT UNSIGNED NULL, ADD KEY ix_webhooks_source (source_channel_id);
