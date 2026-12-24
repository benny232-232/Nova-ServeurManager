"""Points d'entrée WebSocket : événements, terminal, journaux."""
from __future__ import annotations

import asyncio
import json

import httpx
from fastapi import APIRouter, HTTPException, WebSocket, WebSocketDisconnect

from app.api.music import engine_status
from app.core.config import get_settings
from app.core.permissions import has_permission
from app.core.security import SESSION_COOKIE, AuthContext, origin_is_allowed, resolve_session
from app.database.base import get_session_factory
from app.services.hub import hub
from app.services.logs import stream_unit_logs
from app.terminal.manager import terminal_manager

router = APIRouter(tags=["websocket"])


async def _ws_authenticate(websocket: WebSocket, permission: str) -> AuthContext | None:
    settings = get_settings()
    if not origin_is_allowed(websocket.headers.get("origin"), websocket.headers.get("host"), settings.cors_origins):
        await websocket.close(code=4403)
        return None
    token = websocket.cookies.get(SESSION_COOKIE)
    factory = get_session_factory()
    db = factory()
    try:
        ctx = resolve_session(db, token)
        if ctx is None:
            await websocket.close(code=4401)
            return None
        if not has_permission(ctx.user.role, permission):
            await websocket.close(code=4403)
            return None
        db.expunge(ctx.user)
        db.expunge(ctx.session)
        return ctx
    finally:
        db.close()


@router.websocket("/api/ws/events")
async def ws_events(websocket: WebSocket) -> None:
    ctx = await _ws_authenticate(websocket, "metrics.view")
    if ctx is None:
        return
    await hub.connect(websocket)
    try:
        await websocket.send_json({"type": "hello", "username": ctx.user.username})
        monitoring = getattr(websocket.app.state, "monitoring", None)
        if monitoring is not None and monitoring.latest is not None:
            await websocket.send_json({"type": "metrics", "data": monitoring.latest})
        while True:
            try:
                message = await asyncio.wait_for(websocket.receive_text(), timeout=30.0)
                if message == "ping":
                    await websocket.send_json({"type": "pong"})
            except asyncio.TimeoutError:
                try:
                    await websocket.send_json({"type": "heartbeat"})
                except Exception:
                    break
    except WebSocketDisconnect:
        pass
    except Exception:
        pass
    finally:
        await hub.disconnect(websocket)


@router.websocket("/api/ws/music")
async def ws_music(websocket: WebSocket) -> None:
    """Statut du lecteur musical en temps réel (état, position, file, volume)."""
    ctx = await _ws_authenticate(websocket, "music.view")
    if ctx is None:
        return
    settings = get_settings()
    if not settings.music_enabled:
        await websocket.close(code=4404)
        return
    await websocket.accept()
    last_payload: str | None = None
    unavailable = False
    try:
        while True:
            playing = False
            try:
                status = await engine_status()
                playing = status.get("state") == "playing"
                payload = json.dumps(status, sort_keys=True, ensure_ascii=False)
                if payload != last_payload:
                    await websocket.send_json({"type": "music.status", "data": status})
                    last_payload = payload
                unavailable = False
            except (HTTPException, httpx.HTTPError):
                if not unavailable:
                    await websocket.send_json({"type": "music.error", "detail": "Moteur musical indisponible."})
                    unavailable = True
                    last_payload = None
            timeout = 0.5 if playing else 2.0
            try:
                message = await asyncio.wait_for(websocket.receive_text(), timeout=timeout)
                if message == "ping":
                    await websocket.send_json({"type": "pong"})
            except asyncio.TimeoutError:
                pass
    except WebSocketDisconnect:
        pass
    except Exception:
        pass


@router.websocket("/api/ws/terminal/{session_id}")
async def ws_terminal(websocket: WebSocket, session_id: str) -> None:
    ctx = await _ws_authenticate(websocket, "terminal.use")
    if ctx is None:
        return
    session = terminal_manager.get_session(session_id)
    if session is None:
        await websocket.close(code=4404)
        return
    if session.user_id != ctx.user.id:
        await websocket.close(code=4403)
        return
    await terminal_manager.attach(session, websocket, ctx.user.id)


@router.websocket("/api/ws/logs/{unit}")
async def ws_logs(websocket: WebSocket, unit: str) -> None:
    await stream_unit_logs(websocket, unit, lines=100)
