# Phoenix Connect Python SDK

The official Python SDK for building bots and apps on [Phoenix Connect](../../README.md). Async,
built on aiohttp; Python 3.10 or newer.

```python
import os, random
import phoenix_connect as phx

bot = phx.Client("https://chat.example.com", token=os.environ["PHOENIX_BOT_TOKEN"])

@bot.command(description="Roll a die", options=[phx.option.integer("sides", "How many sides")])
async def roll(i: phx.Interaction):
    await i.reply(embeds=[phx.Embed().title(f"🎲 {random.randint(1, i.option('sides', 6))}")])

@bot.event
async def on_message(m):
    if m["content"] == "ping":
        await bot.reply(m, "pong")

@bot.event
async def on_ready():
    await bot.sync_commands()  # registers /roll

bot.run()
```

Make the app and its token in the developer portal (`/developers` on your instance). A full example
is in [`examples/bot.py`](examples/bot.py).

## Install

Until it's on PyPI, install it from the repository:

```sh
pip install ./sdk/python            # from a clone of phoenix-connect
pip install "./sdk/python[http]"    # also for HTTP interactions (signature checks)
```

## What's in it

| | |
|---|---|
| `Client` | Connects to the gateway (reconnects on its own), caches `servers` and `channels`, and routes interactions to your handlers. `bot.run()` runs forever; `await bot.login()` connects in the background. |
| `@bot.command(...)` | A slash command named after the function (or `name=`). `type=2` or `3` for user and message commands. `await bot.sync_commands(server_id=None)` registers them. |
| `@bot.component(id)` | Button clicks and menu picks. `id` can be a compiled regex, e.g. `re.compile(r"^vote:")`. |
| `@bot.modal(id)` | Form submits. Read fields with `i.field("custom_id")`. |
| `@bot.autocomplete(name)` | Suggestions while someone types: `name, typed = i.focused`, then `await i.respond([...])`. |
| `@bot.event` | `on_ready`, `on_message`, `on_message_update`, `on_message_delete`, `on_interaction`, `on_server_create`, `on_server_update`, `on_server_delete`, `on_member_add`, `on_member_update`, `on_member_remove`, `on_reaction_add`, `on_reaction_remove`, `on_dispatch` (every event, raw), `on_error`. |
| `Interaction` | `reply`, `defer`, `defer_update`, `update`, `respond`, `show_modal`, `follow_up`, `edit_reply`, `delete_reply`, plus `option()`, `options`, `subcommand`, `values`, `focused`, `user`. Pass `ephemeral=True` to show a reply only to the user. |
| `bot.send / reply / edit / delete_message / react / messages / typing / dm` | Messages, with `files=[phx.File("a.png", data)]` for uploads. |
| `bot.member / members / add_role / remove_role / kick / ban / timeout` | Members and moderation. Pass `reason=` to show it in the audit log. |
| `phx.REST` | Any `/api/v1` endpoint: `await rest.get("/servers/123/roles")`. Retries on rate limits; errors raise `PhoenixError` with `status` and `code`. |
| `phx.Gateway` | The raw gateway, if you'd rather handle events yourself. |
| `phx.Embed`, `row`, `button`, `select`, `text_input`, `modal`, `option.*` | Builders for embeds, components, forms, and command options. |
| `phx.interactions_app(public_key, client=bot)` | An aiohttp app for an interactions endpoint URL: checks signatures, answers PINGs, runs your handlers. |
| `phx.timestamp(dt, "R")`, `phx.mention.user(id)` | Message formatting helpers. |

Objects (messages, members, servers) are the API's JSON as plain dicts.

Message text: bots only see the text of messages that mention them, their DMs, and their own
messages unless the **Message content** intent is on (developer portal, Bot tab).

## HTTP interactions instead of the gateway

```python
from aiohttp import web
web.run_app(phx.interactions_app(os.environ["PHOENIX_PUBLIC_KEY"], client=bot), port=3000)
```

Set the URL as the app's **Interactions endpoint URL** in the portal.

## Tests

`python tests/e2e.py http://localhost:8080` runs the SDK against a local Phoenix server: commands,
autocomplete, buttons, menus, forms, deferred replies, files, and the HTTP endpoint (start the
server with `PHOENIX_ALLOW_PRIVATE_ENDPOINTS=1` for that part).

Discord bots don't need this SDK: discord.py bots run on Phoenix as they are (see
[discord-compat.md](../../docs/discord-compat.md)).
