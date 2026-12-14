// End-to-end check of apps people add to their own account, the App Directory, and OAuth2 sign-in.
// Usage: node scripts/app-directory-test.mjs [http://localhost:8080]
// Needs the server started with PHOENIX_ALLOW_PRIVATE_ENDPOINTS=1 (the test app listens on 127.0.0.1).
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
async function raw(method, path, auth, body, type = "application/json") {
  const res = await fetch(path.startsWith("http") ? path : API + path, {
    method,
    headers: { "content-type": type, ...(auth ? { authorization: auth } : {}) },
    body: body === undefined ? undefined : type === "application/json" ? JSON.stringify(body) : body,
  });
  return { status: res.status, json: res.status === 204 ? null : await res.json().catch(() => null) };
}
async function call(method, path, auth, body) {
  const r = await raw(method, path, auth, body);
  if (r.status >= 400) throw Object.assign(new Error(`${method} ${path} -> ${r.status} ${JSON.stringify(r.json)}`), { status: r.status, body: r.json });
  return r.json;
}
const fails = (p) => p.then(() => false, () => true);
const reg = (n) => call("POST", "/auth/register", null, { username: `${n}_${tag}`, email: `${n}_${tag}@example.com`, password: "correct horse battery" });

// A tiny app that answers over HTTP (and checks Phoenix's signature, as apps must).
const seen = [];
let pub = null;
const appServer = http.createServer((req, res) => {
  const chunks = [];
  req.on("data", (c) => chunks.push(c));
  req.on("end", () => {
    const body = Buffer.concat(chunks).toString();
    const ok = pub && crypto.verify(null, Buffer.from(req.headers["x-signature-timestamp"] + body), pub, Buffer.from(req.headers["x-signature-ed25519"] ?? "", "hex"));
    if (!ok) return res.writeHead(401).end("bad signature");
    const i = JSON.parse(body);
    res.setHeader("content-type", "application/json");
    if (i.type === 1) return res.end(JSON.stringify({ type: 1 }));
    seen.push(i);
    const who = (i.member?.user ?? i.user)?.username;
    res.end(JSON.stringify({ type: 4, data: { content: `hello ${who}` } }));
  });
});
await new Promise((r) => appServer.listen(0, "127.0.0.1", r));
const endpoint = `http://127.0.0.1:${appServer.address().port}/i`;

const dev = await reg("ad");
const amy = await reg("aa");
const ben = await reg("ab");
const D = `Bearer ${dev.token}`;
const A = `Bearer ${amy.token}`;
const B = `Bearer ${ben.token}`;

const app = await call("POST", "/applications", D, { name: `Dice ${tag.slice(-4)}`, description: "Rolls dice" });
pub = crypto.createPublicKey({ key: Buffer.concat([Buffer.from("302a300506032b6570032100", "hex"), Buffer.from(app.verify_key, "hex")]), format: "der", type: "spki" });
await call("PATCH", `/applications/${app.id}`, D, { interactions_endpoint_url: endpoint });

// ---- Apps people add to their own account -------------------------------------------------
check(/servers/i.test((await raw("PATCH", `/applications/${app.id}`, D, { integration_types: [] })).json?.message ?? ""), "an app has to be addable somewhere");
const edited = await call("PATCH", `/applications/${app.id}`, D, { integration_types: [0, 1] });
check(JSON.stringify(edited.integration_types) === "[0,1]" && edited.integration_types_config["1"], "apps can allow adding to people's accounts");
const roll = await call("POST", `/applications/${app.id}/commands`, D, { name: "roll", description: "Roll a die", integration_types: [0, 1], contexts: [0, 1, 2] });
const serverOnly = await call("POST", `/applications/${app.id}/commands`, D, { name: "setup", description: "Server setup" });
check(JSON.stringify(roll.integration_types) === "[0,1]" && JSON.stringify(roll.contexts) === "[0,1,2]", "commands say where they can be installed and used");
check(JSON.stringify(serverOnly.integration_types) === "[0]", "commands default to server installs");

