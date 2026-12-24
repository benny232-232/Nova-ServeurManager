"""Mises à jour Fedora via le helper root nova-dnf (dnf check-update, upgrade, history...)."""
from __future__ import annotations

import re
import time
from typing import Any

from app.monitoring.collector import get_fedora_version, get_kernel, get_os_name
from app.services import command_runner as cr
from app.services.command_runner import error_summary
from app.services.secrets_filter import redact_secrets

_UPDATE_LINE_RE = re.compile(r"^([A-Za-z0-9_.+-]+)\.([A-Za-z0-9_]+)\s+(\S+)\s+(\S+)\s*$")
_SEARCH_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._+*? -]{0,63}$")
_SKIP_PREFIXES = (
    "Last metadata", "Updating", "Loaded plugins", "Metadata cache", "Security:", "Obsoleting",
    "Excluding", "Modular", "Waiting", "Downloading", "Running transaction", "Complete!", "Dependencies resolved",
    "Package", "====", "Name", "Installed", "Available", "There are", "No updates", "No match", "Failed",
    "Error", "warning", "Warning", "This system is", "Determining", "Repositories loaded", "Extra", "Modular",
)


class UpdatesError(Exception):
    def __init__(self, message: str, status_code: int = 502) -> None:
        super().__init__(message)
        self.message = message
        self.status_code = status_code


_cache: dict[str, Any] = {"check": None, "ts": 0.0, "installed": None, "installed_ts": 0.0, "history": None, "history_ts": 0.0}
CACHE_SECONDS = 60.0


def parse_check_update(text: str) -> list[dict[str, str]]:
    updates: list[dict[str, str]] = []
    seen: set[str] = set()
    for raw in text.splitlines():
        line = raw.strip()
        if not line or line.startswith(_SKIP_PREFIXES) or line.startswith(" ") or line.startswith("="):
            continue
        match = _UPDATE_LINE_RE.match(line)
        if not match:
            continue
        name, arch, version, repo = match.groups()
        if not re.search(r"\d", version) or repo.startswith(("(", "@")):
            continue
        key = f"{name}.{arch}"
        if key in seen:
            continue
        seen.add(key)
        updates.append({"name": name, "arch": arch, "package": key, "version": version, "repo": repo})
    updates.sort(key=lambda u: u["name"])
    return updates


async def check_updates(force: bool = False) -> dict[str, Any]:
    now = time.monotonic()
    if not force and _cache["check"] is not None and now - _cache["ts"] < CACHE_SECONDS:
        return _cache["check"]
    res = await cr.run_command(cr.helper_command("nova-dnf", "check-update"), timeout=180)
    text = (res.stdout or "") + "\n" + (res.stderr or "")
    if res.returncode == 124:
        result = {"ok": False, "updates": [], "count": 0, "checked_at": time.time(), "error": "dnf check-update a dépassé le délai."}
    elif res.returncode not in (0, 100):
        result = {
            "ok": False, "updates": [], "count": 0, "checked_at": time.time(),
            "error": redact_secrets(error_summary(res)),
        }
    else:
        updates = parse_check_update(text)
        result = {"ok": True, "updates": updates, "count": len(updates), "checked_at": time.time(), "error": None}
    _cache["check"] = result
    _cache["ts"] = now
    return result


async def installed_count(force: bool = False) -> dict[str, Any]:
    now = time.monotonic()
    if not force and _cache["installed"] is not None and now - _cache["installed_ts"] < CACHE_SECONDS * 5:
        return _cache["installed"]
    res = await cr.run_command(cr.helper_command("nova-dnf", "installed-count"), timeout=60)
    count = None
    if res.ok:
        match = re.search(r"(\d+)", res.stdout.strip().splitlines()[-1] if res.stdout.strip() else "")
        if match:
            count = int(match.group(1))
    result = {"count": count, "error": None if res.ok else redact_secrets(error_summary(res))}
    _cache["installed"] = result
    _cache["installed_ts"] = now
    return result


async def get_status(force: bool = False) -> dict[str, Any]:
    check = await check_updates(force=force)
    installed = await installed_count(force=force)
    return {
        "fedora_version": get_fedora_version(),
        "os": get_os_name(),
        "kernel": get_kernel(),
        "updates": check["updates"],
        "updates_count": check["count"],
        "updates_ok": check["ok"],
        "updates_error": check["error"],
        "checked_at": check["checked_at"],
        "installed_packages": installed["count"],
        "installed_error": installed["error"],
    }


async def get_history(force: bool = False) -> dict[str, Any]:
    now = time.monotonic()
    if not force and _cache["history"] is not None and now - _cache["history_ts"] < CACHE_SECONDS:
        return _cache["history"]
    res = await cr.run_command(cr.helper_command("nova-dnf", "history"), timeout=60)
    lines = [redact_secrets(line) for line in (res.stdout or "").strip().splitlines()[-60:]]
    result = {"ok": res.ok, "lines": lines, "error": None if res.ok else redact_secrets(error_summary(res))}
    _cache["history"] = result
    _cache["history_ts"] = now
    return result


async def search_packages(query: str) -> dict[str, Any]:
    if not isinstance(query, str) or not _SEARCH_RE.match(query.strip()):
        raise UpdatesError("Terme de recherche invalide (lettres, chiffres, . _ + - * ? uniquement).", 400)
    res = await cr.run_command(cr.helper_command("nova-dnf", "search", query.strip()), timeout=120)
    lines = [redact_secrets(line) for line in (res.stdout or "").strip().splitlines()[:80]]
    return {"ok": res.ok, "query": query.strip(), "lines": lines, "error": None if res.ok else redact_secrets(error_summary(res))}


def invalidate_cache() -> None:
    _cache["ts"] = 0.0
    _cache["history_ts"] = 0.0
