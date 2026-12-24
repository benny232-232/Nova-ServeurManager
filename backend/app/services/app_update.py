"""Mise à jour de l'application NOVA depuis le dépôt git (helper root nova-update)."""
from __future__ import annotations

import json
from typing import Any

from app.services import command_runner as cr


async def get_status() -> dict[str, Any]:
    res = await cr.run_command(cr.helper_command("nova-update", "status"), timeout=30)
    text = (res.stdout or "").strip()
    if not text:
        return {"ok": False, "error": cr.error_summary(res), "source_dir": None}
    try:
        data = json.loads(text)
    except json.JSONDecodeError:
        return {"ok": False, "error": "Réponse invalide du helper nova-update.", "raw": text}
    data["ok"] = bool(res.ok) and data.get("error") is None
    return data
