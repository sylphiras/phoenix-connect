// End-to-end check of outgoing webhooks: signed deliveries, event filters, retries, and the log.
// Usage: node scripts/outgoing-webhook-test.mjs [http://localhost:8080]
// Needs the server started with PHOENIX_ALLOW_PRIVATE_ENDPOINTS=1 (the receiver listens on 127.0.0.1).
import http from "node:http";
import crypto from "node:crypto";

const BASE = process.argv[2] ?? process.env.PHOENIX_API ?? "http://localhost:8080";
const API = `${BASE}/api/v1`;
const tag = Date.now().toString(36);
let failures = 0;
const check = (c, w) => {
  console.log(`${c ? "✓" : "✗"} ${w}`);
  if (!c) failures++;
};
async function call(method, path, auth, body) {
  const res = await fetch(API + path, { method, headers: { "content-type": "application/json", ...(auth ? { authorization: auth } : {}) }, body: body === undefined ? undefined : JSON.stringify(body) });
  const json = res.status === 204 ? null : await res.json().catch(() => null);
  if (!res.ok) throw Object.assign(new Error(`${method} ${path} -> ${res.status} ${JSON.stringify(json)}`), { status: res.status });
  return json;
}
const fails = async (p) => p.then(() => false, () => true);
const until = async (fn, ms = 4000) => {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    const v = fn();
    if (v) return v;
    await new Promise((r) => setTimeout(r, 100));
  }
  return null;
};

// A receiver that records requests; answers 500 when told to.
const got = [];
let failNext = 0;
const srv = http.createServer((req, res) => {
  const chunks = [];
  req.on("data", (c) => chunks.push(c));
  req.on("end", () => {
    got.push({ headers: req.headers, raw: Buffer.concat(chunks).toString() });
    if (failNext > 0) {
      failNext--;
      res.writeHead(500).end("nope");
    } else res.writeHead(200).end("ok");
  });
});
await new Promise((r) => srv.listen(0, "127.0.0.1", r));
const url = `http://127.0.0.1:${srv.address().port}/hook`;

const owner = await call("POST", "/auth/register", null, { username: `ow_${tag}`, email: `ow_${tag}@example.com`, password: "correct horse battery" });
const member = await call("POST", "/auth/register", null, { username: `om_${tag}`, email: `om_${tag}@example.com`, password: "correct horse battery" });
const U = `Bearer ${owner.token}`;
const M = `Bearer ${member.token}`;
const server = await call("POST", "/servers", U, { name: `Out ${tag}` });
const general = server.channels.find((c) => c.name === "general");
const other = await call("POST", `/servers/${server.id}/channels`, U, { name: "other", type: 0 });
const inv = await call("POST", `/channels/${general.id}/invites`, U, {});

check(await fails(call("POST", `/servers/${server.id}/outgoing-webhooks`, M, { url, events: ["MESSAGE_CREATE"] })), "people without Manage Webhooks can't make one");
check(await fails(call("POST", `/servers/${server.id}/outgoing-webhooks`, U, { url: "nope", events: ["MESSAGE_CREATE"] })), "bad URLs are refused");
check(await fails(call("POST", `/servers/${server.id}/outgoing-webhooks`, U, { url, events: ["WHAT"] })), "unknown events are refused");
const hook = await call("POST", `/servers/${server.id}/outgoing-webhooks`, U, { name: "Logger", url, channel_id: general.id, events: ["MESSAGE_CREATE", "MESSAGE_REACTION_ADD", "GUILD_MEMBER_ADD"] });
check(hook.secret.length === 64 && hook.enabled, "create an outgoing webhook with a secret");

// Test ping
const ping = await call("POST", `/outgoing-webhooks/${hook.id}/test`, U);
check(ping.ok && ping.status_code === 200 && got.at(-1)?.headers["x-phoenix-event"] === "PING", "test sends a PING");
const verify = (g) => {
  const expected = "sha256=" + crypto.createHmac("sha256", hook.secret).update(`${g.headers["x-phoenix-timestamp"]}.${g.raw}`).digest("hex");
  return expected === g.headers["x-phoenix-signature"];
};
check(verify(got.at(-1)), "the signature is HMAC-SHA256 of timestamp.body");

// Events
got.length = 0;
const msg = await call("POST", `/channels/${general.id}/messages`, U, { content: "hello hooks" });
const created = await until(() => got.find((g) => JSON.parse(g.raw).type === "MESSAGE_CREATE"));
const body = created && JSON.parse(created.raw);
check(body?.data?.id === msg.id && body.data.content === "hello hooks" && body.data.guild_id === server.id && body.data.timestamp, "MESSAGE_CREATE arrives in Discord's shape");
check(created && verify(created), "event deliveries are signed");
await call("POST", `/channels/${other.id}/messages`, U, { content: "elsewhere" });
await call("PUT", `/channels/${general.id}/messages/${msg.id}/reactions/${encodeURIComponent("👍")}/@me`, U);
const react = await until(() => got.find((g) => JSON.parse(g.raw).type === "MESSAGE_REACTION_ADD"));
check(react && JSON.parse(react.raw).data.emoji.name === "👍", "reactions arrive");
check(!got.some((g) => g.raw.includes("elsewhere")), "messages in other channels are left out");
await call("POST", `/invites/${inv.code}`, M);
check(await until(() => got.find((g) => JSON.parse(g.raw).type === "GUILD_MEMBER_ADD")), "member joins arrive");
await call("PATCH", `/outgoing-webhooks/${hook.id}`, U, { events: ["MESSAGE_UPDATE"] });
await new Promise((r) => setTimeout(r, 300));
got.length = 0;
await call("POST", `/channels/${general.id}/messages`, U, { content: "filtered" });
await new Promise((r) => setTimeout(r, 800));
check(got.length === 0, "events the hook didn't pick aren't sent");

// Retries
await call("PATCH", `/outgoing-webhooks/${hook.id}`, U, { events: ["MESSAGE_CREATE"] });
await new Promise((r) => setTimeout(r, 300));
got.length = 0;
failNext = 1;
await call("POST", `/channels/${general.id}/messages`, U, { content: "retry me" });
const retried = await until(() => got.filter((g) => g.raw.includes("retry me")).length >= 2, 9000);
check(retried, "a failed delivery is retried");
const log = await until(() => null, 300) ?? (await call("GET", `/outgoing-webhooks/${hook.id}/deliveries`, U));
const last = log.find((d) => d.payload.includes("retry me"));
check(last && last.ok && last.attempts === 2, "the delivery log shows the retry");
const again = await call("POST", `/outgoing-webhooks/${hook.id}/deliveries/${last.id}/redeliver`, U);
check(again.ok, "send a delivery again");
const old = hook.secret;
const rotated = await call("POST", `/outgoing-webhooks/${hook.id}/secret`, U);
check(rotated.secret !== old, "rotate the secret");
await call("DELETE", `/outgoing-webhooks/${hook.id}`, U);
check((await call("GET", `/servers/${server.id}/outgoing-webhooks`, U)).webhooks.length === 0, "delete it");

srv.close();
console.log(failures ? `\n${failures} check(s) failed` : "\nAll outgoing webhook checks passed");
process.exit(failures ? 1 : 0);
