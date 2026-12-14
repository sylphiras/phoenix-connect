"""Phoenix Connect Python SDK (phoenix.py).

Build bots and apps for Phoenix Connect: REST, the gateway, slash commands, buttons, select menus,
forms, autocomplete, and HTTP interactions.

    import phoenix_connect as phx

    bot = phx.Client("https://chat.example.com", token=os.environ["PHOENIX_BOT_TOKEN"])

    @bot.command(description="Roll a die", options=[phx.option.integer("sides", "How many sides")])
    async def roll(i: phx.Interaction):
        await i.reply(f"🎲 {random.randint(1, i.option('sides', 6))}")

    bot.run()
"""

from .client import Client, Gateway, Interaction, PhoenixError, REST, File
from .builders import Embed, row, button, select, text_input, modal, option, timestamp, mention
from .constants import (
    ButtonStyle,
    CommandType,
    ComponentType,
    InteractionType,
    MessageFlags,
    OptionType,
    Permissions,
    ResponseType,
    TextInputStyle,
)
from .signature import verify_signature, interactions_app

__version__ = "0.1.0"

__all__ = [
    "Client",
    "Gateway",
    "Interaction",
    "PhoenixError",
    "REST",
    "File",
    "Embed",
    "row",
    "button",
    "select",
    "text_input",
    "modal",
    "option",
    "timestamp",
    "mention",
    "ButtonStyle",
    "CommandType",
    "ComponentType",
    "InteractionType",
    "MessageFlags",
    "OptionType",
    "Permissions",
    "ResponseType",
    "TextInputStyle",
    "verify_signature",
    "interactions_app",
]
