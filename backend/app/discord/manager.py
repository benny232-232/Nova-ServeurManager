"""État du bot Discord (service systemd + processus Node.js + erreurs récentes)."""
from __future__ import annotations

import asyncio
import os
import re
from typing import Any

from app.core.config import get_settings
from app.monitoring.collector import get_process_tree_usage
from app.services import command_runner as cr
from app.services import systemd
from app.services.secrets_filter import redact_secrets

_SECRET_ENV_FILE = re.compile(r"\.env(\.|$)", re.IGNORECASE)


async def _node_version() -> str | None:
    settings = get_settings()
    res = await cr.run_command([settings.node_bin, "--version"], timeout=5)
    if res.ok:
        return res.stdout.strip() or None
    return None


def _looks_like_node(usage: dict[str, Any]) -> bool:
    names = [usage.get("process_name") or ""] + [c.get("name") or "" for c in usage.get("children", [])]
    return any("node" in n.lower() for n in names)


async def _recent_errors(unit: str, lines: int = 60) -> list[str]:
    res = await systemd.journal_logs(unit, lines=lines, priority="err")
    extra: list[str] = []
    text = res.stdout.strip()
    if not text:
        return []
    result: list[str] = []
    for line in text.splitlines()[-25:]:
        redacted = redact_secrets(line, extra)
        result.append(redacted)
    return result


async def get_discord_status() -> dict[str, Any]:
    settings = get_settings()
    units = await systemd.get_many([settings.discord_unit])
    unit = units[settings.discord_unit]
    node_version = await _node_version()
    usage = await asyncio.to_thread(get_process_tree_usage, unit.get("main_pid"))
    errors = await _recent_errors(settings.discord_unit)
    node_running = bool(unit.get("active")) and _looks_like_node(usage)
    if unit.get("active") and usage.get("process_name") is None and unit.get("main_pid"):
        node_running = False  # processus introuvable ou accès refusé
    return {
        "service": settings.discord_unit,
        "directory": str(settings.discord_dir),
        "directory_exists": settings.discord_dir.is_dir(),
        "unit": unit,
        "status": unit.get("active_state", "unknown"),
        "active": bool(unit.get("active")),
        "failed": bool(unit.get("failed")),
        "uptime_seconds": unit.get("uptime_seconds"),
        "last_start": unit.get("active_since"),
        "last_activity": unit.get("last_change"),
        "main_pid": unit.get("main_pid"),
        "node": {
            "version": node_version,
            "running": node_running,
            "process_name": usage.get("process_name"),
            "process_count": usage.get("process_count", 0),
            "cpu": usage.get("cpu", 0.0),
            "memory": usage.get("memory", 0),
        },
        "recent_errors": errors,
        "secrets_policy": "Le contenu de .env et les jetons Discord ne sont jamais exposés.",
    }
