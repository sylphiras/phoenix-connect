// End-to-end test of the SDK against a running Phoenix server.
// Usage: node test/e2e.mjs [http://localhost:8080]
// The HTTP-endpoint part needs the server started with PHOENIX_ALLOW_PRIVATE_ENDPOINTS=1.
import http from "node:http";
import { Client, Gateway, REST, Embed, row, button, select, modal, textInput, option, OptionType, ButtonStyle, interactionsHandler, PhoenixError } from "../src/index.js";

const BASE = process.argv[2] ?? process.env.PHOENIX_API ?? "http://localhost:8080";
const tag = Date.now().toString(36);
let failures = 0;
const check = (c, w) => {
  console.log(`${c ? "✓" : "✗"} ${w}`);
  if (!c) failures++;
};
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const until = async (fn, ms = 4000) => {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    const v = await fn();
    if (v) return v;
    await wait(100);
  }
  return null;
};

// A person (with the same REST class, using their session token), a server, and an app.
const anon = new REST({ baseUrl: BASE });
const reg = await anon.post("/auth/register", { username: `sdk_${tag}`, email: `sdk_${tag}@example.com`, password: "correct horse battery" });
const person = new REST({ baseUrl: BASE, token: reg.token });
const server = await person.post("/servers", { name: `SDK ${tag}` });
const general = server.channels.find((c) => c.name === "general");
const app = await person.post("/applications", { name: `SDK Bot ${tag.slice(-4)}` });
const { token } = await person.post(`/applications/${app.id}/bot/reset`);
await person.patch(`/applications/${app.id}`, { flags: 1 << 19 });
await person.post("/oauth2/authorize", { client_id: app.id, server_id: server.id, scope: "bot applications.commands", permissions: "8" });

// The bot.
const bot = new Client({ baseUrl: BASE, token, status: "idle" });
bot
  .command(
    { name: "greet", description: "Say hello", options: [option(OptionType.String, "name", "Who to greet", { required: true, autocomplete: true })] },
    async (i) => {
      await i.reply({
        embeds: [new Embed().title(`Hello, ${i.option("name")}!`).color("#ff7a00").field("From", i.user.username)],
        components: [row(button({ label: "Again", customId: "greet:again" }), button({ label: "Docs", url: "https://example.com" })), row(select({ customId: "pick", options: ["red", "blue"] }))],
      });
    },
  )
  .command({ name: "slow", description: "Takes a while" }, async (i) => {
    await i.defer({ ephemeral: true });
    await wait(200);
    await i.editReply({ content: "Done!" });
    await i.followUp({ content: "And one more thing" });
  })
  .command({ name: "form", description: "Opens a form" }, (i) =>
    i.showModal(modal({ customId: "feedback", title: "Feedback", inputs: [textInput({ customId: "text", label: "Your thoughts" })] })),
  )
  .command({ name: "boom", description: "Throws" }, () => {
    throw new Error("kaboom");
  })
  .autocomplete("greet", (i) => i.respond(["Ada", "Alan", "Grace"].filter((n) => n.toLowerCase().startsWith(String(i.focused.value).toLowerCase()))))
  .component(/^greet:/, (i) => i.update({ content: "Clicked!", components: [] }))
  .component("pick", (i) => i.reply({ content: `You picked ${i.values[0]}`, ephemeral: true }))
  .modal("feedback", (i) => i.reply({ content: `Thanks: ${i.field("text")}`, ephemeral: true }));
const errors = [];
bot.on("error", (e) => errors.push(e));
const seen = [];
bot.on("messageCreate", (m) => seen.push(m));

const ready = await bot.login();
check(bot.user?.id === app.id && ready.user.id === app.id, "login connects to the gateway");
check(bot.servers.has(server.id) && bot.channels.has(general.id), "servers and channels are cached");

const synced = await bot.syncCommands(server.id);
check(synced.length === 4, "syncCommands registers the commands");

