# Bots, slash commands, and interactive components

Phoenix Connect apps work like Discord apps: same JSON shapes, same flow, same Ed25519 signatures.
Everything here is free, on every instance.

- **Developer portal:** `/developers` on your instance (create apps, get a bot token, build invite links, manage commands)
- **Add an app to a server:** `/oauth2/authorize?client_id=<app id>&scope=bot+applications.commands&permissions=<bits>`
- **Official SDKs:** [JavaScript](../sdk/js/README.md) (`@phoenix-connect/sdk`) and [Python](../sdk/python/README.md) (`phoenix-connect`)
- **Already have a Discord bot?** Run it unchanged through the Discord-compatible API: see [discord-compat.md](discord-compat.md)
- **End-to-end example:** [`scripts/bot-test.mjs`](../scripts/bot-test.mjs) exercises everything on this page

## 1. Make an app and a bot token

1. Open `/developers` and click **New app**. Every app has a bot user whose id is the app id.
2. On the **Bot** tab, click **Make a token**. It's shown once. Reset it if it leaks.
3. On the **Install** tab, pick permissions and copy the invite link. Anyone with Manage Server can
   use it (turn **Public bot** off to keep it to yourself). The bot joins with its own role holding
   those permissions; the role goes away when the bot is removed and can't be given to anyone else.

Authenticate REST calls with `Authorization: Bot <token>`. On the gateway, identify with
`{ "op": "identify", "d": { "token": "Bot <token>" } }` (the `Bot ` prefix is optional).

Bots can't create servers, join through invites, add friends, or change account settings.

### Privileged intents

| Intent | Flag the portal sets | Without it |
|---|---|---|
| Message content | `1 << 19` | `MESSAGE_CREATE`/`MESSAGE_UPDATE` and message lists have empty `content`, `embeds`, `attachments`, `components`, and `poll`, except for messages that mention the bot, are in its DMs, or that it sent |
| Server members | `1 << 15` | Reserved for the Discord-compatible gateway (member chunking) |
| Presence | `1 << 13` | Reserved for the Discord-compatible gateway |

READY for a bot includes `application: { id, flags }`.

## 2. Register commands

| Endpoint | What it does |
|---|---|
| `GET/POST/PUT /applications/{app_id}/commands` | List, create (or update by name), or replace all global commands |
| `GET/PATCH/DELETE /applications/{app_id}/commands/{id}` | One global command |
| `GET/POST/PUT /applications/{app_id}/servers/{server_id}/commands` | Commands for one server (the app must be in it) |
| `GET/PATCH/DELETE /applications/{app_id}/servers/{server_id}/commands/{id}` | One server command |

The bot token or the app owner's session both work. A command is Discord's shape:

```json
{
  "name": "roll",
  "type": 1,
  "description": "Roll some dice",
  "options": [
    { "type": 4, "name": "sides", "description": "How many sides", "required": true, "min_value": 2, "max_value": 100 },
    { "type": 5, "name": "secret", "description": "Only you see the result" }
  ],
  "default_member_permissions": null,
  "dm_permission": true
}
```

