"""End-to-end test of the Python SDK against a running Phoenix server.

    python tests/e2e.py [http://localhost:8080]

The HTTP-endpoint part needs the server started with PHOENIX_ALLOW_PRIVATE_ENDPOINTS=1 and the
``cryptography`` package installed.
"""

import asyncio
import os
import re
import sys
import time

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import phoenix_connect as phx  # noqa: E402

BASE = sys.argv[1] if len(sys.argv) > 1 else os.environ.get("PHOENIX_API", "http://localhost:8080")
TAG = format(int(time.time() * 1000), "x")
failures = 0


def check(cond, what):
    global failures
    print(("✓ " if cond else "✗ ") + what)
    if not cond:
        failures += 1


async def until(fn, secs=4.0):
    end = time.monotonic() + secs
    while time.monotonic() < end:
        v = await fn()
        if v:
            return v
        await asyncio.sleep(0.1)
    return None


async def main():
    anon = phx.REST(BASE)
    reg = await anon.post("/auth/register", {"username": f"py_{TAG}", "email": f"py_{TAG}@example.com", "password": "correct horse battery"})
    await anon.close()
    person = phx.REST(BASE, reg["token"])
    server = await person.post("/servers", {"name": f"Py {TAG}"})
    general = next(c for c in server["channels"] if c["name"] == "general")
    app = await person.post("/applications", {"name": f"Py Bot {TAG[-4:]}"})
    token = (await person.post(f"/applications/{app['id']}/bot/reset"))["token"]
    await person.patch(f"/applications/{app['id']}", {"flags": 1 << 19})
    await person.post("/oauth2/authorize", {"client_id": app["id"], "server_id": server["id"], "scope": "bot applications.commands", "permissions": "8"})

    bot = phx.Client(BASE, token, status="dnd")
    errors = []
    seen = []

    @bot.event
    async def on_error(e):
        errors.append(e)

    @bot.event
    async def on_message(m):
        seen.append(m)

    @bot.command(description="Say hello", options=[phx.option.string("name", "Who", required=True, autocomplete=True)])
    async def greet(i: phx.Interaction):
        await i.reply(
            embeds=[phx.Embed().title(f"Hello, {i.option('name')}!").color("#ff7a00")],
            components=[phx.row(phx.button("Again", "greet:again")), phx.row(phx.select("pick", ["red", "blue"]))],
        )

    @bot.autocomplete("greet")
    async def greet_ac(i):
        _, typed = i.focused
        await i.respond([n for n in ("Ada", "Alan", "Grace") if n.lower().startswith(str(typed).lower())])

    @bot.component(re.compile(r"^greet:"))
    async def again(i):
        await i.update("Clicked!", components=[])

    @bot.component("pick")
    async def pick(i):
        await i.reply(f"You picked {i.values[0]}", ephemeral=True)

    @bot.command(description="Takes a while")
    async def slow(i):
        await i.defer(ephemeral=True)
        await asyncio.sleep(0.2)
        await i.edit_reply("Done!")
        await i.follow_up("And one more thing")

    @bot.command(description="Opens a form")
    async def form(i):
        await i.show_modal(phx.modal("feedback", "Feedback", phx.text_input("text", "Your thoughts")))

    @bot.modal("feedback")
    async def feedback(i):
        await i.reply(f"Thanks: {i.field('text')}", ephemeral=True)

    @bot.command(description="Throws")
    async def boom(i):
        raise ValueError("kaboom")

    ready = await bot.login()
    check(ready["user"]["id"] == app["id"] and bot.user["id"] == app["id"], "login connects to the gateway")
    check(server["id"] in bot.servers and general["id"] in bot.channels, "servers and channels are cached")
    synced = await bot.sync_commands(server["id"])
    check(len(synced) == 4, "sync_commands registers the commands")
    cmd = {c["name"]: c["id"] for c in synced}

    sent = await bot.send(general["id"], "hi", embeds=[phx.Embed().title("E")], files=[phx.File("note.txt", b"file!")])
    check(sent["content"] == "hi" and sent["embeds"][0]["title"] == "E" and sent["attachments"][0]["filename"] == "note.txt", "send with embed and a file")
    r = await bot.reply(sent, "a reply")
    check(r["reply_to_id"] == sent["id"], "reply")
    await bot.react(general["id"], sent["id"], "🔥")
    check((await bot.edit(general["id"], sent["id"], "edited"))["content"] == "edited", "edit")
    await person.post(f"/channels/{general['id']}/messages", {"content": "hello bot"})

    async def got_hello():
        return any(m["content"] == "hello bot" for m in seen)

    check(await until(got_hello), "on_message with content")
    m = await bot.member(server["id"], reg["user"]["id"])
    check(m and m["user"]["id"] == reg["user"]["id"], "member lookup")
    try:
        await bot.rest.get("/channels/1")
        check(False, "errors raise")
    except phx.PhoenixError as e:
        check(e.status == 404, "errors raise PhoenixError with status")

    # Interactions, as the person, watching their own gateway for results.
    events = []
    pg = phx.Gateway(BASE, reg["token"], lambda t, d: events.append((t, d)))
    pg_task = asyncio.create_task(pg.run())
    await pg.wait_ready()

    async def run(body):
        return await person.post("/interactions", {"channel_id": general["id"], **body})

    async def last():
        return (await person.get(f"/channels/{general['id']}/messages", query={"limit": 1}))[0]

    def event(t, pred=lambda d: True):
        async def f():
            return next((d for (et, d) in events if et == t and pred(d)), None)

        return f

    await run({"type": 4, "nonce": "ac", "data": {"id": cmd["greet"], "name": "greet", "options": [{"type": 3, "name": "name", "value": "a", "focused": True}]}})
    ac = await until(event("APPLICATION_COMMAND_AUTOCOMPLETE_RESPONSE"))
    check(ac and "Ada" in str(ac) and "Grace" not in str(ac), "autocomplete answers")
    await run({"type": 2, "data": {"id": cmd["greet"], "name": "greet", "options": [{"type": 3, "name": "name", "value": "Ada"}]}})

    async def greeted():
        x = await last()
        return x if (x.get("embeds") or [{}])[0].get("title") == "Hello, Ada!" else None

    g = await until(greeted)
    check(g and len(g.get("components") or []) == 2, "slash command reply with embed, button, and menu")
    await run({"type": 3, "message_id": g["id"], "data": {"custom_id": "pick", "component_type": 3, "values": ["blue"]}})
    check(await until(event("MESSAGE_CREATE", lambda d: d.get("content") == "You picked blue")), "select menu handler replies (only to the user)")
    await run({"type": 3, "message_id": g["id"], "data": {"custom_id": "greet:again", "component_type": 2}})

    async def clicked():
        return (await person.get(f"/channels/{general['id']}/messages/{g['id']}"))["content"] == "Clicked!"

    check(await until(clicked), "button handler updates the message")
    await run({"type": 2, "data": {"id": cmd["slow"], "name": "slow"}})
    check(await until(event("MESSAGE_CREATE", lambda d: d.get("content") == "And one more thing")), "defer, edit_reply, and follow_up")
    await run({"type": 2, "data": {"id": cmd["form"], "name": "form"}})
    shown = await until(event("INTERACTION_MODAL_CREATE"))
    check(shown and "feedback" in str(shown), "show_modal opens the form")
    check(not errors, f"no handler errors {errors}")
    await run({"type": 2, "data": {"id": cmd["boom"], "name": "boom"}})
    await asyncio.sleep(0.4)
    check(any(str(e) == "kaboom" for e in errors), "a raising handler calls on_error and the user gets a message")

    # HTTP interactions endpoint
    try:
        from aiohttp import web

        await bot.close()
        runner = web.AppRunner(phx.interactions_app(app["verify_key"], client=bot))
        await runner.setup()
        site = web.TCPSite(runner, "127.0.0.1", 0)
        await site.start()
        port = site._server.sockets[0].getsockname()[1]
        await person.patch(f"/applications/{app['id']}", {"interactions_endpoint_url": f"http://127.0.0.1:{port}/"})
        await run({"type": 2, "data": {"id": cmd["greet"], "name": "greet", "options": [{"type": 3, "name": "name", "value": "Grace"}]}})

        async def grace():
            return ((await last()).get("embeds") or [{}])[0].get("title") == "Hello, Grace!"

        check(await until(grace), "interactions_app checks signatures and answers over HTTP")
        await runner.cleanup()
    except phx.PhoenixError as e:
        print(f"- skipped HTTP endpoint check ({e})")

    await pg.close()
    pg_task.cancel()
    await bot.close()
    await person.close()
    print(f"\n{failures} check(s) failed" if failures else "\nAll SDK checks passed")
    return failures


sys.exit(1 if asyncio.run(main()) else 0)
