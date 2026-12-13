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
const chat = history.filter((m) => m.type === 0);
check(chat.length === 2 && chat[0].reactions[0]?.count === 1 && history.some((m) => m.type === 7 && m.author.id === b.user.id), "history with reactions and Bob's join message");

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

// Moderation: timeouts, AutoMod, audit log, bans
async function expectFail(p) { try { await p; return false; } catch { return true; } }
await call("PUT", `/servers/${server.id}/members/${b.user.id}/timeout`, a.token, { seconds: 60 });
const timedOut = await gb.next("MEMBER_UPDATE", (d) => d.user.id === b.user.id && d.communication_disabled_until);
check(!!timedOut, "timeouts reach members in real time");
check(await expectFail(call("POST", `/channels/${general.id}/messages`, b.token, { content: "let me talk" })), "timed-out members can't send messages");
check((await call("GET", `/channels/${general.id}/messages?limit=1`, b.token)).length === 1, "timed-out members can still read");
check(await expectFail(call("PUT", `/servers/${server.id}/members/${a.user.id}/timeout`, b.token, { seconds: 60 })), "members can't time out the owner");
await call("PUT", `/servers/${server.id}/members/${b.user.id}/timeout`, a.token, { seconds: 0 });
await call("POST", `/channels/${general.id}/messages`, b.token, { content: "back again" });
check(true, "removing a timeout lets them talk again");
const rule = await call("POST", `/servers/${server.id}/automod/rules`, a.token, {
  name: "No bad words", kind: "keyword", config: { keywords: ["frobnicate"] }, actions: { block: true, alert: true },
});
check(rule.kind === "keyword", "AutoMod rule created");
await call("PATCH", `/servers/${server.id}`, a.token, { alert_channel_id: general.id });
let blockedMsg = "";
try { await call("POST", `/channels/${general.id}/messages`, b.token, { content: "please FROBNICATE this" }); } catch (e) { blockedMsg = e.message; }
check(blockedMsg.includes("AutoMod"), "AutoMod blocks a matching message");
const alertMsg = await gb.next("MESSAGE_CREATE", (d) => d.type === 24);
check(alertMsg.content.includes("FROBNICATE"), "AutoMod posts an alert for moderators");
await call("POST", `/channels/${general.id}/messages`, a.token, { content: "owners can frobnicate" });
check(true, "people with Manage Server skip AutoMod");
const bulk = [];
for (let i = 0; i < 3; i++) bulk.push((await call("POST", `/channels/${general.id}/messages`, b.token, { content: `spam ${i}` })).id);
const del = await call("POST", `/channels/${general.id}/messages/bulk-delete`, a.token, { messages: bulk });
check(del.deleted === 3, "bulk delete removes messages");
const bulkEv = await gb.next("MESSAGE_DELETE_BULK", (d) => d.ids.length === 3);
check(!!bulkEv, "bulk delete reaches clients");
const log = await call("GET", `/servers/${server.id}/audit-log`, a.token);
const actions = log.entries.map((e) => e.action);
check(["member_timeout", "member_timeout_remove", "automod_rule_create", "automod_block", "message_bulk_delete"].every((x) => actions.includes(x)), "audit log records moderation actions");
check(await expectFail(call("GET", `/servers/${server.id}/audit-log`, b.token)), "members can't read the audit log");
const c = await call("POST", "/auth/register", null, { username: `carol_${tag}`, email: `carol_${tag}@example.com`, password: "correct horse battery" });
await call("POST", `/invites/${invite.code}`, c.token);
await call("POST", `/channels/${general.id}/messages`, c.token, { content: "hi from carol" });
const res = await fetch(`${API}/servers/${server.id}/bans/${c.user.id}`, { method: "PUT", headers: { "content-type": "application/json", authorization: `Bearer ${a.token}`, "x-audit-log-reason": "spam%20bot" }, body: JSON.stringify({ delete_message_seconds: 3600 }) });
const banRes = await res.json();
// Their message and their join message.
check(res.ok && banRes.messages_deleted === 2, "ban removes the member and their recent messages");
check(await expectFail(call("POST", `/invites/${invite.code}`, c.token)), "banned users can't rejoin");
const bans = await call("GET", `/servers/${server.id}/bans`, a.token);
check(bans.some((x) => x.user_id === c.user.id && x.reason === "spam bot"), "ban list shows the reason");
await call("DELETE", `/servers/${server.id}/bans/${c.user.id}`, a.token);
await call("POST", `/invites/${invite.code}`, c.token);
check(true, "unbanned users can rejoin");
const hist = await call("GET", `/servers/${server.id}/members/${c.user.id}/moderation`, a.token);
check(hist.history.some((e) => e.action === "member_ban_add" && e.reason === "spam bot"), "a member's moderation history shows the ban");

await call("PATCH", `/servers/${server.id}`, a.token, { verification_level: 1 });
const fresh = await call("POST", "/auth/register", null, { username: `dave_${tag}`, email: `dave_${tag}@example.com`, password: "correct horse battery" });
check(await expectFail(call("POST", `/invites/${invite.code}`, fresh.token)), "verification level 1 keeps brand-new accounts out");
await call("PATCH", `/servers/${server.id}`, a.token, { verification_level: 0, pause_joins_minutes: 5 });
check(await expectFail(call("POST", `/invites/${invite.code}`, fresh.token)), "paused joins stop new members");
await call("PATCH", `/servers/${server.id}`, a.token, { pause_joins_minutes: 0 });

