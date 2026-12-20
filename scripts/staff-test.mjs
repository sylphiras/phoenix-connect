// End-to-end check of the owner and staff dashboard API.
// Usage: node scripts/staff-test.mjs [http://localhost:8080]
// Run it against a fresh database: the first account it creates must become the Owner.
const BASE = process.argv[2] ?? process.env.PHOENIX_API ?? "http://localhost:8080";
const API = `${BASE}/api/v1`;
let fails = 0;
const check = (c, w) => { console.log(`${c ? "✓" : "✗"} ${w}`); if (!c) fails++; };
async function call(method, path, token, body) {
  const res = await fetch(API + path, { method, headers: { "content-type": "application/json", ...(token ? { authorization: `Bearer ${token}` } : {}) }, body: body === undefined ? undefined : JSON.stringify(body) });
  const json = await res.json().catch(() => null);
  return { status: res.status, json };
}
const tag = Date.now().toString(36);
const reg = async (n) => (await call("POST", "/auth/register", null, { username: `${n}_${tag}`, email: `${n}_${tag}@example.com`, password: "correct horse battery" })).json;
const owner = await reg("owner");
if (owner.user.staff_rank !== "owner") {
  console.log("Skipped: this database already has an Owner. Run against a fresh database.");
  process.exit(0);
}
check(true, "first account is the Owner");
const mod = await reg("mod"); const sup = await reg("sup"); const joe = await reg("joe");
const O = owner.token;
let r = await call("GET", "/staff/@me", joe.token); check(r.status === 403, "non-staff blocked");
r = await call("GET", "/staff/@me", O); check(r.json.permissions.length === 17, "owner has all perms");
r = await call("PUT", `/staff/users/${mod.user.id}/rank`, O, { rank: "moderator" }); check(r.status === 400, "rank change needs reason");
r = await call("PUT", `/staff/users/${mod.user.id}/rank`, O, { rank: "moderator", reason: "hired" }); check(r.json.user?.staff_rank === "moderator" && r.json.badges.some(b => b.id === "moderator"), "make moderator + badge");
r = await call("PUT", `/staff/users/${sup.user.id}/rank`, O, { rank: "support", reason: "hired" }); check(r.status === 200, "make support");
// moderator re-login? token still valid; rank read per request
r = await call("GET", "/staff/@me", mod.token); check(r.json.rank === "moderator" && !r.json.permissions.includes("manage_staff"), "mod perms");
r = await call("PUT", `/staff/users/${joe.user.id}/rank`, mod.token, { rank: "support", reason: "x" }); check(r.status === 403, "mod can't manage staff");
r = await call("POST", `/staff/users/${owner.user.id}/ban`, mod.token, { reason: "x" }); check(r.status === 403, "can't ban owner");
r = await call("POST", `/staff/users/${joe.user.id}/ban`, sup.token, { reason: "x" }); check(r.status === 403, "support can't ban");
r = await call("POST", `/staff/users/${sup.user.id}/ban`, mod.token, { reason: "x" }); check(r.status === 200, "mod can ban support (lower rank)? " + r.status);
r = await call("POST", `/staff/users/${sup.user.id}/unban`, mod.token, {}); check(r.status === 200, "unban");
sup.token = (await call("POST", "/auth/login", null, { login: `sup_${tag}`, password: "correct horse battery" })).json.token;
r = await call("POST", `/staff/users/${joe.user.id}/suspend`, mod.token, { reason: "spam", hours: 2 }); check(r.json.user?.suspended_until, "suspend");
r = await call("GET", "/users/@me", joe.token); check(r.status === 401 || r.status === 403, "suspended session gone " + r.status);
r = await call("POST", "/auth/login", null, { login: `joe_${tag}`, password: "correct horse battery" }); check(r.status === 403 && /suspended/.test(r.json.message), "suspended can't log in: " + r.json?.message);
r = await call("POST", `/staff/users/${joe.user.id}/unsuspend`, mod.token, {}); check(r.status === 200, "unsuspend");
r = await call("POST", "/auth/login", null, { login: `joe_${tag}`, password: "correct horse battery" }); check(!!r.json.token, "can log in again"); const J = r.json.token;
r = await call("PUT", `/staff/users/${joe.user.id}/badges/bug_hunter`, O, { tier: "gold" }); check(r.json.badges?.some(b => b.id === "bug_hunter" && b.tier === "gold"), "give bug hunter gold");
r = await call("PUT", `/staff/users/${joe.user.id}/badges/staff`, O, {}); check(r.status === 400, "staff badge needs staff");
r = await call("PUT", `/staff/users/${joe.user.id}/badges/founder`, O, {}); check(r.status === 400, "locked badge");
r = await call("DELETE", `/staff/users/${joe.user.id}/badges/bug_hunter`, O); check(r.status === 200 && !r.json.badges.some(b => b.id === "bug_hunter"), "remove badge");
r = await call("GET", `/staff/users?q=joe_${tag}`, sup.token); check(r.json.length === 1, "search users");
r = await call("GET", `/staff/users?filter=staff`, O); check(r.json.length >= 3, "filter staff");
// server + message + report
const srv = (await call("POST", "/servers", J, { name: "Joe's place" })).json;
const ch = srv.channels.find(c => c.type === 0);
const msg = (await call("POST", `/channels/${ch.id}/messages`, J, { content: "buy cheap stuff" })).json;
await call("POST", "/reports", O, { target_type: "message", target_id: msg.id, reason: "spam", details: "ads" });
await call("POST", "/reports", O, { target_type: "user", target_id: joe.user.id, reason: "harassment" });
r = await call("GET", "/staff/reports", mod.token); check(r.json.length >= 2 && r.json[0].reason === "harassment", "queue sorted by severity");
const mrep = r.json.find(x => x.target_type === "message"); check(mrep.target.content === "buy cheap stuff", "message target shown");
r = await call("POST", `/staff/reports/${mrep.id}`, sup.token, { action: "claim" }); check(r.status === 403, "support read-only on reports");
r = await call("POST", `/staff/reports/${mrep.id}`, mod.token, { action: "claim" }); check(r.json.assigned_to === mod.user.id, "claim");
r = await call("DELETE", `/staff/messages/${msg.id}`, mod.token, { reason: "spam" }); check(r.status === 200, "takedown message");
r = await call("POST", `/staff/reports/${mrep.id}`, mod.token, { action: "resolve", note: "removed" }); check(r.json.status === "resolved" && r.json.target.exists === false, "resolve");
r = await call("GET", `/staff/servers?q=Joe`, sup.token); check(r.json.some(s => s.id === srv.id && s.member_count === 1), "server search");
r = await call("GET", `/staff/servers/${srv.id}`, sup.token); check(r.json.channels >= 1, "server detail");
r = await call("DELETE", `/staff/servers/${srv.id}`, mod.token, { reason: "x" }); check(r.status === 403, "mod can't delete server");
r = await call("DELETE", `/staff/servers/${srv.id}`, O, { reason: "rules" }); check(r.status === 200, "owner deletes server");
r = await call("GET", "/staff/stats", sup.token); check(r.json.users.total >= 4 && r.json.signups_by_day.length === 14, "stats");
r = await call("GET", "/staff/system", sup.token); check(r.status === 403, "support no system");
r = await call("GET", "/staff/system", O); check(r.json.database?.version, "system " + JSON.stringify(r.json).slice(0, 200));
r = await call("GET", "/staff/audit", O); check(r.json.length >= 8, "audit log has entries: " + r.json.length);
r = await call("GET", "/staff/audit", mod.token); check(r.status === 403, "mod no audit");
r = await call("GET", `/staff/users/${joe.user.id}`, mod.token); check(r.json.history.length >= 2 && r.json.reports_against >= 1, "user detail with history " + r.json.history.length);
r = await call("GET", `/staff/team`, mod.token); check(r.json[0].staff_rank === "owner", "team sorted");
r = await call("PUT", `/staff/users/${mod.user.id}/rank`, O, { rank: null, reason: "left" }); check(r.json.user.staff_rank === null && !r.json.badges.some(b=>b.id==="moderator"), "remove staff");
// Official account: DMs from the dashboard that nobody can answer.
r = await call("POST", "/staff/official/messages", mod.token, { to: joe.user.username, content: "hi" }); check(r.status === 403, "mods can't send official messages");
r = await call("POST", "/staff/official/messages", O, { to: joe.user.username, content: "Welcome to **Phoenix**! We will never ask for your password." }); check(r.status === 200 && r.json.recipients === 1, "owner sends an official DM");
const dms = (await call("GET", "/users/@me/channels", J)).json;
const odm = dms.find((c) => c.recipients?.some((u) => u.official));
check(!!odm, "it shows up as a DM from the official account");
const omsgs = (await call("GET", `/channels/${odm?.id}/messages`, J)).json;
check(omsgs?.[0]?.author?.official && /never ask/.test(omsgs[0].content), "the message is marked official");
r = await call("POST", `/channels/${odm?.id}/messages`, J, { content: "can I reply?" }); check(r.status === 403, "nobody can reply to the official account");
const oid = odm?.recipients.find((u) => u.official).id;
r = await call("POST", "/users/@me/channels", J, { recipient_ids: [oid] }); check(r.status === 403, "or start a DM with it");
r = await call("PUT", `/users/@me/relationships/${oid}`, J, { type: 1 }); check(r.status === 403, "or friend it");
const oname = odm?.recipients.find((u) => u.official).username;
r = await call("POST", "/auth/login", null, { login: oname, password: "!" }); check(r.status === 400, "nobody can log in as it");
r = await call("POST", "/auth/register", null, { username: "phoenix_official", email: `fake_${tag}@example.com`, password: "correct horse battery" }); check(r.status === 409, "look-alike usernames are reserved");
r = await call("POST", "/staff/official/messages", O, { everyone: true, content: "Maintenance tonight at 10pm." }); check(r.status === 200 && r.json.recipients >= 4, "owner can message everyone: " + r.json?.recipients);
await new Promise((res) => setTimeout(res, 1500));
r = await call("GET", "/staff/official", O); check(r.json.account?.official && r.json.history.length >= 2 && r.json.history[0].everyone && r.json.history[0].delivered >= 4, "history shows what was sent");
r = await call("GET", "/staff/audit?action=official_message", O); check(r.status === 200, "official messages are audited");
console.log(fails ? `${fails} failed` : "all passed"); process.exit(fails ? 1 : 0);
