# 🔥 Phoenix Connect

**A community chat platform where almost everything is free.**

Phoenix Connect is a real-time platform for communities, friends, and creators: servers, text, voice, video, streaming, and everything in between. It aims to match the full feature set of today's leading community chat apps, with one big difference: **far more is free.** Custom emoji everywhere, animated avatars, profile effects, per-server profiles, and the soundboard are included for everyone. A cheap optional subscription, **Phoenix Plus**, adds a short list of extras, and servers can be powered up with **Flares** (Phoenix's version of server boosting).

Phoenix Connect is **fully self-hosted**: you build it from source and run every part on your own hardware.

On top of that baseline, Phoenix Connect adds its own signature features: **Ember** reputation, **Flight Paths** onboarding, **Nests**, built-in **creator tools**, and a **privacy-first** design with end-to-end encrypted DMs.

> **Status:** Early development. Phase 0 (foundation) and the core of Phase 1 (text chat) are built: accounts with 2FA, servers, channels, roles and permissions, invites, real-time messaging, reactions, friends, DMs, file uploads, link previews, and reporting. Phase 2 voice and video is done: voice channels, DM and group calls, camera, and screen share up to 1080p 60fps for everyone, powered by a self-hosted LiveKit that `install.sh` builds for you. Stage channels are in too, with speakers, an audience, raised hands, and moderators. Phase 3 has started with moderation: bans and softbans, timeouts, bulk delete, an audit log, AutoMod, raid protection, verification levels, and mod notes. Threads (public and private), forum channels with tags and guidelines, and media gallery channels are in too. So are Community servers, with rules screening, a welcome screen, join messages, server discovery with search and categories, and scheduled events with reminders and repeats. The web app has a Discord-style layout in Phoenix colors with dark, midnight, and light themes, works on phones (slide-out panels and a bottom tab bar), and has profile cards, full profiles with notes and mutual servers, profile editing (avatar, banner, bio, pronouns, color), and full user settings (account, privacy, devices, appearance, accessibility, notifications, voice, keybinds, language) that sync across your devices. Chat has @mentions with suggestions, unread markers and mention badges, pins, message search with filters, a full emoji picker, a Ctrl+K quick switcher, and server folders; server admins get a role editor, per-channel permissions, and an invites list. There are also polls, message forwarding, custom server emoji (usable everywhere, free), a mentions inbox, per-server and per-channel notification settings, server nicknames, and server icon uploads. Voice messages are in, with waveforms and playback speed, and they are transcribed for free on your own server by whisper.cpp, which `install.sh` builds for you. Voice channels and Stages have free live captions too. Stickers and the soundboard are in too, free for everyone: servers can add up to 60 stickers and 48 sounds, anyone can use them in any server they share, Phoenix has eight built-in sounds, and you can pick an entrance sound. Phase 5 has started: anyone can build apps and bots in the free **developer portal** (`/developers`), with bot tokens, slash commands, user and message commands, buttons, select menus, forms, autocomplete, ephemeral replies, and Discord's interaction format over the gateway or a signed HTTP endpoint (see [docs/bots.md](docs/bots.md) and the [REST API reference](docs/api.md)). Official SDKs for [JavaScript](sdk/js) and [Python](sdk/python) make new bots quick to write, and bots made for Discord with discord.js, discord.py, and other libraries run on Phoenix too: point them at `/api/v10` and `/discord-gateway`, and the portal's compatibility checker shows what your bot uses and whether it works (see [Discord bots on Phoenix](docs/discord-compat.md)). Servers can move over from Discord too: paste a server template link, or let the migration bot copy emoji and message history as well (see [Moving a server from Discord](docs/discord-import.md)). The free **App Directory** (`/apps`) lists community apps, apps can be added to your own account so their commands work everywhere, and apps can offer "Sign in with Phoenix" with OAuth2. Channels can have Discord-compatible webhooks (with rich embeds), the message box has slash commands (`/shrug`, `/me`, `/spoiler`, `/nick`, `/poll`, `/timestamp` and more), messages support timestamps, subtext, and lists, and there are Discord-style keyboard shortcuts (press Ctrl+/ to see them all). Phase 8 revenue is built and off until the owner turns it on: Phoenix Plus, Flares with Flare Levels, the Phoenix Shop (with plenty of free cosmetics) and gifting, donations with the Phoenix Supporter badge, and a creator and app marketplace with a 15% platform cut and Stripe payouts (see [payments setup](docs/self-hosting.md#payments-phoenix-plus-flares-the-shop-donations-and-the-marketplace-optional)). The rest of Phase 3 and the phases in between are still to come. See the [roadmap](#roadmap).

---

## Table of contents

- [Principles](#principles)
- [Tech stack](#tech-stack)
- [Self-hosting and install from source](#self-hosting-and-install-from-source)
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
- [Discord migration and compatibility](#discord-migration-and-compatibility)
- [Developer portal](#developer-portal)
- [Channel webhooks](#channel-webhooks)
- [Safety and legal](#safety-and-legal)
- [Accessibility](#accessibility)
- [Languages (easy to add and edit)](#languages-easy-to-add-and-edit)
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

Phoenix Connect is built to be **self-hosted**. Each part uses the language and tool best suited to its job, while keeping the number of moving parts small enough for one person to run.

### Core (required)

| Part | Technology | Language | Why |
|---|---|---|---|
| Web app (UI) | **React** + **Next.js** | TypeScript | Fast, component-based UI with server rendering and great tooling |
| REST API | **Axum** | Rust | Very fast, memory-safe, low resource use on a self-hosted box |
| Real-time gateway | **WebSockets** on **Tokio** | Rust | Handles hundreds of thousands of open connections with little RAM |
| Database | **MariaDB** | SQL | Reliable, open source, easy to back up; Galera clustering when you grow |
| Cache, presence, pub/sub | **Valkey** (open-source Redis fork) | — | Presence, typing, rate limits, and fan-out between gateway nodes |
| Voice, video, screen share | **LiveKit** (self-hosted WebRTC SFU) | Go | Open source, battle-tested media server for calls, Stage, and Go Live |
| File storage | Local disk, or any S3-compatible store (**SeaweedFS** or **Garage**) | — | Start on disk, move to object storage without code changes |
| Search | **Meilisearch** | Rust | Fast full-text message search that is simple to self-host |
| Media processing | **FFmpeg** + **libvips** | C | Thumbnails, video transcoding, image resizing, and avatar cropping |
| E2E encryption | **OpenMLS** (Messaging Layer Security) | Rust | Modern, standardized group encryption for DMs and calls |
| Reverse proxy and HTTPS | **Caddy** | Go | Automatic HTTPS certificates with almost no config |

### Clients

| Client | Technology | Language |
|---|---|---|
| Web | React + Next.js | TypeScript |
| Desktop (Windows, macOS, Linux) | **Tauri** (shares the web UI, much lighter than Electron) | Rust + TypeScript |
| Mobile (iOS, Android) | **React Native** | TypeScript |

### Why not one language for everything?
TypeScript is the best fit for the UI, and Rust is the best fit for the parts that must stay fast and stable under heavy load (API, gateway, encryption). LiveKit, Caddy, MariaDB, and the rest are mature open-source servers that Phoenix uses rather than rebuilds.

---

## Self-hosting and install from source

Phoenix Connect is designed so **you run everything on your own hardware**. Nothing depends on a Phoenix-owned cloud, and you are never forced onto a prebuilt binary or the latest release.

### Install script (build from source)

The `install.sh` script downloads the **source code** for the version you choose and builds it on your machine.

**One-line install** (Linux, as root):

```bash
curl -fsSL https://raw.githubusercontent.com/sylphiras/phoenix-connect/main/install.sh | sudo bash -s -- --domain chat.example.com
```

Leave out `--domain` to try it on a local machine over plain HTTP. Then open the server in your browser; the first account you create becomes the Owner.

**Prefer to read it first?**

```bash
curl -fsSLO https://raw.githubusercontent.com/sylphiras/phoenix-connect/main/install.sh
less install.sh
sudo bash install.sh --version v1.0.0 --domain chat.example.com
```

**While the repository is private**, give the script a GitHub token that can read it (it is only used for downloading and is never saved):

```bash
export GITHUB_TOKEN=ghp_yourtoken
curl -fsSL -H "Authorization: token $GITHUB_TOKEN" https://raw.githubusercontent.com/sylphiras/phoenix-connect/main/install.sh \
  | sudo GITHUB_TOKEN=$GITHUB_TOKEN bash -s -- --domain chat.example.com
```

Every step the script runs is written out in [docs/self-hosting.md](docs/self-hosting.md) if you'd rather do it by hand.

What the script does:
1. Checks your OS, CPU, RAM, and disk space
2. Installs build tools and dependencies (Rust, Node.js, MariaDB, Caddy today; Valkey, LiveKit, Meilisearch, and FFmpeg as the features that need them land) through your system's package manager, or tells you what is missing
3. Downloads the source for the **exact version you pick** (tag, branch, or commit); Git checks every file against the commit hash, and signed release tags are verified
4. Builds the web app, API, and gateway from source
5. Creates the MariaDB database and user, and runs migrations
6. Generates a config file (`/etc/phoenix/phoenix.toml`) with random secrets
7. Sets up systemd services and HTTPS through Caddy (without systemd, as in containers or WSL, `phoenix start` runs the services directly)
8. Installs the short **`phoenix`** command (see below)
9. Creates the **Owner** account (you) on first launch

### The `phoenix` command

The install script also installs a short **`phoenix`** command, so you never have to type long commands. After the first install, everything is `phoenix <command>`.

```bash
phoenix status          # is everything running?
phoenix update v1.3.0   # rebuild at a new version (backs up first)
phoenix logs gateway    # follow the gateway's logs
```

| Command | What it does |
|---|---|
| `phoenix install` | Install and build Phoenix (the same thing `install.sh` runs) |
| `phoenix start` / `stop` / `restart` | Start, stop, or restart every service (or one: `phoenix restart api`) |
| `phoenix status` | Show which services are running, versions, and health |
| `phoenix logs [service]` | Follow logs for everything or one service (`api`, `gateway`, `web`, `voice`, `whisper`, `db`) |
| `phoenix update [version]` | Download and build a version from source (latest if none given), with an automatic backup first |
| `phoenix rollback` | Go back to the previous build |
| `phoenix version` | Show the installed version and the source commit it was built from |
| `phoenix backup` | Back up the database, config, and uploads |
| `phoenix restore <file>` | Restore from a backup |
| `phoenix config` | Open the config file in your editor and check it for mistakes |
| `phoenix doctor` | Find and explain common problems (ports, HTTPS, disk space, database) |
| `phoenix user <name>` | Look up a user, or `phoenix user <name> ban` / `unban` / `reset-2fa` |
| `phoenix staff add <user> <rank>` | Give someone a staff rank (Owner only) |
| `phoenix badge give <user> <badge>` | Give a badge |
| `phoenix i18n check` | Find missing or broken translations |
| `phoenix i18n add <lang>` | Create a new language folder from English |
| `phoenix uninstall` | Remove Phoenix (keeps your data unless `--purge` is added) |
| `phoenix help [command]` | Show help for any command |

**Install options** (for `install.sh` and `phoenix install`):

| Option | What it does |
|---|---|
| `--version <tag>` | Build a specific release (for example `v1.2.0`) |
| `--ref <branch or commit>` | Build any branch or commit, including your own fork |
| `--repo <url>` | Build from a different Git repo (your fork) |
| `--domain <name>` | Your server's domain for HTTPS |
| `--prefix <path>` | Install location (default `/opt/phoenix`) |
| `--no-voice` | Skip voice and video (LiveKit) for small servers |
| `--no-search` | Skip Meilisearch and use basic database search |
| `--no-transcription` | Skip local speech-to-text (whisper.cpp) for voice message transcripts and live captions |
| `--whisper-model <name>` | Whisper model to download (default `base`; `tiny` is lightest, `small` and `medium` are more accurate) |
| `--storage <disk or s3>` | Where uploads are stored |
| `--dry-run` | Show what would happen without changing anything |

### Other ways to run it
- **Manual build:** every step the script runs is documented, so you can do it by hand
- **Docker Compose (optional):** for people who prefer containers. It's never required.

### Supported systems
- Linux (Debian, Ubuntu, Fedora, Arch) is the main target
- macOS for development
- Windows through WSL2

### Minimum hardware (small community, up to ~500 users)
- 2 CPU cores, 4 GB RAM, 40 GB SSD
- Voice and video need more bandwidth and CPU as calls grow
- Transcription with the default `base` model uses about 400 MB of RAM and one CPU core while it runs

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
- Voice messages with waveforms, seeking, and 1x / 1.5x / 2x playback
- Free voice message transcripts, made on your own server (no paid speech API)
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
- Free live captions in voice channels and Stages, transcribed on your own server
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
- Channel webhooks, incoming and outgoing (see [Channel webhooks](#channel-webhooks))
- Discord bot and template compatibility (see [Discord migration](#discord-migration-and-compatibility))
- Developer portal (see [Developer portal](#developer-portal))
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
- Language and region settings (see [Languages](#languages-easy-to-add-and-edit))
- Full accessibility plan in [Accessibility](#accessibility)
- Clients: web, desktop (Windows, macOS, Linux), and mobile (iOS, Android). See [apps/README.md](apps/README.md) to build them and publish them to stores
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
| **Phoenix Founder** | Only the Owner who founded Phoenix Connect (one account, ever). Can't be given to anyone else. |
| **Bug Hunter** | People who report bugs the team confirms. Three tiers: **Bronze** (1 confirmed bug), **Silver** (10), **Gold** (50). |
| **Translator** | People who translate Phoenix into a language or make large translation fixes that get accepted. Shows the language they helped with. |
| **Phoenix Partner** | Owners of verified **partnered servers** (active, well-moderated communities approved by the Community Team). |
| **Anniversary** | Everyone, on their account's birthday. The flame **grows each year**, with special designs at **1, 2, and 5 years** and beyond. |
| **Early Phoenix** | The **first 200 accounts** ever created on Phoenix Connect. Never given out again. |
| **Phoenix Supporter** | Anyone who donates |
| **Phoenix Plus** | Active Plus subscribers |
| **Flare** | Members currently giving Flares to a server (grows with time) |
| **Phoenix Staff** | Official Phoenix Connect employees only |
| **Phoenix Moderator** | Official Trust & Safety team only |
| **Phoenix Developer** | Official Phoenix engineering team only |
| **Phoenix Support** | Official support team only |
| **Phoenix Community Team** | Official community managers only |

**Earned and staff-granted badges** (Founder, Bug Hunter, Translator, Partner, Anniversary, Early Phoenix, and all staff badges) **can never be bought.** They are earned automatically or granted by staff, and every grant is recorded in the staff audit log.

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

## Discord migration and compatibility

Phoenix Connect lets communities and developers move over from Discord without starting from scratch.

### Run Discord bots on Phoenix
- Phoenix provides a **Discord-compatible API layer**: REST endpoints, gateway events, intents, and data shapes that match Discord's public API
- Existing bots built with popular libraries (discord.js, discord.py, JDA, Discord.Net, Serenity, and others) can run by **changing the API and gateway URL** to your Phoenix server and using a Phoenix bot token
- Slash commands, buttons, select menus, modals, embeds, and webhooks are supported
- A **compatibility report** in the developer portal shows which endpoints a bot uses and anything that isn't supported yet
- Phoenix-only features (Embers, Nests, Flight Paths) are available through the native Phoenix API

### Import Discord server templates
- Paste a **Discord server template link** and Phoenix creates a matching server: categories, channels, roles, colors, and permissions
- Discord permissions are mapped to Phoenix permissions automatically, with a review screen before creating
- Phoenix also has its own templates that can be shared and imported

### Server migration tool
- An optional **migration bot** can be added to a Discord server by its owner to copy the server's structure (channels, roles, permissions, emoji, stickers, and settings) into Phoenix
- Members get an invite link to the new Phoenix server
- Message history import is limited to what Discord's rules allow and what the server owner has the right to copy

### Import your own data
- Users can upload their **Discord data package** to bring over their profile info and friends list (friends must also be on Phoenix to connect)

> Compatibility is best effort. Discord changes its API over time, and Phoenix is not affiliated with Discord Inc.

---

## Developer portal

A web portal (`/developers`) where anyone can build bots and apps for Phoenix Connect.

- **Create applications** and bot accounts in a few clicks
- **Bot tokens:** create, view once, and regenerate
- **OAuth2:** scopes, redirect URLs, and an invite link generator with a permission calculator
- **Gateway intents:** toggle which events your bot receives (privileged intents need approval on large bots)
- **Slash command manager:** create, edit, and test commands without writing code
- **Interactions endpoint:** receive commands over HTTP instead of the gateway
- **Test servers:** one-click private sandbox server for testing bots
- **API explorer:** try every REST endpoint from the browser
- **Docs:** full REST and gateway reference, guides, and examples in TypeScript, Python, Rust, Java, and C#
- **Official SDKs:** `phoenix.js` (TypeScript), `phoenix.py` (Python), and `phoenix-rs` (Rust)
- **Discord compatibility checker** (see above)
- **Analytics:** server count, command usage, errors, and rate-limit hits
- **Bot verification** for bots in many servers, and App Directory listing
- **Team accounts** so several developers can manage one app
- **Monetization:** sell premium bot features (15% platform cut)

---

## Channel webhooks

### Incoming webhooks (post into a channel)
- Create webhooks in **Channel settings → Integrations → Webhooks**
- Each webhook has its own **name, avatar, and secret URL**
- Send messages with a simple HTTP `POST` of JSON: text, embeds, files, polls, and buttons (for app-owned webhooks)
- **Discord-compatible format:** services that already send Discord webhooks (GitHub, GitLab, CI tools, monitoring, game servers) work by swapping the URL
- Post into **threads and forum posts**, or create new forum posts
- Override username and avatar per message
- Edit and delete messages sent by the webhook
- Regenerate the URL if it leaks, and see who created each webhook
- Per-webhook rate limits and a delivery log

```bash
curl -X POST "https://chat.example.com/api/webhooks/<id>/<token>" \
  -H "Content-Type: application/json" \
  -d '{"content": "Build passed ✅", "username": "CI Bot"}'
```

### Outgoing webhooks (events sent to your service)
- Subscribe a URL to channel or server events (new message, member join, reaction, and more)
- Requests are **signed with HMAC-SHA256** so your service can check they're real
- Automatic retries with backoff and a delivery log

### Announcement channel following
- Follow an announcement channel from another server; new posts are copied into your channel through a webhook

### Permissions and safety
- Only members with the **Manage Webhooks** permission can create or edit them
- Webhook creation and changes show in the server's audit log
- AutoMod applies to webhook messages too

---

## Safety and legal

> This section is a plan, not legal advice. Have a lawyer review the final Terms, Privacy Policy, and processes before launch, especially for the countries your users live in.

### Required documents
- **Terms of Service:** the rules for using Phoenix Connect
- **Privacy Policy:** what data is collected, why, how long it's kept, and who can see it
- **Community Guidelines:** plain-language rules for behavior and content
- **Copyright (DMCA) Policy:** how copyright owners can report content and how users can counter-notify
- **Law Enforcement Guidelines:** how legal requests for data are handled (valid legal process required)
- **Cookie Policy:** only essential cookies by default
- All documents are versioned, and users are told when they change

### Age rules
- Minimum age **13** (or higher where local law requires, for example 16 in some EU countries)
- Birthday asked at signup; underage accounts are blocked
- **18+ age-restricted** channels and servers require age confirmation
- Teen accounts get safer defaults: DMs from strangers filtered, explicit media blurred
- Optional Family Center for parents (opt-in, no message reading)

### Illegal and harmful content
- Zero tolerance for child sexual abuse material (CSAM): automatic hash matching on uploads, immediate removal, account ban, and reporting to **NCMEC** as required by US law (and the matching authority in other countries)
- Fast removal of terrorist content, non-consensual intimate images, and credible threats
- Reporting on every message, user, server, and profile
- Clear appeals process for bans and removals
- Yearly **transparency report**: number of reports, removals, bans, and legal requests

### Privacy laws
- **GDPR** (EU/UK) and **CCPA/CPRA** (California) rights: access, export, correct, and delete your data
- Data export and real account deletion in settings
- Minimal data collection and documented retention periods
- **EU Digital Services Act** requirements: easy reporting, statement of reasons for removals, and appeals

### Payments and money
- Payments handled by a licensed payment processor; Phoenix never stores card numbers
- Clear refund policy for Plus, Flares, and Shop items
- Sales tax and VAT handled by the payment processor
- Creator payouts follow the processor's identity checks (KYC)

### If you self-host
- **The person running the server is the operator** and is responsible for following the law where they and their users are
- The install creates template legal documents that operators must review and edit
- Operators get the same moderation, reporting, and takedown tools as the official Phoenix team

### Trademark note
Phoenix Connect is an independent project and is **not affiliated with or endorsed by Discord Inc.** "Discord" is a trademark of Discord Inc. and is used only to describe compatibility.

---

## Accessibility

Goal: meet **WCAG 2.2 level AA** on every client.

- Full **keyboard navigation**, visible focus, and documented shortcuts
- **Screen reader** support (NVDA, JAWS, VoiceOver, TalkBack) with proper labels and live regions for new messages
- **Reduced motion** mode that stops animated emoji, avatars, and effects
- **High contrast** themes and color-blind safe colors
- **Font scaling**, zoom, line spacing, and a dyslexia-friendly font option
- **Alt text** for images, with reminders when it's missing
- **Live captions** in voice and video calls, and **text-to-speech** for messages
- Role and status colors never carry meaning on their own (icons too)
- Accessibility checks run automatically in CI (`scripts/a11y-audit.mjs` runs axe-core's WCAG 2.2 A and AA rules on every main screen, desktop and phone sizes, and fails on any serious or critical problem), plus a manual audit before each major release. See [docs/accessibility.md](docs/accessibility.md) for the latest audit

---

## Languages (easy to add and edit)

Phoenix Connect is built for translation from day one, and adding a language should take minutes, not code changes.

### How translations are stored
```
locales/
  en/
    common.json
    settings.json
    errors.json
  es/
    common.json
    ...
  ar/          # right-to-left languages work automatically
```

- Every piece of UI text lives in simple **JSON files**, one folder per language
- Text uses **ICU MessageFormat**, so plurals, genders, and numbers work correctly in every language
- Missing text falls back to English, so a half-finished translation still works
- Shipped today: English (complete), plus starter translations in Spanish (`es`), French (`fr`), German (`de`), Brazilian Portuguese (`pt-BR`), Japanese (`ja`), and Arabic (`ar`). Run `phoenix i18n check` to see how far along each one is; contributions are welcome
- **Right-to-left** languages (Arabic, Hebrew, Persian) are supported automatically

### Adding a language
1. Copy the `locales/en` folder and rename it (for example `locales/fr`)
2. Translate the text in the JSON files
3. Run `phoenix i18n check` to find missing or broken strings (or start with `phoenix i18n add fr`)
4. Restart (or hot-reload in dev) and pick the language in settings

### Editing translations
- Edit any JSON file directly; changes show up instantly in development
- Optional self-hosted **Weblate** setup lets non-coders translate in a web page
- Operators can **override** any text for their own server without editing the main files (`locales/overrides/`)
- Dates, times, and numbers follow the user's region automatically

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

Each rank gets its matching staff-only badge (see [Badges](#badges)). The Owner account shows the **Phoenix Founder** badge.

### Staff admin dashboard

A private web dashboard, reachable only by staff accounts. Open it at **`/staff`** on your instance, or from **User Settings > Staff dashboard** (the link only shows for staff).

**Available today:** an overview of the instance (people online, open reports, sign-ups and messages per day), the report queue (claim, resolve, dismiss, remove the reported message), user lookup (ban, suspend for a set time, sign out everywhere, reset two-factor, give or remove badges, change staff rank), server lookup (take a server out of Discovery, delete it), the staff team, the staff audit log, and system health. Every serious action asks for a reason, which goes in the audit log with the staff member's name and IP.

| Tool | Owner | Admin | Moderator | Support | Developer | Community |
|---|:-:|:-:|:-:|:-:|:-:|:-:|
| Overview | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| Look up users | ✓ | ✓ | ✓ | ✓ | | ✓ |
| Ban, suspend, sign out | ✓ | ✓ | ✓ | sign out only | | |
| Reset two-factor | ✓ | ✓ | | ✓ | | |
| Give badges (Bug Hunter, Translator, Partner, Supporter) | ✓ | ✓ | | | | ✓ |
| Give staff badges, change staff ranks | ✓ | ✓ (below Admin) | | | | |
| Look up servers | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| Take servers out of Discovery | ✓ | ✓ | ✓ | | | ✓ |
| Delete servers | ✓ | ✓ | | | | |
| Report queue | ✓ | ✓ | ✓ | read only | | |
| Remove reported messages | ✓ | ✓ | ✓ | | | |
| Staff audit log | everything | ranks below Admin | | | | |
| System health | ✓ | ✓ | | | ✓ | |

Nobody can act on themselves, on the Owner, or on anyone at or above their own rank. The Owner rank can only be moved with the `phoenix` CLI on the host.

**Planned:**

- **User lookup:** search by username, ID, or email; view profile, badges, servers, Plus/Flare status, past reports, and moderation history
- **Server lookup:** owner, members, Flare level, reports, and moderation history
- **Bans and suspensions:** warn, temporary suspend, permanent ban, IP and device bans, with a required reason
- **Report queue:** user reports and AutoMod flags, sorted by severity, with assign, claim, and resolve actions
- **Appeals queue:** review and reverse bans and suspensions
- **Content takedown:** remove messages, files, emoji, stickers, and servers that break the rules
- **Badge management:** grant or remove Bug Hunter, Translator, Partner, Early Phoenix, Supporter, and staff badges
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
- Set up the monorepo: Next.js + React (TypeScript) web app, Rust API and gateway, CI, linting, and testing
- `install.sh` build-from-source script and the `phoenix` command (install, start, stop, update, logs, backup, rollback)
- Translation system (`locales/` JSON files) and accessibility checks in CI
- Draft Terms of Service, Privacy Policy, and Community Guidelines
- Auth: sign up, login, sessions, 2FA
- Owner account and staff rank system

### Phase 1: Core chat (MVP)
- Servers, categories, text channels, and invites
- Real-time messaging over WebSockets: send, edit, delete, reply, reactions, typing, presence
- Roles and permissions (basic hierarchy and channel overrides)
- Friends, DMs, and group DMs
- Badges, including **Early Phoenix** for the first 200 accounts and staff-only badges
- File uploads and link embeds
- Web client with keyboard and screen reader support
- Reporting tools and CSAM hash matching on uploads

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
- Bots, slash commands, and interactive components
- Developer portal and official SDKs
- Incoming and outgoing channel webhooks (Discord-compatible format)
- Discord-compatible bot API layer and compatibility checker
- Discord server template import and migration bot
- App Directory and user-installable apps
- Activities and the embedded app SDK

### Phase 6: Privacy, creators, and Nests
- End-to-end encrypted DMs, group DMs, and calls
- **Nests**
- **Creator tools**: dashboard, subscriptions, content drops
- Disappearing messages and device verification
- Creator marketplace payouts and revenue share

### Phase 7: Apps and scale
- Desktop apps (Windows, macOS, Linux) and mobile apps (iOS, Android), one Tauri codebase in [`apps/`](apps/README.md)
- Game overlay, game detection, rich presence (Discord-compatible local RPC), and connected accounts (GitHub, Twitch, Spotify, Reddit, YouTube, Steam; see [docs/connections.md](docs/connections.md))
- Horizontal scaling: multi-node cluster over Valkey, sharded gateway, database read replicas, CDN (see [docs/scaling.md](docs/scaling.md))
- Accessibility audit (WCAG 2.2 AA, checked in CI; see [docs/accessibility.md](docs/accessibility.md)) and localization: starter translations in Spanish, French, German, Brazilian Portuguese, Japanese, and Arabic (right to left) cover sign-in, navigation, chat, friends, invites, and profiles, and fall back to English for the rest

### Phase 8: Revenue ✅
- Phoenix Shop (cosmetics) and gifting
- Creator and app marketplace with a 15% platform cut and payouts
- Donations with the Phoenix Supporter badge
- Phoenix Plus subscription
- Flares (server boosting) and Flare Levels

---

## Repository layout

| Path | What's there |
|---|---|
| `server/` | Rust API (`/api/v1`) and WebSocket gateway (`/gateway`) in one binary, plus the admin commands behind `phoenix` |
| `server/migrations/` | MariaDB schema |
| `web/` | Next.js + React web client |
| `sdk/js/`, `sdk/python/` | Official bot SDKs for JavaScript and Python |
| `locales/` | Translations (`locales/<lang>/*.json`) |
| `install.sh` | Build-from-source installer |
| `scripts/phoenix` | The `phoenix` command |
| `scripts/smoke-test.mjs` | End-to-end check against a running server |
| `docs/` | Self-hosting, development, REST API, gateway protocol, and bot docs |
| `docs/` | Self-hosting, development, scaling, connected accounts, and gateway protocol docs |
| `apps/` | Desktop and mobile apps (Tauri) |

## Contributing

Ideas, feedback, and feature suggestions are welcome through GitHub issues. To work on the code, see [docs/development.md](docs/development.md).

## License

To be decided.
