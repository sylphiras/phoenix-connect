# 🔥 Phoenix Connect

**A community chat platform where almost everything is free.**

Phoenix Connect is a real-time platform for communities, friends, and creators: servers, text, voice, video, streaming, and everything in between. It aims to match the full feature set of today's leading community chat apps, with one big difference: **far more is free.** Custom emoji everywhere, animated avatars, profile effects, per-server profiles, and the soundboard are included for everyone. A cheap optional subscription, **Phoenix Plus**, adds a short list of extras, and servers can be powered up with **Flares** (Phoenix's version of server boosting).

On top of that baseline, Phoenix Connect adds its own signature features: **Ember** reputation, **Flight Paths** onboarding, **Nests**, built-in **creator tools**, and a **privacy-first** design with end-to-end encrypted DMs.

> **Status:** Planning. This repository currently holds only the project vision and roadmap. No code yet.

---

## Table of contents

- [Principles](#principles)
- [Tech stack](#tech-stack)
- [Feature list](#feature-list)
  - [Accounts and profiles](#accounts-and-profiles)
  - [Friends and social](#friends-and-social)
  - [Direct messages and group DMs](#direct-messages-and-group-dms)
  - [Servers](#servers)
  - [Channels](#channels)
  - [Messaging](#messaging)
  - [Voice, video, and streaming](#voice-video-and-streaming)
  - [Roles and permissions](#roles-and-permissions)
  - [Moderation and safety](#moderation-and-safety)
  - [Community and discovery](#community-and-discovery)
  - [Events](#events)
  - [Expression: emoji, stickers, soundboard](#expression-emoji-stickers-soundboard)
  - [Activities and apps](#activities-and-apps)
  - [Bots, webhooks, and developer platform](#bots-webhooks-and-developer-platform)
  - [Notifications](#notifications)
  - [Search](#search)
  - [Settings, accessibility, and clients](#settings-accessibility-and-clients)
- [Free vs. Phoenix Plus](#free-vs-phoenix-plus)
- [Flares (server boosting)](#flares-server-boosting)
- [Badges](#badges)
- [Phoenix signature features](#phoenix-signature-features)
- [Platform staff and admin](#platform-staff-and-admin)
- [How Phoenix makes money](#how-phoenix-makes-money)
- [Roadmap](#roadmap)
- [Contributing](#contributing)
- [License](#license)

---

## Principles

1. **Generous for free.** Most features other platforms charge for are standard here. Only a short, clearly listed set of extras is in Phoenix Plus.
2. **Privacy first.** End-to-end encrypted DMs, minimal data collection, clear controls, and no selling user data.
3. **Community owned.** Every server gets the full moderation and community toolset for free; Flares only add extra slots and polish.
4. **Fast and real-time.** Messages, presence, and typing indicators feel instant.
5. **Open to builders.** A public API, bots, and webhooks from day one.

---

## Tech stack

| Layer | Technology | Purpose |
|---|---|---|
| UI | **React** | Component-based interface for web and desktop |
| Web framework | **Next.js** | Routing, server rendering, API routes, auth flows |
| Database | **MariaDB** | Users, servers, channels, messages, roles, permissions |
| Real-time | **WebSockets** | Gateway for messages, presence, typing, voice signaling |

Supporting pieces likely to be added as the build starts (not final):

- **WebRTC** media servers (SFU) for voice, video, screen share, and Go Live
- **Redis** for presence, rate limiting, and pub/sub between gateway nodes
- **Object storage** (S3-compatible) and a CDN for uploads, avatars, emoji, and stickers
- **Search index** (for example Meilisearch or OpenSearch) for message search
- **Electron or Tauri** desktop app and **React Native** mobile apps

---

## Feature list

Features below are free for every user unless marked **(Plus)** for Phoenix Plus or **(Flares)** for boosted servers.

### Accounts and profiles

- Sign up with email or phone, unique usernames, and display names
- Two-factor authentication (authenticator app, SMS, security keys/passkeys) and backup codes
- QR code login from mobile
- Profiles with avatar, banner, bio ("About me"), pronouns, and connected accounts
- **Animated avatars and banners, profile themes, colors, and effects for everyone**
- Avatar decorations and profile effects
- Per-server profiles (different nickname, avatar, banner, and bio in each server)
- Custom status with emoji, plus Online, Idle, Do Not Disturb, and Invisible
- Rich presence: show what you're playing, listening to, or streaming
- Connected accounts (gaming platforms, music, streaming, social)
- Multiple account switching
- Data export and account deletion
- Profile badges (see [Badges](#badges))

### Friends and social

- Friend requests, friends list, pending, and blocked lists
- Mutual friends and mutual servers
- Friend nicknames and notes on users
- Activity feed showing what friends are doing
- Ignore and block with fine-grained controls
- Friend finder via contacts (opt-in)

### Direct messages and group DMs

- One-on-one DMs and group DMs
- **End-to-end encrypted DMs and group DMs by default** (see [privacy](#privacy-first-and-e2e-dms))
- Voice and video calls in DMs, including screen share
- Message requests and spam filtering for DMs from strangers
- DM search, pinned messages, and file sharing

### Servers

- Create servers from templates or from scratch
- Server icon, banner, invite splash, and description
- Invite links with expiry, use limits, and temporary membership
- Custom vanity invite URLs **(Flares, Level 3)**
- Categories to group channels, with drag-and-drop ordering
- Server folders on the user's sidebar
- Membership screening and rules acceptance
- Onboarding questions and customized channel/role selection (see [Flight Paths](#flight-paths-onboarding))
- Welcome screen and system messages (joins, Flares, etc.)
- Server templates (save and share a server's structure)
- Server insights and analytics
- Server ownership transfer

### Channels

- **Text channels**
- **Voice channels** with user limits, bitrate control, and region selection
- **Video channels** (voice channels with camera)
- **Stage channels** for talks, AMAs, and panels with speakers and audience
- **Forum channels** with posts, tags, sorting, and guidelines
- **Media channels** for image and video galleries
- **Announcement channels** that other servers can follow
- **Rules and community update channels**
- **Threads** (public and private), with archive settings
- Age-restricted channels
- Slowmode, channel topics, and channel permissions
- Text chat inside voice channels
- Channel browsing (hide channels you don't use)

### Messaging

- Rich text with Markdown: bold, italic, underline, strikethrough, spoilers, headers, lists, quotes, code blocks with syntax highlighting, and masked links
- Mentions: users, roles, channels, `@everyone`, and `@here`
- Replies, message forwarding, editing, and deleting
- Reactions with any emoji, including **super reactions (burst reactions) for everyone**
- Pinned messages
- Polls
- File and media uploads with previews, galleries, and alt text (25 MB free; up to 500 MB with **Plus**)
- Messages up to 2,000 characters (4,000 with **Plus**)
- Link embeds and rich previews
- Voice messages
- GIF search and picker
- Stickers
- Typing indicators and read state ("new messages" markers)
- Scheduled messages and drafts
- Message history and jump-to-message links
- Unread and inbox views
- Timestamps that display in each reader's local time

### Voice, video, and streaming

- Low-latency voice with noise suppression, echo cancellation, and automatic gain
- Push-to-talk and voice activity detection
- Per-user volume, server mute/deafen, and priority speaker
- Video calls with camera and background blur/replacement
- Screen share and Go Live streaming at 720p / 30fps for everyone
- HD streaming at 1080p / 60fps **(Plus)**
- Watch streams in voice channels with multiple viewers
- Stream preview thumbnails
- Video and voice in DMs and group DMs
- Krisp-style noise suppression
- Voice channel status (set what the channel is doing)
- End-to-end encrypted voice and video calls (DMs first, then servers)

### Roles and permissions

- Unlimited roles with names, colors, and hierarchy
- Role icons and gradient role colors **(Flares, Level 2)**
- Granular permissions at server, category, and channel level
- Permission overrides per role and per user
- Linked roles (based on connected accounts)
- Self-assignable roles through onboarding
- Admin-only "view as role" preview
- Role member counts and bulk management

### Moderation and safety

- Kick, ban, timeout, and softban
- Bulk message deletion
- **AutoMod**: keyword filters, spam detection, mention spam limits, harmful link blocking, and custom regex rules
- Raid protection and join verification levels
- Explicit image filtering
- **Audit log** of every moderator and admin action
- Member list with join dates, roles, and moderation history
- Moderator view and mod-only notes on users
- Reporting tools for messages, users, and servers
- Safety alerts and DM warnings for suspicious accounts
- Server-wide 2FA requirement for moderators
- Family Center (parent/teen activity overview, opt-in)

### Community and discovery

- Community servers with extra tools (welcome screen, rules, insights, announcements)
- Server discovery directory with categories and search
- Server guides and resource pages
- Server tags (show your favorite server next to your name)
- Clans/guild-style tags and badges
- Partner and verified server programs

### Events

- Scheduled events in stage, voice, or external locations
- RSVP ("Interested"), reminders, and attendee lists
- Recurring events
- Event cover images and descriptions
- Event announcements in channels

### Expression: emoji, stickers, soundboard

- Unicode emoji with skin tones
- **Custom emoji and animated emoji usable in every server and DM**
- Custom stickers per server
- Expanded emoji, sticker, and soundboard slots **(Flares)**
- Emoji and sticker picker with favorites and search
- **Soundboard** with default and custom sounds, **usable in any server for everyone**
- Voice channel entrance sounds
- Custom app icons and client themes **(Plus)**

### Activities and apps

- Activities in voice channels: games, watch-together, whiteboards, and more
- App Directory to find and add apps
- User-installable apps (use an app anywhere, not just in servers)
- Embedded app SDK for building activities

### Bots, webhooks, and developer platform

- Public REST API and WebSocket gateway
- Bot accounts with OAuth2 authorization
- Slash commands, user commands, and message commands
- Interactive components: buttons, select menus, modals, and rich message layouts
- Webhooks for posting from external services
- Developer portal with app management, tokens, and analytics
- Rate limits and intents documented publicly
- Sharding support for large bots
- Server subscriptions and app monetization tools for creators (15% platform cut on sales)

### Notifications

- Per-server, per-channel, and per-thread notification settings
- Mute for a set time or indefinitely
- Mention-only, all messages, or nothing
- Suppress `@everyone` and role mentions
- Push, desktop, and email notifications
- Notification inbox (mentions, unreads, and for-you)
- Quiet hours

### Search

- Full-text message search across servers and DMs (client-side for encrypted DMs)
- Filters: from user, in channel, has link/file/image, before/after date, mentions, pinned
- Member search and channel search
- Quick switcher (jump to any server, channel, or DM)

### Settings, accessibility, and clients

- Light and dark themes (custom client themes with **Plus**); compact and cozy message display
- Font scaling, zoom, and saturation controls
- Screen reader support, reduced motion, and keyboard navigation
- Text-to-speech and speech captions
- Keybinds and overlay for games
- Streamer mode (hide personal info while streaming)
- Language and region settings
- Clients: web, desktop (Windows, macOS, Linux), and mobile (iOS, Android)
- Cross-device sync of settings and read state

---

## Free vs. Phoenix Plus

| Perk | Free | Phoenix Plus |
|---|---|---|
| Custom emoji and stickers anywhere | ✅ | ✅ |
| Animated avatars, banners, profile effects, decorations | ✅ | ✅ |
| Per-server profiles | ✅ | ✅ |
| Super reactions | ✅ | ✅ |
| Soundboard sounds across servers | ✅ | ✅ |
| Message length | 2,000 characters | **4,000 characters** |
| File upload size | 25 MB | **500 MB** ⚠️ |
| Streaming and screen share | 720p / 30fps | **HD 1080p / 60fps** |
| Servers you can join | 100 | **200+** (target: 300) |
| Custom app icons | ❌ | ✅ |
| Custom client themes | Light / dark only | ✅ |
| Plus badge | ❌ | ✅ |
| Free Flares | ❌ | **1 Flare per month** |
| Flare discount | ❌ | 20% off |

> ⚠️ **Large file warning:** Files over 25 MB uploaded with Plus are **automatically deleted 7 days after upload.** The uploader sees a warning before sending, and the file shows an expiry date in chat. Files of 25 MB or less are kept like normal messages.

---

## Flares (server boosting)

**Flares** are Phoenix's version of server boosting. Members buy Flares and give them to servers they love; the more Flares a server has, the higher its **Flare Level** and the more perks it unlocks for everyone in it.

- Price target: **$1.99 per Flare per month** (Plus members get 1 free Flare a month and 20% off more)
- Flares can be moved to another server after 7 days
- Servers lose a level if their Flare count drops, with a 3-day grace period

| Perk | No Flares | Level 1 (2 Flares) | Level 2 (7 Flares) | Level 3 (14 Flares) |
|---|---|---|---|---|
| Emoji slots | 50 | 100 | 150 | 250 |
| Sticker slots | 5 | 15 | 30 | 60 |
| Soundboard slots | 8 | 24 | 36 | 48 |
| Voice audio quality | 96 kbps | 128 kbps | 256 kbps | 384 kbps |
| Stream quality for members | 720p / 30fps | 720p / 60fps | 1080p / 60fps | 1080p / 60fps |
| Upload limit for all members | 25 MB | 25 MB | 50 MB | 100 MB |
| Animated server icon | ❌ | ✅ | ✅ | ✅ |
| Invite splash background | ❌ | ✅ | ✅ | ✅ |
| Server banner | ❌ | ❌ | ✅ | ✅ (animated) |
| Role icons and gradient role colors | ❌ | ❌ | ✅ | ✅ |
| **Custom vanity invite URL** | ❌ | ❌ | ❌ | ✅ |

**Perks for people who give Flares:**
- A **Flare badge** that grows over time (1 month, 3 months, 6 months, 1 year, 2 years)
- A special "Flared" role and highlighted name in the server's member list

---

## Badges

| Badge | Who gets it |
|---|---|
| **Early Phoenix** | The **first 200 accounts** ever created on Phoenix Connect. Never given out again. |
| **Phoenix Supporter** | Anyone who donates |
| **Phoenix Plus** | Active Plus subscribers |
| **Flare** | Members currently giving Flares to a server (grows with time) |
| **Phoenix Staff** | Official Phoenix Connect employees only |
| **Phoenix Moderator** | Official Trust & Safety team only |
| **Phoenix Developer** | Official Phoenix engineering team only |
| **Phoenix Support** | Official support team only |
| **Phoenix Community Team** | Official community managers only |

Staff badges (**Staff, Moderator, Developer, Support, Community Team**) can **only** be assigned by Phoenix administrators to verified staff accounts. They cannot be bought, earned, or requested, and the client shows a verification checkmark on hover so they can't be faked.

---

## Phoenix signature features

### Ember reputation

A trust and contribution score that builds over time.

- Members earn **Embers** for helpful messages, event hosting, answering forum posts, and positive reactions from others
- Server-level and global Ember levels, shown as a flame badge
- Servers can unlock channels or roles based on Ember level
- Anti-abuse: diminishing returns, mod overrides, and no buying Embers
- Helps moderators spot trustworthy members and new accounts at a glance

### Flight Paths onboarding

Guided journeys that help new members find their place.

- Server owners design step-by-step paths: pick interests, read key channels, say hello, get roles
- Progress tracking and completion rewards (roles, Embers)
- Multiple paths per server (for example "New player", "Content creator", "Moderator applicant")
- Platform-level Flight Path for brand-new users to learn Phoenix Connect itself

### Nests

Small, persistent spaces for close groups inside or outside servers.

- A Nest is a lightweight hangout with its own chat, voice room, shared media, and notes
- Create a Nest inside a server for a team or squad, or standalone with friends
- Shared board for links, files, and plans
- Simpler than a full server, more permanent than a group DM

### Creator tools

Built for streamers, artists, and community leaders.

- Creator dashboard with member growth, engagement, and event analytics
- Server subscriptions and tip jars, with a flat 15% platform cut
- Content drops: scheduled announcements, exclusive channels, and early access
- Stream integration: go-live alerts and synced roles from streaming platforms
- Fan rewards tied to Ember levels

### Privacy-first and E2E DMs

- **End-to-end encryption for DMs and group DMs** (based on the MLS or Signal protocols)
- Encrypted voice and video calls
- Device verification and safety numbers
- Disappearing messages (optional)
- Minimal metadata retention and a clear, readable privacy policy
- No ads based on message content, and no selling user data
- Full data export and real account deletion

---

## Platform staff and admin

How the Phoenix Connect team runs the platform. These are **platform** roles for Phoenix employees, separate from the roles server owners create inside their own servers.

### Staff hierarchy

| Rank | Who | What they can do |
|---|---|---|
| **Owner** | The founder of Phoenix Connect (one account) | **Full, unrestricted access to everything.** Every Admin power, plus owner-only actions: grant or remove Admin, change platform-wide settings and pricing, manage payouts and finances, delete or restore any account or server, override any other staff action, and access the emergency "kill switch" for features. |
| **Admin** | Senior staff appointed by the Owner | Manage all staff below Admin, grant and remove staff badges, change feature flags, manage Plus and Flare subscriptions, issue refunds, permanently ban accounts and shut down servers, view platform analytics. |
| **Moderator** (Trust & Safety) | Safety team | Work the report queue, warn, suspend, or ban users, remove messages and content, lock or quarantine servers, review appeals, and handle AutoMod escalations. |
| **Support** | Support team | Look up accounts and servers, help with login and 2FA recovery, fix billing problems, apply small credits, and escalate to Moderators or Admins. Read-only for most moderation tools. |
| **Developer** | Engineering team | View system health, logs, and error reports; manage feature flags in test environments; manage the bot and app review queue for the App Directory. No access to user messages. |
| **Community Team** | Community managers | Manage server discovery and featured servers, partner and verified server programs, official events, Phoenix Shop collections, and announcements. |

Each rank gets its matching staff-only badge (see [Badges](#badges)). The Owner account shows the **Phoenix Staff** badge with an Owner crown.

### Staff admin dashboard

A private web dashboard, reachable only by staff accounts:

- **User lookup:** search by username, ID, or email; view profile, badges, servers, Plus/Flare status, past reports, and moderation history
- **Server lookup:** owner, members, Flare level, reports, and moderation history
- **Bans and suspensions:** warn, temporary suspend, permanent ban, IP and device bans, with a required reason
- **Report queue:** user reports and AutoMod flags, sorted by severity, with assign, claim, and resolve actions
- **Appeals queue:** review and reverse bans and suspensions
- **Content takedown:** remove messages, files, emoji, stickers, and servers that break the rules
- **Badge management:** grant or remove Early Phoenix, Supporter, and staff badges
- **Plus, Flares, and billing:** view subscriptions, grant free Plus or Flares, issue refunds, cancel subscriptions
- **Phoenix Shop management:** add, schedule, and retire cosmetics
- **Feature flags:** turn features on or off for everyone, for a percentage of users, or for specific servers
- **Platform announcements:** in-app banners and system messages
- **Analytics:** daily and monthly active users, new signups, messages sent, voice minutes, revenue, and Plus/Flare numbers
- **Staff management:** add staff, change ranks, and remove access (Admin and Owner only)

### Audit log for staff

- **Every** staff action is recorded: who did it, what they did, to whom, when, from which IP/device, and the reason given
- Staff cannot edit or delete audit log entries; only the Owner can view the full log, and Admins can view entries for ranks below them
- Sensitive actions (viewing private data, refunds, bans over a set size, badge grants) trigger an alert to Admins and the Owner

### Safeguards

- **2FA required** for every staff account (security key or authenticator app), and staff sessions expire quickly
- **Owner-only actions:** granting or removing Admin, changing prices and payouts, deleting the staff audit log's retention settings, and the feature kill switch
- **Least privilege:** each rank only sees the tools it needs; Developers and Support cannot read private messages
- **E2E DMs stay private:** encrypted DMs cannot be read by any staff member, including the Owner; staff only see messages that are reported by a participant
- **Two-person approval** for the most serious actions (for example deleting a large server or mass-banning), except the Owner, who can act alone
- **Staff can't moderate themselves** or anyone above their rank
- Staff accounts are separate from personal accounts, and access is removed immediately when someone leaves the team

---

## How Phoenix makes money

Phoenix earns money in five ways.

### 1. 15% platform cut
- Creators can sell server subscriptions, paid roles, exclusive channels, digital goods, and emoji/sticker/theme packs
- Developers can sell premium bot features, games, and Activities
- Phoenix takes a flat, transparent **15% cut** of each sale; the creator or developer keeps 85%

### 2. Donations and the Phoenix Supporter badge
- Anyone can donate any amount, once or monthly
- Every donor gets the **Phoenix Supporter badge** on their profile

### 3. Phoenix Shop
- Optional one-time purchases: exclusive avatar decorations, profile effects, nameplates, sticker packs, and soundboard packs
- Free users still get a large set of cosmetics; the Shop sells *extra* styles
- Seasonal and limited collections, artist collaborations, and gifting to friends

### 4. Phoenix Plus
A cheap optional subscription (target: **$2.99/month or $29.99/year**) with a short list of extras:

- **Longer messages:** up to 4,000 characters
- **Bigger file uploads:** up to 500 MB (⚠️ files over 25 MB are deleted after 7 days)
- **HD streaming:** 1080p / 60fps
- **More servers:** join 200+ servers
- **Custom app icons and client themes**
- **Plus badge**
- **1 free Flare per month** and 20% off extra Flares

See [Free vs. Phoenix Plus](#free-vs-phoenix-plus) for the full comparison.

### 5. Flares
- Members buy Flares (target: $1.99 each per month) to power up servers
- See [Flares (server boosting)](#flares-server-boosting)

### What Phoenix will never do
- Sell user data
- Read messages to target ads
- Put ads in DMs or in the middle of conversations
- Take a feature away from free users after it has launched

---

## Roadmap

### Phase 0: Foundation
- Finalize architecture, data model (MariaDB schema), and WebSocket gateway protocol
- Set up Next.js + React monorepo, CI, linting, and testing
- Auth: sign up, login, sessions, 2FA
- Owner account and staff rank system

### Phase 1: Core chat (MVP)
- Servers, categories, text channels, and invites
- Real-time messaging over WebSockets: send, edit, delete, reply, reactions, typing, presence
- Roles and permissions (basic hierarchy and channel overrides)
- Friends, DMs, and group DMs
- Badges, including **Early Phoenix** for the first 200 accounts and staff-only badges
- File uploads and link embeds
- Web client

### Phase 2: Voice and video
- Voice channels, DM calls, and group calls (WebRTC SFU)
- Video, screen share, and Go Live (720p free, 1080p/60fps with Plus)
- Stage channels
- Noise suppression and voice settings

### Phase 3: Community and moderation
- Threads, forum channels, media channels, and announcement channels
- AutoMod, audit log, timeouts, bans, raid protection
- Community servers, rules screening, welcome screen, and discovery
- Staff admin dashboard: report queue, bans, takedowns, badge management, and staff audit log
- Scheduled events
- **Flight Paths** onboarding
- **Ember** reputation (v1)

### Phase 4: Expression and personalization
- Custom emoji, animated emoji, and stickers usable everywhere
- Soundboard and entrance sounds
- Profile themes, animated avatars/banners, decorations, per-server profiles
- Polls, voice messages, super reactions

### Phase 5: Platform and developers
- Public REST API and gateway docs
- Bots, slash commands, interactive components, and webhooks
- App Directory and user-installable apps
- Activities and the embedded app SDK

### Phase 6: Privacy, creators, and Nests
- End-to-end encrypted DMs, group DMs, and calls
- **Nests**
- **Creator tools**: dashboard, subscriptions, content drops
- Disappearing messages and device verification
- Creator marketplace payouts and revenue share

### Phase 7: Apps and scale
- Desktop apps (Windows, macOS, Linux) and mobile apps (iOS, Android)
- Game overlay, rich presence, and connected accounts
- Horizontal scaling: sharded gateway, database replication, CDN
- Accessibility audit and localization

### Phase 8: Revenue
- Phoenix Shop (cosmetics) and gifting
- Creator and app marketplace with a 15% platform cut and payouts
- Donations with the Phoenix Supporter badge
- Phoenix Plus subscription
- Flares (server boosting) and Flare Levels

---

## Contributing

The project is in the planning stage. Ideas, feedback, and feature suggestions are welcome through GitHub issues.

## License

To be decided.