- `type`: 1 slash command, 2 user command (right-click a person), 3 message command (on a message)
- Option types: 1 subcommand, 2 subcommand group, 3 string, 4 integer, 5 boolean, 6 user, 7 channel, 8 role,
  9 mentionable, 10 number (11 attachment isn't supported yet)
- Slash command and option names are 1-32 lowercase letters, numbers, `-` or `_`. Required options come first.
- Choices (up to 25), `min_value`/`max_value`, `min_length`/`max_length`, `channel_types`, and `autocomplete` work as on Discord.
- `default_member_permissions`: bits a member needs to see the command (`"0"` means admins only).
- Limits: 100 slash commands and 5 each of user and message commands, per app, per scope.

Commands show up in the `/` menu as soon as they're registered; there's no propagation delay.

## 3. Receive interactions

When someone runs a command, clicks a button, picks from a menu, or submits a form, the app gets an
**interaction**. Two ways to receive them:

**Gateway (default).** Connect the bot to `/gateway`; interactions arrive as `INTERACTION_CREATE`
dispatches. If the bot isn't connected (and has no endpoint), the person sees "<App> is offline".

**HTTP endpoint.** Set an **Interactions endpoint URL** in the portal. Phoenix POSTs each interaction
there with `X-Signature-Ed25519` and `X-Signature-Timestamp` headers: an Ed25519 signature of
`timestamp + body`, checkable with the app's **public key**. Before saving the URL, Phoenix sends a
`PING` (`type: 1`) that must be answered with `{"type": 1}`, and a request with a bad signature that
must be refused. You can answer in the HTTP response body, or later through the callback route.

> On a public instance, endpoints must be on public addresses. To point at `localhost` or your LAN,
> set `[developers] allow_private_endpoints = true` in `phoenix.toml` (or `PHOENIX_ALLOW_PRIVATE_ENDPOINTS=1`).

An interaction looks like Discord's:

```json
{
  "id": "125712...", "application_id": "125700...", "type": 2, "token": "aW50...", "version": 1,
  "data": { "id": "1257...", "name": "roll", "type": 1, "options": [{ "type": 4, "name": "sides", "value": 20 }] },
  "guild_id": "1257...", "channel_id": "1257...", "channel": { "...": "..." },
  "member": { "user": { "id": "...", "username": "ava" }, "roles": [], "permissions": "..." },
  "app_permissions": "8192", "locale": "en-US", "context": 0
}
```

Types: 1 PING, 2 APPLICATION_COMMAND, 3 MESSAGE_COMPONENT, 4 APPLICATION_COMMAND_AUTOCOMPLETE, 5 MODAL_SUBMIT.
User, role, channel, and mentionable options (and user/message command targets) come with `data.resolved`.
Component interactions include the `message` they were on. In DMs you get `user` instead of `member`.

## 4. Answer within 3 seconds

`POST /interactions/{id}/{token}/callback` (no auth header: the token is the key). Add
`?with_response=true` to get the created message back.

| `type` | Meaning | Allowed for |
|---|---|---|
| 4 | Reply with a message (`data` is a message) | commands, components, modals |
| 5 | "<App> is thinking…" — reply later | commands, components, modals |
| 6 | Acknowledge a click without changing anything | components |
| 7 | Edit the message the component is on | components |
| 8 | Autocomplete choices: `{ "choices": [{ "name", "value" }] }` | autocomplete |
| 9 | Open a modal: `{ "title", "custom_id", "components" }` | commands, components |

Message data: `content`, `embeds` (up to 10, Discord's embed shape), `components`, `allowed_mentions`, and
`flags` (`64` = ephemeral: only the person who used the command sees it; it isn't stored in channel history and
they can dismiss it). If nobody answers within 3 seconds, the person sees "The app didn't respond in time."

## 5. Follow up for 15 minutes

| Endpoint | What it does |
|---|---|
| `POST /webhooks/{app_id}/{token}` | Send a follow-up message. After type 5, the first follow-up replaces the "thinking" message |
| `GET/PATCH/DELETE /webhooks/{app_id}/{token}/messages/@original` | The first reply (or the clicked message, after 6/7) |
| `GET/PATCH/DELETE /webhooks/{app_id}/{token}/messages/{message_id}` | Any follow-up |

The same `/webhooks/{id}/{token}/messages/{message_id}` routes also let channel webhooks edit and delete
their own messages.

## Components

Messages from apps can have up to 5 **action rows** (`type: 1`), each holding up to 5 **buttons** or one
**select menu**:

```json
{
  "content": "Pick one",
  "components": [
    { "type": 1, "components": [
      { "type": 2, "style": 1, "label": "Yes", "custom_id": "yes" },
      { "type": 2, "style": 4, "label": "No", "custom_id": "no" },
      { "type": 2, "style": 5, "label": "Docs", "url": "https://example.com" }
    ]},
    { "type": 1, "components": [
      { "type": 3, "custom_id": "flavor", "placeholder": "Flavor", "min_values": 1, "max_values": 2,
        "options": [{ "label": "Vanilla", "value": "v" }, { "label": "Chocolate", "value": "c", "emoji": { "name": "🍫" } }] }
    ]}
  ]
}
```

- Button styles: 1 primary, 2 secondary, 3 success, 4 danger, 5 link (opens `url`, no interaction).
- Selects: 3 string, 5 user, 6 role, 7 mentionable, 8 channel (`channel_types` filters it).
- Modals hold 1 to 5 text inputs (`type: 4`, `style` 1 short or 2 paragraph, `label`, `min_length`, `max_length`, `required`, `value`, `placeholder`).
- `custom_id`s are up to 100 characters and must be different within a message. Disabled components can't be used.

Bots can also send components and embeds directly: `POST /channels/{id}/messages` with `embeds` and
`components` (people can't), and edit them with `PATCH`.

## Apps on people's accounts

Turn on **People's accounts** under *Install* in the portal (or `PATCH /applications/{id}` with
`"integration_types": [0, 1]`). People add the app with
`/oauth2/authorize?client_id=APP_ID&scope=applications.commands&integration_type=1`, or from the
App Directory, and manage it in **User Settings → Your apps**.

Commands decide where they show up, as on Discord:

- `integration_types`: `[0]` server installs (default), `[1]` account installs, or both.
- `contexts`: `[0]` servers, `[1]` DMs with your bot, `[2]` other DMs and group DMs. Leaving it out
  follows `dm_permission`.

A command with `integration_types` including `1` works for someone who added your app wherever they
are, even in servers and DMs your bot isn't in. The interaction tells you why it was allowed:
`authorizing_integration_owners` is `{"1": "<user id>"}` for an account install (`{"0": "<server id>"}`
for a server install), and `context` is `0`, `1` or `2`. Answer it as usual. In servers where people
don't have **Use External Apps**, your answers go only to the person who used the command.

## The App Directory

The **App Directory** tab in the portal lists your app at `/apps` for everyone on the instance
(no sign-in needed to browse). A listing needs a summary and a category, and the app must be
addable (a public bot, or account installs) and set up (a bot token, commands, or an interactions
endpoint). Instance staff can take listings down; the app keeps working.

## Sign in with Phoenix (OAuth2)

The **Sign-in** tab gives you a client secret, your redirect links, and a sign-in link. It's the
standard authorization code flow, in Discord's shapes, so Discord OAuth2 libraries work with the
base URL changed:

1. Send people to `/oauth2/authorize?client_id=APP_ID&response_type=code&redirect_uri=…&scope=identify+email+guilds&state=…`.
2. They come back to your redirect link with `?code=…&state=…`.
3. `POST /api/v1/oauth2/token` (form or JSON) with `grant_type=authorization_code`, `code`,
   `redirect_uri`, and `client_id` + `client_secret` (in the body or HTTP Basic). Apps that can't
   keep a secret use PKCE instead: `code_challenge` + `code_challenge_method=S256` on step 1,
   `code_verifier` here.
4. Use `Authorization: Bearer <access_token>`: `GET /api/v1/users/@me` (`identify`; `email` adds the
   address), `GET /api/v1/users/@me/guilds` (`guilds`), `GET /api/v1/oauth2/@me`.

Access tokens last 7 days; trade the refresh token (`grant_type=refresh_token`) for a new pair, and
revoke with `POST /api/v1/oauth2/token/revoke`. They can't do anything else with the account. You
can combine sign-in with `applications.commands` and `integration_type=1` to add the app at the
same time.

## Server admins

**Server Settings → Apps** lists the apps in a server, who added them, and how many commands they bring.
Removing an app (or kicking or banning its bot) removes its bot, its role, and its server commands. Adding and
removing apps shows in the audit log (`bot_add`, `bot_remove`).

## Differences from Discord

- Everything is free; there are no premium buttons (style 6) or entitlements.
- Ids are Phoenix snowflakes. Use them as opaque strings.
- `interaction_metadata.name` on Phoenix messages is shown as typed (`/remind add`); `command_name` is the bare name.
- Attachment options and Components V2 layouts are on the roadmap.
- There's no app verification or entitlements, and `verified` on OAuth2 users is always `false` (Phoenix doesn't check email addresses yet).
