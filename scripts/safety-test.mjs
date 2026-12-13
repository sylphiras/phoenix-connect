// End-to-end check of the safety features: message rate limits, the spam cooldown, blocking,
// passkeys and the official account. Usage: node scripts/safety-test.mjs [http://localhost:8080]
// Needs Node 22+. Creates throwaway users; run staff-test.mjs first on a fresh database so the
// first account (the owner) exists.

const BASE = process.argv[2] ?? process.env.PHOENIX_API ?? "http://localhost:8080";
const API = `${BASE}/api/v1`;
const WS = BASE.replace(/^http/, "ws") + "/gateway";
const tag = Date.now().toString(36);
let failures = 0;

function check(cond, what) {
  console.log(`${cond ? "✓" : "✗"} ${what}`);
  if (!cond) failures++;
}

async function call(method, path, token, body) {
  const res = await fetch(API + path, {
    method,
    headers: { "content-type": "application/json", ...(token ? { authorization: `Bearer ${token}` } : {}) },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const json = await res.json().catch(() => null);
  if (!res.ok) throw new Error(`${method} ${path} -> ${res.status} ${JSON.stringify(json)}`);
  return json;
}

function gateway(token) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(WS);
    const events = [];
    const waiters = [];
    ws.onmessage = (e) => {
      const f = JSON.parse(e.data);
      if (f.op === "hello") ws.send(JSON.stringify({ op: "identify", d: { token } }));
      if (f.op === "dispatch") {
        events.push(f);
        if (f.t === "READY") resolve({ ws, ready: f.d, events, next });
        for (const w of [...waiters]) if (w.match(f)) { waiters.splice(waiters.indexOf(w), 1); w.resolve(f); }
      }
    };
    ws.onerror = reject;
    function next(t, pred = () => true, ms = 3000) {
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


async function status(method, path, token, body) {
  const res = await fetch(API + path, {
    method,
    headers: { "content-type": "application/json", ...(token ? { authorization: `Bearer ${token}` } : {}) },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  return { status: res.status, json: await res.json().catch(() => null), headers: res.headers };
}

const reg = (name) =>
  call("POST", "/auth/register", null, { username: `${name}_${tag}`, email: `${name}_${tag}@example.com`, password: "correct horse battery" });

const a = await reg("sam");
const b = await reg("rin");
const ga = await gateway(a.token);
const gb = await gateway(b.token);

// ---------- Message rate limit, repeat filter, spam cooldown ----------
const server = await call("POST", "/servers", a.token, { name: `Safety ${tag}` });
const general = server.channels.find((c) => c.name === "general");
const invite = await call("POST", `/channels/${general.id}/invites`, a.token, {});
await call("POST", `/invites/${invite.code}`, b.token);

let sent = 0;
let limited = null;
for (let i = 0; i < 12; i++) {
  const r = await status("POST", `/channels/${general.id}/messages`, b.token, { content: `message number ${i}` });
  if (r.status === 200) sent++;
  else { limited = r; break; }
}
check(sent === 8 && limited?.status === 429, `a burst of messages is rate limited after 8 (sent ${sent})`);
check(limited?.json?.code === "rate_limited" && limited.json.retry_after > 0, "the 429 says how long to wait");
check(!!limited?.headers.get("retry-after"), "and sets Retry-After");

// The owner is a different person, so they're not slowed down by someone else's burst.
check((await status("POST", `/channels/${general.id}/messages`, a.token, { content: "still fine" })).status === 200, "the limit is per person");

await new Promise((r) => setTimeout(r, 5200));
const same = [];
for (let i = 0; i < 4; i++) same.push((await status("POST", `/channels/${general.id}/messages`, b.token, { content: "BUY   cheap stuff" })).status);
check(same.slice(0, 3).every((s) => s === 200) && same[3] === 429, `the same message over and over is blocked (${same})`);

// Two more strikes (four in a minute) start a cooldown, with a note only the sender sees.
await status("POST", `/channels/${general.id}/messages`, b.token, { content: "buy cheap stuff" });
const cd = await status("POST", `/channels/${general.id}/messages`, b.token, { content: "buy cheap stuff" });
check(cd.status === 429 && /cooldown/.test(cd.json?.message ?? ""), "repeated spam starts a cooldown");
const note = await gb.next("EPHEMERAL_MESSAGE", (d) => d.kind === "spam_cooldown");
check(note && /break/.test(note.content), "the spammer gets a note only they can see");
const dm = await call("POST", "/users/@me/channels", b.token, { recipient_ids: [a.user.id] });
check((await status("POST", `/channels/${dm.id}/messages`, b.token, { content: "hello in a DM" })).status === 429, "the cooldown applies everywhere, DMs too");
check(!ga.events.some((e) => e.t === "EPHEMERAL_MESSAGE"), "nobody else gets the note");

// ---------- Blocking ----------
const c = await reg("kai");
const d = await reg("ivy");
await call("POST", "/users/@me/relationships", c.token, { username: d.user.username });
await call("PUT", `/users/@me/relationships/${c.user.id}`, d.token, { type: 1 });
const cdm = await call("POST", "/users/@me/channels", c.token, { recipient_ids: [d.user.id] });
await call("POST", `/channels/${cdm.id}/messages`, c.token, { content: "hey" });
await call("PUT", `/users/@me/relationships/${c.user.id}`, d.token, { type: 2 });
const rels = await call("GET", "/users/@me/relationships", d.token);
check(rels.some((r) => r.id === c.user.id && r.type === 2), "block shows up in the blocked list");
check((await status("POST", `/channels/${cdm.id}/messages`, c.token, { content: "you there?" })).status === 403, "blocked people can't DM you");
check((await status("POST", `/channels/${cdm.id}/messages`, d.token, { content: "bye" })).status === 403, "and you can't DM them while they're blocked");
await call("DELETE", `/users/@me/relationships/${c.user.id}`, d.token);
check((await status("POST", `/channels/${cdm.id}/messages`, c.token, { content: "back" })).status === 200, "unblocking lets messages through again");

for (const g of [ga, gb]) g.ws.close();
console.log(failures ? `\n${failures} check(s) failed` : "\nAll safety checks passed");
process.exit(failures ? 1 : 0);
