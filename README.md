# 🔥 Phoenix Connect

**A community chat platform where every feature is free.**

Phoenix Connect is a real-time platform for communities, friends, and creators: servers, text, voice, video, streaming, and everything in between. It aims to match the full feature set of today's leading community chat apps, with one big difference: **there is no paid tier.** HD streaming, large uploads, custom emoji everywhere, profile customization, and server perks are included for everyone.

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
- [Premium perks, free for everyone](#premium-perks-free-for-everyone)
- [Phoenix signature features](#phoenix-signature-features)
- [How Phoenix makes money](#how-phoenix-makes-money)
- [Roadmap](#roadmap)
- [Contributing](#contributing)
- [License](#license)

---

## Principles

1. **Everything free.** No subscription, no paywalled perks. Features that other platforms charge for are standard here.
2. **Privacy first.** End-to-end encrypted DMs, minimal data collection, clear controls, and no selling user data.
3. **Community owned.** Server owners get powerful tools without needing to buy boosts.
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

Every feature below is free for every user.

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
- **Custom vanity invite URLs for every server**
- Categories to group channels, with drag-and-drop ordering
- Server folders on the user's sidebar
- Membership screening and rules acceptance
- Onboarding questions and customized channel/role selection (see [Flight Paths](#flight-paths-onboarding))
- Welcome screen and system messages (joins, boosts, etc.)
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
- File and media uploads with previews, galleries, and alt text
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
- **Screen share and Go Live streaming in up to 4K / 60fps for everyone**
- Watch streams in voice channels with multiple viewers
- Stream preview thumbnails
- Video and voice in DMs and group DMs
- Krisp-style noise suppression
- Voice channel status (set what the channel is doing)
- End-to-end encrypted voice and video calls (DMs first, then servers)

### Roles and permissions

- Unlimited roles with names, colors, and hierarchy
- **Role icons and gradient/holographic role colors for every server**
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
- **Expanded emoji and sticker slots for every server** (no boost needed)
- Emoji and sticker picker with favorites and search
- **Soundboard** with default and custom sounds, **usable in any server for everyone**
- Voice channel entrance sounds
- Custom app icons and client themes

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
- Server subscriptions and app monetization tools for creators (Phoenix takes no cut on free perks)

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

- Light, dark, and custom themes; compact and cozy message display
- Font scaling, zoom, and saturation controls
- Screen reader support, reduced motion, and keyboard navigation
- Text-to-speech and speech captions
- Keybinds and overlay for games
- Streamer mode (hide personal info while streaming)
- Language and region settings
- Clients: web, desktop (Windows, macOS, Linux), and mobile (iOS, Android)
- Cross-device sync of settings and read state

---

## Premium perks, free for everyone

On other platforms these require a paid subscription or server boosts. In Phoenix Connect, they are standard.

| Perk | Phoenix Connect |
|---|---|
| HD streaming and screen share | Up to 4K / 60fps for everyone |
| File upload size | Large uploads for every user (target: 500 MB) |
| Custom emoji and stickers anywhere | Use any emoji or sticker you have access to, in any server or DM |
| Animated avatars, banners, profile themes | Included |
| Per-server profiles | Included |
| Avatar decorations and profile effects | Included |
| Super reactions | Included |
| Longer messages | Up to 4,000 characters for everyone |
| Custom app icons and client themes | Included |
| Soundboard sounds across servers | Included |
| More servers joined | High limit for everyone (target: 200) |
| Custom profile badge | Supporter-free "Phoenix" badge for everyone |
| **Server boost perks** | Every server gets the top tier automatically: max emoji, sticker, and soundboard slots, best audio quality, vanity URL, animated server icon and banner, invite background, role icons, and larger upload limits |

> Phoenix Connect earns money from optional extras and from helping creators earn, never by locking features. See [How Phoenix makes money](#how-phoenix-makes-money).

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
- Server subscriptions and tip jars, with low platform fees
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

## How Phoenix makes money

Rule one: **no feature is ever paywalled.** Everything in the feature list stays free. Revenue comes from optional purchases, a share of money creators earn, and business customers.

### 1. Phoenix Shop (cosmetics)
- Optional one-time purchases: exclusive avatar decorations, profile effects, nameplates, animated themes, sticker packs, soundboard packs, and app icons
- Free users still get a large set of cosmetics; the Shop sells *extra* styles, not features
- Seasonal and limited collections, plus collaborations with artists and games
- Gifting cosmetics to friends

### 2. Creator marketplace (revenue share)
- Creators sell server subscriptions, paid roles, exclusive channels, digital goods, and tips
- Phoenix takes a small, transparent fee (target: 5-10%, lower than competitors)
- Artists can sell emoji, sticker, and theme packs in the marketplace, and Phoenix takes a share of each sale

### 3. App and Activity store
- Developers sell premium bot features, games, and Activities
- Phoenix takes a platform fee on in-app purchases (target: 10-15%)

### 4. Phoenix Supporter (optional)
- A voluntary monthly or one-time contribution for people who want to fund the platform
- Supporters get a thank-you badge, early access to beta features, and a monthly Shop credit
- Supporting unlocks **no features** that free users lack

### 5. Phoenix for Business and Education
- Paid plans for companies, schools, and large organizations that need extras such as SSO/SAML, compliance and data retention controls, admin consoles, guaranteed uptime (SLA), and priority support
- Optional self-hosted or dedicated-region deployments

### 6. Sponsored discovery and events (opt-in, privacy-safe)
- Brands and game studios can sponsor events, Quests, or featured placement in server discovery
- Clearly labeled, never based on message content, never inside DMs, and users can turn them off
- Sponsored Quests reward users with cosmetics or Embers for trying a game or watching a stream

### 7. Partnerships
- Game launches, esports tournaments, and creator collaborations with revenue share
- Official merch for Phoenix and for big community servers

### What Phoenix will never do
- Sell user data
- Read messages to target ads
- Put ads in DMs or in the middle of conversations
- Lock existing free features behind a paywall later

---

## Roadmap

### Phase 0: Foundation
- Finalize architecture, data model (MariaDB schema), and WebSocket gateway protocol
- Set up Next.js + React monorepo, CI, linting, and testing
- Auth: sign up, login, sessions, 2FA

### Phase 1: Core chat (MVP)
- Servers, categories, text channels, and invites
- Real-time messaging over WebSockets: send, edit, delete, reply, reactions, typing, presence
- Roles and permissions (basic hierarchy and channel overrides)
- Friends, DMs, and group DMs
- File uploads and link embeds
- Web client

### Phase 2: Voice and video
- Voice channels, DM calls, and group calls (WebRTC SFU)
- Video, screen share, and Go Live at HD/4K
- Stage channels
- Noise suppression and voice settings

### Phase 3: Community and moderation
- Threads, forum channels, media channels, and announcement channels
- AutoMod, audit log, timeouts, bans, raid protection
- Community servers, rules screening, welcome screen, and discovery
- Scheduled events
- **Flight Paths** onboarding
- **Ember** reputation (v1)

### Phase 4: Expression and personalization
- Custom emoji, animated emoji, and stickers usable everywhere
- Soundboard and entrance sounds
- Profile themes, animated avatars/banners, decorations, per-server profiles
- All "boost" perks enabled for every server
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
- App and Activity store with developer payouts
- Phoenix Supporter program
- Phoenix for Business and Education plans
- Opt-in sponsored Quests, events, and discovery placement

---

## Contributing

The project is in the planning stage. Ideas, feedback, and feature suggestions are welcome through GitHub issues.

## License

To be decided.
