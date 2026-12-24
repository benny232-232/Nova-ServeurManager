"""Informations système et cartes de services du tableau de bord."""
from __future__ import annotations

import asyncio
from datetime import datetime, timezone
from typing import Any

from fastapi import APIRouter, Depends, Request

from app import __version__
from app.core.config import get_settings
from app.core.deps import require_permission
from app.core.security import AuthContext
from app.monitoring.collector import get_system_info
from app.services import systemd

router = APIRouter(prefix="/api/system", tags=["system"])


async def build_service_cards() -> list[dict[str, Any]]:
    settings = get_settings()
    entries = [
        ("minecraft", f"Minecraft · {settings.minecraft_label}", settings.minecraft_unit, "/minecraft"),
        ("discord", "Bot Discord", settings.discord_unit, "/discord"),
        ("playit", "Playit", settings.playit_unit, "/playit"),
        ("nova", "NOVA Server Manager", settings.self_unit, "/services?unit=" + settings.self_unit),
    ]
    units = await systemd.get_many([e[2] for e in entries])
    cards: list[dict[str, Any]] = []
    for key, label, unit, href in entries:
        info = units.get(unit, {})
        cards.append(
            {
                "key": key,
                "name": label,
                "unit": unit,
                "href": href,
                "description": info.get("description") or "",
                "active": bool(info.get("active")),
                "failed": bool(info.get("failed")),
                "state": info.get("active_state", "unknown"),
                "sub_state": info.get("sub_state", "unknown"),
                "load_state": info.get("load_state", "unknown"),
                "uptime_seconds": info.get("uptime_seconds"),
                "last_activity": info.get("last_change") or info.get("active_since"),
                "active_since": info.get("active_since"),
                "main_pid": info.get("main_pid"),
                "managed": unit in settings.managed_units,
                "error": info.get("error"),
            }
        )
    return cards


@router.get("/overview")
async def overview(request: Request, auth: AuthContext = Depends(require_permission("system.view"))):
    monitoring = getattr(request.app.state, "monitoring", None)
    info = await asyncio.to_thread(get_system_info)
    metrics = await monitoring.get_latest() if monitoring is not None else None
    cards = await build_service_cards()
    return {
        "info": info,
        "metrics": metrics,
        "services": cards,
        "server_time": datetime.now(timezone.utc).isoformat(),
        "version": __version__,
    }


@router.get("/info")
async def system_info(auth: AuthContext = Depends(require_permission("system.view"))):
    return await asyncio.to_thread(get_system_info)
