// End-to-end check of a running API + gateway.
// Usage: node scripts/smoke-test.mjs [http://localhost:8080]
// Needs Node 22+ (built-in fetch and WebSocket). Creates throwaway users.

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

const health = await call("GET", "/health");
check(health.status === "ok", "API is healthy");

const a = await call("POST", "/auth/register", null, { username: `alice_${tag}`, email: `alice_${tag}@example.com`, password: "correct horse battery" });
const b = await call("POST", "/auth/register", null, { username: `bob_${tag}`, email: `bob_${tag}@example.com`, password: "correct horse battery" });
check(a.token && b.token, "two accounts registered");
check(a.user.badges.some((x) => x.id === "early_phoenix"), "early accounts get the Early Phoenix badge");

const login = await call("POST", "/auth/login", null, { login: `alice_${tag}`, password: "correct horse battery" });
check(login.token, "login works");
let wrong = false;
try { await call("POST", "/auth/login", null, { login: `alice_${tag}`, password: "nope" }); } catch { wrong = true; }
check(wrong, "wrong password is rejected");

const ga = await gateway(a.token);
const gb = await gateway(b.token);
check(ga.ready.user.username === `alice_${tag}`, "gateway READY for alice");

const server = await call("POST", "/servers", a.token, { name: `Test ${tag}` });
const general = server.channels.find((c) => c.name === "general");
check(general && server.channels.length === 4, "new server has starter channels");
await ga.next("SERVER_CREATE", (d) => d.id === server.id);
check(true, "creator gets SERVER_CREATE");

const invite = await call("POST", `/channels/${general.id}/invites`, a.token, { max_uses: 5 });
const preview = await call("GET", `/invites/${invite.code}`);
check(preview.server.id === server.id, "invite preview works without login");
await call("POST", `/invites/${invite.code}`, b.token);
await gb.next("SERVER_CREATE", (d) => d.id === server.id);
await ga.next("MEMBER_ADD", (d) => d.user.username === `bob_${tag}`);
check(true, "joining by invite notifies both sides");

const msg = await call("POST", `/channels/${general.id}/messages`, b.token, { content: "Hello **Phoenix**!", nonce: "n1" });
const got = await ga.next("MESSAGE_CREATE", (d) => d.id === msg.id);
check(got.content === "Hello **Phoenix**!" && got.author.username === `bob_${tag}`, "messages arrive in real time");

const reply = await call("POST", `/channels/${general.id}/messages`, a.token, { content: "Welcome!", reply_to_id: msg.id });
check(reply.reply_to_id === msg.id, "replies link to the original");

await call("PUT", `/channels/${general.id}/messages/${msg.id}/reactions/${encodeURIComponent("🔥")}/@me`, a.token);
const r = await gb.next("REACTION_ADD", (d) => d.message_id === msg.id);
check(r.emoji === "🔥", "reactions broadcast");

await call("PATCH", `/channels/${general.id}/messages/${msg.id}`, b.token, { content: "Hello again" });
const upd = await ga.next("MESSAGE_UPDATE", (d) => d.id === msg.id);
check(upd.content === "Hello again" && upd.edited_at, "edits broadcast");

let forbidden = false;
try { await call("PATCH", `/channels/${general.id}/messages/${msg.id}`, a.token, { content: "hijack" }); } catch { forbidden = true; }
check(forbidden, "can't edit someone else's message");

await call("POST", `/channels/${general.id}/typing`, b.token);
await ga.next("TYPING_START", (d) => d.channel_id === general.id);
check(true, "typing indicator broadcast");

const history = await call("GET", `/channels/${general.id}/messages?limit=10`, b.token);
check(history.length === 2 && history[0].reactions[0]?.count === 1, "history with reactions");

// Hidden channel: only people with the Mods role can see it.
const mods = await call("POST", `/servers/${server.id}/roles`, a.token, { name: "Mods", color: 0xff6a00 });
const secret = await call("POST", `/servers/${server.id}/channels`, a.token, { name: "mod chat", type: 0 });
check(secret.name === "mod-chat", "text channel names are normalized");
await call("PUT", `/channels/${secret.id}/permissions/${server.id}`, a.token, { type: 0, deny: String(1 << 10) });
await call("PUT", `/channels/${secret.id}/permissions/${mods.id}`, a.token, { type: 0, allow: String(1 << 10) });
let hidden = false;
try { await call("GET", `/channels/${secret.id}/messages`, b.token); } catch { hidden = true; }
check(hidden, "private channel hidden from regular members");
await call("PUT", `/servers/${server.id}/members/${b.user.id}/roles/${mods.id}`, a.token);
const visible = await call("GET", `/channels/${secret.id}/messages`, b.token);
check(Array.isArray(visible), "role grants access to private channel");

