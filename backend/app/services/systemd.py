"""Adaptateur systemd : lecture des unités, actions contrôlées, journaux."""
from __future__ import annotations

import asyncio
import re
import time
from dataclasses import asdict, dataclass
from datetime import datetime, timedelta, timezone
from typing import Any

from app.core.config import get_settings
from app.services import command_runner as cr
from app.services.command_runner import CommandResult, error_summary

UNIT_RE = re.compile(r"^[A-Za-z0-9_.@:\\-]+\.service$")
ALLOWED_ACTIONS = {"start", "stop", "restart", "enable", "disable"}

SHOW_PROPERTIES = ",".join(
    [
        "Id",
        "Description",
        "LoadState",
        "ActiveState",
        "SubState",
        "UnitFileState",
        "MainPID",
        "ActiveEnterTimestamp",
        "ActiveEnterTimestampMonotonic",
        "StateChangeTimestamp",
        "StateChangeTimestampMonotonic",
        "ExecMainStartTimestamp",
        "FragmentPath",
        "WorkingDirectory",
        "MemoryCurrent",
        "TasksCurrent",
    ]
)


class SystemdError(Exception):
    pass


def validate_unit(unit: str) -> str:
    if not unit or not UNIT_RE.match(unit):
        raise SystemdError("Nom d'unité systemd invalide.")
    return unit


def _mono_to_seconds(value: str | None) -> float | None:
    try:
        if value and value.strip() not in ("", "0", "[not set]"):
            mono = int(value.strip()) / 1_000_000
            if mono > 0:
                return max(0.0, time.monotonic() - mono)
    except (ValueError, OverflowError):
        pass
    return None


def _parse_systemd_timestamp(value: str | None) -> str | None:
    if not value or value.strip() in ("", "n/a", "[not set]"):
        return None
    text = value.strip()
    # Exemple : "Sat 2026-12-20 10:00:00 UTC" ou "Sat 2026-12-20 10:00:00 CET"
    match = re.match(r"^[A-Za-z]{3}\s+(\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2})\s+(\S+)$", text)
    if match:
        stamp, zone = match.groups()
        if zone in ("UTC", "GMT"):
            try:
                dt = datetime.strptime(stamp, "%Y-%m-%d %H:%M:%S").replace(tzinfo=timezone.utc)
                return dt.isoformat()
            except ValueError:
                return None
        return None
    try:
        return datetime.fromisoformat(text.replace("Z", "+00:00")).astimezone(timezone.utc).isoformat()
    except ValueError:
        return None


def parse_show_blocks(text: str) -> list[dict[str, str]]:
    """Parse la sortie de `systemctl show` pour une ou plusieurs unités."""
    blocks: list[dict[str, str]] = []
    current: dict[str, str] = {}
    for line in text.splitlines():
        if not line.strip():
            if current:
                blocks.append(current)
                current = {}
            continue
        if "=" in line:
            key, value = line.split("=", 1)
            if key in current and current:
                # Nouvelle unité sans ligne vide intermédiaire
                blocks.append(current)
                current = {}
            current[key] = value
    if current:
        blocks.append(current)
    return blocks


def parse_list_units(text: str) -> list[dict[str, str]]:
    units: list[dict[str, str]] = []
    for line in text.splitlines():
        line = line.strip()
        if not line or line.startswith(("UNIT ", "LOAD ", "●", "To show", "Legend")):
            continue
        line = line.lstrip("●").strip()
        parts = line.split(None, 4)
        if len(parts) < 4:
            continue
        unit, load, active, sub = parts[:4]
        description = parts[4] if len(parts) > 4 else ""
        if not unit.endswith(".service"):
            continue
        units.append({"unit": unit, "load": load, "active": active, "sub": sub, "description": description})
    return units


def _block_to_unit(block: dict[str, str], fallback: dict[str, str] | None = None) -> dict[str, Any]:
    name = block.get("Id") or (fallback or {}).get("unit") or ""
    uptime = _mono_to_seconds(block.get("ActiveEnterTimestampMonotonic"))
    last_change_secs = _mono_to_seconds(block.get("StateChangeTimestampMonotonic"))
    now = datetime.now(timezone.utc)
    active_enter = _parse_systemd_timestamp(block.get("ActiveEnterTimestamp"))
    if uptime is not None:
        active_enter = (now - timedelta(seconds=uptime)).isoformat()
    state_change = _parse_systemd_timestamp(block.get("StateChangeTimestamp"))
    if last_change_secs is not None:
        state_change = (now - timedelta(seconds=last_change_secs)).isoformat()
    active_state = block.get("ActiveState") or (fallback or {}).get("active") or "unknown"
    main_pid = block.get("MainPID") or "0"
    try:
        main_pid_int = int(main_pid) if main_pid not in ("", "0") else None
    except ValueError:
        main_pid_int = None
    memory_current = block.get("MemoryCurrent")
    tasks_current = block.get("TasksCurrent")
    return {
        "name": name,
        "unit": name,
        "description": block.get("Description") or (fallback or {}).get("description") or "",
        "load_state": block.get("LoadState") or (fallback or {}).get("load") or "unknown",
        "active_state": active_state,
        "sub_state": block.get("SubState") or (fallback or {}).get("sub") or "unknown",
        "unit_file_state": block.get("UnitFileState") or ("disabled" if active_state == "inactive" else "static"),
        "active": active_state == "active",
        "failed": active_state == "failed",
        "main_pid": main_pid_int,
        "uptime_seconds": round(uptime, 1) if uptime is not None and active_state == "active" else None,
        "active_since": active_enter,
        "last_change": state_change,
        "fragment_path": block.get("FragmentPath") or None,
        "working_directory": block.get("WorkingDirectory") or None,
        "memory_current": int(memory_current) if memory_current and memory_current.isdigit() else None,
        "tasks_current": int(tasks_current) if tasks_current and tasks_current.isdigit() else None,
        "managed": name in get_settings().managed_units,
    }


