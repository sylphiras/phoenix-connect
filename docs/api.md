# REST API reference

Every Phoenix Connect instance serves the same public API at `https://<your instance>/api/v1`. The web app
uses nothing else, so anything it can do, your code can do too. Real-time events come over the
[gateway](gateway.md); bots and slash commands are in [bots.md](bots.md).

## Conventions

- **Auth:** `Authorization: Bearer phx_…` for people (from `/auth/login`), `Authorization: Bot <token>` for
  bots. Routes marked *public* need no header. Webhook and interaction routes use the token in the URL.
- **Ids** are 64-bit snowflakes sent as strings. Times are ISO 8601 UTC.
- **Bodies** are JSON (`Content-Type: application/json`), except uploads (`multipart/form-data`).
- **Errors** are `{ "code": "bad_request" | "unauthorized" | "forbidden" | "not_found" | "conflict" | "internal", "message": "…" }`
  with the matching HTTP status. Messages are written for people and safe to show.
- **Permissions** use Discord's bit layout (strings, since they pass 2^32). See `server/src/perms.rs`.
- **Moderation reasons:** send `X-Audit-Log-Reason` (percent-encoded) to record a reason in the audit log.
- **Rate limits:** webhooks take 5 posts every 2 seconds. Other routes have per-feature limits (slowmode,
  reports, uploads) that answer `400` with a readable message.

## Instance and auth

| Method | Path | Notes |
|---|---|---|
| GET | `/health` | *public* `{ status, version }` |
| GET | `/instance` | *public* name, limits, enabled features |
| POST | `/auth/register` | *public* `{ username, email, password, display_name? }` → `{ token, user }` |
| POST | `/auth/login` | *public* `{ login, password, code? }` → `{ token, user }` (`code` when 2FA is on) |
| POST | `/auth/logout` | Ends this session |
| POST | `/auth/mfa/setup` · `/auth/mfa/enable` · `/auth/mfa/disable` | Two-factor (TOTP) |

## Users, friends, and DMs

| Method | Path | Notes |
|---|---|---|
| GET · PATCH · DELETE | `/users/@me` | You. PATCH: profile fields. DELETE: delete the account |
| PATCH | `/users/@me/settings` | Synced settings (theme, privacy, notifications, …) |
| PATCH | `/users/@me/account` | Username, email, password |
| GET · DELETE | `/users/@me/sessions` · `/users/@me/sessions/{id}` | Devices |
| PUT | `/users/@me/notes/{user_id}` | Private note on someone |
| GET | `/users/{id}` · `/users/{id}/profile` | A user; a full profile with mutual servers |
| GET | `/users/@me/servers` | Your servers |
| GET · POST | `/users/@me/channels` | DMs; open a DM or group DM `{ recipients }` |
| GET · POST | `/users/@me/relationships` | Friends, requests, blocks; send a request `{ username }` |
| PUT · DELETE | `/users/@me/relationships/{user_id}` | Accept / block (`{ type: 2 }`); remove |
| GET | `/users/@me/mentions` | Mentions inbox |

## Servers, members, and roles

| Method | Path | Notes |
|---|---|---|
| POST | `/servers` | `{ name, description?, icon_url? }` |
| GET · PATCH · DELETE | `/servers/{id}` | Settings (Manage Server); delete (owner) |
| GET · POST | `/servers/{id}/channels` | Channels you can see; create (Manage Channels) |
| GET | `/servers/{id}/members` | Members |
| PATCH · DELETE | `/servers/{id}/members/{user_id}` | Nickname (`@me` for yourself); kick |
| PUT | `/servers/{id}/screening/@me` | Accept the rules |
| GET · POST | `/servers/{id}/roles` | Roles; create (Manage Roles) |
| PATCH · DELETE | `/servers/{id}/roles/{role_id}` | Edit, reorder, delete |
| PUT · DELETE | `/servers/{id}/members/{user_id}/roles/{role_id}` | Give / take a role |
| GET | `/servers/{id}/invites` | Invites (Manage Server) |
| GET · POST | `/servers/{id}/events` · PATCH · DELETE `/servers/{id}/events/{event_id}` | Scheduled events |
| GET · PUT · DELETE | `/servers/{id}/events/{event_id}/users[/@me]` | Interested people; mark yourself |
| GET · POST | `/servers/{id}/emojis` · PATCH · DELETE `…/{emoji_id}` | Custom emoji |
| GET · POST | `/servers/{id}/stickers` · PATCH · DELETE `…/{sticker_id}` | Stickers |
| GET · POST | `/servers/{id}/soundboard-sounds` · PATCH · DELETE `…/{sound_id}` | Soundboard |
| GET | `/servers/{id}/webhooks` | Every webhook in the server |
| GET · DELETE | `/servers/{id}/integrations[/{app_id}]` | Apps added to the server; remove one |
| POST | `/servers/{id}/ack` | Mark the whole server read |
| GET | `/servers/{id}/messages/search` | Search (`content`, `author_id`, `mentions`, `has`, `before`, `after`, `channel_id`) |
| GET | `/discovery` · POST `/discovery/{id}/join` | Server discovery |

