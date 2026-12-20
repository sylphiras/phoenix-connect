import { createHash, generateKeyPairSync, sign as cryptoSign, randomBytes } from "node:crypto";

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

// ---------- Passkeys (with a software authenticator) ----------
// The server's public_url decides the site; the default is http://localhost:3000.
const ORIGIN = process.env.PHOENIX_ORIGIN ?? "http://localhost:3000";
const RP_ID = new URL(ORIGIN).hostname;
const b64u = (buf) => Buffer.from(buf).toString("base64url");

// Just enough CBOR for WebAuthn: maps, ints, text and bytes.
function cbor(v) {
  const head = (major, n) => {
    if (n < 24) return Buffer.from([(major << 5) | n]);
    if (n < 256) return Buffer.from([(major << 5) | 24, n]);
    if (n < 65536) { const b = Buffer.alloc(3); b[0] = (major << 5) | 25; b.writeUInt16BE(n, 1); return b; }
    const b = Buffer.alloc(5); b[0] = (major << 5) | 26; b.writeUInt32BE(n, 1); return b;
  };
  if (typeof v === "number") return v >= 0 ? head(0, v) : head(1, -1 - v);
  if (typeof v === "string") { const s = Buffer.from(v); return Buffer.concat([head(3, s.length), s]); }
  if (Buffer.isBuffer(v)) return Buffer.concat([head(2, v.length), v]);
  if (v instanceof Map) return Buffer.concat([head(5, v.size), ...[...v].flatMap(([k, x]) => [cbor(k), cbor(x)])]);
  throw new Error("cbor: unsupported");
}

const { privateKey, publicKey } = generateKeyPairSync("ec", { namedCurve: "P-256" });
const jwk = publicKey.export({ format: "jwk" });
const coseKey = cbor(new Map([[1, 2], [3, -7], [-1, 1], [-2, Buffer.from(jwk.x, "base64url")], [-3, Buffer.from(jwk.y, "base64url")]]));
const credId = randomBytes(16);
let counter = 0;
const rpHash = createHash("sha256").update(RP_ID).digest();
const authData = (withCred) => {
  const flags = Buffer.from([0x01 | 0x04 | (withCred ? 0x40 : 0)]);
  const count = Buffer.alloc(4); count.writeUInt32BE(++counter);
  if (!withCred) return Buffer.concat([rpHash, flags, count]);
  const len = Buffer.alloc(2); len.writeUInt16BE(credId.length);
  return Buffer.concat([rpHash, flags, count, Buffer.alloc(16), len, credId, coseKey]);
};
const clientData = (type, challenge, origin = ORIGIN) => Buffer.from(JSON.stringify({ type, challenge, origin, crossOrigin: false }));

check((await status("POST", "/users/@me/passkeys/options", c.token, { password: "wrong" })).status === 400, "adding a passkey asks for your password");
const createOpts = await call("POST", "/users/@me/passkeys/options", c.token, { password: "correct horse battery" });
check(createOpts.public_key.rp.id === RP_ID && createOpts.public_key.authenticatorSelection.residentKey === "required", "passkey options name this site");
const attestation = cbor(new Map([["fmt", "none"], ["attStmt", new Map()], ["authData", authData(true)]]));
const added = await call("POST", "/users/@me/passkeys", c.token, {
  challenge_id: createOpts.challenge_id,
  name: "Test laptop",
  credential: { id: b64u(credId), response: { clientDataJSON: b64u(clientData("webauthn.create", createOpts.public_key.challenge)), attestationObject: b64u(attestation) } },
});
check(added.name === "Test laptop", "a passkey can be added");
const listed = await call("GET", "/users/@me/passkeys", c.token);
check(listed.length === 1 && listed[0].id === added.id, "and is listed in settings");

async function passkeyLogin(opts = {}) {
  const o = await call("POST", "/auth/passkeys/options", null, {});
  const ad = authData(false);
  const cd = clientData("webauthn.get", opts.challenge ?? o.public_key.challenge, opts.origin);
  const sig = cryptoSign("sha256", Buffer.concat([ad, createHash("sha256").update(cd).digest()]), privateKey);
  return status("POST", "/auth/passkeys/login", null, {
    challenge_id: o.challenge_id,
    credential: { id: b64u(credId), response: { clientDataJSON: b64u(cd), authenticatorData: b64u(ad), signature: b64u(opts.badSig ? randomBytes(70) : sig), userHandle: null } },
  });
}
const pk = await passkeyLogin();
check(pk.status === 200 && pk.json.token && pk.json.user.id === c.user.id, "signing in with a passkey works, no password needed");
check((await passkeyLogin({ origin: "https://phish.example" })).status === 400, "a passkey used on another site is refused");
check((await passkeyLogin({ challenge: b64u(randomBytes(32)) })).status === 400, "an old or made-up challenge is refused");
check((await passkeyLogin({ badSig: true })).status === 400, "a bad signature is refused");
await call("DELETE", `/users/@me/passkeys/${added.id}`, c.token);
check((await passkeyLogin()).status === 400, "a removed passkey stops working");

for (const g of [ga, gb]) g.ws.close();
console.log(failures ? `\n${failures} check(s) failed` : "\nAll safety checks passed");
process.exit(failures ? 1 : 0);
