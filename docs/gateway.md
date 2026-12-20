# Gateway protocol

Connect a WebSocket to `/gateway`. Every frame is JSON: `{ "op": string, "d": any, "t"?: string, "s"?: number }`.

| Direction | op | Payload |
|---|---|---|
| server → client | `hello` | `{ heartbeat_interval }` in ms |
| client → server | `identify` | `{ token, shard? }`, within 10 seconds. Bots send `Bot <token>` (see [bots.md](bots.md)). `shard: [shard_id, num_shards]` splits a big bot's servers across connections (see [scaling](scaling.md#2-gateway-sharding-for-big-bots)) |
| client → server | `heartbeat` | none; send every `heartbeat_interval` |
| server → client | `heartbeat_ack` | none |
| client → server | `presence_update` | `{ status: "online" \| "idle" \| "dnd" \| "invisible" }` |
| client → server | `voice_state_update` | `{ channel_id, self_mute, self_deaf, self_video, self_stream, self_captions }`; `channel_id: null` to leave. Join with `POST /channels/{id}/voice` first; it returns the LiveKit `url` and `token` |
| server → client | `dispatch` | event name in `t`, sequence in `s`, data in `d` |

A bad token closes the socket with code `4004`; an invalid shard with `4010`. Missing two heartbeats closes the connection.

## Events