## Moderation

| Method | Path | Notes |
|---|---|---|
| GET | `/servers/{id}/bans` | Ban Members |
| PUT · DELETE | `/servers/{id}/bans/{user_id}` | Ban `{ delete_message_seconds, softban, reason }`; unban |
| PUT | `/servers/{id}/members/{user_id}/timeout` | `{ seconds }`, up to 28 days, `0` removes |
| GET | `/servers/{id}/members/{user_id}/moderation` | Notes, history, ban status |
| POST · DELETE | `/servers/{id}/members/{user_id}/notes[/{note_id}]` | Mod notes |
| GET | `/servers/{id}/audit-log` | `action`, `user_id`, `target_id`, `before`, `limit` |
| GET · POST · PATCH · DELETE | `/servers/{id}/automod/rules[/{rule_id}]` | AutoMod |
| POST | `/channels/{id}/messages/bulk-delete` | `{ messages: [ids] }`, up to 100 |

## Channels, threads, and messages

| Method | Path | Notes |
|---|---|---|
| GET · PATCH · DELETE | `/channels/{id}` | A channel |
| PUT · DELETE | `/channels/{id}/permissions/{target_id}` | Overwrites `{ type: 0 role \| 1 member, allow, deny }` |
| POST | `/channels/{id}/typing` | Typing indicator |
| POST | `/channels/{id}/invites` | `{ max_age?, max_uses? }` |
| GET · POST | `/channels/{id}/threads` | Threads and forum posts |
| GET · PUT · DELETE | `/channels/{id}/thread-members[/{user_id}]` | Thread members (`@me` to join/leave) |
| GET · POST | `/channels/{id}/messages` | History (`before`, `after`, `around`, `limit` ≤ 100); send |
| GET · PATCH · DELETE | `/channels/{id}/messages/{message_id}` | One message |
| PUT · DELETE | `/channels/{id}/messages/{message_id}/reactions/{emoji}/@me` | React |
| POST | `/channels/{id}/messages/{message_id}/ack` | Mark read up to here |
| GET · PUT · DELETE | `/channels/{id}/pins[/{message_id}]` | Pins |
| GET | `/channels/{id}/messages/search` | Search one channel |
| PUT · POST | `/channels/{id}/polls/{message_id}/answers/@me` · `…/expire` | Vote; end a poll |
| POST | `/channels/{id}/send-soundboard-sound` | Play a sound in your voice channel |
| GET · POST | `/channels/{id}/webhooks` | Webhooks (Manage Webhooks) |
| GET | `/channels/{id}/application-commands` | Commands usable here |
| DELETE | `/channels/{id}/ephemeral/{message_id}` | Dismiss an ephemeral app reply |

Sending a message: `{ content, attachment_ids?, reply_to_id?, mention_reply?, nonce?, poll?, forward?, sticker_ids?, flags? }`.
Bots may also send `embeds` and `components` ([bots.md](bots.md)).

## Files, media, and voice

| Method | Path | Notes |
|---|---|---|
| POST | `/channels/{id}/attachments` | Upload a file (multipart `file`) → attachment; then send its id |
| POST | `/media` | Upload an avatar, banner, icon, emoji, or sticker image |
| GET | `/attachments/{id}/{filename}` | Signed download URL (as given in messages) |
| GET | `/media-proxy` | Link-preview images through this server |
| GET | `/gifs/trending` · `/gifs/search?q=` | GIF picker (if configured) |
| POST | `/channels/{id}/voice` | Join voice: returns the LiveKit `url` and `token` |
| PATCH | `/channels/{id}/voice-states/{user_id}` | Stage: raise hand, move to speakers or audience |
| POST | `/channels/{id}/messages/{message_id}/transcribe` | Transcribe a voice message again |
| POST | `/channels/{id}/voice/captions` | Live caption audio clip |

## Invites

| Method | Path | Notes |
|---|---|---|
| GET | `/invites/{code}` | *public* preview |
| POST | `/invites/{code}` | Join |
| DELETE | `/invites/{code}` | Revoke |

## Webhooks (Discord-compatible)

| Method | Path | Notes |
|---|---|---|
| GET · PATCH · DELETE | `/webhooks/{id}` | Manage (Manage Webhooks). PATCH `{ name, avatar_url, channel_id, reset_token }` |
| GET · POST · DELETE | `/webhooks/{id}/{token}` | *token* Execute with Discord's body (`content`, `username`, `avatar_url`, `embeds`); `?wait=true` returns the message |
| GET · PATCH · DELETE | `/webhooks/{id}/{token}/messages/{message_id}` | *token* The webhook's own messages |

### Outgoing webhooks

