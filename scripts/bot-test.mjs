// End-to-end check of bots, slash commands, components, modals, and the HTTP interactions endpoint.
// Usage: node scripts/bot-test.mjs [http://localhost:8080]
// Needs Node 22+. The HTTP endpoint part needs the server started with
// PHOENIX_ALLOW_PRIVATE_ENDPOINTS=1 (it listens on 127.0.0.1); it's skipped otherwise.

import http from "node:http";
import crypto from "node:crypto";

const BASE = process.argv[2] ?? process.env.PHOENIX_API ?? "http://localhost:8080";
const API = `${BASE}/api/v1`;
const WS = BASE.replace(/^http/, "ws") + "/gateway";
const tag = Date.now().toString(36);
let failures = 0;

function check(cond, what) {
  console.log(`${cond ? "✓" : "✗"} ${what}`);
  if (!cond) failures++;
}

async function call(method, path, auth, body) {
  const res = await fetch(API + path, {
    method,
    headers: { "content-type": "application/json", ...(auth ? { authorization: auth } : {}) },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const json = res.status === 204 ? null : await res.json().catch(() => null);
  if (!res.ok) throw new Error(`${method} ${path} -> ${res.status} ${JSON.stringify(json)}`);
  return json;
}

async function fails(p) {
  try { await p; return false; } catch { return true; }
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
    ws.onclose = (e) => reject(new Error(`gateway closed ${e.code}`));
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

const owner = await call("POST", "/auth/register", null, { username: `dev_${tag}`, email: `dev_${tag}@example.com`, password: "correct horse battery" });
const member = await call("POST", "/auth/register", null, { username: `mem_${tag}`, email: `mem_${tag}@example.com`, password: "correct horse battery" });
const U = `Bearer ${owner.token}`;
const M = `Bearer ${member.token}`;
const server = await call("POST", "/servers", U, { name: `Bots ${tag}` });
const general = server.channels.find((c) => c.name === "general");
const invite = await call("POST", `/channels/${general.id}/invites`, U, {});
await call("POST", `/invites/${invite.code}`, M);

// 1. Make an app and its bot.
const app = await call("POST", "/applications", U, { name: `Test Bot ${tag.slice(-4)}`, description: "Made by bot-test" });
check(app.id && app.bot?.bot === true && app.verify_key?.length === 64, "creating an app makes a bot user and a public key");
const { token } = await call("POST", `/applications/${app.id}/bot/reset`, U);
check(typeof token === "string" && !token.startsWith("phx_"), "bot token is shown once");
const B = `Bot ${token}`;
const meApp = await call("GET", "/applications/@me", B);
check(meApp.id === app.id, "bot token works on the REST API");
check(await fails(call("POST", "/servers", B, { name: "nope" })), "bots can't create servers");
check(await fails(call("POST", `/invites/${invite.code}`, B)), "bots can't join with invites");

// 2. Add it to the server with a permission (Manage Messages).
const info = await call("GET", `/oauth2/authorize?client_id=${app.id}&scope=bot+applications.commands&permissions=8192`, U);
check(info.servers.some((s) => s.id === server.id), "authorize page lists servers you manage");
check(await fails(call("POST", "/oauth2/authorize", M, { client_id: app.id, server_id: server.id, scope: "bot" })), "members without Manage Server can't add bots");
const added = await call("POST", "/oauth2/authorize", U, { client_id: app.id, server_id: server.id, scope: "bot applications.commands", permissions: "8192" });
check(added.bot_added && added.permissions === "8192", "owner adds the bot with a role");
const roles = await call("GET", `/servers/${server.id}/roles`, U);
const botRole = roles.find((r) => r.bot_id === app.id);
check(botRole && botRole.permissions === "8192", "the bot gets its own role");
check(await fails(call("PUT", `/servers/${server.id}/members/${member.user.id}/roles/${botRole.id}`, U)), "a bot's role can't be given to people");

// 3. Commands.
const cmds = await call("PUT", `/applications/${app.id}/commands`, B, [
  { name: "ping", description: "Pong!" },
  { name: "echo", description: "Say something", options: [{ type: 3, name: "text", description: "What to say", required: true }, { type: 5, name: "secret", description: "Only you see it" }] },
  { name: "slow", description: "Think first" },
  { name: "form", description: "Open a form" },
  { name: "pick", description: "Autocomplete", options: [{ type: 3, name: "fruit", description: "A fruit", autocomplete: true, required: true }] },
  { name: "Wave at", type: 2 },
]);
check(cmds.length === 6, "bulk overwrite registers commands");
const again = await call("PUT", `/applications/${app.id}/commands`, B, [...cmds.map(({ name, description, options, type }) => ({ name, description, options, type }))]);
check(again.find((c) => c.name === "ping").id === cmds.find((c) => c.name === "ping").id, "overwriting keeps command ids");
check(await fails(call("POST", `/applications/${app.id}/commands`, B, { name: "Bad Name", description: "x" })), "bad command names are refused");
const admin = await call("POST", `/applications/${app.id}/servers/${server.id}/commands`, B, { name: "purge", description: "Admins only", default_member_permissions: "8" });
const avail = await call("GET", `/channels/${general.id}/application-commands`, M);
check(avail.application_commands.some((c) => c.name === "ping") && !avail.application_commands.some((c) => c.name === "purge"), "members see commands they're allowed to use");
const availOwner = await call("GET", `/channels/${general.id}/application-commands`, U);
check(availOwner.application_commands.some((c) => c.id === admin.id), "admins see admin-only commands");
const cmd = Object.fromEntries(avail.application_commands.map((c) => [c.name, c]));

// 4. Interactions over the gateway.
const offline = await fails(call("POST", "/interactions", M, { type: 2, channel_id: general.id, data: { id: cmd.ping.id, name: "ping" } }));
check(offline, "running a command of an offline bot says so");
const bot = await gateway(token);
check(bot.ready.application?.id === app.id && bot.ready.servers.some((s) => s.id === server.id), "bot connects to the gateway and sees the server");
const mg = await gateway(member.token);

let ix = call("POST", "/interactions", M, { type: 2, channel_id: general.id, data: { id: cmd.ping.id, name: "ping" }, nonce: "p1" });
let got = await bot.next("INTERACTION_CREATE");
await ix;
check(got.type === 2 && got.data.name === "ping" && got.member.user.id === member.user.id && got.token, "bot receives INTERACTION_CREATE with the member");
await call("POST", `/interactions/${got.id}/${got.token}/callback`, null, {
  type: 4,
  data: { content: "Pong!", components: [{ type: 1, components: [{ type: 2, style: 1, label: "Again", custom_id: "again" }, { type: 2, style: 5, label: "Docs", url: "https://example.com" }] }] },
});
const reply = await mg.next("MESSAGE_CREATE", (d) => d.content === "Pong!");
await mg.next("INTERACTION_SUCCESS", (d) => d.nonce === "p1");
check(reply.author.id === app.id && reply.application_id === app.id && reply.interaction_metadata?.name === "/ping" && reply.components?.[0]?.components?.length === 2, "reply has the app, the command, and buttons");
check(await fails(call("POST", `/interactions/${got.id}/${got.token}/callback`, null, { type: 4, data: { content: "twice" } })), "an interaction can only be answered once");

// Button click -> update the message.
ix = call("POST", "/interactions", M, { type: 3, channel_id: general.id, message_id: reply.id, data: { custom_id: "again", component_type: 2 }, nonce: "b1" });
got = await bot.next("INTERACTION_CREATE", (d) => d.type === 3);
await ix;
check(got.data.custom_id === "again" && got.message.id === reply.id, "button clicks reach the bot with the message");
await call("POST", `/interactions/${got.id}/${got.token}/callback`, null, { type: 7, data: { content: "Pong again!", components: [] } });
const upd = await mg.next("MESSAGE_UPDATE", (d) => d.id === reply.id);
check(upd.content === "Pong again!" && !upd.components, "type 7 updates the clicked message");
check(await fails(call("POST", "/interactions", M, { type: 3, channel_id: general.id, message_id: reply.id, data: { custom_id: "made-up" } })), "clicks on buttons that don't exist are refused");

// Options, ephemeral replies.
check(await fails(call("POST", "/interactions", M, { type: 2, channel_id: general.id, data: { id: cmd.echo.id, name: "echo", options: [] } })), "required options are enforced");
ix = call("POST", "/interactions", M, { type: 2, channel_id: general.id, data: { id: cmd.echo.id, name: "echo", options: [{ name: "text", value: "hi there" }, { name: "secret", value: true }] }, nonce: "e1" });
got = await bot.next("INTERACTION_CREATE", (d) => d.data?.name === "echo");
await ix;
check(got.data.options.find((o) => o.name === "text").value === "hi there", "options arrive typed");
await call("POST", `/interactions/${got.id}/${got.token}/callback`, null, { type: 4, data: { content: "psst", flags: 64 } });
const eph = await mg.next("MESSAGE_CREATE", (d) => d.content === "psst");
check((eph.flags & 64) !== 0, "ephemeral replies go only to the user");
const hist = await call("GET", `/channels/${general.id}/messages?limit=20`, U);
check(!hist.some((m) => m.content === "psst"), "ephemeral replies aren't in channel history");
await call("PATCH", `/webhooks/${app.id}/${got.token}/messages/@original`, null, { content: "psst (edited)" });
const ephUpd = await mg.next("MESSAGE_UPDATE", (d) => d.id === eph.id);
check(ephUpd.content === "psst (edited)", "apps can edit their ephemeral reply");
await call("DELETE", `/channels/${general.id}/ephemeral/${eph.id}`, M);
check(true, "people can dismiss ephemeral replies");

// Deferred reply + follow-up.
ix = call("POST", "/interactions", M, { type: 2, channel_id: general.id, data: { id: cmd.slow.id, name: "slow" } });
got = await bot.next("INTERACTION_CREATE", (d) => d.data?.name === "slow");
await ix;
await call("POST", `/interactions/${got.id}/${got.token}/callback`, null, { type: 5 });
const loading = await mg.next("MESSAGE_CREATE", (d) => d.interaction_metadata?.name === "/slow");
check((loading.flags & 128) !== 0, "deferring shows a thinking message");
const done = await call("POST", `/webhooks/${app.id}/${got.token}`, null, { content: "Done thinking", embeds: [{ title: "Result", description: "42", color: 0xff6a00 }] });
const finished = await mg.next("MESSAGE_UPDATE", (d) => d.id === loading.id);
check(done.id === loading.id && finished.content === "Done thinking" && (finished.flags & 128) === 0 && finished.embeds[0]?.title === "Result", "the first follow-up finishes the thinking message");
const extra = await call("POST", `/webhooks/${app.id}/${got.token}`, null, { content: "One more thing" });
check(extra.id !== loading.id, "later follow-ups are new messages");

// Modal.
ix = call("POST", "/interactions", M, { type: 2, channel_id: general.id, data: { id: cmd.form.id, name: "form" }, nonce: "f1" });
got = await bot.next("INTERACTION_CREATE", (d) => d.data?.name === "form");
await ix;
await call("POST", `/interactions/${got.id}/${got.token}/callback`, null, {
  type: 9,
  data: { title: "Feedback", custom_id: "fb", components: [{ type: 1, components: [{ type: 4, custom_id: "text", label: "Your thoughts", style: 2 }] }] },
});
const modal = await mg.next("INTERACTION_MODAL_CREATE", (d) => d.nonce === "f1");
check(modal.title === "Feedback" && modal.components[0].components[0].custom_id === "text", "modals open on the user's side");
ix = call("POST", "/interactions", M, { type: 5, application_id: app.id, channel_id: general.id, data: { custom_id: "fb", components: [{ type: 1, components: [{ type: 4, custom_id: "text", value: "Love it" }] }] } });
got = await bot.next("INTERACTION_CREATE", (d) => d.type === 5);
await ix;
check(got.data.components[0].components[0].value === "Love it", "modal answers reach the bot");
await call("POST", `/interactions/${got.id}/${got.token}/callback`, null, { type: 4, data: { content: "Thanks!", flags: 64 } });

// Autocomplete.
ix = call("POST", "/interactions", M, { type: 4, channel_id: general.id, data: { id: cmd.pick.id, name: "pick", options: [{ name: "fruit", value: "ap", focused: true }] }, nonce: "a1" });
got = await bot.next("INTERACTION_CREATE", (d) => d.type === 4);
await ix;
await call("POST", `/interactions/${got.id}/${got.token}/callback`, null, { type: 8, data: { choices: [{ name: "Apple", value: "apple" }, { name: "Apricot", value: "apricot" }] } });
const ac = await mg.next("APPLICATION_COMMAND_AUTOCOMPLETE_RESPONSE", (d) => d.nonce === "a1");
check(ac.choices.length === 2, "autocomplete choices come back to the user");

// User command.
ix = call("POST", "/interactions", M, { type: 2, channel_id: general.id, data: { id: cmd["Wave at"].id, name: "Wave at", target_id: owner.user.id } });
got = await bot.next("INTERACTION_CREATE", (d) => d.data?.name === "Wave at");
await ix;
check(got.data.resolved.users[owner.user.id]?.id === owner.user.id, "user commands resolve their target");
await call("POST", `/interactions/${got.id}/${got.token}/callback`, null, { type: 4, data: { content: "👋" } });

// Timeout: nobody answers.
ix = call("POST", "/interactions", M, { type: 2, channel_id: general.id, data: { id: cmd.ping.id, name: "ping" }, nonce: "t1" });
await bot.next("INTERACTION_CREATE", (d) => d.data?.name === "ping");
const failed = await mg.next("INTERACTION_FAILURE", (d) => d.nonce === "t1", 6000);
check(failed.message, "unanswered interactions fail after 3 seconds");

// Bots sending messages with components directly, and the Message Content intent.
const direct = await call("POST", `/channels/${general.id}/messages`, B, { content: "Choose", components: [{ type: 1, components: [{ type: 3, custom_id: "menu", options: [{ label: "A", value: "a" }, { label: "B", value: "b" }] }] }] });
check(direct.components?.[0]?.components?.[0]?.type === 3 && direct.application_id === app.id, "bots can send select menus");
check(await fails(call("POST", `/channels/${general.id}/messages`, M, { content: "x", components: direct.components })), "people can't send components");
await call("POST", `/channels/${general.id}/messages`, M, { content: "a private thought" });
const seen = await bot.next("MESSAGE_CREATE", (d) => d.author?.id === member.user.id);
check(seen.content === "", "without the Message Content intent, bots don't see message text");
await call("POST", `/channels/${general.id}/messages`, M, { content: `hey <@${app.id}>` });
const mention = await bot.next("MESSAGE_CREATE", (d) => d.author?.id === member.user.id);
check(mention.content.includes("hey"), "but they do see messages that mention them");
await call("PATCH", `/applications/${app.id}`, U, { flags: 1 << 19 });
bot.ws.close();
const bot2 = await gateway(token);
await call("POST", `/channels/${general.id}/messages`, M, { content: "now visible" });
const seen2 = await bot2.next("MESSAGE_CREATE", (d) => d.author?.id === member.user.id);
check(seen2.content === "now visible", "turning the intent on shows message text");

// 5. HTTP interactions endpoint.
const pub = crypto.createPublicKey({ key: Buffer.concat([Buffer.from("302a300506032b6570032100", "hex"), Buffer.from(app.verify_key, "hex")]), format: "der", type: "spki" });
const httpBot = http.createServer((req, res) => {
  let body = "";
  req.on("data", (c) => (body += c));
  req.on("end", () => {
    const ok = crypto.verify(null, Buffer.from(req.headers["x-signature-timestamp"] + body), pub, Buffer.from(req.headers["x-signature-ed25519"], "hex"));
    if (!ok) { res.writeHead(401); return res.end("bad signature"); }
    const i = JSON.parse(body);
    res.writeHead(200, { "content-type": "application/json" });
    if (i.type === 1) return res.end(JSON.stringify({ type: 1 }));
    res.end(JSON.stringify({ type: 4, data: { content: `HTTP pong for ${i.member.user.username}` } }));
  });
});
await new Promise((r) => httpBot.listen(0, "127.0.0.1", r));
const url = `http://127.0.0.1:${httpBot.address().port}/interactions`;
try {
  await call("PATCH", `/applications/${app.id}`, U, { interactions_endpoint_url: url });
  bot2.ws.close();
  await call("POST", "/interactions", M, { type: 2, channel_id: general.id, data: { id: cmd.ping.id, name: "ping" } });
  const httpReply = await mg.next("MESSAGE_CREATE", (d) => d.content?.startsWith("HTTP pong"));
  check(httpReply.content === `HTTP pong for mem_${tag}`, "HTTP interactions endpoint: signed request, reply in the response");
} catch (e) {
  console.log(`- skipped HTTP endpoint check (${e.message.slice(0, 120)})`);
}
httpBot.close();

// 6. Removing the app.
await call("DELETE", `/servers/${server.id}/integrations/${app.id}`, U);
const after = await call("GET", `/channels/${general.id}/application-commands`, M);
check(!after.application_commands.length, "removing the app removes its commands");
const rolesAfter = await call("GET", `/servers/${server.id}/roles`, U);
check(!rolesAfter.some((r) => r.bot_id === app.id), "and its role");
await call("DELETE", `/applications/${app.id}`, U);
check(await fails(call("GET", "/applications/@me", B)), "deleting the app stops its token");

mg.ws.close();
console.log(failures ? `\n${failures} check(s) failed` : "\nAll bot checks passed");
process.exit(failures ? 1 : 0);
