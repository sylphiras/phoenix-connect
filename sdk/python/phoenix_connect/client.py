"""REST client, gateway connection, interactions, and the bot ``Client``."""

from __future__ import annotations

import asyncio
import inspect
import json
import logging
import random
import re
from dataclasses import dataclass
from typing import Any, Awaitable, Callable, Iterable
from urllib.parse import quote

import aiohttp

from .builders import to_dict
from .constants import ComponentType, InteractionType, MessageFlags, OptionType, ResponseType

log = logging.getLogger("phoenix_connect")
VERSION = "0.1.0"

Handler = Callable[["Interaction"], Awaitable[Any]]


class PhoenixError(Exception):
    """The API answered with an error. ``status`` is the HTTP status, ``code`` Phoenix's error code."""

    def __init__(self, status: int, body: Any, method: str, path: str) -> None:
        msg = body.get("message") if isinstance(body, dict) else None
        super().__init__(msg or f"{method} {path} failed with {status}")
        self.status = status
        self.code = body.get("code") if isinstance(body, dict) else None
        self.body = body
        self.method = method
        self.path = path


@dataclass
class File:
    """A file to upload with a message."""

    name: str
    data: bytes
    description: str | None = None
    content_type: str = "application/octet-stream"


def _auth(token: str | None) -> str | None:
    if not token:
        return None
    if token.startswith(("Bot ", "Bearer ")):
        return token
    return f"Bearer {token}" if token.startswith("phx_") else f"Bot {token}"


def message_body(opts: str | dict | None = None, **kw: Any) -> tuple[dict[str, Any], list[File]]:
    """Turn a string or keyword options into a Phoenix message body.

    Options: content, embeds, embed, components, files, reply (message or id), mention_reply,
    ephemeral, flags, poll, sticker_ids, nonce.
    """
    o: dict[str, Any] = {"content": opts} if isinstance(opts, str) else dict(opts or {})
    o.update(kw)
    body: dict[str, Any] = {}
    if o.get("content") is not None:
        body["content"] = o["content"]
    if o.get("embeds") is not None:
        body["embeds"] = [to_dict(e) for e in o["embeds"]]
    if o.get("embed") is not None:
        body["embeds"] = [to_dict(o["embed"])]
    if o.get("components") is not None:
        body["components"] = [to_dict(c) for c in o["components"]]
    reply = o.get("reply")
    if reply:
        body["reply_to_id"] = reply if isinstance(reply, str) else reply["id"]
    if o.get("mention_reply") is not None:
        body["mention_reply"] = o["mention_reply"]
    for k in ("poll", "sticker_ids", "nonce", "allowed_mentions"):
        if o.get(k) is not None:
            body[k] = o[k]
    flags = int(o.get("flags") or 0)
    if o.get("ephemeral"):
        flags |= MessageFlags.EPHEMERAL
    if flags:
        body["flags"] = flags
    return body, list(o.get("files") or [])


