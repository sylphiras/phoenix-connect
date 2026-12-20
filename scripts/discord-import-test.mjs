// End-to-end check of the Discord importer, against a pretend Discord.
// Usage: node scripts/discord-import-test.mjs [http://localhost:8080]
// Start the server with:
//   PHOENIX_ALLOW_PRIVATE_ENDPOINTS=1
//   PHOENIX_DISCORD_API_URL=http://127.0.0.1:8099/api/v10
//   PHOENIX_DISCORD_CDN_URL=http://127.0.0.1:8099/cdn
import http from "node:http";

const BASE = process.argv[2] ?? process.env.PHOENIX_API ?? "http://localhost:8080";
const API = `${BASE}/api/v1`;
const PORT = 8099;
const tag = Date.now().toString(36);
let failures = 0;
const check = (c, w) => {
  console.log(`${c ? "✓" : "✗"} ${w}`);
  if (!c) failures++;
};
async function call(method, path, auth, body) {
  const res = await fetch(API + path, { method, headers: { "content-type": "application/json", ...(auth ? { authorization: auth } : {}) }, body: body === undefined ? undefined : JSON.stringify(body) });
  const json = res.status === 204 ? null : await res.json().catch(() => null);
  if (!res.ok) throw Object.assign(new Error(`${method} ${path} -> ${res.status} ${JSON.stringify(json)}`), { status: res.status, body: json });
  return json;
}
const error = (p) => p.then(() => null, (e) => e.body?.message ?? e.message);

// ---- Pretend Discord ------------------------------------------------------------------------
const PNG = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==", "base64");
const TOKEN = "MTA3Nzc.fake-token.abcdefghijklmnop";
const template = {
  code: "phxtest",
  name: "Study Group",
  source_guild_id: "900",
  serialized_source_guild: {
    name: "Study Group",
    description: "We study",
    verification_level: 2,
    icon_hash: "abc",
    system_channel_id: 3,
    roles: [
      { id: 0, name: "@everyone", permissions: "1071698660929", color: 0 },
      { id: 1, name: "Tutors", permissions: "268435456", color: 15158332, hoist: true, mentionable: true },
      { id: 2, name: "Students", permissions: "0", color: 3447003 },
    ],
    channels: [
      { id: 1, type: 4, name: "Info", position: 0, parent_id: null, permission_overwrites: [] },
      { id: 2, type: 0, name: "Rules And Info", position: 0, parent_id: 1, topic: "Read me", rate_limit_per_user: 10,
        permission_overwrites: [ { id: 0, type: 0, allow: "0", deny: "2048" }, { id: 1, type: 0, allow: "2048", deny: "0" } ] },
      { id: 3, type: 0, name: "general", position: 1, parent_id: 1, permission_overwrites: [ { id: 44, type: 1, allow: "0", deny: "1024" } ] },
      { id: 4, type: 2, name: "Study Room", position: 2, parent_id: 1, permission_overwrites: [] },
      { id: 5, type: 15, name: "help", position: 3, parent_id: 1, available_tags: [ { id: 0, name: "Solved", emoji_name: "✅", moderated: true } ], permission_overwrites: [] },
      { id: 6, type: 14, name: "directory", position: 4, parent_id: null, permission_overwrites: [] },
    ],
  },
};
const guild = {
  id: "901",
  name: "Old Place",
  icon: "def",
  description: null,
  verification_level: 1,
  system_channel_id: "11",
  rules_channel_id: null,
  roles: [
    { id: "901", name: "@everyone", permissions: "1071698660929", position: 0, color: 0 },
    { id: "31", name: "Mods", permissions: "8", position: 2, color: 1752220, hoist: true },
    { id: "32", name: "Regulars", permissions: "0", position: 1, color: 0 },
    { id: "33", name: "Mover", permissions: "66560", position: 3, managed: true, tags: { bot_id: "777" } },
  ],
  emojis: [
    { id: "41", name: "party", animated: false, available: true },
    { id: "42", name: "x", animated: false, available: true },
  ],
};
const channels = [
  { id: "10", type: 4, name: "Chat", position: 0, parent_id: null, permission_overwrites: [] },
  { id: "11", type: 0, name: "general", position: 0, parent_id: "10", permission_overwrites: [] },
  { id: "12", type: 0, name: "secret", position: 1, parent_id: "10", permission_overwrites: [ { id: "901", type: 0, allow: "0", deny: "1024" } ] },
  { id: "13", type: 5, name: "news", position: 2, parent_id: "10", permission_overwrites: [] },
  { id: "14", type: 2, name: "Voice", position: 3, parent_id: "10", permission_overwrites: [] },
];
const ann = { id: "51", username: "ann", global_name: "Ann", avatar: "av1" };
const bob = { id: "52", username: "bob", global_name: null, avatar: null };
// 150 messages in #general, oldest first.
const history = [];
for (let i = 0; i < 150; i++) {
  const id = String(5000 + i);
  const m = { id, type: 0, channel_id: "11", author: i % 2 ? bob : ann, content: `message ${i}`, timestamp: new Date(Date.UTC(2024, 0, 1, 0, i)).toISOString(), edited_timestamp: null, attachments: [], embeds: [], mentions: [], pinned: false };
  history.push(m);
}
const at = (i) => history[i];
at(140).content = "hey <@52> see <#11> and <#999> <@&31> <:party:41> <a:gone:77>";
at(140).mentions = [bob];
at(141).type = 19;
at(141).content = "a reply";
at(141).message_reference = { message_id: at(140).id, channel_id: "11" };
at(142).type = 7; // someone joined: not copied
at(143).content = "";
at(143).attachments = [
  { id: "61", filename: "photo.png", size: PNG.length, url: `http://127.0.0.1:${PORT}/files/photo.png` },
  { id: "62", filename: "huge.zip", size: 5_000_000_000, url: `http://127.0.0.1:${PORT}/files/huge.zip` },
];
at(144).embeds = [{ type: "rich", title: "Weekly quiz", description: "Answers on Friday", color: 16711680, fields: [{ name: "Q1", value: "2+2", inline: true }] }];
at(145).pinned = true;
at(146).edited_timestamp = new Date(Date.UTC(2024, 0, 2)).toISOString();