// Threads, forums and media channels
const starter = await call("POST", `/channels/${general.id}/messages`, a.token, { content: "Thread starter" });
const thread = await call("POST", `/channels/${general.id}/threads`, a.token, { name: "Side chat", message_id: starter.id });
check(thread.id === starter.id && thread.type === 11 && thread.thread_metadata.archived === false, "thread started from a message takes its id");
const tc = await gb.next("THREAD_CREATE", (d) => d.id === thread.id);
check(tc.parent_id === general.id, "members get THREAD_CREATE");
const inThread = await call("POST", `/channels/${thread.id}/messages`, b.token, { content: "replying in the thread" });
const tMsg = await ga.next("MESSAGE_CREATE", (d) => d.id === inThread.id);
check(tMsg.channel_id === thread.id, "thread messages arrive in real time");
const parentMsg = await call("GET", `/channels/${general.id}/messages/${starter.id}`, a.token);
check(parentMsg.thread?.message_count === 1, "the starter message shows its thread");
const priv = await call("POST", `/channels/${general.id}/threads`, a.token, { name: "Mods only", type: 12 });
check(await expectFail(call("GET", `/channels/${priv.id}/messages`, b.token)), "private threads are hidden from non-members");
await call("PUT", `/channels/${priv.id}/thread-members/${b.user.id}`, a.token);
check((await call("GET", `/channels/${priv.id}/messages`, b.token)).length === 0, "adding someone to a private thread lets them in");
await call("PATCH", `/channels/${thread.id}`, a.token, { locked: true });
check(await expectFail(call("POST", `/channels/${thread.id}/messages`, b.token, { content: "locked?" })), "locked threads only take messages from moderators");
check(await expectFail(call("PATCH", `/channels/${thread.id}`, b.token, { name: "mine" })), "only the creator or moderators can edit a thread");
await call("PATCH", `/channels/${thread.id}`, a.token, { archived: true, locked: false });
await call("POST", `/channels/${thread.id}/messages`, b.token, { content: "waking it up" });
const woke = await call("GET", `/channels/${thread.id}`, a.token);
check(woke.thread_metadata.archived === false && woke.thread_metadata.message_count === 2, "a new message unarchives a thread");
const forum = await call("POST", `/servers/${server.id}/channels`, a.token, { name: "Help", type: 15, topic: "Be kind" });
const tagged = await call("PATCH", `/channels/${forum.id}`, a.token, { available_tags: [{ id: "", name: "Question", emoji: "❓" }, { id: "", name: "Solved", moderated: true }] });
check(tagged.available_tags.length === 2, "forum tags saved");
const q = tagged.available_tags.find((t) => t.name === "Question"), solved = tagged.available_tags.find((t) => t.name === "Solved");
check(await expectFail(call("POST", `/channels/${forum.id}/messages`, b.token, { content: "hi" })), "forums only take posts");
const post = await call("POST", `/channels/${forum.id}/threads`, b.token, { name: "How do I install?", message: { content: "Asking for a friend" }, applied_tags: [q.id] });
check(post.thread_metadata.applied_tags[0] === q.id && post.thread_metadata.message_count === 1, "forum post created with a tag");
check(await expectFail(call("POST", `/channels/${forum.id}/threads`, b.token, { name: "x", message: { content: "y" }, applied_tags: [solved.id] })), "moderated tags need Manage Threads");
const listing = await call("GET", `/channels/${forum.id}/threads`, a.token);
check(listing.threads[0].id === post.id && listing.threads[0].first_message.content === "Asking for a friend", "forum listing shows posts with their first message");
check((await call("GET", `/channels/${forum.id}/threads?tag=${solved.id}`, a.token)).threads.length === 0, "forum listing filters by tag");
const media = await call("POST", `/servers/${server.id}/channels`, a.token, { name: "Gallery", type: 16 });
check(await expectFail(call("POST", `/channels/${media.id}/threads`, b.token, { name: "No pic", message: { content: "text only" } })), "media posts need a file");
const pic = await upload(b.token, media.id, png, "cat.png", "image/png");
const mpost = await call("POST", `/channels/${media.id}/threads`, b.token, { name: "My cat", message: { content: "", attachment_ids: [pic.id] } });
const mlist = await call("GET", `/channels/${media.id}/threads`, b.token);
check(mlist.threads[0].id === mpost.id && mlist.threads[0].first_message.attachments[0].id === pic.id, "media post keeps its image");
const srv2 = await call("GET", `/servers/${server.id}`, b.token);
check(srv2.threads.some((t) => t.id === post.id) && srv2.joined_threads.includes(post.id), "server payload lists active threads and the ones you joined");
await call("DELETE", `/channels/${post.id}`, a.token);
check((await call("GET", `/channels/${forum.id}/threads`, a.token)).threads.length === 0, "moderators can delete posts");

// Community: screening, welcome screen, join messages, discovery
check(await expectFail(call("PATCH", `/servers/${server.id}`, a.token, { community: true })), "community needs verification level Low");
const comm = await call("PATCH", `/servers/${server.id}`, a.token, { verification_level: 1, community: true, rules_channel_id: general.id });
check(comm.community && comm.rules_channel_id === general.id && comm.system_channel_id === general.id, "community turned on with a rules channel; join messages go to #general");
await call("PATCH", `/servers/${server.id}`, a.token, { verification_level: 0 });
check(await expectFail(call("PATCH", `/servers/${server.id}`, a.token, { screening: { enabled: true, rules: [] } })), "screening needs at least one rule");
const scr = await call("PATCH", `/servers/${server.id}`, a.token, {
  screening: { enabled: true, description: "Read these first", rules: ["Be kind", "No spam"] },
  welcome_screen: { enabled: true, description: "Glad you're here", channels: [{ channel_id: general.id, description: "Say hi", emoji: "👋" }] },
});
check(scr.screening.enabled && scr.screening.rules.length === 2 && scr.welcome_screen.channels[0].emoji === "👋", "screening rules and welcome screen saved");
const cara = await call("POST", "/auth/register", null, { username: `cara_${tag}`, email: `cara_${tag}@example.com`, password: "correct horse battery" });
const inv2 = await call("POST", `/channels/${general.id}/invites`, a.token, {});
const joinedC = await call("POST", `/invites/${inv2.code}`, cara.token);
check(joinedC.member.pending === true, "new members start pending while screening is on");
const hello = await ga.next("MESSAGE_CREATE", (d) => d.type === 7 && d.author.id === cara.user.id);
check(hello.channel_id === general.id, "a join message is posted in the system channel");
check(await expectFail(call("POST", `/channels/${general.id}/messages`, cara.token, { content: "hi before rules" })), "pending members can't talk");
await call("PUT", `/servers/${server.id}/screening/@me`, cara.token);
const upC = await ga.next("MEMBER_UPDATE", (d) => d.user.id === cara.user.id);
check(upC.pending === false, "accepting the rules clears pending");
await call("POST", `/channels/${general.id}/messages`, cara.token, { content: "hi after rules" });
check(true, "members can talk after accepting the rules");
check(await expectFail(call("PATCH", `/servers/${server.id}`, a.token, { discoverable: true })), "discovery needs a description and category");
await call("PATCH", `/servers/${server.id}`, a.token, { description: `A friendly test server ${tag}`, discovery_category: "gaming", discovery_keywords: "tests, phoenix", discoverable: true });
const found = await call("GET", `/discovery?q=${tag}`, cara.token);
check(found.servers.length === 1 && found.servers[0].id === server.id && found.servers[0].joined && found.servers[0].keywords.includes("phoenix"), "discovery search finds the server");
check((await call("GET", `/discovery?q=${tag}&category=music`, cara.token)).servers.length === 0, "discovery filters by category");
const dev = await call("POST", "/auth/register", null, { username: `dev_${tag}`, email: `dev_${tag}@example.com`, password: "correct horse battery" });
const viaDiscovery = await call("POST", `/discovery/${server.id}/join`, dev.token);
check(viaDiscovery.id === server.id && viaDiscovery.member.pending, "joining from discovery works without an invite");
await call("PATCH", `/servers/${server.id}`, a.token, { discoverable: false });
check((await call("GET", `/discovery?q=${tag}`, cara.token)).servers.length === 0, "unlisted servers leave discovery");
check(await expectFail(call("POST", `/discovery/${server.id}/join`, b.token)), "unlisted servers can't be joined from discovery");

