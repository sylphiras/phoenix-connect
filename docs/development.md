# Developing Phoenix Connect

You need Rust 1.85+, Node.js 20.9+, and MariaDB 10.6+ (or Docker for the database).

## 1. Database

```bash
# With a local MariaDB:
sudo mariadb -e "CREATE DATABASE phoenix CHARACTER SET utf8mb4;
  CREATE USER 'phoenix'@'localhost' IDENTIFIED BY 'phoenix';
  GRANT ALL ON phoenix.* TO 'phoenix'@'localhost';"

# Or with Docker:
docker run -d --name phoenix-db -p 3306:3306 -e MARIADB_DATABASE=phoenix \
  -e MARIADB_USER=phoenix -e MARIADB_PASSWORD=phoenix -e MARIADB_RANDOM_ROOT_PASSWORD=yes mariadb:11
```

## 2. API and gateway

```bash
cd server
PHOENIX_DATABASE_URL=mysql://phoenix:phoenix@localhost:3306/phoenix cargo run
```

It listens on `127.0.0.1:8080` and applies migrations on start. With no config file the defaults in
`server/src/config.rs` apply; environment variables `PHOENIX_DATABASE_URL`, `PHOENIX_BIND` and
`PHOENIX_PUBLIC_URL` override the file.

## 3. Web app

```bash
cd web
npm install
npm run dev
```

Open http://localhost:3000. The first account becomes the Owner. `web/.env.development` points the
gateway at `ws://localhost:8080/gateway`, and REST calls go through the Next.js rewrite to port 8080.

## Checks

```bash
cd server && cargo test            # unit tests (permissions, ids, i18n, usernames)
node scripts/smoke-test.mjs        # end-to-end against a running API (two users, chat, DMs, permissions)
node scripts/bot-test.mjs          # bots, slash commands, components, modals (start the API with PHOENIX_ALLOW_PRIVATE_ENDPOINTS=1)
node scripts/discord-compat-test.mjs  # the Discord-compatible API and gateway (/api/v10, /discord-gateway)
node scripts/outgoing-webhook-test.mjs  # outgoing webhooks (start the API with PHOENIX_ALLOW_PRIVATE_ENDPOINTS=1)
node scripts/app-directory-test.mjs    # account installs, the App Directory, and OAuth2 sign-in
node scripts/discord-import-test.mjs    # Discord import (also set PHOENIX_DISCORD_API_URL=http://127.0.0.1:8099/api/v10 and PHOENIX_DISCORD_CDN_URL=http://127.0.0.1:8099/cdn)
node sdk/js/test/e2e.mjs             # the JavaScript SDK
python3 sdk/python/tests/e2e.py      # the Python SDK (pip install aiohttp cryptography)
cd web && npm run typecheck && npm run build
cargo run -- i18n check --dir ../locales
```

## Docker Compose (optional)

`docker compose up --build`, then open http://localhost:8000.

## Code map

- `server/src/routes/` REST handlers, one file per area
- `server/src/gateway.rs` WebSocket gateway and event fan-out (see [gateway.md](gateway.md))
- `server/src/perms.rs` permission bits and the permission calculation
- `server/src/admin.rs` `phoenix user | staff | badge` commands
- `server/src/routes/staff.rs` owner and staff dashboard API (`/api/v1/staff/...`) and which rank can do what
- `web/components/staff/` the staff dashboard UI, served at `/staff`
- `web/lib/store.ts` client state, updated from gateway events
- `web/components/` UI