const info = await call("GET", `/oauth2/authorize?client_id=${app.id}&scope=applications.commands&integration_type=1`, A);
check(info.integration_type === 1 && info.needs_server === false && info.installed_for_me === false, "the add page knows it's for your account");
check(await fails(call("POST", "/oauth2/authorize", A, { client_id: app.id, scope: "bot", integration_type: 1 })), "the bot scope can't go on an account");
await call("POST", "/oauth2/authorize", A, { client_id: app.id, scope: "applications.commands", integration_type: 1 });
const mine = await call("GET", "/users/@me/applications", A);
check(mine.length === 1 && mine[0].installed && mine[0].application.id === app.id, "the app shows in your apps");

// Amy's own server, where the app isn't added; and a DM with Ben.
const s = await call("POST", "/servers", A, { name: `Amy ${tag}` });
const general = s.channels.find((c) => c.name === "general");
const inv = await call("POST", `/channels/${general.id}/invites`, A, {});
await call("POST", `/invites/${inv.code}`, B);
const dm = await call("POST", "/users/@me/channels", A, { recipient_ids: [ben.user.id] });
const inServer = await call("GET", `/channels/${general.id}/application-commands`, A);
check(inServer.application_commands.map((c) => c.name).join() === "roll", "your app's commands work in servers that don't have the app (only the ones made for accounts)");
const inDm = await call("GET", `/channels/${dm.id}/application-commands`, A);
check(inDm.application_commands.some((c) => c.name === "roll"), "and in DMs with other people");
const benSees = await call("GET", `/channels/${dm.id}/application-commands`, B);
check(!benSees.application_commands.length, "people who haven't added it don't get its commands");

await call("POST", "/interactions", A, { type: 2, channel_id: dm.id, data: { id: roll.id, name: "roll" } });
await new Promise((r) => setTimeout(r, 300));
const ix = seen.at(-1);
check(ix?.authorizing_integration_owners?.["1"] === amy.user.id && ix.context === 2, "the app learns it was added by the person, used in a private chat");
const dmMsgs = await call("GET", `/channels/${dm.id}/messages?limit=5`, B);
check(dmMsgs.some((m) => m.content === `hello aa_${tag}` && m.author.id === app.id), "the app's answer shows in the DM for everyone in it");

await call("POST", "/interactions", A, { type: 2, channel_id: general.id, data: { id: roll.id, name: "roll" } });
await new Promise((r) => setTimeout(r, 300));
check(seen.at(-1)?.authorizing_integration_owners?.["1"] === amy.user.id && seen.at(-1).context === 0, "in servers too");
let gm = await call("GET", `/channels/${general.id}/messages?limit=5`, A);
check(gm.some((m) => m.content === `hello aa_${tag}`), "answers are public where people can use external apps");

// Take Use External Apps away: answers become private.
await call("PATCH", `/servers/${s.id}/roles/${s.id}`, A, { permissions: (BigInt(s.roles.find((r) => r.id === s.id).permissions) & ~(1n << 50n)).toString() });
await call("POST", "/oauth2/authorize", B, { client_id: app.id, scope: "applications.commands", integration_type: 1 });
await call("POST", "/interactions", B, { type: 2, channel_id: general.id, data: { id: roll.id, name: "roll" } });
await new Promise((r) => setTimeout(r, 300));
gm = await call("GET", `/channels/${general.id}/messages?limit=10`, A);
check(!gm.some((m) => m.content === `hello ab_${tag}`), "without Use External Apps, answers only go to the person who asked");

await call("DELETE", `/users/@me/applications/${app.id}`, A);
const after = await call("GET", `/channels/${dm.id}/application-commands`, A);
check(!after.application_commands.length && !(await call("GET", "/users/@me/applications", A)).length, "removing the app takes its commands away");

