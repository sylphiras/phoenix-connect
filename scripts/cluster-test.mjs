// End-to-end check of two Phoenix nodes sharing one Valkey (see docs/scaling.md).
// Usage: node scripts/cluster-test.mjs http://localhost:8080 http://localhost:8081
// Needs Node 22+ (built-in fetch and WebSocket). Creates throwaway users.

const [A_BASE = "http://localhost:8080", B_BASE = "http://localhost:8081"] = process.argv.slice(2);
const tag = Date.now().toString(36);
let failures = 0;

function check(cond, what) {
  console.log(`${cond ? "✓" : "✗"} ${what}`);
  if (!cond) failures++;
}

async function call(base, method, path, token, body) {
  const res = await fetch(`${base}/api/v1${path}`, {
    method,
    headers: { "content-type": "application/json", ...(token ? { authorization: `Bearer ${token}` } : {}) },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const json = await res.json().catch(() => null);
  if (!res.ok) throw new Error(`${method} ${path} -> ${res.status} ${JSON.stringify(json)}`);
  return json;
}

function gateway(base, token, extra = {}) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(base.replace(/^http/, "ws") + "/gateway");
    const events = [];
    const waiters = [];
    ws.onmessage = (e) => {
      const f = JSON.parse(e.data);
      if (f.op === "hello") ws.send(JSON.stringify({ op: "identify", d: { token, ...extra } }));
      if (f.op === "dispatch") {
        events.push(f);
        if (f.t === "READY") resolve({ ws, ready: f.d, events, next });
        for (const w of [...waiters]) if (w.match(f)) { waiters.splice(waiters.indexOf(w), 1); w.resolve(f); }
      }
    };
    ws.onclose = (e) => reject(new Error(`closed ${e.code}`));
    ws.onerror = reject;
    function next(t, pred = () => true, ms = 4000) {
      const found = events.find((f) => f.t === t && pred(f.d));
      if (found) { events.splice(events.indexOf(found), 1); return Promise.resolve(found.d); }
      return new Promise((res, rej) => {
        const w = { match: (f) => f.t === t && pred(f.d), resolve: (f) => { events.splice(events.indexOf(f), 1); res(f.d); } };
        waiters.push(w);
        setTimeout(() => rej(new Error(`timed out waiting for ${t}`)), ms);
      });
    }
  });
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const a = await call(A_BASE, "POST", "/auth/register", null, { username: `ca_${tag}`, email: `ca_${tag}@example.com`, password: "correct horse battery" });
const b = await call(B_BASE, "POST", "/auth/register", null, { username: `cb_${tag}`, email: `cb_${tag}@example.com`, password: "correct horse battery" });

const ga = await gateway(A_BASE, a.token);
const gb = await gateway(B_BASE, b.token);
check(true, "alice on node A, bob on node B");

const server = await call(A_BASE, "POST", "/servers", a.token, { name: `Cluster ${tag}` });
const general = server.channels.find((c) => c.name === "general");
const invite = await call(A_BASE, "POST", `/channels/${general.id}/invites`, a.token, {});
await call(B_BASE, "POST", `/invites/${invite.code}`, b.token);
await ga.next("MEMBER_ADD", (d) => d.user.id === b.user.id);
check(true, "a join on node B reaches node A");

const msg = await call(B_BASE, "POST", `/channels/${general.id}/messages`, b.token, { content: "across nodes" });
const got = await ga.next("MESSAGE_CREATE", (d) => d.id === msg.id);
check(got.content === "across nodes", "a message sent through node B arrives on node A");
await gb.next("MESSAGE_CREATE", (d) => d.id === msg.id);
check(true, "the sender's own node delivers it once too");

// Presence across nodes.
await call(A_BASE, "POST", "/users/@me/relationships", a.token, { username: b.user.username });
await call(B_BASE, "PUT", `/users/@me/relationships/${a.user.id}`, b.token, { type: 1 });
await sleep(300);
const prof = await call(A_BASE, "GET", `/users/${b.user.id}/profile`, a.token).catch(() => null);
if (prof && "status" in prof) check(prof.status === "online", "node A knows bob is online on node B");
gb.ws.send(JSON.stringify({ op: "presence_update", d: { status: "dnd" } }));
const p = await ga.next("PRESENCE_UPDATE", (d) => d.user_id === b.user.id && d.status === "dnd");
check(p.status === "dnd", "a status change on node B reaches node A");

// Rich presence: a game set on node B shows on node A.
gb.ws.send(JSON.stringify({ op: "presence_update", d: { activities: [{ type: 0, name: "Factorio", details: "Building a base", timestamps: { start: Date.now() }, junk: 1 }] } }));
const pa = await ga.next("PRESENCE_UPDATE", (d) => d.user_id === b.user.id && d.activities?.length === 1);
check(pa.activities[0].name === "Factorio" && pa.status === "dnd" && !("junk" in pa.activities[0]), "rich presence crosses nodes, cleaned, and keeps the status");
const withGame = await call(A_BASE, "GET", `/users/${b.user.id}/profile`, a.token);
check(withGame.activities?.[0]?.name === "Factorio" && Array.isArray(withGame.connections), "profiles show activities and connections");
const games = await call(A_BASE, "GET", "/applications/detectable");
check(games.length > 50 && games.every((g) => g.executables.length), "detectable games list");
const providers = await call(A_BASE, "GET", "/connections");
check(Array.isArray(providers), "connection services list");
check((await call(A_BASE, "GET", "/users/@me/connections", a.token)).length === 0, "no connections yet");

// A second device on node A follows bob's status.
const gb2 = await gateway(A_BASE, b.token);
const me2 = await call(A_BASE, "GET", `/users/${b.user.id}/profile`, a.token).catch(() => null);
if (me2 && "status" in me2) check(me2.status === "dnd", "bob's second device keeps Do Not Disturb");

gb.ws.close();
gb2.ws.close();
const off = await ga.next("PRESENCE_UPDATE", (d) => d.user_id === b.user.id && d.status === "offline");
check(off.status === "offline", "bob goes offline once his last device on any node closes");

// Sharding: a connection on shard 1 of 2 only gets that shard's servers.
const shard = Number((BigInt(server.id) >> 22n) % 2n);
const gs = await gateway(B_BASE, a.token, { shard: [shard, 2] });
const go = await gateway(B_BASE, a.token, { shard: [1 - shard, 2] });
check(gs.ready.servers.some((s) => s.id === server.id), "the right shard gets the server in READY");
check(!go.ready.servers.some((s) => s.id === server.id), "the other shard doesn't");
const m2 = await call(A_BASE, "POST", `/channels/${general.id}/messages`, a.token, { content: "sharded" });
await gs.next("MESSAGE_CREATE", (d) => d.id === m2.id);
check(true, "the right shard gets the server's messages");
let leaked = false;
try { await go.next("MESSAGE_CREATE", (d) => d.id === m2.id, 800); leaked = true; } catch {}
check(!leaked, "the other shard doesn't");
let rejected = false;
try { await gateway(B_BASE, a.token, { shard: [2, 2] }); } catch { rejected = true; }
check(rejected, "an invalid shard is refused");

for (const g of [ga, gs, go]) g.ws.close();
console.log(failures ? `\n${failures} check(s) failed` : "\nAll cluster checks passed");
process.exit(failures ? 1 : 0);