// Scheduled events
const voiceCh = server.channels.find((x) => x.type === 2);
const inHour = new Date(Date.now() + 3600_000).toISOString();
check(await expectFail(call("POST", `/servers/${server.id}/events`, b.token, { name: "Nope", entity_type: 2, channel_id: voiceCh.id, start_at: inHour })), "creating events needs permission");
check(await expectFail(call("POST", `/servers/${server.id}/events`, a.token, { name: "Meetup", entity_type: 3, location: "Park", start_at: inHour })), "events elsewhere need an end time");
const ev = await call("POST", `/servers/${server.id}/events`, a.token, { name: "Game night", description: "Bring snacks", entity_type: 2, channel_id: voiceCh.id, start_at: inHour, recurrence: 2 });
await gb.next("SCHEDULED_EVENT_CREATE", (x) => x.id === ev.id);
check(ev.user_count === 1 && ev.creator.id === a.user.id, "event created; members get it live and the host is interested");
await call("PUT", `/servers/${server.id}/events/${ev.id}/users/@me`, b.token);
await ga.next("SCHEDULED_EVENT_USER_ADD", (x) => x.event_id === ev.id && x.user_id === b.user.id);
const evs = await call("GET", `/servers/${server.id}/events`, b.token);
check(evs[0].id === ev.id && evs[0].user_count === 2 && evs[0].me, "marking interested counts you in");
await call("PATCH", `/servers/${server.id}/events/${ev.id}`, a.token, { status: 2 });
const live = await gb.next("SCHEDULED_EVENT_UPDATE", (x) => x.id === ev.id && x.status === 2);
check(live.status === 2, "the host starts the event");
const done = await call("PATCH", `/servers/${server.id}/events/${ev.id}`, a.token, { status: 3 });
check(done.status === 1 && new Date(done.start_at) - new Date(ev.start_at) === 7 * 86400_000, "ending a weekly event schedules next week's");
const soon = await call("POST", `/servers/${server.id}/events`, a.token, { name: "Soon", entity_type: 3, location: "Online", start_at: new Date(Date.now() + 600_000).toISOString(), end_at: new Date(Date.now() + 4200_000).toISOString() });
const remind = await ga.next("SCHEDULED_EVENT_REMINDER", (x) => x.id === soon.id, 45000);
check(remind.name === "Soon", "interested people get a reminder 15 minutes before");
await call("DELETE", `/servers/${server.id}/events/${soon.id}`, a.token);
await gb.next("SCHEDULED_EVENT_DELETE", (x) => x.id === soon.id);
check(true, "deleting an event reaches members");

// Profiles and settings
const mediaForm = new FormData();
mediaForm.append("file", new Blob([png], { type: "image/png" }), "me.png");
const mediaRes = await fetch(`${API}/media`, { method: "POST", headers: { authorization: `Bearer ${b.token}` }, body: mediaForm });
const pfp = await mediaRes.json();
check(mediaRes.ok && pfp.url.startsWith("/api/v1/attachments/"), "profile pictures upload without a channel");
const textForm = new FormData();
textForm.append("file", new Blob(["hi"], { type: "text/plain" }), "a.txt");
check((await fetch(`${API}/media`, { method: "POST", headers: { authorization: `Bearer ${b.token}` }, body: textForm })).status === 400, "only images are accepted as profile media");
const meB = await call("PATCH", "/users/@me", b.token, { avatar_url: pfp.url, bio: "Hi, I'm Bob", pronouns: "they/them", accent_color: 0x3366ff });
const meUpd = await ga.next("USER_UPDATE", (u) => u.id === b.user.id && u.accent_color === 0x3366ff);
check(meB.bio === "Hi, I'm Bob" && meUpd.avatar_url === pfp.url, "profile edits reach people who can see you");
const cleared = await call("PATCH", "/users/@me", b.token, { accent_color: null });
check(cleared.accent_color === null, "accent color can be cleared");
let badUrl = false;
try { await call("PATCH", "/users/@me", b.token, { avatar_url: "https://tracker.example/x.png" }); } catch { badUrl = true; }
check(badUrl, "outside picture links are refused");
await call("PATCH", "/users/@me/settings", b.token, { theme: "light", locale: "en" });
const setEv = await gb.next("USER_SETTINGS_UPDATE", (d) => d.theme === "light");
const set2 = await call("PATCH", "/users/@me/settings", b.token, { locale: null });
check(setEv.locale === "en" && set2.theme === "light" && !("locale" in set2), "settings sync and merge across devices");
await call("PUT", `/users/@me/notes/${a.user.id}`, b.token, { note: "Runs the test server" });
const prof = await call("GET", `/users/${a.user.id}/profile?server_id=${server.id}`, b.token);
check(prof.note === "Runs the test server" && prof.mutual_servers.some((s) => s.id === server.id) && prof.member, "full profiles show notes, mutual servers, and membership");
const sess = await call("GET", "/users/@me/sessions", a.token);
check(sess.length >= 2 && sess.some((s) => s.current), "you can see your signed-in devices");
for (const other of sess.filter((s) => !s.current)) await call("DELETE", `/users/@me/sessions/${other.id}`, a.token);
check((await fetch(`${API}/users/@me`, { headers: { authorization: `Bearer ${login.token}` } })).status === 401, "signing out a device revokes its token");
let wrongPw = false;
try { await call("PATCH", "/users/@me/account", b.token, { password: "nope", username: `bobby_${tag}` }); } catch { wrongPw = true; }
const renamed = await call("PATCH", "/users/@me/account", b.token, { password: "correct horse battery", username: `bobby_${tag}` });
check(wrongPw && renamed.username === `bobby_${tag}`, "account changes need your password");