// ---- App Directory --------------------------------------------------------------------------
check(/summary/i.test((await raw("PATCH", `/applications/${app.id}/directory`, D, { listed: true })).json?.message ?? ""), "listing needs a summary");
check(/category/i.test((await raw("PATCH", `/applications/${app.id}/directory`, D, { listed: true, summary: "Roll dice anywhere" })).json?.message ?? ""), "and a category");
const listing = await call("PATCH", `/applications/${app.id}/directory`, D, {
  listed: true, summary: "Roll dice anywhere", category: "games", tags: ["Dice", "RPG"], details: "Type /roll.", support_url: "https://example.com/help",
});
check(listing.listed && listing.tags.join() === "dice,rpg", "the developer lists the app");
check(await fails(call("PATCH", `/applications/${app.id}/directory`, A, { listed: false })), "only the developer can change the listing");
const browse = await (await fetch(`${API}/directory/apps?q=${encodeURIComponent("roll dice")}`)).json();
check(browse.apps.some((a) => a.id === app.id && a.can_add_to_account && a.summary === "Roll dice anywhere"), "anyone can search the directory, no sign-in needed");
const games = await (await fetch(`${API}/directory/apps?category=games&sort=new`)).json();
const music = await (await fetch(`${API}/directory/apps?category=music`)).json();
check(games.apps.some((a) => a.id === app.id) && !music.apps.some((a) => a.id === app.id), "categories filter the list");
const page = await (await fetch(`${API}/directory/apps/${app.id}`)).json();
check(page.details === "Type /roll." && page.commands.some((c) => c.name === "roll") && page.user_count === 1, "the app page shows details, commands and how many use it");
await call("PATCH", `/applications/${app.id}/directory`, D, { listed: false });
check((await fetch(`${API}/directory/apps/${app.id}`)).status === 404, "unlisted apps leave the directory");

// ---- OAuth2 sign-in -------------------------------------------------------------------------
const redirect = "https://dice.example.com/callback";
check(/redirect/i.test((await raw("GET", `/oauth2/authorize?client_id=${app.id}&scope=identify&response_type=code&redirect_uri=${encodeURIComponent(redirect)}`, A)).json?.message ?? ""), "unknown redirect links are refused");
await call("PATCH", `/applications/${app.id}`, D, { redirect_uris: [redirect] });
const { secret } = await call("POST", `/applications/${app.id}/secret/reset`, D);
check(secret?.length > 30, "developers get a client secret, shown once");
check(/response_type/i.test((await raw("GET", `/oauth2/authorize?client_id=${app.id}&scope=identify`, A)).json?.message ?? ""), "identify needs the code flow");
const si = await call("GET", `/oauth2/authorize?client_id=${app.id}&scope=identify+guilds&response_type=code&redirect_uri=${encodeURIComponent(redirect)}`, A);
check(si.sign_in && !si.needs_server, "the sign-in page knows what's asked");
const go = await call("POST", "/oauth2/authorize", A, { client_id: app.id, scope: "identify guilds", response_type: "code", redirect_uri: redirect, state: "xyz" });
const back = new URL(go.location);
const code = back.searchParams.get("code");
check(back.origin + back.pathname === redirect && back.searchParams.get("state") === "xyz" && code, "you're sent back with a code and the state");

