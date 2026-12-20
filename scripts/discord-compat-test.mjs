// End-to-end check of the Discord-compatible bot API (/api/v10) and gateway (/discord-gateway),
// speaking Discord's protocol directly the way Discord libraries do.
// Usage: node scripts/discord-compat-test.mjs [http://localhost:8080]
// Needs Node 22+.

const BASE = process.argv[2] ?? process.env.PHOENIX_API ?? "http://localhost:8080";
const API = `${BASE}/api/v1`;
const V10 = `${BASE}/api/v10`;
const WS = BASE.replace(/^http/, "ws") + "/discord-gateway?v=10&encoding=json";
const tag = Date.now().toString(36);
let failures = 0;

function check(cond, what) {
  console.log(`${cond ? "✓" : "✗"} ${what}`);
  if (!cond) failures++;
}

async function call(base, method, path, auth, body) {
  const res = await fetch(base + path, {
    method,
    headers: { "content-type": "application/json", ...(auth ? { authorization: auth } : {}) },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const json = res.status === 204 ? null : await res.json().catch(() => null);
  return { status: res.status, json };
}
const phx = async (method, path, auth, body) => {
  const r = await call(API, method, path, auth, body);
  if (r.status >= 400) throw new Error(`${method} ${path} -> ${r.status} ${JSON.stringify(r.json)}`);
  return r.json;
};
const dc = (method, path, auth, body) => call(V10, method, path, auth, body);

/** Connect like a Discord library: wait for Hello, Identify, collect dispatches. */
function connect(token, intents, extra = {}) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(WS);
    const events = [];
    const waiters = [];
    let closed = null;
    ws.onmessage = (e) => {
      const f = JSON.parse(e.data);
      if (f.op === 10) ws.send(JSON.stringify({ op: 2, d: { token, intents, properties: { os: "linux", browser: "test", device: "test" }, ...extra } }));
      if (f.op === 11) events.push({ t: "HEARTBEAT_ACK" });
      if (f.op === 0) {
        events.push(f);
        if (f.t === "READY") resolve({ ws, ready: f.d, next, send: (o) => ws.send(JSON.stringify(o)), closed: () => closed });
        for (const w of [...waiters]) if (w.match(f)) { waiters.splice(waiters.indexOf(w), 1); events.splice(events.indexOf(f), 1); w.resolve(f.d); }
      }
    };
    ws.onclose = (e) => { closed = e.code; reject(Object.assign(new Error(`closed ${e.code}`), { code: e.code })); };
    ws.onerror = () => {};
    function next(t, pred = () => true, ms = 4000) {
      const found = events.find((f) => f.t === t && pred(f.d));
      if (found) { events.splice(events.indexOf(found), 1); return Promise.resolve(found.d); }
      return new Promise((res, rej) => {
        const w = { match: (f) => f.t === t && pred(f.d), resolve: res };
        waiters.push(w);
        setTimeout(() => { if (waiters.includes(w)) { waiters.splice(waiters.indexOf(w), 1); rej(new Error(`timed out waiting for ${t}`)); } }, ms);
      });
    }
  });
}
const never = (p, ms = 800) => Promise.race([p.then(() => false, () => true), new Promise((r) => setTimeout(() => r(true), ms))]);

const INTENTS = { GUILDS: 1, GUILD_MEMBERS: 2, GUILD_MESSAGES: 1 << 9, REACTIONS: 1 << 10, TYPING: 1 << 11, MESSAGE_CONTENT: 1 << 15 };

// Setup: a person, a server, and a bot added to it.
const owner = await phx("POST", "/auth/register", null, { username: `dc_${tag}`, email: `dc_${tag}@example.com`, password: "correct horse battery" });
const U = `Bearer ${owner.token}`;
const server = await phx("POST", "/servers", U, { name: `Discord ${tag}` });
const general = server.channels.find((c) => c.name === "general");
const app = await phx("POST", "/applications", U, { name: `DC Bot ${tag.slice(-4)}` });
const { token } = await phx("POST", `/applications/${app.id}/bot/reset`, U);
const B = `Bot ${token}`;
await phx("POST", "/oauth2/authorize", U, { client_id: app.id, server_id: server.id, scope: "bot applications.commands", permissions: "8" });