const dana = await call("POST", "/auth/register", null, { username: `dana_${tag}`, email: `dana_${tag}@example.com`, password: "correct horse battery" });
await call("PATCH", "/users/@me/settings", dana.token, { friend_requests: { everyone: false, mutual_friends: false, mutual_servers: false } });
const refused = async (fn) => { try { await fn(); return false; } catch (e) { return / 40[03] /.test(e.message); } };
check(await refused(() => call("POST", "/users/@me/relationships", a.token, { username: `dana_${tag}` })), "people can turn off friend requests");
check(await refused(() => call("POST", "/users/@me/channels", a.token, { recipient_ids: [dana.user.id] })), "strangers with no shared server can't DM you");
check(await refused(() => call("DELETE", "/users/@me", dana.token, { password: "wrong" })), "deleting your account needs your password");
check(await refused(() => call("PATCH", `/servers/${server.id}`, a.token, { icon_url: "https://example.com/x.png" })), "server icons must be uploaded here first");
await call("DELETE", "/users/@me", dana.token, { password: "correct horse battery" });
check((await fetch(`${API}/users/@me`, { headers: { authorization: `Bearer ${dana.token}` } })).status === 401, "deleting your account signs you out everywhere");
// Mentions, unread state, pins, and search
const ping = await call("POST", `/channels/${general.id}/messages`, a.token, { content: `hey <@${b.user.id}> look at this https://example.com/x` });
const pingEv = await gb.next("MESSAGE_CREATE", (m) => m.id === ping.id);
check(pingEv.mentions.includes(b.user.id) && !pingEv.mention_everyone, "mentions are parsed when you send");
await new Promise((r) => setTimeout(r, 300));
const ready2 = await call("GET", "/users/@me", b.token).then(() => gateway(b.token));
const rs = ready2.ready.read_states.find((x) => x.channel_id === general.id);
check(rs && rs.mention_count >= 1, "mentioned people get a mention badge");
ready2.ws.close();
await call("POST", `/channels/${general.id}/messages/${ping.id}/ack`, b.token);
const ackEv = await gb.next("MESSAGE_ACK", (x) => x.channel_id === general.id);
check(ackEv.message_id === ping.id, "reading a channel clears it on all your devices");
const ready3 = await gateway(b.token);
check(ready3.ready.read_states.find((x) => x.channel_id === general.id).mention_count === 0, "the mention badge clears once read");
ready3.ws.close();
const everyoneMsg = await call("POST", `/channels/${general.id}/messages`, b.token, { content: "@everyone hello" });
check(everyoneMsg.mention_everyone === false, "@everyone needs permission");
await call("PUT", `/channels/${general.id}/pins/${ping.id}`, a.token);
const pinUpd = await gb.next("MESSAGE_UPDATE", (m) => m.id === ping.id && m.pinned);
const pinSys = await gb.next("MESSAGE_CREATE", (m) => m.type === 6 && m.reply_to_id === ping.id);
check(pinUpd.pinned && pinSys, "pinning a message tells everyone");
let pinDenied = false;
try { await call("PUT", `/channels/${general.id}/pins/${everyoneMsg.id}`, b.token); } catch { pinDenied = true; }
check(pinDenied, "pinning needs Manage Messages");
const pinList = await call("GET", `/channels/${general.id}/pins`, b.token);
check(pinList.length === 1 && pinList[0].id === ping.id, "pinned messages list");
const foundWords = await call("GET", `/servers/${server.id}/messages/search?q=look`, b.token);
check(foundWords.total >= 1 && foundWords.messages.some((m) => m.id === ping.id), "search finds messages by words");
const foundLinks = await call("GET", `/servers/${server.id}/messages/search?has=link&author_id=${a.user.id}`, b.token);
check(foundLinks.messages.every((m) => m.author.id === a.user.id) && foundLinks.messages.some((m) => m.id === ping.id), "search filters by author and links");
const foundMention = await call("GET", `/servers/${server.id}/messages/search?mentions=${b.user.id}`, b.token);
check(foundMention.messages.some((m) => m.id === ping.id), "search finds mentions of you");
await call("DELETE", `/channels/${general.id}/pins/${ping.id}`, a.token);
check((await call("GET", `/channels/${general.id}/pins`, b.token)).length === 0, "unpinning works");