const form = (o) => new URLSearchParams(o).toString();
const FORM = "application/x-www-form-urlencoded";
check((await raw("POST", "/oauth2/token", null, form({ grant_type: "authorization_code", code, redirect_uri: redirect, client_id: app.id, client_secret: "wrong" }), FORM)).status === 400, "a wrong secret is refused");
let t = await raw("POST", "/oauth2/token", null, form({ grant_type: "authorization_code", code, redirect_uri: redirect, client_id: app.id, client_secret: secret }), FORM);
check(t.status === 400, "codes work only once (even after a failed try)");
const go2 = await call("POST", "/oauth2/authorize", A, { client_id: app.id, scope: "identify guilds", response_type: "code", redirect_uri: redirect });
const code2 = new URL(go2.location).searchParams.get("code");
const basic = "Basic " + Buffer.from(`${app.id}:${secret}`).toString("base64");
t = await raw("POST", "/oauth2/token", basic, form({ grant_type: "authorization_code", code: code2, redirect_uri: redirect }), FORM);
check(t.status === 200 && t.json.access_token.startsWith("phxo_") && t.json.scope === "identify guilds", "the code becomes an access token (Basic auth works)");
const AT = `Bearer ${t.json.access_token}`;
const meViaApp = await call("GET", "/users/@me", AT);
check(meViaApp.username === `aa_${tag}` && meViaApp.email === undefined, "with identify the app sees your profile, but not your email");
const guilds = await call("GET", "/users/@me/guilds", AT);
check(guilds.some((g) => g.id === s.id && g.owner === true), "with guilds it sees your servers");
const v10 = await raw("GET", `${BASE}/api/v10/users/@me`, AT);
check(v10.status === 200 && v10.json.id === amy.user.id, "Discord OAuth2 libraries work on /api/v10 too");
const o2 = await call("GET", "/oauth2/@me", AT);
check(o2.application.id === app.id && o2.scopes.join() === "identify,guilds" && o2.user.id === amy.user.id, "GET /oauth2/@me describes the token");
check((await raw("GET", "/users/@me/servers", AT)).status === 401 && (await raw("PATCH", "/users/@me", AT, { bio: "hacked" })).status === 401, "app tokens can't do anything else with your account");
check((await raw("GET", "/users/@me/settings", AT)).status >= 400, "or read your settings");

const refreshed = await raw("POST", "/oauth2/token", null, form({ grant_type: "refresh_token", refresh_token: t.json.refresh_token, client_id: app.id, client_secret: secret }), FORM);
check(refreshed.status === 200 && (await raw("GET", "/users/@me", AT)).status === 401, "refreshing swaps the token");
const AT2 = `Bearer ${refreshed.json.access_token}`;
await raw("POST", "/oauth2/token/revoke", null, form({ token: refreshed.json.access_token, client_id: app.id, client_secret: secret }), FORM);
check((await raw("GET", "/users/@me", AT2)).status === 401, "revoked tokens stop working");

// PKCE for apps without a server (no secret).
const verifier = crypto.randomBytes(32).toString("base64url");
const challenge = crypto.createHash("sha256").update(verifier).digest("base64url");
const go3 = await call("POST", "/oauth2/authorize", A, { client_id: app.id, scope: "identify email", response_type: "code", redirect_uri: redirect, code_challenge: challenge, code_challenge_method: "S256" });
const code3 = new URL(go3.location).searchParams.get("code");
const pk = await raw("POST", "/oauth2/token", null, { grant_type: "authorization_code", code: code3, redirect_uri: redirect, client_id: app.id, code_verifier: verifier });
check(pk.status === 200, "PKCE works without a client secret (JSON body works too)");
const withEmail = await call("GET", "/users/@me", `Bearer ${pk.json.access_token}`);
check(withEmail.email === `aa_${tag}@example.com`, "the email scope adds your email address");
check((await raw("GET", "/users/@me/guilds", `Bearer ${pk.json.access_token}`)).status === 403, "without the guilds scope, no server list");
const signedIn = await call("GET", "/users/@me/applications", A);
check(signedIn.some((x) => x.application.id === app.id && !x.installed && x.scopes.includes("email")), "apps you signed in to show in your apps");
await call("DELETE", `/users/@me/applications/${app.id}`, A);
check((await raw("GET", "/users/@me", `Bearer ${pk.json.access_token}`)).status === 401, "removing the app signs it out");

appServer.close();
console.log(failures ? `\n${failures} check(s) failed` : "\nAll app directory and OAuth2 checks passed");
process.exit(failures ? 1 : 0);
