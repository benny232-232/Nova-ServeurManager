"""Flux de journaux systemd en direct (WebSocket), avec masquage des secrets."""
from __future__ import annotations

import asyncio
import json
from collections.abc import AsyncIterator

from fastapi import WebSocket, WebSocketDisconnect

from app.core.config import get_settings
from app.core.permissions import has_permission
from app.core.security import SESSION_COOKIE, origin_is_allowed, resolve_session
from app.database.base import get_session_factory
from app.services import systemd
from app.services.secrets_filter import redact_secrets


def _extra_secrets() -> list[str]:
    from app.minecraft.manager import read_rcon_password

    secrets: list[str] = []
    password = read_rcon_password()
    if password:
        secrets.append(password)
    return secrets


async def _authenticate(websocket: WebSocket, permission: str = "logs.view"):
    settings = get_settings()
    origin = websocket.headers.get("origin")
    host = websocket.headers.get("host")
    if not origin_is_allowed(origin, host, settings.cors_origins):
        await websocket.close(code=4403)
        return None
    token = websocket.cookies.get(SESSION_COOKIE)
    factory = get_session_factory()
    db = factory()
    try:
        ctx = resolve_session(db, token)
        if ctx is None or not has_permission(ctx.user.role, permission):
            await websocket.close(code=4401)
            return None
        # Détache l'utilisateur de la session DB avant fermeture
        db.expunge(ctx.user)
        return ctx
    finally:
        db.close()


async def stream_unit_logs(websocket: WebSocket, unit: str, lines: int = 100) -> None:
    """Diffuse `journalctl -u <unit> -f` vers le client WebSocket."""
    ctx = await _authenticate(websocket, "logs.view")
    if ctx is None:
        return
    settings = get_settings()
    if unit not in settings.managed_units:
        await websocket.accept()
        await websocket.send_json({"type": "error", "message": "Unité non autorisée pour les journaux."})
        await websocket.close(code=4403)
        return
    try:
        unit = systemd.validate_unit(unit)
    except systemd.SystemdError:
        await websocket.close(code=4400)
        return

    await websocket.accept()
    args = systemd.journal_args_for_stream(unit, lines)
    proc: asyncio.subprocess.Process | None = None
    extra = await asyncio.to_thread(_extra_secrets)
    try:
        proc = await asyncio.create_subprocess_exec(
            *args,
            stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.PIPE,
            env={
                "PATH": "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
                "LC_ALL": "C.UTF-8",
                "LANG": "C.UTF-8",
            },
        )
    except FileNotFoundError:
        await websocket.send_json({"type": "error", "message": "journalctl est introuvable sur ce serveur."})
        await websocket.close()
        return

    async def pump_stdout() -> None:
        assert proc and proc.stdout
        while True:
            raw = await proc.stdout.readline()
            if not raw:
                break
            line = redact_secrets(raw.decode("utf-8", "replace").rstrip("\n"), extra)
            try:
                await websocket.send_json({"type": "log", "line": line})
            except Exception:
                break

    async def pump_stderr() -> None:
        assert proc and proc.stderr
        message = (await proc.stderr.read()).decode("utf-8", "replace").strip()
        if message and proc.returncode not in (0, None, -15):
            try:
                await websocket.send_json({"type": "error", "message": redact_secrets(message[:500], extra)})
            except Exception:
                pass

    async def watch_disconnect() -> None:
        try:
            while True:
                msg = await websocket.receive_text()
                if msg == "ping":
                    await websocket.send_json({"type": "pong"})
        except (WebSocketDisconnect, RuntimeError, Exception):
            pass

    tasks = [
        asyncio.create_task(pump_stdout()),
        asyncio.create_task(pump_stderr()),
        asyncio.create_task(watch_disconnect()),
    ]
    try:
        done, pending = await asyncio.wait(tasks, return_when=asyncio.FIRST_COMPLETED)
        for task in pending:
            task.cancel()
        # Si le flux s'arrête seul (service arrêté, journalctl terminé), prévenir le client.
        if not any(isinstance(t.exception(), WebSocketDisconnect) for t in done if not t.cancelled()):
            try:
                await websocket.send_json({"type": "end"})
            except Exception:
                pass
    finally:
        if proc and proc.returncode is None:
            try:
                proc.terminate()
                await asyncio.wait_for(proc.wait(), timeout=3)
            except Exception:
                try:
                    proc.kill()
                except Exception:
                    pass
        for task in tasks:
            task.cancel()