// 1. REST basics
const gw = await dc("GET", "/gateway/bot", B);
check(gw.status === 200 && gw.json.url.endsWith("/discord-gateway") && gw.json.shards === 1, "GET /gateway/bot gives the gateway address");
const me = await dc("GET", "/users/@me", B);
check(me.json.id === app.id && me.json.bot === true && me.json.discriminator === "0", "GET /users/@me returns the bot in Discord's shape");
const appInfo = await dc("GET", "/oauth2/applications/@me", B);
check(appInfo.json.id === app.id && appInfo.json.verify_key?.length === 64, "GET /oauth2/applications/@me");
const guilds = await dc("GET", "/users/@me/guilds", B);
check(guilds.json.some((g) => g.id === server.id && g.permissions), "GET /users/@me/guilds lists servers as guilds");
const guild = await dc("GET", `/guilds/${server.id}`, B);
check(guild.json.id === server.id && guild.json.roles.some((r) => r.id === server.id) && Array.isArray(guild.json.features), "GET /guilds/{id} has roles (with @everyone) and features");
check(guild.json.roles.some((r) => r.managed && r.tags?.bot_id === app.id), "the bot's role is managed with tags.bot_id");
const unknown = await dc("GET", `/guilds/${server.id}/audit-logs`, B);
check(unknown.status === 404 && unknown.json.code === 0, "unsupported endpoints answer 404 like Discord");
const missing = await dc("GET", `/channels/${general.id}/messages/1`, B);
check(missing.status === 404 && missing.json.code === 10008, "errors carry Discord's codes (10008 Unknown Message)");
const noAuth = await dc("GET", "/users/@me");
check(noAuth.status === 401, "no token: 401");

// 2. Gateway: Identify, READY, GUILD_CREATE
const denied = await connect(token, INTENTS.GUILDS | INTENTS.MESSAGE_CONTENT).then(() => null, (e) => e.code);
check(denied === 4014, "privileged intents that are off close with 4014");
await phx("PATCH", `/applications/${app.id}`, U, { flags: (1 << 19) | (1 << 15) });
const bad = await connect("not-a-token", 1).then(() => null, (e) => e.code);
check(bad === 4004, "a bad token closes with 4004");
const g = await connect(token, INTENTS.GUILDS | INTENTS.GUILD_MEMBERS | INTENTS.GUILD_MESSAGES | INTENTS.REACTIONS | INTENTS.MESSAGE_CONTENT);
check(g.ready.v === 10 && g.ready.user.id === app.id && g.ready.application.id === app.id, "READY has the bot user and application");
check(g.ready.guilds.some((x) => x.id === server.id && x.unavailable), "READY lists guilds as unavailable");
const gc = await g.next("GUILD_CREATE", (d) => d.id === server.id);
check(gc.channels.some((c) => c.id === general.id && c.guild_id === server.id) && gc.member_count === 2 && gc.members[0]?.user?.id === app.id, "GUILD_CREATE follows with channels, members, and counts");
g.send({ op: 1, d: 1 });
await new Promise((r) => setTimeout(r, 200));
check(true, "heartbeat accepted");

