"""A small Phoenix bot: /roll, a button, a form, and a reply to "ping".

    PHOENIX_URL=https://chat.example.com PHOENIX_BOT_TOKEN=... python examples/bot.py
"""

import os
import random
import re

import phoenix_connect as phx

bot = phx.Client(os.environ["PHOENIX_URL"], token=os.environ["PHOENIX_BOT_TOKEN"])


@bot.command(description="Roll a die", options=[phx.option.integer("sides", "How many sides", min_value=2, max_value=1000)])
async def roll(i: phx.Interaction):
    sides = i.option("sides", 6)
    await i.reply(
        embeds=[phx.Embed().title(f"🎲 {random.randint(1, sides)}").description(f"{i.user['username']} rolled a d{sides}").color("#ff7a00")],
        components=[phx.row(phx.button("Roll again", f"roll:{sides}"))],
    )


@bot.component(re.compile(r"^roll:"))
async def roll_again(i: phx.Interaction):
    sides = int(i.custom_id.split(":")[1])
    await i.update(embeds=[phx.Embed().title(f"🎲 {random.randint(1, sides)}").color("#ff7a00")])


@bot.command(description="Send feedback")
async def feedback(i: phx.Interaction):
    await i.show_modal(phx.modal("feedback", "Feedback", phx.text_input("text", "What's on your mind?", style=phx.TextInputStyle.PARAGRAPH)))


@bot.modal("feedback")
async def got_feedback(i: phx.Interaction):
    await i.reply(f"Thanks! You said: {i.field('text')}", ephemeral=True)


@bot.event
async def on_message(m):
    if m["content"] == "ping" and not m["author"].get("bot"):
        await bot.reply(m, "pong")


@bot.event
async def on_ready():
    await bot.sync_commands()
    print(f"Logged in as {bot.user['username']} in {len(bot.servers)} servers")


bot.run()
