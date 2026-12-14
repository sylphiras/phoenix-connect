# Moving a server from Discord

Phoenix can rebuild your Discord server for you. Open the **+** button in the server list, then
**Moving from Discord? Import your server**. There are two ways in.

## Quick: a server template link

Copies categories, channels (text, voice, announcement, stage, forum and media), topics, slowmode,
forum tags, roles with their colors and permissions, per-channel role permissions, the
verification level, the welcome channel, and the server icon. No Discord bot needed.

1. In Discord, open **Server Settings → Server Template** and make a template.
2. Copy the link (it looks like `https://discord.new/AbCdEf123456`) and paste it into Phoenix.
3. Check the preview, rename the server if you like, and press **Import**.

Instances that can't reach Discord can send the template JSON instead (`template_json`, below).

## Everything: the migration bot

Copies all of the above plus **custom emoji** and **message history**, with files and images.
Each copied message keeps its author's name and picture, its original time, replies, pins,
edits and embeds, and is marked **Imported**. Mentions of channels, roles and emoji point at the
new copies; mentions of people become plain `@names` (nobody gets pinged).

1. Make an application at <https://discord.com/developers/applications>.
2. On its **Bot** page, turn on **Message Content Intent**, then reset and copy the token.
3. Paste the token into Phoenix and press **Check**. Phoenix shows a link to add the bot to your
   Discord server with only *View Channels* and *Read Message History*.
4. Pick the server, choose what to copy and how many messages per channel (newest 100 to 10,000),
   and press **Import**.

The server appears right away; emoji and messages follow in the background. You can close the
dialog. Phoenix keeps the token in memory only while copying and never writes it to disk, so
delete the Discord application when you're done. If Phoenix restarts mid-copy, the import stops
and you can start a new one.

## What doesn't come over

- Roles managed by Discord (bot roles, the booster role) and permissions set for single members.
- Threads, forum posts and stickers.
- Reactions, and files bigger than the instance's upload limit (their names are kept).
- Members. Send your community an invite link to the new server.

Only import servers you run, and follow Discord's terms when you do.

## API

All endpoints need a user token (bots can't import).

| Method | Path | What it does |
| --- | --- | --- |
| POST | `/api/v1/discord-import/preview` | What an import would bring over. Body: `{ "template": "<link or code>" }`, `{ "template_json": {…} }`, or `{ "bot_token": "…", "guild_id": "…" }` |
| POST | `/api/v1/discord-import/bot` | Check a bot token: `{ bot, guilds, invite_url }` |
| POST | `/api/v1/discord-import` | Make the server. Same body as preview, plus optional `name`, and for bots `emojis`, `messages`, `attachments` (all default `true`) and `messages_per_channel` (default 1000, max 10000). Returns `{ server, import }` |
| GET | `/api/v1/servers/{id}/imports` | Imports into a server, newest first (Manage Server) |
| POST | `/api/v1/servers/{id}/imports/{import_id}/cancel` | Stop a running import; what's copied stays |

The importer also gets `SERVER_IMPORT_UPDATE` gateway events with the same import object as it
goes: `status` is `running`, `done`, `failed` or `cancelled`, and `progress` counts channels,
messages, files and emoji, with warnings for channels the bot couldn't read (`channels_no_access`)
and a missing Message Content intent (`no_content`).

## For instance owners

Nothing to set up. The importer reaches `discord.com` and `cdn.discordapp.com`; to use a proxy or
a test double, set `discord_api_url` and `discord_cdn_url` under `[developers]` (or
`PHOENIX_DISCORD_API_URL` and `PHOENIX_DISCORD_CDN_URL`). `scripts/discord-import-test.mjs` runs a
pretend Discord on port 8099 for the end-to-end test.