async def list_units() -> list[dict[str, Any]]:
    settings = get_settings()
    res = await cr.run_command(
        [settings.systemctl_bin, "list-units", "--type=service", "--all", "--plain", "--no-legend", "--no-pager"],
        timeout=20,
    )
    if not res.ok:
        raise SystemdError(f"Impossible de lister les services : {error_summary(res)}")
    base_units = parse_list_units(res.stdout)
    by_name = {u["unit"]: u for u in base_units}
    details: dict[str, dict[str, str]] = {}
    names = [u["unit"] for u in base_units]
    show_ok = True
    for i in range(0, len(names), 40):
        chunk = names[i : i + 40]
        show = await cr.run_command(
            [settings.systemctl_bin, "show", *chunk, f"--property={SHOW_PROPERTIES}", "--no-pager"],
            timeout=20,
        )
        if not show.ok:
            show_ok = False
            break
        for block in parse_show_blocks(show.stdout):
            unit_id = block.get("Id")
            if unit_id:
                details[unit_id] = block
    units: list[dict[str, Any]] = []
    for u in base_units:
        block = details.get(u["unit"], {})
        if show_ok and block:
            units.append(_block_to_unit(block, u))
        else:
            units.append(_block_to_unit({}, u))
    units.sort(key=lambda u: u["name"])
    return units


async def get_unit(unit: str) -> dict[str, Any]:
    unit = validate_unit(unit)
    settings = get_settings()
    res = await cr.run_command(
        [settings.systemctl_bin, "show", unit, f"--property={SHOW_PROPERTIES}", "--no-pager"],
        timeout=15,
    )
    if not res.ok:
        raise SystemdError(f"Service introuvable ou systemd indisponible : {error_summary(res)}")
    blocks = parse_show_blocks(res.stdout)
    if not blocks:
        raise SystemdError("Service introuvable.")
    block = blocks[0]
    if block.get("LoadState") == "not-found" and not block.get("Description"):
        block.setdefault("Id", unit)
    block.setdefault("Id", unit)
    return _block_to_unit(block)


async def get_many(units: list[str]) -> dict[str, dict[str, Any]]:
    result: dict[str, dict[str, Any]] = {}
    for unit in units:
        try:
            result[unit] = await get_unit(unit)
        except SystemdError as exc:
            result[unit] = {
                "name": unit,
                "unit": unit,
                "description": "",
                "load_state": "not-found",
                "active_state": "unknown",
                "sub_state": "unknown",
                "unit_file_state": "unknown",
                "active": False,
                "failed": False,
                "main_pid": None,
                "uptime_seconds": None,
                "active_since": None,
                "last_change": None,
                "fragment_path": None,
                "working_directory": None,
                "memory_current": None,
                "tasks_current": None,
                "managed": unit in get_settings().managed_units,
                "error": str(exc),
            }
    return result


async def unit_action(unit: str, action: str, allow_unmanaged: bool = False) -> CommandResult:
    unit = validate_unit(unit)
    if action not in ALLOWED_ACTIONS:
        raise SystemdError("Action non autorisée.")
    settings = get_settings()
    if not allow_unmanaged and unit not in settings.managed_units:
        raise SystemdError(
            "Ce service n'est pas dans la liste des unités gérées par NOVA. "
            "Ajoutez-le à NOVA_MANAGED_UNITS et à /etc/nova/managed-units."
        )
    return await cr.run_command(cr.helper_command("nova-ctl", action, unit), timeout=60)


async def journal_logs(
    unit: str,
    *,
    lines: int = 200,
    since: str | None = None,
    priority: str | None = None,
    follow: bool = False,
    timeout: float = 20.0,
) -> CommandResult:
    unit = validate_unit(unit)
    settings = get_settings()
    lines = max(1, min(int(lines), 2000))
    args = [settings.journalctl_bin, "-u", unit, "-n", str(lines), "--no-pager", "-o", "short-iso"]
    if follow:
        args.append("-f")
    if since:
        if not re.match(r"^[A-Za-z0-9 :._@+-]{1,64}$", since):
            raise SystemdError("Paramètre 'since' invalide.")
        args.extend(["--since", since])
    if priority:
        if priority not in ("emerg", "alert", "crit", "err", "warning", "notice", "info", "debug"):
            raise SystemdError("Priorité de journal invalide.")
        args.extend(["-p", priority])
    res = await cr.run_command(args, timeout=timeout)
    if not res.ok and ("permission" in res.stderr.lower() or "access denied" in res.stderr.lower() or res.returncode in (1,)):
        # Repli via sudo -n journalctl si l'accès direct est refusé.
        retry_args = [*cr.sudo_prefix(), *args]
        retry = await cr.run_command(retry_args, timeout=timeout)
        if retry.ok or (not res.stdout and retry.stdout):
            return retry
    return res


def journal_args_for_stream(unit: str, lines: int = 100) -> list[str]:
    unit = validate_unit(unit)
    settings = get_settings()
    return [settings.journalctl_bin, "-u", unit, "-f", "-n", str(max(1, min(lines, 500))), "--no-pager", "-o", "short-iso"]


def unit_to_dict(unit: dict[str, Any]) -> dict[str, Any]:  # compat utilitaire
    return asdict(unit) if not isinstance(unit, dict) else unit