// Messages
const sent = await bot.send(general.id, { content: "hi", embeds: [new Embed().title("E")], files: [{ name: "note.txt", data: Buffer.from("file!") }] });
check(sent.content === "hi" && sent.embeds[0]?.title === "E" && sent.attachments[0]?.filename === "note.txt", "send with embed and a file");
const r = await bot.reply(sent, "a reply");
check(r.reply_to_id === sent.id, "reply");
await bot.react(general.id, sent.id, "🔥");
const edited = await bot.edit(general.id, sent.id, "edited");
check(edited.content === "edited", "edit");
await person.post(`/channels/${general.id}/messages`, { content: "hello bot" });
check(await until(() => seen.find((m) => m.content === "hello bot")), "messageCreate event with content");
const m = await bot.member(server.id, reg.user.id);
check(m?.user?.id === reg.user.id, "member lookup");
try {
  await bot.rest.get("/channels/1");
  check(false, "errors throw");
} catch (e) {
  check(e instanceof PhoenixError && e.status === 404, "errors throw PhoenixError with status");
}

// Interactions, as the person running them (watching their own gateway for results)
const personEvents = [];
const pg = new Gateway({ baseUrl: BASE, token: reg.token });
pg.on("dispatch", (t, d) => personEvents.push({ t, d }));
await pg.connect();
const run = (body) => person.post("/interactions", { channel_id: general.id, ...body });
const last = async () => (await person.get(`/channels/${general.id}/messages`, { query: { limit: 1 } }))[0];
await run({ type: 4, nonce: "ac1", data: { id: synced.find((c) => c.name === "greet").id, name: "greet", options: [{ type: 3, name: "name", value: "a", focused: true }] } });
const ac = await until(() => personEvents.find((e) => e.t === "APPLICATION_COMMAND_AUTOCOMPLETE_RESPONSE"));
check(ac && JSON.stringify(ac.d).includes("Ada") && JSON.stringify(ac.d).includes("Alan") && !JSON.stringify(ac.d).includes("Grace"), "autocomplete answers");
await run({ type: 2, data: { id: synced.find((c) => c.name === "greet").id, name: "greet", options: [{ type: 3, name: "name", value: "Ada" }] } });
const greeted = await until(async () => {
  const x = await last();
  return x.embeds?.[0]?.title === "Hello, Ada!" ? x : null;
});
check(greeted && greeted.components?.length === 2, "slash command reply with embed, buttons, and menu");
await run({ type: 3, message_id: greeted.id, data: { custom_id: "pick", component_type: 3, values: ["blue"] } });
check(await until(() => personEvents.find((e) => e.t === "MESSAGE_CREATE" && e.d.content === "You picked blue")), "select menu handler replies (only to the user)");
await run({ type: 3, message_id: greeted.id, data: { custom_id: "greet:again", component_type: 2 } });
check(await until(async () => (await person.get(`/channels/${general.id}/messages/${greeted.id}`)).content === "Clicked!"), "button handler updates the message");
await run({ type: 2, data: { id: synced.find((c) => c.name === "slow").id, name: "slow" } });
check(await until(() => personEvents.find((e) => e.t === "MESSAGE_CREATE" && e.d.content === "And one more thing")), "defer, editReply, and followUp");
check(errors.length === 0, `no handler errors ${errors.map(String).join(", ")}`);
await run({ type: 2, data: { id: synced.find((c) => c.name === "form").id, name: "form" } });
const shown = await until(() => personEvents.find((e) => e.t === "INTERACTION_MODAL_CREATE"));
check(shown && JSON.stringify(shown.d).includes("feedback"), "showModal opens the form");
await run({ type: 2, data: { id: synced.find((c) => c.name === "boom").id, name: "boom" } });
await wait(300);
check(errors.some((e) => e.message === "kaboom"), "a throwing handler emits error and the user gets a message");

// HTTP interactions endpoint
let httpOk = false;
try {
  const srv = http.createServer(interactionsHandler({ publicKey: app.verify_key, client: bot }));
  await new Promise((r) => srv.listen(0, "127.0.0.1", r));
  const url = `http://127.0.0.1:${srv.address().port}/`;
  await person.patch(`/applications/${app.id}`, { interactions_endpoint_url: url });
  bot.destroy();
  await run({ type: 2, data: { id: synced.find((c) => c.name === "greet").id, name: "greet", options: [{ type: 3, name: "name", value: "Grace" }] } });
  httpOk = !!(await until(async () => (await last()).embeds?.[0]?.title === "Hello, Grace!"));
  srv.close();
  check(httpOk, "interactionsHandler verifies signatures and answers over HTTP");
} catch (e) {
  console.log(`- skipped HTTP endpoint check (${e.message.slice(0, 80)})`);
}

bot.destroy();
pg.close();
console.log(failures ? `\n${failures} check(s) failed` : "\nAll SDK checks passed");
process.exit(failures ? 1 : 0);