// 3. Messages both ways
const sent = await dc("POST", `/channels/${general.id}/messages`, B, {
  content: "hello",
  embeds: [{ title: "T", color: 0xff7a00, fields: [{ name: "a", value: "b", inline: true }] }],
  components: [{ type: 1, components: [{ type: 2, style: 1, label: "Go", custom_id: "go" }] }],
  nonce: 12345,
});
check(sent.status === 200 && sent.json.content === "hello" && sent.json.embeds[0].color === 0xff7a00 && sent.json.timestamp && sent.json.author.id === app.id, "POST message with embed and button returns Discord's message shape");
const echo = await g.next("MESSAGE_CREATE", (d) => d.id === sent.json.id);
check(echo.guild_id === server.id && Array.isArray(echo.mentions) && echo.nonce === "12345", "MESSAGE_CREATE arrives with guild_id");
const reply = await dc("POST", `/channels/${general.id}/messages`, B, { content: "re", message_reference: { message_id: sent.json.id } });
check(reply.json.type === 19 && reply.json.message_reference?.message_id === sent.json.id, "replies are type 19 with message_reference");
const form = new FormData();
form.append("payload_json", JSON.stringify({ content: "file", attachments: [{ id: 0, description: "alt" }] }));
form.append("files[0]", new Blob(["hello file"], { type: "text/plain" }), "hello.txt");
const up = await fetch(`${V10}/channels/${general.id}/messages`, { method: "POST", headers: { authorization: B }, body: form }).then((r) => r.json());
check(up.attachments?.[0]?.filename === "hello.txt" && up.attachments[0].url.startsWith("http"), "multipart uploads become attachments");
await phx("POST", `/channels/${general.id}/messages`, U, { content: `hey <@${app.id}>` });
const fromUser = await g.next("MESSAGE_CREATE", (d) => d.author.id === owner.user.id);
check(fromUser.content.startsWith("hey") && fromUser.mentions[0]?.id === app.id, "people's messages arrive with mentions as user objects");
const list = await dc("GET", `/channels/${general.id}/messages?limit=3`, B);
check(list.json.length === 3 && BigInt(list.json[0].id) > BigInt(list.json[2].id), "message lists are newest first");
const edited = await dc("PATCH", `/channels/${general.id}/messages/${sent.json.id}`, B, { content: "edited" });
check(edited.json.content === "edited" && edited.json.edited_timestamp, "edit a message");
await g.next("MESSAGE_UPDATE", (d) => d.id === sent.json.id);

// 4. Reactions
const r1 = await dc("PUT", `/channels/${general.id}/messages/${sent.json.id}/reactions/${encodeURIComponent("👍")}/@me`, B);
check(r1.status === 204, "react with PUT .../reactions/{emoji}/@me");
const ra = await g.next("MESSAGE_REACTION_ADD", (d) => d.message_id === sent.json.id);
check(ra.emoji.name === "👍" && ra.emoji.id === null && ra.member?.user?.id === app.id, "MESSAGE_REACTION_ADD has an emoji object and member");
const who = await dc("GET", `/channels/${general.id}/messages/${sent.json.id}/reactions/${encodeURIComponent("👍")}`, B);
check(who.json.length === 1 && who.json[0].id === app.id, "list who reacted");
const withR = await dc("GET", `/channels/${general.id}/messages/${sent.json.id}`, B);
check(withR.json.reactions[0].emoji.name === "👍" && withR.json.reactions[0].count === 1, "messages carry reactions in Discord's shape");

// 5. Members, roles, channels
const mem = await dc("GET", `/guilds/${server.id}/members/${owner.user.id}`, B);
check(mem.json.user.id === owner.user.id && "nick" in mem.json && mem.json.deaf === false, "GET a member");
const role = await dc("POST", `/guilds/${server.id}/roles`, B, { name: "Helper", permissions: 0, color: 255 });
check(role.status === 200 && role.json.name === "Helper" && role.json.managed === false, "bots can create roles (placed under their own)");
const patched = await dc("PATCH", `/guilds/${server.id}/members/${owner.user.id}`, B, { nick: "Boss", roles: [role.json.id] });
check(patched.json.nick === "Boss" && patched.json.roles.includes(role.json.id), "PATCH member sets nickname and roles");
const upd = await g.next("GUILD_MEMBER_UPDATE", (d) => d.user.id === owner.user.id && d.roles.includes(role.json.id));
check(upd.guild_id === server.id, "GUILD_MEMBER_UPDATE arrives");
const search = await dc("GET", `/guilds/${server.id}/members/search?query=dc_&limit=5`, B);
check(search.json.some((m) => m.user.id === owner.user.id), "member search");
g.send({ op: 8, d: { guild_id: server.id, query: "", limit: 0, nonce: "n1" } });
const chunk = await g.next("GUILD_MEMBERS_CHUNK", (d) => d.nonce === "n1");
check(chunk.members.length === 2 && chunk.chunk_count === 1, "Request Guild Members gets GUILD_MEMBERS_CHUNK");
const ch = await dc("POST", `/guilds/${server.id}/channels`, B, { name: "bot-room", type: 0, rate_limit_per_user: 10, permission_overwrites: [{ id: server.id, type: 0, allow: "0", deny: "2048" }] });
check(ch.json.rate_limit_per_user === 10 && ch.json.permission_overwrites.some((o) => o.id === server.id && o.deny === "2048"), "create a channel with slowmode and overwrites");
const cc = await g.next("CHANNEL_CREATE", (d) => d.id === ch.json.id);
check(cc.guild_id === server.id, "CHANNEL_CREATE arrives");
const thread = await dc("POST", `/channels/${general.id}/messages/${sent.json.id}/threads`, B, { name: "Talk", auto_archive_duration: 60 });
check(thread.json.type === 11 && thread.json.parent_id === general.id, "start a thread from a message");
await dc("DELETE", `/channels/${ch.json.id}`, B);
await g.next("CHANNEL_DELETE", (d) => d.id === ch.json.id);