// Mentions inbox, polls, forwarding, and custom emoji
const inbox = await call("GET", "/users/@me/mentions", b.token);
check(inbox.some((m) => m.id === ping.id), "the mentions inbox lists messages that mention you");
const pollMsg = await call("POST", `/channels/${general.id}/messages`, a.token, { poll: { question: "Pizza or tacos?", answers: [{ text: "Pizza" }, { text: "Tacos", emoji: "🌮" }], duration: 1 } });
check(pollMsg.poll && pollMsg.poll.answers.length === 2 && pollMsg.poll.total === 0, "a message can carry a poll");
check(await refused(() => call("POST", `/channels/${general.id}/messages`, a.token, { poll: { question: "One?", answers: [{ text: "Only" }] } })), "a poll needs at least two answers");
await call("PUT", `/channels/${general.id}/polls/${pollMsg.id}/answers/@me`, b.token, { answer_ids: [2] });
const voteEv = await ga.next("MESSAGE_POLL_VOTE", (d) => d.message_id === pollMsg.id);
check(voteEv.total === 1 && voteEv.counts.find((c) => c.id === 2).count === 1, "votes reach everyone in the channel");
check(await refused(() => call("PUT", `/channels/${general.id}/polls/${pollMsg.id}/answers/@me`, b.token, { answer_ids: [1, 2] })), "single-choice polls take one answer");
check(await refused(() => call("POST", `/channels/${general.id}/polls/${pollMsg.id}/expire`, b.token)), "only the author or moderators can end a poll");
await call("POST", `/channels/${general.id}/polls/${pollMsg.id}/expire`, a.token);
check(await refused(() => call("PUT", `/channels/${general.id}/polls/${pollMsg.id}/answers/@me`, b.token, { answer_ids: [1] })), "ended polls don't take votes");
const reloaded = (await call("GET", `/channels/${general.id}/messages?limit=5`, b.token)).find((m) => m.id === pollMsg.id);
check(reloaded.poll.answers.find((x) => x.id === 2).me === true, "you can see which answer you picked");
const fwdTo = await call("POST", `/servers/${server.id}/channels`, a.token, { name: "forwards", type: 0 });
const fwd = await call("POST", `/channels/${fwdTo.id}/messages`, a.token, { forward: { channel_id: general.id, message_id: ping.id } });
check(fwd.forwarded && fwd.forwarded.content === ping.content && fwd.forwarded.message_id === ping.id, "messages can be forwarded");
const outsider = await call("POST", "/auth/register", null, { username: `eve_${tag}`, email: `eve_${tag}@example.com`, password: "correct horse battery" });
const eveHome = await call("POST", "/servers", outsider.token, { name: `Eve ${tag}` });
const sneaky = await call("POST", `/channels/${eveHome.channels.find((c) => c.type === 0).id}/messages`, outsider.token, { forward: { channel_id: general.id, message_id: ping.id } }).then(() => "sent", (e) => e.message);
check(/ 404 /.test(sneaky), "you can't forward what you can't read");
const emojiForm = new FormData();
emojiForm.append("file", new Blob([png], { type: "image/png" }), "blob.png");
const emojiImg = await (await fetch(`${API}/media`, { method: "POST", headers: { authorization: `Bearer ${a.token}` }, body: emojiForm })).json();
check(await refused(() => call("POST", `/servers/${server.id}/emojis`, b.token, { name: "blob", url: emojiImg.url })), "adding emoji needs Manage Expressions");
const emo = await call("POST", `/servers/${server.id}/emojis`, a.token, { name: "blob wave", url: emojiImg.url });
const emoEv = await gb.next("SERVER_EMOJIS_UPDATE", (d) => d.server_id === server.id);
check(emo.name === "blob_wave" && emoEv.emojis.some((e) => e.id === emo.id), "servers can add custom emoji");
check(await refused(() => call("POST", `/servers/${server.id}/emojis`, a.token, { name: "blob_wave", url: emojiImg.url })), "emoji names are unique in a server");
const emoRes = await fetch(`${API}/emojis/${emo.id}`, { redirect: "manual" });
check(emoRes.status === 302 && emoRes.headers.get("location") === emojiImg.url, "custom emoji images load anywhere");
await call("PUT", `/channels/${general.id}/messages/${ping.id}/reactions/${encodeURIComponent(`blob_wave:${emo.id}`)}/@me`, b.token);
check(true, "people can react with custom emoji");
check(await refused(() => call("PUT", `/channels/${general.id}/messages/${ping.id}/reactions/${encodeURIComponent("fake:123")}/@me`, b.token)), "made-up custom emoji are refused");
await call("DELETE", `/servers/${server.id}/emojis/${emo.id}`, a.token);
check((await call("GET", `/servers/${server.id}/emojis`, b.token)).length === 0, "custom emoji can be removed");

// Voice messages and transcripts
function wav(seconds = 1, rate = 8000) {
  const n = seconds * rate, buf = Buffer.alloc(44 + n * 2);
  buf.write("RIFF", 0); buf.writeUInt32LE(36 + n * 2, 4); buf.write("WAVEfmt ", 8);
  buf.writeUInt32LE(16, 16); buf.writeUInt16LE(1, 20); buf.writeUInt16LE(1, 22); buf.writeUInt32LE(rate, 24);
  buf.writeUInt32LE(rate * 2, 28); buf.writeUInt16LE(2, 32); buf.writeUInt16LE(16, 34); buf.write("data", 36); buf.writeUInt32LE(n * 2, 40);
  for (let i = 0; i < n; i++) buf.writeInt16LE(Math.round(Math.sin((i / rate) * 2 * Math.PI * 440) * 8000), 44 + i * 2);
  return buf;
}
async function uploadVoice(token, channelId, fields = { duration_secs: "1.0", waveform: Buffer.from([10, 200, 90, 30]).toString("base64") }) {
  const f = new FormData();
  for (const [k, v] of Object.entries(fields)) f.append(k, v);
  f.append("file", new Blob([wav()], { type: "audio/wav" }), "voice-message.wav");
  const r = await fetch(`${API}/channels/${channelId}/attachments`, { method: "POST", headers: { authorization: `Bearer ${token}` }, body: f });
  return r.json();
}
const vAtt = await uploadVoice(a.token, general.id);
check(vAtt.duration_secs === 1 && vAtt.waveform && vAtt.content_type.startsWith("audio/"), "voice recordings keep their length and waveform");
check(await refused(() => call("POST", `/channels/${general.id}/messages`, a.token, { content: "hi", attachment_ids: [vAtt.id], flags: 8192 })), "a voice message can't have text");
const noLen = await uploadVoice(a.token, general.id, {});
check(await refused(() => call("POST", `/channels/${general.id}/messages`, a.token, { attachment_ids: [noLen.id], flags: 8192 })), "a voice message needs its length");
const vMsg = await call("POST", `/channels/${general.id}/messages`, a.token, { attachment_ids: [vAtt.id], flags: 8192 });
check(vMsg.flags === 8192 && vMsg.attachments[0].duration_secs === 1, "voice messages can be sent");
check(await refused(() => call("PATCH", `/channels/${general.id}/messages/${vMsg.id}`, a.token, { content: "edited" })), "voice messages can't be edited");
if (ga.ready.transcription?.enabled) {
  const done = await gb.next("MESSAGE_UPDATE", (m) => m.id === vMsg.id && m.attachments?.[0]?.transcript_status === "done", 30000);
  check(done.attachments[0].transcript.length > 0, "voice messages are transcribed");
  const fresh = (await call("GET", `/channels/${general.id}/messages?limit=10`, b.token)).find((m) => m.id === vMsg.id);
  check(fresh.attachments[0].transcript === done.attachments[0].transcript, "transcripts are saved");
  check(await refused(() => fetch(`${API}/channels/${general.id}/voice/captions`, { method: "POST", headers: { authorization: `Bearer ${a.token}` }, body: new FormData() }).then(async (r) => { if (!r.ok) throw new Error(` ${r.status} `); })), "live captions need you in the voice channel");
} else {
  check(await refused(() => call("POST", `/channels/${general.id}/messages/${vMsg.id}/transcribe`, a.token)), "transcription says when it isn't set up");
}