class REST:
    """Talks to the Phoenix REST API (``/api/v1``)."""

    def __init__(self, base_url: str, token: str | None = None, retries: int = 3, session: aiohttp.ClientSession | None = None) -> None:
        self.base_url = base_url.rstrip("/")
        self.api = f"{self.base_url}/api/v1"
        self.token = token
        self.retries = retries
        self._session = session

    async def session(self) -> aiohttp.ClientSession:
        if self._session is None or self._session.closed:
            self._session = aiohttp.ClientSession(headers={"user-agent": f"PhoenixSDK (python, {VERSION})"})
        return self._session

    async def close(self) -> None:
        if self._session and not self._session.closed:
            await self._session.close()

    async def request(
        self,
        method: str,
        path: str,
        *,
        json_body: Any = None,
        form: aiohttp.FormData | None = None,
        reason: str | None = None,
        auth: bool = True,
        query: dict[str, Any] | None = None,
    ) -> Any:
        s = await self.session()
        headers: dict[str, str] = {}
        a = _auth(self.token) if auth else None
        if a:
            headers["authorization"] = a
        if reason:
            headers["x-audit-log-reason"] = quote(reason)
        params = {k: str(v) for k, v in (query or {}).items() if v is not None}
        for attempt in range(self.retries + 1):
            kwargs: dict[str, Any] = {"headers": headers, "params": params}
            if form is not None:
                kwargs["data"] = form
            elif json_body is not None:
                kwargs["json"] = json_body
            async with s.request(method, self.api + path, **kwargs) as res:
                if res.status == 204:
                    return None
                text = await res.text()
                try:
                    body = json.loads(text) if text else None
                except ValueError:
                    body = {"message": text}
                if res.status == 429 and attempt < self.retries:
                    wait = float((body or {}).get("retry_after") or res.headers.get("retry-after") or 1)
                    await asyncio.sleep(min(wait, 60))
                    continue
                if res.status >= 500 and method == "GET" and attempt < self.retries:
                    await asyncio.sleep(0.5 * 2**attempt)
                    continue
                if res.status >= 400:
                    raise PhoenixError(res.status, body, method, path)
                return body

    async def get(self, path: str, **kw: Any) -> Any:
        return await self.request("GET", path, **kw)

    async def post(self, path: str, body: Any = None, **kw: Any) -> Any:
        return await self.request("POST", path, json_body=body, **kw)

    async def patch(self, path: str, body: Any = None, **kw: Any) -> Any:
        return await self.request("PATCH", path, json_body=body, **kw)

    async def put(self, path: str, body: Any = None, **kw: Any) -> Any:
        return await self.request("PUT", path, json_body=body, **kw)

    async def delete(self, path: str, **kw: Any) -> Any:
        return await self.request("DELETE", path, **kw)

    async def upload(self, channel_id: str, file: File) -> dict[str, Any]:
        """Upload a file into a channel. Use the returned id in ``attachment_ids``."""
        form = aiohttp.FormData()
        form.add_field("file", file.data, filename=file.name, content_type=file.content_type)
        if file.description:
            form.add_field("description", file.description)
        return await self.request("POST", f"/channels/{channel_id}/attachments", form=form)


class Gateway:
    """The Phoenix gateway (``/gateway``): hello, identify, heartbeats, dispatches, reconnects."""

    def __init__(self, base_url: str, token: str, on_dispatch: Callable[[str, Any], Any], reconnect: bool = True) -> None:
        self.url = re.sub(r"^http", "ws", base_url.rstrip("/")) + "/gateway"
        self.token = token
        self.on_dispatch = on_dispatch
        self.reconnect = reconnect
        self.seq = 0
        self._ws: aiohttp.ClientWebSocketResponse | None = None
        self._session: aiohttp.ClientSession | None = None
        self._stopped = False
        self._ready = asyncio.Event()
        self.ready_data: Any = None

    async def send(self, frame: dict[str, Any]) -> None:
        if self._ws is not None and not self._ws.closed:
            await self._ws.send_str(json.dumps(frame))

    async def set_status(self, status: str) -> None:
        """"online", "idle", "dnd", or "invisible"."""
        await self.send({"op": "presence_update", "d": {"status": status}})

    async def close(self) -> None:
        self._stopped = True
        if self._ws is not None:
            await self._ws.close()
        if self._session is not None:
            await self._session.close()

    async def run(self) -> None:
        """Connect and keep the connection up until close()."""
        attempts = 0
        self._session = aiohttp.ClientSession()
        token = (_auth(self.token) or "").removeprefix("Bearer ")
        while not self._stopped:
            beat: asyncio.Task | None = None
            try:
                async with self._session.ws_connect(self.url, heartbeat=None, max_msg_size=0) as ws:
                    self._ws = ws
                    acked = True

                    async def heartbeats(every: float) -> None:
                        nonlocal acked
                        while True:
                            await asyncio.sleep(every)
                            if not acked:
                                await ws.close(code=4000, message=b"zombie connection")
                                return
                            acked = False
                            await self.send({"op": "heartbeat", "d": self.seq})

                    async for msg in ws:
                        if msg.type != aiohttp.WSMsgType.TEXT:
                            continue
                        f = json.loads(msg.data)
                        op = f.get("op")
                        if op == "hello":
                            every = (f.get("d") or {}).get("heartbeat_interval", 41250) / 1000
                            beat = asyncio.create_task(heartbeats(every))
                            await self.send({"op": "identify", "d": {"token": token}})
                        elif op == "heartbeat_ack":
                            acked = True
                        elif op == "dispatch":
                            self.seq = f.get("s") or self.seq
                            if f.get("t") == "READY":
                                attempts = 0
                                self.ready_data = f.get("d")
                                self._ready.set()
                            res = self.on_dispatch(f.get("t"), f.get("d"))
                            if inspect.isawaitable(res):
                                asyncio.create_task(res)
                    if ws.close_code == 4004:
                        raise PhoenixError(401, {"message": "Authentication failed: check your bot token."}, "GATEWAY", "/gateway")
            except PhoenixError:
                self._stopped = True
                raise
            except (aiohttp.ClientError, asyncio.TimeoutError) as e:
                log.warning("gateway connection failed: %s", e)
            finally:
                if beat:
                    beat.cancel()
            if self._stopped or not self.reconnect:
                return
            delay = min(30.0, 2**attempts) + random.random() / 2
            attempts += 1
            log.info("gateway reconnecting in %.1fs", delay)
            await asyncio.sleep(delay)

    async def wait_ready(self) -> Any:
        await self._ready.wait()
        return self.ready_data


