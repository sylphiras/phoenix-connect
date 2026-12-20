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

### GIF picker

The GIF button in the message box searches [KLIPY](https://klipy.com), the free GIF service Discord
switched to when Google shut down the Tenor API on 30 June 2026. KLIPY's API is free for life, but it
needs a key, so the GIF button stays hidden until you add one:

1. Sign up at [partner.klipy.com](https://partner.klipy.com), open **API Keys**, and create a platform.
2. Run `sudo phoenix gifs key <your-key>` (or pass `--gif-key <your-key>` to `install.sh`, or set
   `PHOENIX_GIF_API_KEY` with Docker). It restarts the API for you.

A new key is in testing mode, which allows 100 searches an hour. Phoenix keeps results for 10 minutes,
so that goes a long way for a small server; for more, ask for production access (also free) in the
KLIPY panel. [GIPHY](https://developers.giphy.com) works too: `sudo phoenix gifs key <key> giphy`.

```toml
[gifs]
provider = "klipy"          # klipy, giphy, or off
api_key = "your-key"
content_filter = "medium"   # off, low, medium or high
```

Searches go through your server, so the key stays secret and the GIF service never sees your users'
IP addresses. GIF links that people paste (KLIPY, GIPHY, Tenor, or any link to a .gif) show as the GIF
itself, and when a message is only the link, the link text is hidden. This works without a key.

Bots and apps need no setup: anyone can make one at `/developers` on your instance (see
[bots.md](bots.md)). Apps that receive interactions over HTTP, and outgoing webhooks, may only point at
public addresses. If your bots run on the same machine or your LAN, allow private addresses:

```toml
[developers]
allow_private_endpoints = true   # default false
```

### Payments: Phoenix Plus, Flares, the Shop, donations, and the marketplace (optional)

Payments are **off** by default. With them off, nobody is charged, every server gets every Flare perk,
free Shop cosmetics still work, and the paid screens stay hidden. Turn them on only if you want to take
money. Phoenix uses [Stripe](https://stripe.com): people pay on Stripe's own checkout page, so card
details never touch your server.

What you need:

1. **A Stripe account** (free to open; Stripe takes its usual card fee per payment). Finish the
   business details Stripe asks for before you can take live payments.
2. **A secret API key**: Dashboard → Developers → API keys. Use `sk_test_...` to try things first,
   then `sk_live_...`.
3. **A webhook endpoint** so Stripe can tell Phoenix when money arrives: Dashboard → Developers →
   Webhooks → Add endpoint, URL `https://your.domain/api/v1/billing/webhooks/stripe`, with these
   events: `checkout.session.completed`, `checkout.session.async_payment_succeeded`,
   `checkout.session.async_payment_failed`, `checkout.session.expired`, `invoice.paid`,
   `customer.subscription.updated`, `customer.subscription.deleted`, `charge.refunded`, and (for
   seller payouts) `account.updated` with "Events on Connected accounts" also selected. Copy its
   signing secret (`whsec_...`).
4. **Stripe Connect** (only if creators or app developers will sell things and get paid out): turn on
   Connect in the Stripe dashboard. Sellers set up their bank details on Stripe's site from
   Settings → Earnings, and you send each payout from the staff dashboard (Revenue).

```toml
[payments]
enabled = true
provider = "stripe"             # or "test" to try everything with no money moving
currency = "usd"
stripe_secret_key = "sk_live_..."
stripe_webhook_secret = "whsec_..."
# Prices and rules (these are the defaults)
plus_monthly_cents = 299
plus_yearly_cents = 2999
flare_monthly_cents = 199
plus_flare_discount_percent = 20
platform_cut_percent = 15       # Phoenix's share of creator and app sales
min_donation_cents = 100
plus_upload_mb = 500            # Plus files over the normal limit are deleted after plus_large_file_days
plus_large_file_days = 7
payout_hold_days = 7            # new earnings wait this long before they can be paid out
min_payout_cents = 1000
```

Or with environment variables: `PHOENIX_PAYMENTS=stripe` (or `test`, or `off`),
`PHOENIX_STRIPE_SECRET_KEY`, `PHOENIX_STRIPE_WEBHOOK_SECRET`.

`provider = "test"` is for trying it out: every purchase goes through instantly, subscriptions renew
on their own, and the app shows a "test mode" banner. Never use it on a server real people pay on.

Turning payments on applies the Flare Level limits from the README (for example 50 emoji, 5 stickers
and 8 sounds for a server with no Flares). Nothing already uploaded is removed; servers just can't add
more until they have room.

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

## Growing past one machine

When one server is not enough, run several Phoenix nodes behind a load balancer, add MariaDB read replicas, and put a CDN in front of uploads. See [docs/scaling.md](scaling.md).
