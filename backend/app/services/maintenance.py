"""Mode maintenance : un état partagé, stocké dans un fichier JSON.

Le mode maintenance est un petit interrupteur global : l'interface affiche un
bandeau, les alertes automatiques sont mises en pause et le diagnostic le note.
L'état vit dans `$NOVA_DATA_DIR/maintenance.json`, donc les deux backends
(Python et Rust) lisent la même chose. Une date de fin (`until`) coupe la
maintenance automatiquement.
"""
from __future__ import annotations

import json
import os
from datetime import datetime, timedelta, timezone
from pathlib import Path
from typing import Any

from app.core.config import get_settings

FILENAME = "maintenance.json"
MAX_MESSAGE = 280


def empty_state() -> dict[str, Any]:
    return {"enabled": False, "message": "", "until": None, "updated_at": None}


def _path() -> Path:
    return get_settings().data_dir / FILENAME


def _parse_date(value: Any) -> datetime | None:
    if not isinstance(value, str):
        return None
    try:
        parsed = datetime.fromisoformat(value)
    except ValueError:
        return None
    if parsed.tzinfo is None:
        parsed = parsed.replace(tzinfo=timezone.utc)
    return parsed


def read_state() -> dict[str, Any]:
    """État courant. Une date de fin dépassée renvoie `enabled: false`."""
    try:
        data = json.loads(_path().read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return empty_state()
    if not isinstance(data, dict):
        return empty_state()

    enabled = bool(data.get("enabled"))
    until = data.get("until") if isinstance(data.get("until"), str) else None
    if until is not None:
        deadline = _parse_date(until)
        if deadline is not None and deadline <= datetime.now(timezone.utc):
            enabled = False

    return {
        "enabled": enabled,
        "message": str(data.get("message") or "")[:MAX_MESSAGE],
        "until": until,
        "updated_at": data.get("updated_at") if isinstance(data.get("updated_at"), str) else None,
    }


def is_active() -> bool:
    """Vrai quand la maintenance est en cours (utilisé pour couper les alertes)."""
    return bool(read_state()["enabled"])


def write_state(
    *,
    enabled: bool,
    message: str = "",
    minutes: int | None = None,
) -> dict[str, Any]:
    """Enregistre l'état. `minutes` fixe la fin automatique (None = sans fin)."""
    now = datetime.now(timezone.utc)
    until = None
    if enabled and minutes and minutes > 0:
        until = (now + timedelta(minutes=minutes)).isoformat()

    payload = {
        "enabled": bool(enabled),
        "message": (message or "").strip()[:MAX_MESSAGE],
        "until": until,
        "updated_at": now.isoformat(),
    }

    path = _path()
    path.parent.mkdir(parents=True, exist_ok=True)
    temp = path.with_suffix(".json.tmp")
    temp.write_text(json.dumps(payload, ensure_ascii=False, indent=2), encoding="utf-8")
    os.replace(temp, path)
    return read_state()