def _find_options(options: list | None) -> tuple[list[str], list[dict]]:
    path: list[str] = []
    lst = options or []
    while len(lst) == 1 and lst[0].get("type") in (OptionType.SUBCOMMAND, OptionType.SUBCOMMAND_GROUP):
        path.append(lst[0]["name"])
        lst = lst[0].get("options") or []
    return path, lst


class Interaction:
    """One interaction: a slash command, a click, a menu pick, a form submit, or autocomplete."""

    def __init__(self, client: "Client", data: dict[str, Any], respond: Callable[[dict], Awaitable[Any]] | None = None) -> None:
        self.client = client
        self.raw = data
        self.id: str = data["id"]
        self.application_id: str = data["application_id"]
        self.type: int = data["type"]
        self.token: str = data["token"]
        self.data: dict[str, Any] = data.get("data") or {}
        self.channel_id: str | None = data.get("channel_id")
        self.server_id: str | None = data.get("guild_id")
        self.member: dict | None = data.get("member")
        self.message: dict | None = data.get("message")
        self.user: dict = (self.member or {}).get("user") or data.get("user") or {}
        self.responded = False
        self._respond_http = respond
        self.subcommand_path, self._options = _find_options(self.data.get("options"))

    @property
    def command_name(self) -> str | None:
        return self.data.get("name")

    @property
    def custom_id(self) -> str | None:
        return self.data.get("custom_id")

    @property
    def values(self) -> list[str]:
        return self.data.get("values") or []

    @property
    def subcommand(self) -> str:
        return " ".join(self.subcommand_path)

    def is_command(self) -> bool:
        return self.type == InteractionType.APPLICATION_COMMAND

    def is_component(self) -> bool:
        return self.type == InteractionType.MESSAGE_COMPONENT

    def is_button(self) -> bool:
        return self.is_component() and self.data.get("component_type") == ComponentType.BUTTON

    def is_modal_submit(self) -> bool:
        return self.type == InteractionType.MODAL_SUBMIT

    def is_autocomplete(self) -> bool:
        return self.type == InteractionType.AUTOCOMPLETE

    def option(self, name: str, default: Any = None) -> Any:
        """The value of an option (users, roles, and channels come back resolved when possible)."""
        o = next((x for x in self._options if x["name"] == name), None)
        if o is None:
            return default
        r = self.data.get("resolved") or {}
        v = o.get("value")
        t = o.get("type")
        if t == OptionType.USER and v in (r.get("users") or {}):
            return {**r["users"][v], "member": (r.get("members") or {}).get(v)}
        if t == OptionType.ROLE:
            return (r.get("roles") or {}).get(v, v)
        if t == OptionType.CHANNEL:
            return (r.get("channels") or {}).get(v, v)
        if t == OptionType.ATTACHMENT:
            return (r.get("attachments") or {}).get(v, v)
        return v

    @property
    def options(self) -> dict[str, Any]:
        return {o["name"]: self.option(o["name"]) for o in self._options}

    @property
    def focused(self) -> tuple[str, Any] | None:
        """(name, value) of the option being typed in (autocomplete)."""
        o = next((x for x in self._options if x.get("focused")), None)
        return (o["name"], o.get("value")) if o else None

    def field(self, custom_id: str) -> str | None:
        """A text input's value from a submitted form."""
        for r in self.data.get("components") or []:
            for c in r.get("components") or []:
                if c.get("custom_id") == custom_id:
                    return c.get("value")
        return None

    async def _callback(self, kind: int, data: dict | None = None) -> Any:
        if self.responded:
            raise RuntimeError("This interaction was already answered. Use follow_up() or edit_reply().")
        self.responded = True
        payload: dict[str, Any] = {"type": int(kind)}
        if data is not None:
            payload["data"] = data
        if self._respond_http:
            return await self._respond_http(payload)
        return await self.client.rest.post(f"/interactions/{self.id}/{self.token}/callback", payload, auth=False)

    async def reply(self, content: str | dict | None = None, **kw: Any) -> Any:
        """Answer with a message. ``ephemeral=True`` shows it only to the user."""
        return await self._callback(ResponseType.CHANNEL_MESSAGE, message_body(content, **kw)[0])

    async def defer(self, ephemeral: bool = False) -> Any:
        """Show "thinking…" and answer later with edit_reply() or follow_up() (within 15 minutes)."""
        return await self._callback(ResponseType.DEFERRED_CHANNEL_MESSAGE, {"flags": int(MessageFlags.EPHEMERAL)} if ephemeral else None)

    async def defer_update(self) -> Any:
        """Components only: acknowledge the click and edit the message later."""
        return await self._callback(ResponseType.DEFERRED_UPDATE_MESSAGE)

    async def update(self, content: str | dict | None = None, **kw: Any) -> Any:
        """Components only: edit the message the component is on."""
        return await self._callback(ResponseType.UPDATE_MESSAGE, message_body(content, **kw)[0])

    async def respond(self, choices: Iterable[Any]) -> Any:
        """Autocomplete: up to 25 choices, as values or {"name", "value"} dicts."""
        out = [c if isinstance(c, dict) else {"name": str(c), "value": c} for c in list(choices)[:25]]
        return await self._callback(ResponseType.AUTOCOMPLETE_RESULT, {"choices": out})

    async def show_modal(self, modal: dict) -> Any:
        """Open a pop-up form."""
        return await self._callback(ResponseType.MODAL, to_dict(modal))

    async def follow_up(self, content: str | dict | None = None, **kw: Any) -> Any:
        return await self.client.rest.post(f"/webhooks/{self.application_id}/{self.token}", message_body(content, **kw)[0], auth=False)

    async def edit_reply(self, content: str | dict | None = None, **kw: Any) -> Any:
        return await self.client.rest.patch(
            f"/webhooks/{self.application_id}/{self.token}/messages/@original", message_body(content, **kw)[0], auth=False
        )

    async def delete_reply(self) -> Any:
        return await self.client.rest.delete(f"/webhooks/{self.application_id}/{self.token}/messages/@original", auth=False)