// Friends and DMs
await call("POST", "/users/@me/relationships", a.token, { username: `bob_${tag}` });
const incoming = await gb.next("RELATIONSHIP_ADD", (d) => d.type === 3);
check(incoming.user.username === `alice_${tag}`, "friend request arrives");
await call("PUT", `/users/@me/relationships/${a.user.id}`, b.token, { type: 1 });
await ga.next("RELATIONSHIP_ADD", (d) => d.type === 1);
check(true, "friend request accepted");

const dm = await call("POST", "/users/@me/channels", a.token, { recipient_ids: [b.user.id] });
const dm2 = await call("POST", "/users/@me/channels", b.token, { recipient_ids: [a.user.id] });
check(dm.id === dm2.id, "opening a DM twice reuses it");
await call("POST", `/channels/${dm.id}/messages`, a.token, { content: "psst" });
const dmMsg = await gb.next("MESSAGE_CREATE", (d) => d.channel_id === dm.id);
check(dmMsg.content === "psst", "DMs arrive in real time");

await call("PUT", `/users/@me/relationships/${a.user.id}`, b.token, { type: 2 });
let blocked = false;
try { await call("POST", `/channels/${dm.id}/messages`, a.token, { content: "hello?" }); } catch { blocked = true; }
check(blocked, "blocked users can't DM");

// File uploads
const png = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAIAAAADCAYAAAC56t6BAAAAEUlEQVR4nGP8z8DwnwEJMCEJAA5KAQXcEHCyAAAAAElFTkSuQmCC", "base64");
async function upload(token, channelId, bytes, name, type) {
  const form = new FormData();
  form.append("file", new Blob([bytes], { type }), name);
  form.append("description", "a tiny test image");
  const res = await fetch(`${API}/channels/${channelId}/attachments`, { method: "POST", headers: { authorization: `Bearer ${token}` }, body: form });
  const json = await res.json();
  if (!res.ok) throw new Error(`upload -> ${res.status} ${JSON.stringify(json)}`);
  return json;
}
const att = await upload(a.token, general.id, png, "../../tiny.png", "image/png");
check(att.filename === "tiny.png" && att.content_type === "image/png" && att.width === 2 && att.height === 3, "upload detects type and size, strips paths");
const withFile = await call("POST", `/channels/${general.id}/messages`, a.token, { content: "", attachment_ids: [att.id] });
const gotFile = await gb.next("MESSAGE_CREATE", (d) => d.id === withFile.id);
check(gotFile.attachments?.[0]?.id === att.id, "message with only a file arrives in real time");
const fileRes = await fetch(BASE + gotFile.attachments[0].url);
check(fileRes.ok && fileRes.headers.get("content-type") === "image/png" && (await fileRes.arrayBuffer()).byteLength === png.length, "signed file URL serves the image");
const forged = await fetch(BASE + gotFile.attachments[0].url.replace(/sig=[0-9a-f]+/, "sig=" + "0".repeat(32)));
check(forged.status === 404, "forged file URL is refused");
const html = await upload(a.token, general.id, Buffer.from("<html><script>alert(1)</script></html>"), "evil.html", "text/html");
const htmlMsg = await call("POST", `/channels/${general.id}/messages`, a.token, { content: "file", attachment_ids: [html.id] });
const htmlRes = await fetch(BASE + htmlMsg.attachments[0].url);
check(htmlRes.headers.get("content-type") === "application/octet-stream" && htmlRes.headers.get("content-disposition").startsWith("attachment"), "HTML uploads are served as downloads, never as pages");
const stolen = await upload(a.token, general.id, png, "x.png", "image/png");
let reuse = false;
try { await call("POST", `/channels/${general.id}/messages`, b.token, { content: "mine now", attachment_ids: [stolen.id] }); } catch { reuse = true; }
check(reuse, "can't attach someone else's upload");
await call("DELETE", `/channels/${general.id}/messages/${withFile.id}`, a.token);
check((await fetch(BASE + gotFile.attachments[0].url)).status === 404, "deleting a message deletes its files");

// Link previews never reach private addresses
const internal = await call("POST", `/channels/${general.id}/messages`, a.token, { content: "http://127.0.0.1:8080/api/v1/health" });
await new Promise((r) => setTimeout(r, 1500));
const after = await call("GET", `/channels/${general.id}/messages/${internal.id}`, a.token);
check(after.embeds.length === 0, "link previews skip private addresses");

await call("DELETE", `/servers/${server.id}/members/@me`, b.token);
await gb.next("SERVER_DELETE", (d) => d.id === server.id);
check(true, "leaving a server works");

ga.ws.close();
gb.ws.close();
console.log(failures ? `\n${failures} check(s) failed` : "\nAll checks passed");
process.exit(failures ? 1 : 0);