// Stickers, the soundboard, and webhooks
{
async function uploadMedia(token, bytes, name, type, query = "", extra = {}) {
  const form = new FormData();
  for (const [k, v] of Object.entries(extra)) form.append(k, v);
  form.append("file", new Blob([bytes], { type }), name);
  const res = await fetch(`${API}/media${query}`, { method: "POST", headers: { authorization: `Bearer ${token}` }, body: form });
  const json = await res.json().catch(() => null);
  if (!res.ok) throw new Error(`media -> ${res.status} ${JSON.stringify(json)}`);
  return json;
}
const stickerImg = await uploadMedia(a.token, png, "wave.png", "image/png");
check(await refused(() => call("POST", `/servers/${server.id}/stickers`, b.token, { name: "wave", url: stickerImg.url })), "adding stickers needs Manage Expressions");
const sticker = await call("POST", `/servers/${server.id}/stickers`, a.token, { name: "wave", url: stickerImg.url, tags: "👋", description: "Hello!" });
check(sticker.format_type === 1 && sticker.name === "wave", "stickers can be added");
const stUpd = await gb.next("SERVER_STICKERS_UPDATE", (d) => d.server_id === server.id);
check(stUpd.stickers.some((x) => x.id === sticker.id), "everyone hears about new stickers");
const stRes = await fetch(`${API}/stickers/${sticker.id}`, { redirect: "manual" });
check(stRes.status === 302, "sticker images are public");
const stMsg = await call("POST", `/channels/${general.id}/messages`, b.token, { sticker_ids: [sticker.id] });
check(stMsg.sticker_items?.[0]?.id === sticker.id && stMsg.sticker_items[0].url.includes(sticker.id), "stickers can be sent");
check(await refused(() => call("POST", `/channels/${general.id}/messages`, b.token, { sticker_ids: [sticker.id, sticker.id] })), "one sticker per message");
const stranger = await call("POST", "/auth/register", null, { username: `sam_${tag}`, email: `sam_${tag}@example.com`, password: "correct horse battery" });
const samHome = await call("POST", "/servers", stranger.token, { name: `Sam ${tag}` });
check(await refused(() => call("POST", `/channels/${samHome.channels.find((c) => c.type === 0).id}/messages`, stranger.token, { sticker_ids: [sticker.id] })), "you can only send stickers from servers you're in");
await call("PATCH", `/servers/${server.id}/stickers/${sticker.id}`, a.token, { name: "big wave" });
check((await call("GET", `/servers/${server.id}/stickers`, b.token))[0].name === "big wave", "stickers can be renamed");

// Soundboard
const wav = (() => {
  const samples = 800, data = Buffer.alloc(samples * 2);
  const h = Buffer.alloc(44);
  h.write("RIFF", 0); h.writeUInt32LE(36 + data.length, 4); h.write("WAVE", 8); h.write("fmt ", 12);
  h.writeUInt32LE(16, 16); h.writeUInt16LE(1, 20); h.writeUInt16LE(1, 22); h.writeUInt32LE(8000, 24);
  h.writeUInt32LE(16000, 28); h.writeUInt16LE(2, 32); h.writeUInt16LE(16, 34); h.write("data", 36); h.writeUInt32LE(data.length, 40);
  return Buffer.concat([h, data]);
})();
check(await refused(() => uploadMedia(a.token, png, "x.png", "image/png", "?kind=sound")), "sound uploads must be audio");
const clip = await uploadMedia(a.token, wav, "honk.wav", "audio/wav", "?kind=sound", { duration_secs: "0.1" });
const longClip = await uploadMedia(a.token, wav, "long.wav", "audio/wav", "?kind=sound", { duration_secs: "9" });
check(await refused(() => call("POST", `/servers/${server.id}/soundboard-sounds`, a.token, { name: "long", url: longClip.url })), "sounds can be up to 5 seconds");
const sound = await call("POST", `/servers/${server.id}/soundboard-sounds`, a.token, { name: "honk", emoji: "📯", volume: 0.5, url: clip.url });
check(sound.name === "honk" && sound.volume === 0.5, "soundboard sounds can be added");
const sndUpd = await gb.next("SOUNDBOARD_SOUNDS_UPDATE", (d) => d.server_id === server.id);
check(sndUpd.sounds.length === 1 && gb.ready.servers !== undefined, "everyone hears about new sounds");
const defaults = await call("GET", "/soundboard-default-sounds", a.token);
check(defaults.length >= 8 && defaults[0].sound_id.startsWith("default:"), "Phoenix has built-in sounds");
check(await refused(() => call("POST", `/channels/${voiceCh.id}/send-soundboard-sound`, a.token, { sound_id: sound.sound_id })), "the soundboard needs you in the call");
ga.ws.send(JSON.stringify({ op: "voice_state_update", d: { channel_id: voiceCh.id } }));
gb.ws.send(JSON.stringify({ op: "voice_state_update", d: { channel_id: voiceCh.id } }));
await gb.next("VOICE_STATE_UPDATE", (d) => d.user_id === a.user.id && d.channel_id === voiceCh.id);
await ga.next("VOICE_STATE_UPDATE", (d) => d.user_id === b.user.id && d.channel_id === voiceCh.id);
await call("POST", `/channels/${voiceCh.id}/send-soundboard-sound`, a.token, { sound_id: sound.sound_id });
const fx = await gb.next("VOICE_CHANNEL_EFFECT_SEND", (d) => d.channel_id === voiceCh.id);
check(fx.sound_id === sound.sound_id && fx.user_id === a.user.id && fx.emoji === "📯" && fx.sound_volume === 0.5, "playing a sound reaches everyone in the call");
check(await refused(() => call("POST", `/channels/${voiceCh.id}/send-soundboard-sound`, a.token, { sound_id: "default:chime" })), "sounds are rate limited");
await call("POST", `/channels/${voiceCh.id}/send-soundboard-sound`, b.token, { sound_id: "default:chime", entrance: true });
check((await ga.next("VOICE_CHANNEL_EFFECT_SEND", (d) => d.user_id === b.user.id)).entrance === true, "built-in sounds and entrance sounds play");
gb.ws.send(JSON.stringify({ op: "voice_state_update", d: { channel_id: voiceCh.id, self_mute: true } }));
await ga.next("VOICE_STATE_UPDATE", (d) => d.user_id === b.user.id && d.self_mute);
await new Promise((r) => setTimeout(r, 1600));
check(await refused(() => call("POST", `/channels/${voiceCh.id}/send-soundboard-sound`, b.token, { sound_id: "default:pop" })), "muted people can't play sounds");
ga.ws.send(JSON.stringify({ op: "voice_state_update", d: { channel_id: null } }));
gb.ws.send(JSON.stringify({ op: "voice_state_update", d: { channel_id: null } }));
const soundFile = await fetch(`${API}/soundboard-sounds/${sound.sound_id}`, { redirect: "manual" });
check(soundFile.status === 302, "sound files are public for the call to play");

// Webhooks
check(await refused(() => call("POST", `/channels/${general.id}/webhooks`, b.token, { name: "Nope" })), "webhooks need Manage Webhooks");
const hook = await call("POST", `/channels/${general.id}/webhooks`, a.token, { name: "Builds" });
check(hook.token && hook.url === `/api/v1/webhooks/${hook.id}/${hook.token}`, "webhooks can be created");
const execRes = await fetch(`${BASE}${hook.url}?wait=true`, {
  method: "POST",
  headers: { "content-type": "application/json" },
  body: JSON.stringify({ content: "Deploy finished", username: "CI Bot", embeds: [{ title: "Build #42", description: "All **green**", color: 3066993, fields: [{ name: "Branch", value: "main", inline: true }], footer: { text: "Phoenix CI" } }] }),
});
const hookMsg = await execRes.json();
check(execRes.ok && hookMsg.webhook_id === hook.id && hookMsg.author.username === "CI Bot" && hookMsg.author.bot === true, "webhooks post with their own name, marked as an app");
check(hookMsg.embeds[0].type === "rich" && hookMsg.embeds[0].fields[0].name === "Branch" && hookMsg.embeds[0].color === "#2ecc71", "webhooks can post Discord-style embeds");
const seen = await gb.next("MESSAGE_CREATE", (m) => m.id === hookMsg.id);
check(seen.author.username === "CI Bot", "webhook posts arrive in real time");
const bad = await fetch(`${API}/webhooks/${hook.id}/wrong`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ content: "hi" }) });
check(bad.status === 404, "a wrong webhook token is refused");
const quiet = await fetch(`${BASE}${hook.url}`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ content: "no wait" }) });
check(quiet.status === 204, "without ?wait the webhook answers 204 like Discord");
const reset = await call("PATCH", `/webhooks/${hook.id}`, a.token, { reset_token: true, name: "Deploys" });
check(reset.token !== hook.token && reset.name === "Deploys", "webhook URLs can be reset");
const old = await fetch(`${BASE}${hook.url}`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ content: "old" }) });
check(old.status === 404, "the old URL stops working");
check((await call("GET", `/servers/${server.id}/webhooks`, a.token)).length === 1, "server settings list webhooks");
await call("DELETE", `/webhooks/${hook.id}`, a.token);
check((await call("GET", `/channels/${general.id}/webhooks`, a.token)).length === 0, "webhooks can be deleted");
const history = await call("GET", `/channels/${general.id}/messages?limit=20`, b.token);
check(history.some((m) => m.id === hookMsg.id && m.author.username === "CI Bot"), "webhook posts stay after the webhook is deleted");
}


