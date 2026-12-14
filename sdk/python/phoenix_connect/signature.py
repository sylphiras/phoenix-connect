"""Signature checks and an aiohttp app for receiving interactions over HTTP.

Needs the ``cryptography`` package: ``pip install "phoenix-connect[http]"``.
"""

from __future__ import annotations

import json
from typing import TYPE_CHECKING, Any, Awaitable, Callable

from .constants import InteractionType, ResponseType

if TYPE_CHECKING:  # pragma: no cover
    from aiohttp import web

    from .client import Client


def verify_signature(public_key_hex: str, signature_hex: str, timestamp: str, body: bytes) -> bool:
    """Check the ``X-Signature-Ed25519`` header of an interaction Phoenix sent to your endpoint."""
    try:
        from cryptography.exceptions import InvalidSignature
        from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PublicKey
    except ImportError as e:  # pragma: no cover
        raise RuntimeError('Install "phoenix-connect[http]" (the cryptography package) to check signatures.') from e
    try:
        key = Ed25519PublicKey.from_public_bytes(bytes.fromhex(public_key_hex))
        key.verify(bytes.fromhex(signature_hex), timestamp.encode() + body)
        return True
    except (InvalidSignature, ValueError):
        return False


def interactions_app(
    public_key: str,
    client: "Client | None" = None,
    on_interaction: Callable[[dict, Callable[[dict], Awaitable[Any]]], Awaitable[Any]] | None = None,
    path: str = "/",
) -> "web.Application":
    """An aiohttp app for an interactions endpoint URL: checks signatures, answers PINGs, and runs
    ``client``'s handlers (or your own ``on_interaction``).

        web.run_app(interactions_app(PUBLIC_KEY, client=bot), port=3000)
    """
    import asyncio

    from aiohttp import web

    async def handle(request: "web.Request") -> "web.Response":
        raw = await request.read()
        sig = request.headers.get("X-Signature-Ed25519")
        ts = request.headers.get("X-Signature-Timestamp")
        if not sig or not ts or not verify_signature(public_key, sig, ts, raw):
            return web.Response(status=401, text="invalid request signature")
        body = json.loads(raw)
        if body.get("type") == InteractionType.PING:
            return web.json_response({"type": ResponseType.PONG})
        answer: asyncio.Future = asyncio.get_running_loop().create_future()

        async def respond(payload: dict) -> None:
            if not answer.done():
                answer.set_result(payload)

        async def run() -> None:
            try:
                if on_interaction:
                    await on_interaction(body, respond)
                elif client:
                    await client.handle_interaction(body, respond)
            finally:
                # Nothing answered: acknowledge so the user isn't left waiting.
                if not answer.done():
                    answer.set_result({"type": ResponseType.DEFERRED_UPDATE_MESSAGE})

        asyncio.create_task(run())
        return web.json_response(await answer)

    app = web.Application()
    app.router.add_post(path, handle)
    return app
