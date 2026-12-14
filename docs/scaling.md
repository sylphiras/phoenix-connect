# Scaling Phoenix Connect

One Phoenix node (the `phoenix-server` binary) handles a lot: the gateway is async Rust and a
single small VPS holds tens of thousands of open connections. When one machine isn't enough, you
can run several nodes behind a load balancer, add database read replicas, and put a CDN in front
of uploads. Nothing here is needed for a normal install.

| Piece | What it does | Config |
|---|---|---|
| **Cluster bus** (Valkey) | Lets any number of API + gateway nodes act as one | `[cluster] valkey_url` |
| **Gateway sharding** | Splits a big bot's servers across several connections | `identify` with `shard` |
| **Read replicas** (MariaDB) | Takes search, discovery and dashboards off the primary | `[database] replica_urls` |
| **CDN** | Serves files and proxied media from the edge | `[cdn] url` |

## 1. Several nodes (horizontal gateway and API)

Every node runs the whole API and gateway. Point them all at the same MariaDB and the same
[Valkey](https://valkey.io) (the open-source Redis fork; Redis works too):

```toml
# phoenix.toml on every node
[cluster]
valkey_url = "redis://10.0.0.5:6379"
# node_id = 3      # optional, 0-1023. Unset: each node gets the next free number from Valkey.
```

or `PHOENIX_VALKEY_URL=redis://10.0.0.5:6379` (and optionally `PHOENIX_NODE_ID`).

Then load-balance HTTP and WebSocket traffic across the nodes. No sticky sessions are needed. With
Caddy:

```
reverse_proxy /api/* /gateway node1:8080 node2:8080 node3:8080 {
	lb_policy least_conn
	health_uri /api/v1/health
}
```

What the nodes share over Valkey:

- **Events.** Anything one node dispatches (a message, a reaction, a member joining) is published
  and every other node passes it to its own connections. People see the same thing whichever node
  they land on.
- **Presence.** Who is online, and their status, follows a person across nodes and devices. Each
  node also sends a full snapshot every 10 seconds, so a missed message heals itself.
- **Voice states.** Who is in which voice channel is kept in step on every node.
- **One leader.** One node holds a lock in Valkey and runs the jobs that must only run once:
  cleaning up unused uploads, event reminders and thread auto-archive. If it stops, another node
  takes over within 30 seconds and marks the people who were connected only to it as offline.

Each node still keeps its own short-lived rate limits (webhooks, the soundboard, GIF search). With
N nodes, those limits are effectively up to N times looser. That's fine for most setups.

**Uploads** must be on storage every node can read: an NFS share, or an S3-compatible store
(SeaweedFS or Garage) mounted at `[storage] path` on each node.

You can see the cluster in the staff dashboard (System page): this node's id, whether it is the
leader, every live node and how many people are connected to each.

## 2. Gateway sharding (for big bots)

A bot in thousands of servers can split its traffic across several gateway connections, the same
way Discord does. Send `shard: [shard_id, num_shards]` in `identify`:

```json
{ "op": "identify", "d": { "token": "...", "shard": [0, 4] } }
```

That connection only gets servers where `(server_id >> 22) % num_shards == shard_id`, both in
`READY` and in events. DMs and other events that aren't about a server go to shard 0. `READY`
includes `"shard": [id, count]`. Up to 4096 shards; an invalid shard closes the socket with `4010`.

Shards can connect to any node.

## 3. Database replication

MariaDB has built-in replication. Set up one or more replicas of the primary (see
[MariaDB's guide](https://mariadb.com/kb/en/setting-up-replication/)), make each replica read-only
(`read_only = ON`), and list them:

```toml
[database]
url = "mysql://phoenix:...@primary:3306/phoenix"
replica_urls = [
  "mysql://phoenix_ro:...@replica1:3306/phoenix",
  "mysql://phoenix_ro:...@replica2:3306/phoenix",
]
```

or `PHOENIX_DATABASE_REPLICAS=mysql://...@replica1/phoenix,mysql://...@replica2/phoenix`.

Phoenix sends reads that can be a moment behind (message search, server discovery) to a random
replica, and everything else, including all writes, to the primary. Migrations only ever run on the
primary.

For high availability of the primary itself, MariaDB **Galera Cluster** (multi-primary) works as a
drop-in: point `url` at a load balancer in front of the Galera nodes.

## 4. CDN for files and media

Put a pull-through CDN (Cloudflare, Bunny, Fastly, or your own Varnish or Caddy cache) in front of
your Phoenix origin, then set:

```toml
[cdn]
url = "https://cdn.example.com"
```

or `PHOENIX_CDN_URL`. Attachment and media-proxy links then point at the CDN, and files are sent
with `Cache-Control: public, max-age=31536000, immutable`. File links are signed and never change,
so the CDN can keep them forever. Configure the CDN to pass `/api/v1/attachments/*` and
`/api/v1/media-proxy*` through to your origin, keep query strings in the cache key, and cache
nothing else.

## Trying it locally

`docker compose -f docker-compose.yml -f docker-compose.scale.yml up --build` runs three API nodes,
Valkey and a MariaDB replica behind Caddy. To test two nodes by hand:

```sh
valkey-server &
PHOENIX_VALKEY_URL=redis://127.0.0.1:6379 PHOENIX_BIND=127.0.0.1:8080 phoenix-server serve &
PHOENIX_VALKEY_URL=redis://127.0.0.1:6379 PHOENIX_BIND=127.0.0.1:8081 phoenix-server serve &
node scripts/cluster-test.mjs http://127.0.0.1:8080 http://127.0.0.1:8081
```
