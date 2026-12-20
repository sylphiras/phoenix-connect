"""Builders for embeds, components, forms, and command options. They all return plain dicts
(or objects with ``to_dict()``) that you can pass straight to the API."""

from __future__ import annotations

import datetime as _dt
from typing import Any, Iterable

from .constants import ButtonStyle, ComponentType, OptionType, TextInputStyle


def to_dict(x: Any) -> Any:
    return x.to_dict() if hasattr(x, "to_dict") else x


class Embed:
    """A rich embed. Every setter returns the embed, so calls chain."""

    def __init__(self, **data: Any) -> None:
        self.data: dict[str, Any] = dict(data)

    def title(self, t: str) -> "Embed":
        self.data["title"] = t
        return self

    def description(self, d: str) -> "Embed":
        self.data["description"] = d
        return self

    def url(self, u: str) -> "Embed":
        self.data["url"] = u
        return self

    def color(self, c: int | str) -> "Embed":
        self.data["color"] = int(c.lstrip("#"), 16) if isinstance(c, str) else c
        return self

    def field(self, name: str, value: Any, inline: bool = False) -> "Embed":
        self.data.setdefault("fields", []).append({"name": name, "value": str(value), "inline": inline})
        return self

    def author(self, name: str, url: str | None = None, icon_url: str | None = None) -> "Embed":
        self.data["author"] = {"name": name, "url": url, "icon_url": icon_url}
        return self

    def footer(self, text: str, icon_url: str | None = None) -> "Embed":
        self.data["footer"] = {"text": text, "icon_url": icon_url}
        return self

    def image(self, url: str) -> "Embed":
        self.data["image"] = {"url": url}
        return self

    def thumbnail(self, url: str) -> "Embed":
        self.data["thumbnail"] = {"url": url}
        return self

    def timestamp(self, t: _dt.datetime | None = None) -> "Embed":
        self.data["timestamp"] = (t or _dt.datetime.now(_dt.timezone.utc)).isoformat()
        return self

    def to_dict(self) -> dict[str, Any]:
        return self.data


def row(*components: Any) -> dict[str, Any]:
    """A row of up to 5 buttons, or one select menu."""
    return {"type": ComponentType.ACTION_ROW, "components": [to_dict(c) for c in components]}


def button(
    label: str | None = None,
    custom_id: str | None = None,
    style: int = ButtonStyle.PRIMARY,
    url: str | None = None,
    emoji: str | dict | None = None,
    disabled: bool = False,
) -> dict[str, Any]:
    """A button: give ``custom_id`` (and a style), or ``url`` for a link button."""
    b: dict[str, Any] = {"type": ComponentType.BUTTON, "label": label, "style": ButtonStyle.LINK if url else style, "disabled": disabled}
    if url:
        b["url"] = url
    else:
        b["custom_id"] = custom_id
    if emoji:
        b["emoji"] = {"name": emoji} if isinstance(emoji, str) else emoji
    return b


def select(
    custom_id: str,
    options: Iterable[str | dict] = (),
    placeholder: str | None = None,
    min_values: int = 1,
    max_values: int = 1,
    kind: str = "string",
    disabled: bool = False,
) -> dict[str, Any]:
    """A select menu. ``kind`` is "string" (default), "user", "role", "mentionable", or "channel"."""
    t = {"string": 3, "user": 5, "role": 6, "mentionable": 7, "channel": 8}.get(kind, 3)
    s: dict[str, Any] = {
        "type": t,
        "custom_id": custom_id,
        "placeholder": placeholder,
        "min_values": min_values,
        "max_values": max_values,
        "disabled": disabled,
    }
    if t == 3:
        s["options"] = [{"label": o, "value": o} if isinstance(o, str) else o for o in options]
    return s


def text_input(
    custom_id: str,
    label: str,
    style: int = TextInputStyle.SHORT,
    required: bool = True,
    placeholder: str | None = None,
    value: str | None = None,
    min_length: int | None = None,
    max_length: int | None = None,
) -> dict[str, Any]:
    """A text box for a modal (already wrapped in its row)."""
    c = {"type": ComponentType.TEXT_INPUT, "custom_id": custom_id, "label": label, "style": style, "required": required}
    for k, v in (("placeholder", placeholder), ("value", value), ("min_length", min_length), ("max_length", max_length)):
        if v is not None:
            c[k] = v
    return row(c)


def modal(custom_id: str, title: str, *inputs: dict) -> dict[str, Any]:
    """A pop-up form with up to 5 text inputs."""
    return {"custom_id": custom_id, "title": title, "components": list(inputs)}


class _Option:
    """Command options: ``option.string("name", "description", required=True)``."""

    @staticmethod
    def _make(t: int, name: str, description: str, **extra: Any) -> dict[str, Any]:
        return {"type": t, "name": name, "description": description, **extra}

    def string(self, name: str, description: str, **extra: Any) -> dict[str, Any]:
        return self._make(OptionType.STRING, name, description, **extra)

    def integer(self, name: str, description: str, **extra: Any) -> dict[str, Any]:
        return self._make(OptionType.INTEGER, name, description, **extra)

    def number(self, name: str, description: str, **extra: Any) -> dict[str, Any]:
        return self._make(OptionType.NUMBER, name, description, **extra)

    def boolean(self, name: str, description: str, **extra: Any) -> dict[str, Any]:
        return self._make(OptionType.BOOLEAN, name, description, **extra)

    def user(self, name: str, description: str, **extra: Any) -> dict[str, Any]:
        return self._make(OptionType.USER, name, description, **extra)

    def channel(self, name: str, description: str, **extra: Any) -> dict[str, Any]:
        return self._make(OptionType.CHANNEL, name, description, **extra)

    def role(self, name: str, description: str, **extra: Any) -> dict[str, Any]:
        return self._make(OptionType.ROLE, name, description, **extra)

    def mentionable(self, name: str, description: str, **extra: Any) -> dict[str, Any]:
        return self._make(OptionType.MENTIONABLE, name, description, **extra)

    def attachment(self, name: str, description: str, **extra: Any) -> dict[str, Any]:
        return self._make(OptionType.ATTACHMENT, name, description, **extra)

    def subcommand(self, name: str, description: str, options: list | None = None) -> dict[str, Any]:
        return self._make(OptionType.SUBCOMMAND, name, description, options=options or [])

    def group(self, name: str, description: str, subcommands: list) -> dict[str, Any]:
        return self._make(OptionType.SUBCOMMAND_GROUP, name, description, options=subcommands)

    @staticmethod
    def choice(name: str, value: Any) -> dict[str, Any]:
        return {"name": name, "value": value}


option = _Option()


def timestamp(when: _dt.datetime | float, style: str = "f") -> str:
    """Timestamp markdown that shows in each reader's own time zone. Styles: t T d D f F R."""
    seconds = int(when.timestamp() if isinstance(when, _dt.datetime) else when)
    return f"<t:{seconds}:{style}>"


class mention:
    @staticmethod
    def user(user_id: str) -> str:
        return f"<@{user_id}>"

    @staticmethod
    def role(role_id: str) -> str:
        return f"<@&{role_id}>"

    @staticmethod
    def channel(channel_id: str) -> str:
        return f"<#{channel_id}>"