let rateLimited = false;
const hits = {};
const mock = http.createServer((req, res) => {
  const u = new URL(req.url, "http://x");
  const p = u.pathname;
  hits[p] = (hits[p] ?? 0) + 1;
  const json = (status, body, headers = {}) => res.writeHead(status, { "content-type": "application/json", ...headers }).end(JSON.stringify(body));
  if (p.startsWith("/cdn/") || p === "/files/photo.png") return res.writeHead(200, { "content-type": "image/png" }).end(PNG);
  if (p.startsWith("/files/")) return res.writeHead(404).end();
  if (p === "/api/v10/guilds/templates/phxtest") return json(200, template);
  if (p.startsWith("/api/v10/guilds/templates/")) return json(404, { message: "Unknown Guild Template", code: 10057 });
  if (req.headers.authorization !== `Bot ${TOKEN}`) return json(401, { message: "401: Unauthorized", code: 0 });
  if (p === "/api/v10/users/@me") return json(200, { id: "777", username: "Mover", bot: true });
  if (p === "/api/v10/users/@me/guilds") return json(200, [{ id: "901", name: "Old Place" }]);
  if (p === "/api/v10/guilds/901") return json(200, guild);
  if (p === "/api/v10/guilds/901/channels") {
    if (!rateLimited) {
      rateLimited = true;
      return json(429, { message: "You are being rate limited.", retry_after: 0.2, global: false });
    }
    return json(200, channels);
  }
  if (p === "/api/v10/channels/11/messages") {
    const limit = Number(u.searchParams.get("limit") ?? 50);
    const before = u.searchParams.get("before");
    const older = history.filter((m) => !before || BigInt(m.id) < BigInt(before));
    return json(200, older.slice(-limit).reverse());
  }
  if (p === "/api/v10/channels/12/messages") return json(403, { message: "Missing Access", code: 50001 });
  if (p === "/api/v10/channels/13/messages") return json(200, []);
  json(404, { message: "Unknown", code: 0 });
});
await new Promise((r) => mock.listen(PORT, "127.0.0.1", r));

