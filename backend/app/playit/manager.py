"""État du service Playit (systemd + journaux récents)."""
from __future__ import annotations

from typing import Any

from app.core.config import get_settings
from app.services import systemd
from app.services.secrets_filter import redact_secrets


async def get_playit_status() -> dict[str, Any]:
    settings = get_settings()
    units = await systemd.get_many([settings.playit_unit])
    unit = units[settings.playit_unit]
    errors: list[str] = []
    recent: list[str] = []
    res_err = await systemd.journal_logs(settings.playit_unit, lines=60, priority="err")
    for line in (res_err.stdout or "").strip().splitlines()[-25:]:
        errors.append(redact_secrets(line))
    res_logs = await systemd.journal_logs(settings.playit_unit, lines=25)
    for line in (res_logs.stdout or "").strip().splitlines()[-25:]:
        recent.append(redact_secrets(line))
    return {
        "service": settings.playit_unit,
        "unit": unit,
        "status": unit.get("active_state", "unknown"),
        "active": bool(unit.get("active")),
        "failed": bool(unit.get("failed")),
        "uptime_seconds": unit.get("uptime_seconds"),
        "last_start": unit.get("active_since"),
        "last_activity": unit.get("last_change"),
        "main_pid": unit.get("main_pid"),
        "recent_errors": errors,
        "recent_logs": recent,
        "secrets_policy": "Les clés et identifiants Playit ne sont jamais exposés.",
    }