Phoenix POSTs server events to your URL. Needs Manage Webhooks; up to 10 per server.

| Method | Path | Notes |
|---|---|---|
| GET · POST | `/servers/{id}/outgoing-webhooks` | List (with the event names you can pick); create `{ name?, url, channel_id?, events: [...] }` |
| PATCH · DELETE | `/outgoing-webhooks/{id}` | PATCH `{ name, url, channel_id (null = all channels), events, enabled }` |
| POST | `/outgoing-webhooks/{id}/test` | Send a `PING` now and return the result |
| POST | `/outgoing-webhooks/{id}/secret` | Make a new signing secret |
| GET | `/outgoing-webhooks/{id}/deliveries` | The last 50 deliveries with payload and answer |
| POST | `/outgoing-webhooks/{id}/deliveries/{delivery_id}/redeliver` | Send one again |

Events: `MESSAGE_CREATE`, `MESSAGE_UPDATE`, `MESSAGE_DELETE`, `MESSAGE_REACTION_ADD`,
`MESSAGE_REACTION_REMOVE`, `GUILD_MEMBER_ADD`, `GUILD_MEMBER_REMOVE`, `CHANNEL_CREATE`,
`CHANNEL_UPDATE`, `CHANNEL_DELETE`, `THREAD_CREATE`. A hook only gets events from channels its creator
can see; a channel filter applies to channel events, and member events always come through.

Each request body is `{ "id", "type", "timestamp", "webhook_id", "guild_id", "data" }`, where `data`
is the object in Discord's shape (the same as the [Discord-compatible gateway](discord-compat.md)).
Headers: `X-Phoenix-Event`, `X-Phoenix-Delivery`, `X-Phoenix-Webhook`, `X-Phoenix-Timestamp`, and
`X-Phoenix-Signature: sha256=<hex>`, the HMAC-SHA256 of `<timestamp>.<raw body>` keyed with the secret.
Check it, and reject timestamps more than a few minutes old:

```js
const expected = "sha256=" + crypto.createHmac("sha256", secret).update(`${req.headers["x-phoenix-timestamp"]}.${rawBody}`).digest("hex");
const ok = crypto.timingSafeEqual(Buffer.from(expected), Buffer.from(req.headers["x-phoenix-signature"]));
```

Answer with any 2xx within 10 seconds. Timeouts, 429s, and 5xx answers are retried after 5 seconds,
30 seconds, and 2 minutes; after 25 failed deliveries in a row the hook turns itself off (turn it
back on in Server Settings → Integrations). URLs must be public addresses unless the instance owner
sets `[developers] allow_private_endpoints`.

## Apps, bots, and interactions

See [bots.md](bots.md) for the full guide.

| Method | Path | Notes |
|---|---|---|
| GET · POST | `/applications` | Your apps; create `{ name, description? }` |
| GET | `/applications/@me` (also `/oauth2/applications/@me`) | The bot's own app (bot token) |
| GET · PATCH · DELETE | `/applications/{id}` | Owner and bot see everything; others see public info |
| POST | `/applications/{id}/bot/reset` | New bot token (shown once) |
| GET · POST · PUT | `/applications/{id}/commands` | Global commands |
| GET · PATCH · DELETE | `/applications/{id}/commands/{command_id}` | |
| GET · POST · PUT | `/applications/{id}/servers/{server_id}/commands` | Server commands |
| GET · PATCH · DELETE | `/applications/{id}/servers/{server_id}/commands/{command_id}` | |
| GET · POST | `/oauth2/authorize` | Add-app page data; add the app to a server (`integration_type=0`) or your account (`1`), and/or sign in (`response_type=code`) |
| POST | `/oauth2/token` · `/oauth2/token/revoke` | *none* OAuth2 tokens (client secret or PKCE) |
| GET | `/oauth2/@me` | *OAuth2 token* The token's app, scopes and person |
| GET | `/users/@me/guilds` | Your servers, short shape (OAuth2: `guilds` scope) |
| GET | `/users/@me/applications` · DELETE `/users/@me/applications/{id}` | Apps on your account or signed in to; remove one |
| POST | `/applications/{id}/secret/reset` | New OAuth2 client secret (shown once) |
| GET · PATCH | `/applications/{id}/directory` | The app's App Directory listing (owner) |
| GET | `/directory/apps?q=&category=&sort=popular\|new&page=` · `/directory/apps/{id}` | *none* Browse the App Directory |
| PATCH | `/staff/directory/{id}` | *staff* `{ hidden, reason? }` take a listing down |
| POST | `/interactions` | People: run a command, click, submit a modal |
| POST | `/interactions/{id}/{token}/callback` | *token* The app's answer |

## Reports and staff

| Method | Path | Notes |
|---|---|---|
| POST | `/reports` | Report a message, user, or server |
| … | `/staff/*` | The owner and staff dashboard (needs a staff rank); see `server/src/routes/staff.rs` |
