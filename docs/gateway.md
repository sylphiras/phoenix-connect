# Gateway protocol

Connect a WebSocket to `/gateway`. Every frame is JSON: `{ "op": string, "d": any, "t"?: string, "s"?: number }`.

| Direction | op | Payload |
|---|---|---|
| server → client | `hello` | `{ heartbeat_interval }` in ms |
| client → server | `identify` | `{ token }`, within 10 seconds |
| client → server | `heartbeat` | none; send every `heartbeat_interval` |
| server → client | `heartbeat_ack` | none |
| client → server | `presence_update` | `{ status: "online" \| "idle" \| "dnd" \| "invisible" }` |
| client → server | `voice_state_update` | `{ channel_id, self_mute, self_deaf, self_video, self_stream }`; `channel_id: null` to leave. Join with `POST /channels/{id}/voice` first; it returns the LiveKit `url` and `token` |
| server → client | `dispatch` | event name in `t`, sequence in `s`, data in `d` |

A bad token closes the socket with code `4004`. Missing two heartbeats closes the connection.

## Events

| Event | When |
|---|---|
| `READY` | After identify: `user`, `servers` (with visible channels, roles, your member and permissions), `dms`, `relationships`, `presences`, `voice_states`, `voice_enabled`, `instance` |
| `SERVER_CREATE` / `SERVER_UPDATE` / `SERVER_DELETE` | You created or joined a server, it changed, or you left / were removed / it was deleted |
| `CHANNEL_CREATE` / `CHANNEL_UPDATE` / `CHANNEL_DELETE` | Server channels you can see, and your DMs |
| `ROLE_CREATE` / `ROLE_UPDATE` / `ROLE_DELETE` | Roles in your servers |
| `MEMBER_ADD` / `MEMBER_UPDATE` / `MEMBER_REMOVE` | Membership changes in your servers |
| `MESSAGE_CREATE` / `MESSAGE_UPDATE` / `MESSAGE_DELETE` | Messages in channels you can see. `MESSAGE_CREATE` echoes the sender's `nonce` |
| `REACTION_ADD` / `REACTION_REMOVE` | Reactions on messages you can see |
| `TYPING_START` | Someone started typing (lasts about 10 seconds) |
| `PRESENCE_UPDATE` | A friend or server-mate's status changed |
| `VOICE_STATE_UPDATE` | Someone joined, left, muted, deafened, or started a camera or stream in a voice channel or call you can see. A leave has `channel_id: null` and `left_channel_id`. Your voice state clears when your last connection closes |
| `VOICE_STATE_UPDATE` on a Stage | Also carries `suppress` (true while in the audience) and `request_to_speak_timestamp` (a raised hand) |
| `USER_UPDATE` | A profile you can see changed |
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
