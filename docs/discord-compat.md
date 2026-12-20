# Running Discord bots on Phoenix

Phoenix speaks Discord's bot API, so most bots written with Discord libraries run on Phoenix with
two changes: point the library at your Phoenix instance, and use a Phoenix bot token. The code of
the bot itself stays the same.

| | Address |
|---|---|
| REST API | `https://your.instance/api/v10` (also `/api/v9`) |
| Gateway | `wss://your.instance/discord-gateway` |

`GET /api/v10/gateway/bot` returns the gateway address, so libraries that ask for it find it on
their own.

## 1. Make the bot

1. Open **Developer portal** (`/developers`) on your Phoenix instance and make an app.
2. On the **Bot** tab, make a token and turn on the privileged intents your bot uses
   (Server members, Presence, Message content). A bot that asks for an intent that's off is
   disconnected with close code 4014, just like on Discord.
3. On the **Install** tab, copy the invite link and add the bot to a server.

## 2. Point your library at Phoenix

### discord.js (v14)

```js
const { Client, GatewayIntentBits } = require("discord.js");

const client = new Client({
  intents: [GatewayIntentBits.Guilds, GatewayIntentBits.GuildMessages, GatewayIntentBits.MessageContent],
  rest: { api: "https://your.instance/api" },
});
client.login(process.env.PHOENIX_BOT_TOKEN);
```

discord.js gets the gateway address from the API, so `rest.api` is the only change.

### discord.py (2.x)

```python
import discord, yarl

discord.http.Route.BASE = "https://your.instance/api/v10"
discord.gateway.DiscordWebSocket.DEFAULT_GATEWAY = yarl.URL("wss://your.instance/discord-gateway")

client = discord.Client(intents=discord.Intents.default())
client.run(PHOENIX_BOT_TOKEN)
```

Set both lines before the client starts. `app_commands.CommandTree` and `tree.sync()` work as usual.

### Other libraries

Any library that lets you change the API base URL and the gateway URL should work:

- **serenity / twilight (Rust):** use a custom proxy/base URL for HTTP (`HttpBuilder::proxy`) and
  the gateway URL from `/gateway/bot`.
- **JDA (Java):** `RestConfig().setBaseUrl("https://your.instance/api/v10/")`; JDA reads the gateway
  address from the API.
- **Discord.Net (C#):** set `DiscordRestConfig.APIUrl` and `DiscordSocketConfig.GatewayHost`.
- **Raw HTTP and webhooks:** swap `https://discord.com/api` for `https://your.instance/api`.

Use JSON encoding. Phoenix doesn't speak ETF and doesn't compress the gateway; libraries that ask
for `compress=zlib-stream` still work, because Phoenix sends plain text frames, which they accept.

## 3. Check what works: the compatibility checker

Run your bot for a while, then open the **Discord bots** tab of your app in the developer portal.
Phoenix lists every endpoint and gateway feature the bot has used, how often, and whether Phoenix
handled it. Anything marked "not available yet" got a `404` with code `0`.

The same list is at `GET /api/v1/applications/{app_id}/compatibility` (with your user or bot
token), and the full list of what Phoenix supports is at `GET /api/v1/discord-compat`.

## What works

**Gateway:** Hello, Identify with intents (including privileged intent checks), Heartbeat,
Presence Update, Request Guild Members (by query or user ids, with presences), sharding
(`shard: [id, count]`), and READY followed by GUILD_CREATE for every server. Events:
`GUILD_CREATE/UPDATE/DELETE`, `GUILD_ROLE_*`, `CHANNEL_*`, `CHANNEL_PINS_UPDATE`, `THREAD_*`,
`GUILD_MEMBER_ADD/UPDATE/REMOVE`, `GUILD_MEMBERS_CHUNK`, `GUILD_EMOJIS_UPDATE`,
`GUILD_STICKERS_UPDATE`, `MESSAGE_CREATE/UPDATE/DELETE/DELETE_BULK`, `MESSAGE_REACTION_ADD/REMOVE`,
`TYPING_START`, `PRESENCE_UPDATE`, `VOICE_STATE_UPDATE`, `WEBHOOKS_UPDATE`, `INTERACTION_CREATE`,
`USER_UPDATE`, and `GUILD_SCHEDULED_EVENT_*`. Events are filtered by intents the same way Discord
filters them, and message text is hidden from bots without the Message content intent (except
messages that mention the bot, DMs, and the bot's own messages).

**REST:** users, DMs, application info, global and server slash commands (including bulk
overwrite), interaction responses and follow-ups, webhooks, channels, messages (with embeds,
components, replies, polls, stickers, and file uploads as `multipart/form-data`), reactions, pins,
typing, permission overwrites, invites, threads, servers, members (fetch, search, edit nickname,
roles and timeouts, kick), roles, bans, and emoji. The exact list is in the portal and at
`/api/v1/discord-compat`.

**Interactions:** slash, user, and message commands, autocomplete, buttons, select menus, modals,
ephemeral replies, deferring, and follow-ups, over the gateway or a signed HTTP endpoint. See
[bots.md](bots.md).

## Differences from Discord

- **Images are full URLs.** Phoenix has no CDN hashes, so `avatar`, `icon`, and `banner` are `null`
  and the URL is in `avatar_url` (users) and `icon_url` (servers). Libraries fall back to a default
  avatar; read the `_url` fields if you need the real picture.
- **Snowflakes use Phoenix's epoch** (2026-01-01), so a library's "created at" from an id is off.
  Use the timestamps in the objects (`timestamp`, `joined_at`) instead.
- **No voice connections.** Bots can't join voice channels or play audio yet; voice gateway
  requests are counted as unsupported.
- **No resuming.** A Resume gets Invalid Session (`d: false`) and the library identifies again.
  Nothing is lost from REST, but events sent while the bot was disconnected aren't replayed.
- **Rate limits** are Phoenix's own, not Discord's buckets; responses carry generous
  `X-RateLimit-*` headers so libraries don't slow down for nothing.
- **Usernames** have no discriminator (`"0"`) and `global_name` is the display name, the same as
  Discord's current usernames.
- **Not available yet:** audit log reads, AutoMod rule management, stage instances, guild templates,
  soundboard, entitlements and SKUs, OAuth2 user tokens, and changing a bot's username or avatar
  from code (use the portal). Everything you use that isn't available shows up in the checker.
