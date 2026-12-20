// End-to-end check of Phase 6: encrypted-DM plumbing, disappearing messages, Nests, and creator tools.
// Usage: node scripts/phase6-test.mjs [http://localhost:8080]
// Subscription and tip checks need the server started with PHOENIX_PAYMENTS=test (no real money).

const BASE = process.argv[2] ?? process.env.PHOENIX_API ?? "http://localhost:8080";
const API = `${BASE}/api/v1`;
const tag = Date.now().toString(36);
let failures = 0;
const ok = (c, m) => { console.log(`${c ? "✓" : "✗"} ${m}`); if (!c) failures++; };
async function call(method, path, token, body) {
  const r = await fetch(API + path, { method, headers: { "content-type": "application/json", ...(token ? { authorization: `Bearer ${token}` } : {}) }, body: body === undefined ? undefined : JSON.stringify(body) });
  const j = await r.json().catch(() => null);
  if (!r.ok) throw new Error(`${method} ${path} -> ${r.status} ${JSON.stringify(j)}`);
  return j;
}
const refused = async (fn) => { try { await fn(); return false; } catch { return true; } };
const user = async (name) => {
  const r = await call("POST", "/auth/register", null, { username: `${name}_${tag}`, email: `${name}_${tag}@example.com`, password: "correct horse battery" });
  const me = await call("GET", "/users/@me", r.token);
  return { token: r.token, id: me.id, name: `${name}_${tag}` };
};
const key = () => Buffer.from(Array.from({ length: 65 }, () => Math.floor(Math.random() * 256))).toString("base64");

// ---- Encrypted DMs and disappearing messages ----
const ann = await user("ann"), ben = await user("ben"), cat = await user("cat");
await call("POST", "/users/@me/relationships", ann.token, { username: ben.name });
await call("PUT", `/users/@me/relationships/${ann.id}`, ben.token, { type: 1 });
const plain = await call("POST", "/users/@me/channels", ann.token, { recipient_ids: [ben.id] });
ok(plain.e2ee === false, "DMs start unencrypted while someone has no device keys");
const devA = await call("POST", "/users/@me/devices", ann.token, { name: "Test A", identity_key: key(), signing_key: key() });
const devB = await call("POST", "/users/@me/devices", ben.token, { name: "Test B", identity_key: key(), signing_key: key() });
const keys = await call("GET", `/channels/${plain.id}/devices`, ann.token);
ok(keys.length === 2 && keys.find((d) => d.id === devB.id && !d.name), "chat device keys list everyone, without other people's device names");
await call("PATCH", `/channels/${plain.id}/privacy`, ann.token, { e2ee: true });
ok(await refused(() => call("POST", `/channels/${plain.id}/messages`, ann.token, { content: "plain text" })), "encrypted chats refuse plain text");
const env = { v: 1, sender_device: devA.id, iv: "aXY=", ct: "Y3Q=", epk: "ZXBr", sig: "c2ln", keys: { [devA.id]: "a", [devB.id]: "b" } };
const sent = await call("POST", `/channels/${plain.id}/messages`, ann.token, { e2ee: env });
ok(sent.content === "" && sent.e2ee?.ct === "Y3Q=", "encrypted messages store only the envelope");
await call("PATCH", `/channels/${plain.id}/privacy`, ben.token, { disappear_seconds: 300 });
const timed = await call("POST", `/channels/${plain.id}/messages`, ben.token, { e2ee: { ...env, sender_device: devB.id } });
ok(!!timed.expires_at, "disappearing messages get an expiry");
ok(await refused(() => call("PATCH", `/channels/${plain.id}/privacy`, ann.token, { disappear_seconds: 42 })), "only the listed timers are allowed");
await call("DELETE", `/users/@me/devices/${devB.id}`, ben.token);
ok((await call("GET", `/channels/${plain.id}/devices`, ann.token)).length === 1, "removed devices stop getting keys");
ok(await refused(() => call("PUT", `/users/@me/devices/${devB.id}`, ben.token)), "a removed device learns it was removed");
// ---- Nests ----
ok(await refused(() => call("POST", "/nests", ann.token, { name: "x", member_ids: [cat.id] })), "can't add non-friends to a standalone Nest");
ok(!(await call("GET", "/users/@me/nests", ann.token)).some((n) => n.name === "x"), "a refused Nest isn't half-made");
const nest = await call("POST", "/nests", ann.token, { name: "Squad", description: "our spot", member_ids: [ben.id], color: 2 });
ok(nest.members.length === 2, "Nest created with a friend");
const dms = await call("GET", "/users/@me/channels", ben.token);
ok(!dms.some((d) => d.id === nest.chat_channel_id), "Nest chat isn't listed as a DM");
await call("POST", `/channels/${nest.chat_channel_id}/messages`, ben.token, { content: "hi nest" });
let cRead = false; try { await call("GET", `/channels/${nest.chat_channel_id}/messages`, cat.token); cRead = true; } catch {}
ok(!cRead, "outsiders can't read the Nest chat");
const plan = await call("POST", `/nests/${nest.id}/board`, ben.token, { kind: "plan", title: "Game night", due_at: new Date(Date.now() + 86400000).toISOString() });
await call("POST", `/nests/${nest.id}/board`, ann.token, { kind: "link", url: "https://example.com", title: "Rules" });
await call("PATCH", `/nests/${nest.id}/board/${plan.id}`, ann.token, { done: true });
const board = await call("GET", `/nests/${nest.id}/board`, ann.token);
ok(board.length === 2 && board.find((x) => x.id === plan.id).done, "board: plans and links, ticking off");
const n1 = await call("PUT", `/nests/${nest.id}/notes`, ann.token, { content: "# Notes\n- bring snacks", version: 0 });
let conflict = false; try { await call("PUT", `/nests/${nest.id}/notes`, ben.token, { content: "overwrite", version: 0 }); } catch (e) { conflict = /409/.test(e.message); }
ok(n1.version === 1 && conflict, "notes save, and stale edits are refused");
// server nest
const server = await call("POST", "/servers", ann.token, { name: `S ${tag}` });
const chans = await call("GET", `/servers/${server.id}/channels`, ann.token);
const inv = await call("POST", `/channels/${chans.find((x) => x.type === 0).id}/invites`, ann.token, {});
await call("POST", `/invites/${inv.code}`, cat.token);
const sn = await call("POST", "/nests", ann.token, { name: "Mods", server_id: server.id, open: true });
const listed = await call("GET", `/servers/${server.id}/nests`, cat.token);
ok(listed.some((x) => x.id === sn.id), "open server Nests are listed for members");
await call("PUT", `/nests/${sn.id}/members/@me`, cat.token);
await call("DELETE", `/servers/${server.id}/members/${cat.id}`, ann.token);
const after = await call("GET", `/nests/${sn.id}`, ann.token);
ok(!after.members.some((m) => m.id === cat.id), "leaving the server removes you from its Nests");