| Event | When |
|---|---|
| `READY` | After identify: `user`, `servers` (with visible channels, active `threads`, `joined_threads`, roles, your member and permissions), `dms`, `relationships`, `presences`, `voice_states`, `voice_enabled`, `transcription` (`{ enabled, live_captions }`), `instance`, and `read_states`. Each server also has `emojis`, `stickers`, and `soundboard_sounds` (`channel_id`, `last_read_id`, `mention_count`) |
| `SERVER_CREATE` / `SERVER_UPDATE` / `SERVER_DELETE` | You created or joined a server, it changed, or you left / were removed / it was deleted |
| `CHANNEL_CREATE` / `CHANNEL_UPDATE` / `CHANNEL_DELETE` | Server channels you can see, and your DMs |
| `ROLE_CREATE` / `ROLE_UPDATE` / `ROLE_DELETE` | Roles in your servers |
| `MEMBER_ADD` / `MEMBER_UPDATE` / `MEMBER_REMOVE` | Membership changes in your servers |
| `MESSAGE_CREATE` / `MESSAGE_UPDATE` / `MESSAGE_DELETE` | Messages in channels you can see. `MESSAGE_CREATE` echoes the sender's `nonce` |
| `MESSAGE_ACK` | You read a channel up to a message, on any device (sent only to you) |
| `CHANNEL_PINS_UPDATE` | A message in a channel was pinned or unpinned |
| `MESSAGE_POLL_VOTE` | Someone voted in a poll: new counts, the voter, and their answers |
| `MESSAGE_POLL_END` | A poll was ended early |
| `SERVER_EMOJIS_UPDATE` | A server's custom emoji changed (the full list) |
| `SERVER_STICKERS_UPDATE` | A server's stickers changed: `server_id`, `stickers` (the full list) |
| `SOUNDBOARD_SOUNDS_UPDATE` | A server's soundboard sounds changed: `server_id`, `sounds` (the full list) |
| `VOICE_CHANNEL_EFFECT_SEND` | Someone in your voice channel played a soundboard sound: `channel_id`, `guild_id`, `user_id`, `sound_id` (`default:*` for Phoenix's built-in sounds, played by the client), `sound_volume`, `sound_url`, `sound_name`, `emoji`, `entrance` |
| `INTERACTION_CREATE` | (Bots) someone ran a command, clicked a component, or submitted a modal. See [bots.md](bots.md) |
| `INTERACTION_SUCCESS` / `INTERACTION_FAILURE` | (You) the app answered your interaction, or didn't: `id`, `nonce`, and `message` on failure |
| `INTERACTION_MODAL_CREATE` | (You) an app opened a form: `id`, `nonce`, `channel_id`, `application`, `custom_id`, `title`, `components` |
| `APPLICATION_COMMAND_AUTOCOMPLETE_RESPONSE` | (You) autocomplete choices: `nonce`, `choices` |
| `APPLICATION_COMMAND_PERMISSIONS_UPDATE` | An app's commands changed in a server: `application_id`, `guild_id` (refetch `/channels/{id}/application-commands`) |
| `WEBHOOKS_UPDATE` | A webhook in a server was created, changed, or deleted: `guild_id`, `channel_id` |
| `THREAD_CREATE` / `THREAD_UPDATE` / `THREAD_DELETE` | Threads and forum posts you can see (a channel object with `thread_metadata`). Archived threads still get `THREAD_UPDATE` |
| `THREAD_MEMBERS_UPDATE` | You joined or left a thread: `id`, `server_id`, `joined` |
| `SCHEDULED_EVENT_CREATE` / `SCHEDULED_EVENT_UPDATE` / `SCHEDULED_EVENT_DELETE` | Events in your servers (only those in channels you can see) |
| `SCHEDULED_EVENT_USER_ADD` / `SCHEDULED_EVENT_USER_REMOVE` | Someone marked themselves interested, or stopped: `event_id`, `server_id`, `user_id` |
| `SCHEDULED_EVENT_REMINDER` | Sent to interested people 15 minutes before an event starts |
| `MESSAGE_DELETE_BULK` | A moderator deleted several messages at once: `ids`, `channel_id`, `server_id` |
| `REACTION_ADD` / `REACTION_REMOVE` | Reactions on messages you can see |
| `TYPING_START` | Someone started typing (lasts about 10 seconds) |
| `PRESENCE_UPDATE` | A friend or server-mate's status changed |
| `VOICE_STATE_UPDATE` | Someone joined, left, muted, deafened, or started a camera or stream in a voice channel or call you can see. A leave has `channel_id: null` and `left_channel_id`. Your voice state clears when your last connection closes |
| `VOICE_CAPTION` | A live caption in a voice channel you are in: `channel_id`, `user_id`, `text`, `at`. Sent only while someone in the channel has `self_captions` on |
| `VOICE_STATE_UPDATE` on a Stage | Also carries `suppress` (true while in the audience) and `request_to_speak_timestamp` (a raised hand) |
| `USER_UPDATE` | A profile you can see changed |
| `USER_SETTINGS_UPDATE` | Your synced settings changed (sent only to you, on every device). The payload is the whole settings object |
| `RELATIONSHIP_ADD` / `RELATIONSHIP_REMOVE` | Friend requests, friends, blocks |

Ids are strings (64-bit snowflakes). Permission bit values match Discord's public layout, which keeps the
planned Discord-compatible bot API a direct mapping.

## Stage channels

Stage channels (type `13`) work like voice channels, except everyone joins in the audience and can only
listen. `POST /channels/{id}/voice` returns `stage: true` and `moderator` for these.

`PATCH /channels/{id}/voice-states/@me` with `{ "request_to_speak": true }` raises your hand (`false` lowers it),
and `{ "suppress": true }` moves you back to the audience. Moderators (Manage Channels, Mute Members, Move
Members, or Administrator) can send `{ "suppress": false }` for themselves or anyone else to bring them up to speak,
and `{ "suppress": true }` to move a speaker back. The server changes the person's LiveKit publish permission
live, so nobody has to reconnect.

## Moderation

| Endpoint | Permission | What it does |
|---|---|---|
| `PUT /servers/{id}/bans/{user_id}` | Ban Members | Ban. Body: `delete_message_seconds` (up to 7 days), `softban`, `reason` |
| `DELETE /servers/{id}/bans/{user_id}` | Ban Members | Unban |
| `GET /servers/{id}/bans` | Ban Members | List bans |
| `PUT /servers/{id}/members/{user_id}/timeout` | Moderate Members | `{ seconds }`, up to 28 days, `0` removes it |
| `POST /channels/{id}/messages/bulk-delete` | Manage Messages | `{ messages: [ids] }`, up to 100 |
| `GET /servers/{id}/audit-log` | View Audit Log | Filters: `action`, `user_id`, `target_id`, `before`, `limit` |
| `GET/POST /servers/{id}/automod/rules`, `PATCH/DELETE …/{rule_id}` | Manage Server | AutoMod rules |
| `GET /servers/{id}/members/{user_id}/moderation` | any mod permission | Notes, history, ban status |
| `POST /servers/{id}/members/{user_id}/notes`, `DELETE …/notes/{note_id}` | any mod permission | Mod-only notes |

Send `X-Audit-Log-Reason` (percent-encoded) with any moderation request to record a reason.
Members get `communication_disabled_until` while timed out. AutoMod and raid alerts arrive as messages with
`type: 24` in the server's alert channel. `PATCH /servers/{id}` also takes `verification_level` (0 to 3),
`mfa_level` (owner only), `raid_protection`, `alert_channel_id`, and `pause_joins_minutes`.

## Threads, forums, and media channels

Threads are channels of type `11` (public) and `12` (private) whose `parent_id` is a text or announcement
channel. Forum (`15`) and media (`16`) channels hold only posts: every post is a public thread with a starter
message. Media posts need at least one attachment.

| Endpoint | Permission | What it does |
|---|---|---|
| `POST /channels/{id}/threads` | Create Public/Private Threads, or Send Messages in a forum | Body: `name`, `type`, `auto_archive_minutes` (60, 1440, 4320, 10080), and either `message_id` (start from a message; the thread gets that message's id) or, for forum and media posts, `message: { content, attachment_ids }` and `applied_tags` (up to 5) |
| `GET /channels/{id}/threads` | View Channel | `archived`, `before`, `limit`, `tag`, `sort` (`activity` or `created`). Returns `{ threads, has_more }`; each has `first_message` and `owner` |
| `PATCH /channels/{thread_id}` | owner or Manage Threads | `name`, `archived`, `locked` (Manage Threads only), `auto_archive_minutes`, `applied_tags` |
| `DELETE /channels/{thread_id}` | Manage Threads | Delete the thread and its messages |
| `GET /channels/{thread_id}/thread-members` | View Channel | Who joined |
| `PUT/DELETE /channels/{thread_id}/thread-members/{user_id\|@me}` | anyone for `@me`; owner or Manage Threads for others | Join, leave, add, or remove |

Sending a message in a thread joins you to it, unarchives it, and bumps its `message_count`. A locked thread
only takes messages from people with Manage Threads. Private threads are visible only to their members and to
people with Manage Threads. Threads archive themselves after `auto_archive_minutes` without activity.
Forum and media channels take `available_tags` (`[{ id?, name, emoji?, moderated }]`, up to 20; `moderated`
tags can only be applied by people with Manage Threads) and `default_sort` (`0` activity, `1` newest) in
`PATCH /channels/{id}`. The `topic` is shown as post guidelines.

## Community servers

`PATCH /servers/{id}` also takes:

- `community` (turning it on needs verification level 1 or higher)
- `rules_channel_id` and `system_channel_id` (where join messages go)
- `join_messages`
- `screening: { enabled, description, rules: [string] }` (up to 16 rules)
- `welcome_screen: { enabled, description, channels: [{ channel_id, description, emoji }] }` (up to 5 channels)
- `discovery_category`, `discovery_keywords`, and `discoverable` (needs Community, a description, and a category)

While screening is on, new members join with `pending: true`. Pending members can read but can't talk
until they call `PUT /servers/{id}/screening/@me`. Turning screening off lets everyone waiting in.
Join messages are messages with `type: 7`, authored by the person who joined.

| Endpoint | What it does |
|---|---|
| `GET /discovery` | Listed servers, biggest first. Filters: `q`, `category`, `offset`, `limit`. Returns `{ servers, has_more, categories }` |
| `POST /discovery/{server_id}/join` | Join a listed server without an invite. The usual ban, verification, and raid rules apply |

## Scheduled events

| Endpoint | Permission | What it does |
|---|---|---|
| `GET /servers/{id}/events` | member | Upcoming and live events, with `user_count` and `me` |
| `POST /servers/{id}/events` | Create Events or Manage Events | `name`, `description`, `entity_type` (1 Stage, 2 voice, 3 somewhere else), `channel_id` or `location`, `start_at`, `end_at` (required for type 3), `recurrence` (0 none, 1 daily, 2 weekly, 3 every two weeks, 4 monthly) |
| `PATCH /servers/{id}/events/{event_id}` | host or Manage Events | Same fields, plus `status`: 2 starts it, 3 ends it, 4 cancels it |
| `DELETE /servers/{id}/events/{event_id}` | host or Manage Events | Delete it |
| `PUT/DELETE /servers/{id}/events/{event_id}/users/@me` | member | Mark yourself interested, or not |
| `GET /servers/{id}/events/{event_id}/users` | member | Who's interested |

Events somewhere else start on their own at their start time. Live events end at `end_at`, and scheduled
events that nobody started end a day later. When a recurring event ends, it moves to its next date instead.

## Voice messages and transcription

A voice message is a message with flag `1 << 13`, no text, and exactly one audio attachment. Upload the
recording to `POST /channels/{id}/attachments` with extra form fields `duration_secs` and `waveform`
(base64, one byte per bar, up to 400 characters), then send the message with `flags: 8192`. Voice
messages can't be edited.

When the server has `[transcription] enabled = true`, it sends each voice message to the local
whisper.cpp server and fills in the attachment's `transcript`. `transcript_status` goes `pending`, then
`done` or `failed`, and every change arrives as `MESSAGE_UPDATE`. `POST /channels/{c}/messages/{m}/transcribe`
retries a failed one.

Live captions: anyone in a voice channel can set `self_captions: true` in `voice_state_update`. While at
least one listener has captions on, each speaker's app cuts short clips when they talk and posts them to
`POST /channels/{id}/voice/captions` (up to 512 KB each). The server transcribes the clip on this machine
and sends `VOICE_CAPTION` to everyone in the channel. Audio is never stored, and it never leaves the server.

## Stickers, soundboard, and webhooks

| Endpoint | Permission | What it does |
|---|---|---|
| `GET/POST /servers/{id}/stickers`, `PATCH/DELETE /servers/{id}/stickers/{sticker_id}` | Manage Expressions to change | Up to 60 stickers. Body: `name`, `description`, `tags` (an emoji), `url` (from `POST /media`) |
| `POST /channels/{id}/messages` with `sticker_ids: [id]` | Send Messages | Send one sticker from any server you're in. Messages carry `sticker_items` |
| `GET/POST /servers/{id}/soundboard-sounds`, `PATCH/DELETE .../{sound_id}` | Manage Expressions to change | Up to 48 sounds, 5 seconds and 512 KB each. Upload with `POST /media?kind=sound` and a `duration_secs` field |
| `GET /soundboard-default-sounds` | none | Phoenix's built-in sounds |
| `POST /channels/{id}/send-soundboard-sound` | Speak and Use Soundboard | Body: `sound_id`, `entrance`. You must be in the channel and unmuted (entrance sounds also play while muted). One sound every 1.5 seconds |
| `GET/POST /channels/{id}/webhooks`, `GET /servers/{id}/webhooks`, `GET/PATCH/DELETE /webhooks/{id}` | Manage Webhooks | Create, rename, change the picture or channel, `reset_token`, delete |
| `POST /webhooks/{id}/{token}` | the token | Discord-compatible: `content`, `username`, `avatar_url`, `embeds` (title, description, url, color, author, footer, fields, image, thumbnail, timestamp). `?wait=true` returns the message, otherwise 204. Five posts every two seconds |