// ---- Tests ------------------------------------------------------------------------------------
const owner = await call("POST", "/auth/register", null, { username: `im_${tag}`, email: `im_${tag}@example.com`, password: "correct horse battery" });
const other = await call("POST", "/auth/register", null, { username: `io_${tag}`, email: `io_${tag}@example.com`, password: "correct horse battery" });
const U = `Bearer ${owner.token}`;
const O = `Bearer ${other.token}`;

// Template link
const pv = await call("POST", "/discord-import/preview", U, { template: "https://discord.new/phxtest" });
check(pv.name === "Study Group" && pv.source === undefined && pv.kind === "template", "preview reads a discord.new link");
check(pv.roles.length === 2 && pv.roles[0].name === "Tutors" && pv.channels.length === 5, "preview lists roles and channels");
check(pv.skipped.channels === 1 && pv.skipped.member_permissions === 1, "preview counts what can't come over");
check(/couldn't find/i.test((await error(call("POST", "/discord-import/preview", U, { template: "https://discord.new/nope" }))) ?? ""), "an unknown template is explained");
check(/template link/i.test((await error(call("POST", "/discord-import/preview", U, { template: "???" }))) ?? ""), "junk input asks for a template link");

const made = await call("POST", "/discord-import", U, { template: "discord.com/template/phxtest" });
const s1 = made.server;
check(made.import.status === "done" && made.import.source === "template", "template import finishes right away");
check(s1.name === "Study Group" && s1.icon_url?.startsWith("/api/v1/attachments/"), "server name and icon come over (icon is copied, not linked)");
const byName = Object.fromEntries(s1.channels.map((c) => [c.name, c]));
check(byName["rules-and-info"] && byName["rules-and-info"].topic === "Read me" && byName["rules-and-info"].slowmode_seconds === 10, "text channel names, topics and slowmode");
check(byName["Study Room"]?.type === 2 && byName["help"]?.type === 15 && !byName["directory"], "voice and forum channels come over; unsupported types don't");
check(byName["rules-and-info"].parent_id === byName["Info"].id && byName["general"].parent_id === byName["Info"].id, "channels stay in their categories");
check(byName["help"].available_tags?.[0]?.name === "Solved" && byName["help"].available_tags[0].moderated === true, "forum tags come over");
const tutors = s1.roles.find((r) => r.name === "Tutors");
check(tutors && tutors.color === 15158332 && tutors.hoist && tutors.mentionable && s1.roles.length === 3, "roles keep color, hoist and mentionable");
check(s1.roles.find((r) => r.name === "Tutors").position > s1.roles.find((r) => r.name === "Students").position, "role order is kept");
const ow = byName["rules-and-info"].overwrites ?? byName["rules-and-info"].permission_overwrites ?? [];
check(ow.some((o) => o.id === s1.id && o.deny === "2048") && ow.some((o) => o.id === tutors.id && o.allow === "2048"), "channel permissions point at the new roles");
check(s1.system_channel_id === byName["general"].id, "the welcome channel is kept");

// template_json works without reaching Discord
const fromFile = await call("POST", "/discord-import", U, { template_json: template, name: "From a file" });
check(fromFile.server.name === "From a file", "a template file can be imported with a new name");

// Migration bot
check(/bot token/i.test((await error(call("POST", "/discord-import/bot", U, { bot_token: "MTA3Nzc.wrong-token.abcdefghijklmnop" }))) ?? ""), "a wrong bot token is explained");
const info = await call("POST", "/discord-import/bot", U, { bot_token: TOKEN });
check(info.guilds.length === 1 && info.guilds[0].id === "901" && info.invite_url.includes("client_id=777") && info.invite_url.includes("permissions=66560"), "bot check lists its servers and an add-to-server link");
const pv2 = await call("POST", "/discord-import/preview", U, { bot_token: TOKEN, guild_id: "901" });
check(pv2.kind === "bot" && pv2.emojis === 2 && pv2.skipped.roles === 1, "bot preview counts emoji and skips the bot's own role (after a rate limit)");

const started = await call("POST", "/discord-import", U, { bot_token: TOKEN, guild_id: "901", messages_per_channel: 120 });
const s2 = started.server;
check(started.import.status === "running", "bot import runs in the background");
let job;
for (let i = 0; i < 100; i++) {
  [job] = await call("GET", `/servers/${s2.id}/imports`, U);
  if (job.status !== "running") break;
  await new Promise((r) => setTimeout(r, 200));
}
check(job.status === "done", `bot import finishes (${job.status} ${job.error ?? ""})`);
check(job.progress.emojis === 2 && job.progress.channels_no_access === 1 && job.progress.files === 1 && job.progress.files_skipped === 1, "progress counts emoji, files and unreadable channels");
const full = await call("GET", `/servers/${s2.id}`, U);
const g2 = full.channels.find((c) => c.name === "general");
check(full.roles.every((r) => r.name !== "Mover") && full.roles.some((r) => r.name === "Mods"), "bot-managed roles are left out");
const emojis = full.emojis ?? (await call("GET", `/servers/${s2.id}/emojis`, U));
check(emojis.length === 2 && emojis.some((e) => e.name === "party"), "custom emoji are copied");
const secret = full.channels.find((c) => c.name === "secret");
check((secret.overwrites ?? secret.permission_overwrites ?? []).some((o) => o.id === s2.id && o.deny === "1024"), "private channels stay private");

let msgs = [];
let before = null;
for (;;) {
  const page = await call("GET", `/channels/${g2.id}/messages?limit=100${before ? `&before=${before}` : ""}`, U);
  msgs.push(...page);
  if (page.length < 100) break;
  before = page.map((m) => BigInt(m.id)).sort((a, b) => (a < b ? -1 : 1))[0].toString();
}
msgs.sort((a, b) => (BigInt(a.id) < BigInt(b.id) ? -1 : 1));
check(msgs.length === 119, `the newest 120 messages are copied, minus the join message (${msgs.length})`);
check(msgs[0].content === "message 30" && msgs.at(-1).content === "message 149", "they're in the original order");
check(msgs[0].created_at.startsWith("2024-01-01T00:30") , "original times are kept");
const m140 = msgs.find((m) => m.content.startsWith("hey"));
const emojiParty = emojis.find((e) => e.name === "party");
check(m140.content === `hey @bob see <#${g2.id}> and #deleted-channel <@&${full.roles.find((r) => r.name === "Mods").id}> <:party:${emojiParty.id}> :gone:`, "mentions and emoji point at the copies");
check(m140.author.username === "Ann" && m140.author.avatar_url?.startsWith("/api/v1/attachments/") && m140.imported === true, "author name and picture come along, marked as imported");
check(msgs.find((m) => m.content === "message 31").author.username === "bob" && !msgs.find((m) => m.content === "message 31").author.avatar_url, "authors without a picture still get their name");
check(m140.author.id === msgs.find((m) => m.content === "message 30").author.id && m140.author.id !== msgs.find((m) => m.content === "message 31").author.id, "each author keeps one id, so messages group by person");
check(msgs.find((m) => m.content === "a reply").reply_to_id === m140.id, "replies point at the copied message");
const withFile = msgs.find((m) => m.attachments?.length);
check(withFile?.attachments[0].filename === "photo.png" && withFile.content.includes("huge.zip (not copied)"), "files are copied; too-big ones are named");
check(msgs.find((m) => m.content === "message 144")?.embeds?.[0]?.title === "Weekly quiz", "embeds come over");
check(msgs.find((m) => m.content === "message 145")?.pinned === true, "pins are kept");
check(!!msgs.find((m) => m.content === "message 146")?.edited_at, "edited marks are kept");

check(!!(await error(call("GET", `/servers/${s2.id}/imports`, O))), "people outside the server can't see imports");
check(!!(await error(call("POST", `/servers/${s2.id}/imports/${job.id}/cancel`, O))), "or stop them");

mock.close();
console.log(failures ? `\n${failures} check(s) failed` : "\nAll Discord import checks passed");
process.exit(failures ? 1 : 0);