def _matches(key: str | re.Pattern, custom_id: str | None) -> bool:
    if isinstance(key, re.Pattern):
        return bool(key.search(custom_id or ""))
    return key == custom_id


class Client:
    """A bot. Connects to the gateway, caches servers and channels, and routes interactions to
    the handlers you register with the ``command``, ``component``, ``modal``, and ``autocomplete``
    decorators.

    Events (register with ``@client.event``): on_ready, on_message, on_message_update,
    on_message_delete, on_interaction, on_server_create, on_server_delete, on_member_add,
    on_member_remove, on_reaction_add, on_reaction_remove, on_dispatch (every event), on_error.
    """

    def __init__(self, base_url: str, token: str, status: str | None = None) -> None:
        self.base_url = base_url
        self.token = token
        self.status = status
        self.rest = REST(base_url, token)
        self.gateway: Gateway | None = None
        self.user: dict | None = None
        self.application: dict | None = None
        self.servers: dict[str, dict] = {}
        self.channels: dict[str, dict] = {}
        self._events: dict[str, list[Callable]] = {}
        self._commands: dict[str, Handler] = {}
        self._defs: dict[str, dict] = {}
        self._components: list[tuple[str | re.Pattern, Handler]] = []
        self._modals: list[tuple[str | re.Pattern, Handler]] = []
        self._autocomplete: dict[str, Handler] = {}

    # ----- registration -----

    def event(self, fn: Callable) -> Callable:
        """Register an event handler named after the event, e.g. ``async def on_message(m)``."""
        self._events.setdefault(fn.__name__, []).append(fn)
        return fn

    def listen(self, name: str) -> Callable[[Callable], Callable]:
        def deco(fn: Callable) -> Callable:
            self._events.setdefault(name if name.startswith("on_") else f"on_{name}", []).append(fn)
            return fn

        return deco

    def command(
        self,
        name: str | None = None,
        description: str = "",
        options: list | None = None,
        type: int = 1,
        **extra: Any,
    ) -> Callable[[Handler], Handler]:
        """Register a command handler. The name defaults to the function's name."""

        def deco(fn: Handler) -> Handler:
            n = name or fn.__name__
            d = {"name": n, "type": type, "options": options or [], **extra}
            if type == 1:
                d["description"] = description or (fn.__doc__ or n).strip().split("\n")[0][:100]
            self._defs[n] = d
            self._commands[n] = fn
            return fn

        return deco

    def component(self, custom_id: str | re.Pattern) -> Callable[[Handler], Handler]:
        """Handle clicks and menu picks with this custom_id (or matching this compiled regex)."""

        def deco(fn: Handler) -> Handler:
            self._components.append((custom_id, fn))
            return fn

        return deco

    def modal(self, custom_id: str | re.Pattern) -> Callable[[Handler], Handler]:
        """Handle form submits with this custom_id (or matching this compiled regex)."""

        def deco(fn: Handler) -> Handler:
            self._modals.append((custom_id, fn))
            return fn

        return deco

    def autocomplete(self, command_name: str) -> Callable[[Handler], Handler]:
        def deco(fn: Handler) -> Handler:
            self._autocomplete[command_name] = fn
            return fn

        return deco

    async def sync_commands(self, server_id: str | None = None) -> list[dict]:
        """Replace the app's commands with the registered ones. Pass a server id to register them
        in one server only (they show up instantly; good while developing)."""
        app_id = (self.application or {}).get("id") or (await self.rest.get("/applications/@me"))["id"]
        path = f"/applications/{app_id}/servers/{server_id}/commands" if server_id else f"/applications/{app_id}/commands"
        return await self.rest.put(path, list(self._defs.values()))

    # ----- running -----

    async def _emit(self, name: str, *args: Any) -> None:
        for fn in self._events.get(name, []):
            try:
                await fn(*args)
            except Exception as e:  # noqa: BLE001
                if name == "on_error":
                    log.exception("error in on_error")
                else:
                    await self._emit_error(e)

    async def _emit_error(self, e: BaseException) -> None:
        if self._events.get("on_error"):
            await self._emit("on_error", e)
        else:
            log.error("unhandled error", exc_info=e)

    def _cache_server(self, s: dict) -> None:
        self.servers[s["id"]] = s
        for c in (s.get("channels") or []) + (s.get("threads") or []):
            self.channels[c["id"]] = c

    async def _dispatch(self, t: str, d: Any) -> None:
        await self._emit("on_dispatch", t, d)
        if t == "READY":
            self.user = d.get("user")
            self.application = d.get("application") or {"id": (self.user or {}).get("id")}
            self.servers.clear()
            self.channels.clear()
            for s in d.get("servers") or []:
                self._cache_server(s)
            for c in d.get("dms") or []:
                self.channels[c["id"]] = c
            if self.status and self.gateway:
                await self.gateway.set_status(self.status)
            await self._emit("on_ready")
        elif t == "SERVER_CREATE":
            self._cache_server(d)
            await self._emit("on_server_create", d)
        elif t == "SERVER_DELETE":
            for c in (self.servers.pop(d["id"], {}) or {}).get("channels") or []:
                self.channels.pop(c["id"], None)
            await self._emit("on_server_delete", d)
        elif t in ("CHANNEL_CREATE", "CHANNEL_UPDATE", "THREAD_CREATE", "THREAD_UPDATE"):
            self.channels[d["id"]] = d
        elif t in ("CHANNEL_DELETE", "THREAD_DELETE"):
            self.channels.pop(d["id"], None)
        elif t == "INTERACTION_CREATE":
            await self.handle_interaction(d)
        else:
            name = {
                "MESSAGE_CREATE": "on_message",
                "MESSAGE_UPDATE": "on_message_update",
                "MESSAGE_DELETE": "on_message_delete",
                "MEMBER_ADD": "on_member_add",
                "MEMBER_UPDATE": "on_member_update",
                "MEMBER_REMOVE": "on_member_remove",
                "REACTION_ADD": "on_reaction_add",
                "REACTION_REMOVE": "on_reaction_remove",
                "SERVER_UPDATE": "on_server_update",
            }.get(t)
            if name:
                await self._emit(name, d)

    async def handle_interaction(self, data: dict, respond: Callable[[dict], Awaitable[Any]] | None = None) -> Interaction:
        """Run the handlers for an interaction. Called for you on the gateway; call it yourself
        from an HTTP endpoint (see ``interactions_app``) with a ``respond`` coroutine."""
        i = Interaction(self, data, respond)
        await self._emit("on_interaction", i)
        handler: Handler | None = None
        if i.is_command():
            handler = self._commands.get(i.command_name or "")
        elif i.is_autocomplete():
            handler = self._autocomplete.get(i.command_name or "")
        elif i.is_component():
            handler = next((fn for k, fn in self._components if _matches(k, i.custom_id)), None)
        elif i.is_modal_submit():
            handler = next((fn for k, fn in self._modals if _matches(k, i.custom_id)), None)
        if handler is None:
            return i
        try:
            await handler(i)
        except Exception as e:  # noqa: BLE001
            await self._emit_error(e)
            if not i.responded and not i.is_autocomplete():
                try:
                    await i.reply("Something went wrong running that.", ephemeral=True)
                except Exception:  # noqa: BLE001
                    pass
        return i

    async def start(self) -> None:
        """Connect and run until close()."""
        self.gateway = Gateway(self.base_url, self.token, self._dispatch)
        try:
            await self.gateway.run()
        finally:
            await self.rest.close()

    async def login(self) -> dict:
        """Connect in the background and return READY (for scripts and tests)."""
        self.gateway = Gateway(self.base_url, self.token, self._dispatch)
        self._task = asyncio.create_task(self.gateway.run())
        ready = asyncio.create_task(self.gateway.wait_ready())
        done, _ = await asyncio.wait({ready, self._task}, return_when=asyncio.FIRST_COMPLETED)
        if self._task in done:
            ready.cancel()
            self._task.result()
            raise RuntimeError("gateway closed before READY")
        return ready.result()

    async def close(self) -> None:
        if self.gateway:
            await self.gateway.close()
        await self.rest.close()

    def run(self) -> None:
        """Connect and run forever (Ctrl+C to stop)."""
        try:
            asyncio.run(self.start())
        except KeyboardInterrupt:
            pass

    # ----- shortcuts -----

    async def send(self, channel_id: str, content: str | dict | None = None, **kw: Any) -> dict:
        """Send a message. Keyword options: embeds, components, files=[File(...)], reply, ..."""
        body, files = message_body(content, **kw)
        if files:
            atts = await asyncio.gather(*(self.rest.upload(channel_id, f) for f in files))
            body["attachment_ids"] = [a["id"] for a in atts]
        return await self.rest.post(f"/channels/{channel_id}/messages", body)

    async def reply(self, message: dict, content: str | dict | None = None, **kw: Any) -> dict:
        return await self.send(message["channel_id"], content, reply=message["id"], **kw)

    async def edit(self, channel_id: str, message_id: str, content: str | dict | None = None, **kw: Any) -> dict:
        return await self.rest.patch(f"/channels/{channel_id}/messages/{message_id}", message_body(content, **kw)[0])

    async def delete_message(self, channel_id: str, message_id: str, reason: str | None = None) -> Any:
        return await self.rest.delete(f"/channels/{channel_id}/messages/{message_id}", reason=reason)

    async def react(self, channel_id: str, message_id: str, emoji: str) -> Any:
        return await self.rest.put(f"/channels/{channel_id}/messages/{message_id}/reactions/{quote(emoji, safe=':')}/@me")

    async def messages(self, channel_id: str, **query: Any) -> list[dict]:
        return await self.rest.get(f"/channels/{channel_id}/messages", query=query)

    async def typing(self, channel_id: str) -> Any:
        return await self.rest.post(f"/channels/{channel_id}/typing")

    async def dm(self, user_id: str) -> dict:
        return await self.rest.post("/users/@me/channels", {"recipient_ids": [user_id]})

    async def member(self, server_id: str, user_id: str) -> dict | None:
        # Members are listed in id order, so start just before this one.
        found = await self.rest.get(f"/servers/{server_id}/members", query={"after": int(user_id) - 1, "limit": 1})
        return found[0] if found and found[0]["user"]["id"] == user_id else None

    async def members(self, server_id: str, after: str | None = None, limit: int = 1000) -> list[dict]:
        return await self.rest.get(f"/servers/{server_id}/members", query={"after": after, "limit": limit})

    async def add_role(self, server_id: str, user_id: str, role_id: str, reason: str | None = None) -> Any:
        return await self.rest.put(f"/servers/{server_id}/members/{user_id}/roles/{role_id}", reason=reason)

    async def remove_role(self, server_id: str, user_id: str, role_id: str, reason: str | None = None) -> Any:
        return await self.rest.delete(f"/servers/{server_id}/members/{user_id}/roles/{role_id}", reason=reason)

    async def kick(self, server_id: str, user_id: str, reason: str | None = None) -> Any:
        return await self.rest.delete(f"/servers/{server_id}/members/{user_id}", reason=reason)

    async def ban(self, server_id: str, user_id: str, reason: str | None = None, delete_message_seconds: int = 0) -> Any:
        return await self.rest.put(f"/servers/{server_id}/bans/{user_id}", {"delete_message_seconds": delete_message_seconds}, reason=reason)

    async def timeout(self, server_id: str, user_id: str, seconds: int, reason: str | None = None) -> Any:
        return await self.rest.put(f"/servers/{server_id}/members/{user_id}/timeout", {"seconds": seconds}, reason=reason)

    async def set_status(self, status: str) -> None:
        self.status = status
        if self.gateway:
            await self.gateway.set_status(status)
