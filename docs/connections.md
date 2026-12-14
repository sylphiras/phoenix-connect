# Connected accounts and rich presence

## Connected accounts

People can link their GitHub, Twitch, Spotify, Reddit, YouTube and Steam accounts in
**Settings > Connections**. Linked accounts show on their profile (unless they hide one), and
Spotify also shows what they're listening to while they're online.

Each service only appears once you, the server operator, turn it on. Every OAuth service needs an
app of your own on that service; it's free. When you create it, set the **redirect / callback URL**
to:

```
https://YOUR-PHOENIX-URL/api/v1/connections/<type>/callback
```

where `<type>` is `github`, `twitch`, `spotify`, `reddit` or `youtube`, and `YOUR-PHOENIX-URL` is
`[server] public_url`. Then add the app's id and secret to `phoenix.toml` and restart:

```toml
[connections.github]      # https://github.com/settings/developers > New OAuth App
client_id = "..."
client_secret = "..."

[connections.twitch]      # https://dev.twitch.tv/console/apps
client_id = "..."
client_secret = "..."

[connections.spotify]     # https://developer.spotify.com/dashboard
client_id = "..."
client_secret = "..."

[connections.reddit]      # https://www.reddit.com/prefs/apps (type: web app)
client_id = "..."
client_secret = "..."

[connections.youtube]     # Google Cloud console > APIs > Credentials > OAuth client (web),
client_id = "..."         # with the YouTube Data API v3 turned on
client_secret = "..."

[connections.steam]       # Steam uses OpenID and needs no app
enabled = true
api_key = ""              # optional, from https://steamcommunity.com/dev/apikey, to show Steam names
```

Environment variables work too: `PHOENIX_CONNECT_GITHUB_ID`, `PHOENIX_CONNECT_GITHUB_SECRET`,
`PHOENIX_CONNECT_STEAM_ENABLED=1`, `PHOENIX_CONNECT_STEAM_KEY`, and so on.

Phoenix only keeps login tokens for Spotify (to read what's playing). For every other service it
reads the account id and name once while linking and throws the token away.

### API

| Method | Path | |
|---|---|---|
| GET | `/connections` | Services this server supports: `[{ type, name }]` |
| GET | `/users/@me/connections` | Your linked accounts |
| POST | `/users/@me/connections/{type}/authorize` | `{ url }` to open in a browser (or popup) |
| PATCH | `/users/@me/connections/{connection_id}` | `{ visibility: 0 \| 1, show_activity }` |
| DELETE | `/users/@me/connections/{connection_id}` | Unlink |

Profiles (`GET /users/{id}/profile`) include `connections` (only visible ones) and `activities`.
Your devices get `USER_CONNECTIONS_UPDATE` with the full list after any change.

## Rich presence

What someone is doing shows on their profile, in member lists and in DMs: **Playing**, **Streaming**,
**Listening to**, **Watching** or **Competing in**. Activities use Discord's format, so tools built
for Discord rich presence map directly.

- **Clients** set activities with the gateway op `presence_update`:
  `{ "op": "presence_update", "d": { "activities": [{ "type": 0, "name": "Factorio", "details": "...", "state": "...", "timestamps": { "start": 1700000000000 }, "assets": { "large_image": "https://...", "large_text": "..." }, "party": { "size": [1, 4] }, "buttons": [{ "label": "Join", "url": "https://..." }] }] } }`.
  Up to 5; unknown fields are dropped and text is cut to length. `status` is optional.
- The **desktop app** detects running games from `GET /applications/detectable` (and games you add
  yourself), and runs a local rich presence server that games can talk to (see the desktop app's
  README).
- The **server** adds Spotify listening for people who linked Spotify.

`PRESENCE_UPDATE` events, `READY` presences, member lists and profiles all carry `activities`.