// ---------- Round 2: super reactions, profiles, onboarding, following ----------
{
const fail = async (p) => { try { await p; return null; } catch (e) { return String(e.message); } };
// Super reactions
const target = await call("POST", `/channels/${general.id}/messages`, a.token, { content: "react to me" });
await call("PUT", `/channels/${general.id}/messages/${target.id}/reactions/${encodeURIComponent("🔥")}/@me?type=1`, b.token);
const burst = await ga.next("REACTION_ADD", (d) => d.message_id === target.id);
check(burst.burst === true, "super reactions arrive marked as burst");
await call("PUT", `/channels/${general.id}/messages/${target.id}/reactions/${encodeURIComponent("🔥")}/@me`, a.token);
let got = await call("GET", `/channels/${general.id}/messages/${target.id}`, b.token);
let fire = got.reactions.find((r) => r.emoji === "🔥");
check(fire && fire.count === 1 && fire.burst_count === 1 && fire.me_burst === true && fire.me === false, "normal and super reactions are counted separately");
await call("DELETE", `/channels/${general.id}/messages/${target.id}/reactions/${encodeURIComponent("🔥")}/@me?type=1`, b.token);
got = await call("GET", `/channels/${general.id}/messages/${target.id}`, b.token);
fire = got.reactions.find((r) => r.emoji === "🔥");
check(fire && fire.burst_count === 0 && fire.count === 1, "super reactions can be removed on their own");

// Per-server profiles and cosmetics
const sp = await call("PATCH", `/servers/${server.id}/members/@me`, b.token, { bio: "Here for the memes", pronouns: "they/them" });
check(sp.bio === "Here for the memes" && sp.pronouns === "they/them", "per-server bio and pronouns save");
check(!!(await fail(call("PATCH", `/servers/${server.id}/members/@me`, b.token, { avatar_url: "https://evil.example/x.png" }))), "per-server avatars must be uploads");
const cos = await call("PATCH", "/users/@me", b.token, { avatar_decoration: "phoenix_wings", profile_effect: "embers", nameplate: "lava", theme_primary: 0x221133, theme_accent: 0xff6a00 });
check(cos.avatar_decoration === "phoenix_wings" && cos.profile_effect === "embers" && cos.nameplate === "lava" && cos.theme_accent === 0xff6a00, "cosmetics and profile theme save");
check(!!(await fail(call("PATCH", "/users/@me", b.token, { avatar_decoration: "nope" }))), "unknown cosmetics are refused");
const members = await call("GET", `/servers/${server.id}/members`, a.token);
const bm = members.find((m) => m.user.id === b.user.id);
check(bm.bio === "Here for the memes" && bm.user.nameplate === "lava", "the member list carries server profiles and nameplates");
const cleared = await call("PATCH", "/users/@me", b.token, { profile_effect: null });
check(cleared.profile_effect === null && cleared.nameplate === "lava", "a cosmetic can be taken off on its own");

// Onboarding with requirements
const gamers = await call("POST", `/servers/${server.id}/roles`, a.token, { name: "Gamers" });
const modsRole = await call("POST", `/servers/${server.id}/roles`, a.token, { name: "Helpers", permissions: String(1 << 13) });
check(!!(await fail(call("PUT", `/servers/${server.id}/onboarding`, a.token, { enabled: true, prompts: [{ title: "x", options: [{ title: "y", role_ids: [modsRole.id] }] }] }))), "onboarding can't hand out moderator roles");
check(!!(await fail(call("PUT", `/servers/${server.id}/onboarding`, b.token, { enabled: true, prompts: [] }))), "only managers can change onboarding");
const ob = await call("PUT", `/servers/${server.id}/onboarding`, a.token, {
  enabled: true,
  requirements: { account_age_days: 3, require_avatar: false, require_2fa: false },
  default_channel_id: general.id,
  prompts: [{ title: "What do you play?", required: true, single_select: false, options: [{ title: "Games", emoji: "🎮", role_ids: [gamers.id] }, { title: "Just chatting" }] }],
});
check(ob.prompts[0].id && ob.prompts[0].options[0].id, "onboarding questions get ids");
const c = await call("POST", "/auth/register", null, { username: `obie_${tag}`, email: `obie_${tag}@example.com`, password: "correct horse battery" });
const inv2 = await call("POST", `/channels/${general.id}/invites`, a.token, {});
await call("POST", `/invites/${inv2.code}`, c.token);
const mine = await call("GET", `/servers/${server.id}/onboarding/@me`, c.token);
check(mine.onboarded === false && mine.requirements.some((r) => r.key === "account_age" && !r.met), "new members see onboarding and unmet requirements");
check(!!(await fail(call("POST", `/channels/${general.id}/messages`, c.token, { content: "hi" }))), "members can't talk before onboarding");
const answers = { [ob.prompts[0].id]: [ob.prompts[0].options[0].id] };
const blocked = await fail(call("PUT", `/servers/${server.id}/members/@me/onboarding`, c.token, { answers }));
check(blocked && blocked.includes("403"), "requirements block finishing onboarding");
await call("PUT", `/servers/${server.id}/onboarding`, a.token, { ...ob, requirements: { account_age_days: 0, require_avatar: false, require_2fa: false } });
check(!!(await fail(call("PUT", `/servers/${server.id}/members/@me/onboarding`, c.token, { answers: {} }))), "required questions must be answered");
const done = await call("PUT", `/servers/${server.id}/members/@me/onboarding`, c.token, { answers });
check(done.member.onboarded === true && done.member.pending === true && done.member.roles.includes(gamers.id), "finishing onboarding gives roles; the rules still need accepting");
await call("PUT", `/servers/${server.id}/screening/@me`, c.token);
const after = (await call("GET", `/servers/${server.id}/members`, a.token)).find((m) => m.user.id === c.user.id);
check(after.pending === false && after.rules_accepted === true, "rules plus onboarding lets you talk");
check(done.default_channel_id === general.id, "onboarding says where to land");
await call("POST", `/channels/${general.id}/messages`, c.token, { content: "hi all" });
check(true, "onboarded members can talk");
const redo = await call("PUT", `/servers/${server.id}/members/@me/onboarding`, c.token, { answers: { [ob.prompts[0].id]: [ob.prompts[0].options[1].id] } });
check(!redo.member.roles.includes(gamers.id), "changing answers later takes roles back");
const d = await call("POST", "/auth/register", null, { username: `late_${tag}`, email: `late_${tag}@example.com`, password: "correct horse battery" });
await call("POST", `/invites/${inv2.code}`, d.token);
await call("PUT", `/servers/${server.id}/onboarding`, a.token, { ...ob, enabled: false });
const dm2 = (await call("GET", `/servers/${server.id}/members`, a.token)).find((m) => m.user.id === d.user.id);
check(dm2.pending === true && dm2.onboarded === true && dm2.rules_accepted === false, "turning onboarding off skips it, but rules still apply");

// Announcement channel following
const news = await call("POST", `/servers/${server.id}/channels`, a.token, { name: "news", type: 5 });
const fan = await call("POST", "/servers", a.token, { name: `Fans ${tag}` });
const fanGeneral = fan.channels.find((ch) => ch.name === "general");
check(!!(await fail(call("POST", `/channels/${general.id}/followers`, a.token, { webhook_channel_id: fanGeneral.id }))), "only announcement channels can be followed");
check(!!(await fail(call("POST", `/channels/${news.id}/followers`, b.token, { webhook_channel_id: fanGeneral.id }))), "you need Manage Webhooks where the posts go");
const follower = await call("POST", `/channels/${news.id}/followers`, a.token, { webhook_channel_id: fanGeneral.id });
check(follower.type === 2 && follower.source_channel.id === news.id && !follower.token, "following makes a follower webhook without a token");
const post = await call("POST", `/channels/${news.id}/messages`, a.token, { content: "Patch 1.2 is out!" });
check(!!(await fail(call("POST", `/channels/${news.id}/messages/${post.id}/crosspost`, b.token))), "others can't publish your posts without Manage Messages");
const pub = await call("POST", `/channels/${news.id}/messages/${post.id}/crosspost`, a.token);
check((pub.flags & 1) === 1, "published posts are marked");
const fanMsgs = await call("GET", `/channels/${fanGeneral.id}/messages?limit=5`, a.token);
const copy = fanMsgs.find((m) => m.content === "Patch 1.2 is out!");
check(copy && (copy.flags & 2) === 2 && copy.author.bot === true && copy.author.username.includes("#news"), "published posts are copied into following channels");
check(!!(await fail(call("POST", `/channels/${news.id}/messages/${post.id}/crosspost`, a.token))), "a post can only be published once");
await call("DELETE", `/servers/${fan.id}`, a.token);
}

await call("DELETE", `/servers/${server.id}/members/@me`, b.token);
await gb.next("SERVER_DELETE", (d) => d.id === server.id);
check(true, "leaving a server works");

ga.ws.close();
gb.ws.close();
console.log(failures ? `\n${failures} check(s) failed` : "\nAll checks passed");
process.exit(failures ? 1 : 0);