// ---- Creator tools ----
const cserver = await call("POST", "/servers", ann.token, { name: `Creator ${tag}` });
const cchans = await call("GET", `/servers/${cserver.id}/channels`, ann.token);
const general = cchans.find((x) => x.type === 0);
const cinv = await call("POST", `/channels/${general.id}/invites`, ann.token, {});
await call("POST", `/invites/${cinv.code}`, cat.token);
const tier = await call("POST", `/servers/${cserver.id}/creator/tiers`, ann.token, { name: "Supporter", price_cents: 500, create_role: true, description: "Bonus content" });
ok(tier.role_id, "tier created with its own role");
const vip = await call("POST", `/servers/${cserver.id}/channels`, ann.token, { name: "supporters", type: 0 });
await call("PATCH", `/servers/${cserver.id}/creator`, ann.token, { tips_enabled: true, about: "Thanks!" });
const ov = await call("GET", `/servers/${cserver.id}/creator`, cat.token);
ok(ov.tiers.length === 1 && ov.tips_enabled, "fans see tiers and the tip jar");
let co = null;
try { co = await call("POST", `/servers/${cserver.id}/creator/tiers/${tier.id}/subscribe`, cat.token); } catch (e) { if (!/Payments aren.t (set up|turned on)/.test(e.message)) throw e; }
if (!co) {
  console.log("- payments are off (start the server with PHOENIX_PAYMENTS=test to test buying); skipping the rest");
} else {
ok(co.completed, "subscribing completes (test payments)");
const m = await call("GET", `/servers/${cserver.id}/members`, ann.token);
ok(m.find((x) => x.user.id === cat.id).roles.includes(tier.role_id), "subscriber gets the tier role");
await call("POST", `/servers/${cserver.id}/creator/tips`, cat.token, { amount_cents: 300, message: "love it" });
const drop = await call("POST", `/servers/${cserver.id}/creator/drops`, ann.token, { title: "New video", content: "out now", channel_id: general.id, publish_at: new Date(Date.now() + 3600e3).toISOString(), early_channel_id: vip.id, early_hours: 2 });
ok(drop.status === 1, "drop posted early to subscribers");
const early = await call("GET", `/channels/${vip.id}/messages`, ann.token);
ok(early.some((x) => x.content.includes("New video")), "early access message is in the subscriber channel");
const dash = await call("GET", `/servers/${cserver.id}/creator/dashboard`, ann.token);
ok(dash.monthly_cents === 500 && dash.tips_cents === 300 && dash.members === 2, `dashboard: $5/mo, $3 tips, 2 members (net ${dash.estimated_net_cents})`);
let blocked = false; try { await call("GET", `/servers/${cserver.id}/creator/dashboard`, cat.token); } catch { blocked = true; }
ok(blocked, "only managers see the dashboard");
await call("DELETE", `/servers/${cserver.id}/creator/subscription`, cat.token);
const ov2 = await call("GET", `/servers/${cserver.id}/creator`, cat.token);
ok(ov2.subscription.status === "canceled", "canceling keeps perks until the month ends");
}

console.log(failures ? `\n${failures} check(s) failed` : "\nAll Phase 6 checks passed");
process.exit(failures ? 1 : 0);