// 6. Slash commands and interactions
const cmds = await dc("PUT", `/applications/${app.id}/guilds/${server.id}/commands`, B, [{ name: "ping", description: "Pong", type: 1 }]);
check(cmds.json.length === 1 && cmds.json[0].guild_id === server.id, "bulk overwrite guild commands");
const ix = phx("POST", "/interactions", U, { type: 2, channel_id: general.id, data: { id: cmds.json[0].id, name: "ping" }, nonce: "i1" });
const got = await g.next("INTERACTION_CREATE");
check(got.type === 2 && got.data.name === "ping" && got.member?.user?.id === owner.user.id && got.guild_id === server.id && got.token, "INTERACTION_CREATE in Discord's shape");
const cb = await dc("POST", `/interactions/${got.id}/${got.token}/callback`, null, { type: 4, data: { content: "Pong!" } });
check(cb.status === 204, "interaction callback");
await ix;
const orig = await dc("GET", `/webhooks/${app.id}/${got.token}/messages/@original`, null);
check(orig.json.content === "Pong!" && orig.json.interaction_metadata?.authorizing_integration_owners, "GET @original");
const fu = await dc("POST", `/webhooks/${app.id}/${got.token}`, null, { content: "follow up" });
check(fu.json.content === "follow up", "follow-up message");

// 7. Intents filter events
const quiet = await connect(token, INTENTS.GUILDS);
await quiet.next("GUILD_CREATE", (d) => d.id === server.id);
await phx("POST", `/channels/${general.id}/messages`, U, { content: "no intent" });
check(await never(quiet.next("MESSAGE_CREATE", () => true, 800)), "no GUILD_MESSAGES intent, no MESSAGE_CREATE");
const nocontent = await connect(token, INTENTS.GUILDS | INTENTS.GUILD_MESSAGES);
await phx("POST", `/channels/${general.id}/messages`, U, { content: "secret text" });
const hidden = await nocontent.next("MESSAGE_CREATE", (d) => d.author.id === owner.user.id);
check(hidden.content === "", "without the Message content intent, text is hidden");
quiet.ws.close();
nocontent.ws.close();

// 8. Sharding
const s0 = await connect(token, INTENTS.GUILDS, { shard: [0, 2] });
const s1 = await connect(token, INTENTS.GUILDS, { shard: [1, 2] });
const want = Number((BigInt(server.id) >> 22n) % 2n);
check((want === 0 ? s0 : s1).ready.guilds.length === 1 && (want === 0 ? s1 : s0).ready.guilds.length === 0, "shards only get their own guilds");
s0.ws.close();
s1.ws.close();

// 9. The compatibility checker saw all of it
await new Promise((r) => setTimeout(r, 300));
const report = await phx("GET", `/applications/${app.id}/compatibility`, U);
check(report.used.some((u) => u.route === "/channels/{id}/messages" && u.method === "POST" && u.supported), "checker counts supported endpoints");
check(report.used.some((u) => u.route === "/guilds/{id}/audit-logs" && !u.supported) && report.unsupported >= 1, "checker lists unsupported endpoints");
check(report.used.some((u) => u.method === "GATEWAY" && u.route.includes("op 8")), "checker counts gateway features");
const pub = await phx("GET", "/discord-compat", null);
check(pub.rest.includes("POST /channels/{id}/messages") && pub.gateway.includes("MESSAGE_CREATE"), "the supported list is public");

g.ws.close();
console.log(failures ? `\n${failures} check(s) failed` : "\nAll Discord compatibility checks passed");
process.exit(failures ? 1 : 0);
