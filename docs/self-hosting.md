# Self-hosting by hand

`install.sh` does all of this for you. These are the same steps, for people who want to see or change each one.

## 1. Packages

Debian / Ubuntu:

```bash
sudo apt install git curl build-essential pkg-config mariadb-server caddy
```

Fedora: `sudo dnf install git curl gcc make pkgconf-pkg-config mariadb-server caddy`.
Arch: `sudo pacman -S git curl base-devel mariadb caddy`.

Plus Rust 1.85+ (https://rustup.rs) and Node.js 20.9+ (https://nodejs.org).

## 2. Source

```bash
sudo git clone https://github.com/sylphiras/phoenix-connect.git /opt/phoenix/src
cd /opt/phoenix/src && sudo git checkout v1.0.0   # or any branch / commit
```

## 3. Build

```bash
cd /opt/phoenix/src/server && cargo build --release --locked
cd /opt/phoenix/src/web && npm ci && npm run build
```

Assemble a release folder:

```bash
R=/opt/phoenix/releases/v1.0.0
mkdir -p $R/bin $R/web/.next
cp server/target/release/phoenix-server scripts/phoenix $R/bin/   # from /opt/phoenix/src
cp -r web/.next/standalone/. $R/web/ && cp -r web/.next/static $R/web/.next/ && cp -r web/public $R/web/
cp -r locales $R/ && cp install.sh $R/
echo v1.0.0 > $R/VERSION && git rev-parse HEAD > $R/COMMIT
ln -sfn $R /opt/phoenix/current
sudo install -m 755 $R/bin/phoenix /usr/local/bin/phoenix
```

## 4. Database

```bash
sudo mariadb -e "CREATE DATABASE phoenix CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;
  CREATE USER 'phoenix'@'localhost' IDENTIFIED BY 'a-long-random-password';
  GRANT ALL ON phoenix.* TO 'phoenix'@'localhost';"
```

## 5. Config

`/etc/phoenix/phoenix.toml`:

```toml
[server]
bind = "127.0.0.1:8080"
public_url = "https://chat.example.com"
instance_name = "Phoenix Connect"
registration = "open"

[database]
url = "mysql://phoenix:a-long-random-password@localhost:3306/phoenix"

[voice]
enabled = true
url = "/livekit"            # where browsers reach LiveKit (proxied by Caddy below)
api_key = "phx-some-key"
api_secret = "a-long-random-secret"
api_url = "http://127.0.0.1:7880"  # where the API reaches LiveKit (default shown)
```

Voice and video use [LiveKit](https://github.com/livekit/livekit) (Apache 2.0). `install.sh` builds
`livekit-server` from source with Go and writes `/etc/phoenix/livekit.yaml`:

```yaml
port: 7880
bind_addresses: ["127.0.0.1"]
rtc:
  tcp_port: 7881
  udp_port: 7882
  use_external_ip: true
keys:
  phx-some-key: a-long-random-secret   # must match [voice]
room:
  auto_create: true
```

Open **TCP 7881** and **UDP 7882** in your firewall (as well as 80 and 443). Media goes straight to those
ports; only the signalling WebSocket goes through Caddy.

`/etc/phoenix/install.env` tells the `phoenix` command where things are:

```bash
PREFIX="/opt/phoenix"
DOMAIN="chat.example.com"
API_PORT=8080
WEB_PORT=3000
SERVICE_USER="phoenix"
```

Then `PHOENIX_CONFIG=/etc/phoenix/phoenix.toml /opt/phoenix/current/bin/phoenix-server migrate`.

## 6. Services and HTTPS

Four processes:

| Service | Command |
|---|---|
| API + gateway | `phoenix-server serve` (port 8080) |
| Web app | `node /opt/phoenix/current/web/server.js` with `PORT=3000 HOSTNAME=127.0.0.1` |
| Voice | `livekit-server --config /etc/phoenix/livekit.yaml` (port 7880, local only) |
| Proxy | `caddy run --config /etc/phoenix/Caddyfile` |

`/etc/phoenix/Caddyfile`:

```
chat.example.com {
	encode zstd gzip
	handle_path /livekit/* {
		reverse_proxy 127.0.0.1:7880
	}
	@api path /api/* /gateway
	reverse_proxy @api 127.0.0.1:8080
	reverse_proxy 127.0.0.1:3000
}
```

`install.sh` writes systemd units for these (`phoenix-api`, `phoenix-web`, `phoenix-voice`, `phoenix-proxy`). Look at the
`install_services` function in it for the exact unit files.

## 7. First launch

Open your domain and register. The first account is the **Owner** and gets the Phoenix Founder badge.
The first 200 accounts get **Early Phoenix**.

## Updating

`sudo phoenix update v1.1.0` backs up, builds the new version next to the old one, runs migrations,
switches over, and restarts. `sudo phoenix rollback` switches back to the previous build.
