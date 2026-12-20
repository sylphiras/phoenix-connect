# Phoenix Connect JavaScript SDK

The official SDK for building bots and apps on [Phoenix Connect](../../README.md). No dependencies;
needs Node 22 or newer.

```js
import { Client, Embed, OptionType, option, row, button } from "@phoenix-connect/sdk";

const bot = new Client({ baseUrl: "https://chat.example.com", token: process.env.PHOENIX_BOT_TOKEN });

bot.command(
  { name: "roll", description: "Roll a die", options: [option(OptionType.Integer, "sides", "How many sides")] },
  (i) => i.reply({ embeds: [new Embed().title(`🎲 ${1 + Math.floor(Math.random() * i.option("sides", 6))}`)] }),
);

bot.on("messageCreate", (m) => {
  if (m.content === "ping") bot.reply(m, "pong");
});

await bot.login();
await bot.syncCommands(); // registers /roll
```

Make the app and its token in the developer portal (`/developers` on your instance). A full example
is in [`examples/bot.mjs`](examples/bot.mjs).

## Install

Until it's on npm, install it from the repository:

```sh
npm install ./sdk/js          # from a clone of phoenix-connect
```

## What's in it

| | |
|---|---|
| `Client` | Connects to the gateway (reconnects on its own), caches servers and channels, and routes interactions to your handlers. |
| `client.command(def, fn)` | A slash, user, or message command. `client.syncCommands(serverId?)` registers them all. |
| `client.component(id, fn)` | Button clicks and menu picks. `id` can be a RegExp, e.g. `/^vote:/`. |
| `client.modal(id, fn)` | Form submits. Read fields with `i.field("custom_id")`. |
| `client.autocomplete(name, fn)` | Suggestions while someone types. Answer with `i.respond([...])`. |
| `Interaction` | `reply`, `defer`, `deferUpdate`, `update`, `respond`, `showModal`, `followUp`, `editReply`, `deleteReply`, plus `option()`, `options`, `subcommand`, `values`, `focused`, `user`. Pass `ephemeral: true` to show a reply only to the user. |
| `client.send / reply / edit / deleteMessage / react / messages / typing / dm` | Messages, with `files: [{ name, data }]` for uploads. |
| `client.member / members / addRole / removeRole / kick / ban / timeout` | Members and moderation. Pass a reason to show it in the audit log. |
| `REST` | Any `/api/v1` endpoint: `rest.get("/servers/123/roles")`. Retries on rate limits; errors throw `PhoenixError` with `status` and `code`. |
| `Gateway` | The raw gateway, if you'd rather handle events yourself. |
| `Embed`, `row`, `button`, `select`, `textInput`, `modal`, `option` | Builders for embeds, components, forms, and command options. |
| `interactionsHandler({ publicKey, client })` | A Node `http` handler for an interactions endpoint URL: checks signatures, answers PINGs, and runs your handlers. |
| `verifySignature(...)` | Check an `X-Signature-Ed25519` header yourself. |
| `timestamp(date, "R")`, `mention.user(id)` | Message formatting helpers. |

Events on `Client`: `ready`, `messageCreate`, `messageUpdate`, `messageDelete`, `interactionCreate`,
`serverCreate`, `serverUpdate`, `serverDelete`, `channelCreate`, `channelUpdate`, `channelDelete`,
`memberAdd`, `memberUpdate`, `memberRemove`, `reactionAdd`, `reactionRemove`, `dispatch` (every
event, raw), `reconnecting`, and `error`.

Message text: bots only see the text of messages that mention them, their DMs, and their own
messages unless the **Message content** intent is on (developer portal, Bot tab).

## HTTP interactions instead of the gateway

```js
import http from "node:http";
import { Client, interactionsHandler } from "@phoenix-connect/sdk";

const bot = new Client({ baseUrl: "https://chat.example.com", token: process.env.PHOENIX_BOT_TOKEN });
bot.command({ name: "hello", description: "Say hi" }, (i) => i.reply(`Hi ${i.user.username}!`));

http.createServer(interactionsHandler({ publicKey: process.env.PHOENIX_PUBLIC_KEY, client: bot })).listen(3000);
```

Set the URL as the app's **Interactions endpoint URL** in the portal. The first answer goes back in
the HTTP response; follow-ups use the REST API.

## Tests

`npm test` (or `node test/e2e.mjs http://localhost:8080`) runs the SDK against a local Phoenix
server: commands, autocomplete, buttons, menus, forms, deferred replies, files, and the HTTP
endpoint (start the server with `PHOENIX_ALLOW_PRIVATE_ENDPOINTS=1` for that part).

Discord bots don't need this SDK: they run on Phoenix as they are (see
[discord-compat.md](../../docs/discord-compat.md)).
