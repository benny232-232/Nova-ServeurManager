"""Paramètres : préférences utilisateur et informations serveur."""
from __future__ import annotations

import json
import re
import socket
from typing import Any

from fastapi import APIRouter, Depends, HTTPException
from pydantic import BaseModel
from sqlalchemy.orm import Session

from app import __version__
from app.core.config import get_settings
from app.core.deps import get_current_auth
from app.core.security import AuthContext
from app.database.base import get_db
from app.database.models import UserPreference

router = APIRouter(prefix="/api/settings", tags=["settings"])

HEX_COLOR_RE = re.compile(r"^#[0-9A-Fa-f]{6}$")
COLOR_KEYS = {"primary", "secondary", "success", "error", "warning", "background", "surface", "card", "border", "text", "muted"}
TERMINAL_KEYS = {"font_size", "cursor_style", "cursor_blink", "scrollback", "shell", "save_history"}
PREFERENCE_KEYS = {
    "theme", "custom_colors", "language", "font_size", "notifications",
    "auto_refresh_seconds", "terminal", "dashboard_compact", "effects",
}
THEMES = (
    "dark", "light", "midnight", "custom", "neon", "neon-light",
    "forest", "sunset", "ocean", "paper",
)
LANGUAGES = ("fr", "en", "es", "de", "it", "pt", "nl", "pl", "tr", "ru", "uk", "ja", "zh")
EFFECTS = ("full", "reduced", "none")


class PreferencesRequest(BaseModel):
    preferences: dict[str, Any]


def _validate_preferences(prefs: Any) -> dict[str, Any]:
    if not isinstance(prefs, dict):
        raise HTTPException(status_code=400, detail="Préférences invalides.")
    unknown = set(prefs.keys()) - PREFERENCE_KEYS
    if unknown:
        raise HTTPException(status_code=400, detail=f"Clé de préférence inconnue : {sorted(unknown)[0]}.")
    clean: dict[str, Any] = {}
    if "theme" in prefs:
        if prefs["theme"] not in THEMES:
            raise HTTPException(status_code=400, detail="Thème invalide.")
        clean["theme"] = prefs["theme"]
    if "effects" in prefs:
        if prefs["effects"] not in EFFECTS:
            raise HTTPException(status_code=400, detail="Effets visuels invalides.")
        clean["effects"] = prefs["effects"]
    if "custom_colors" in prefs:
        colors = prefs["custom_colors"]
        if not isinstance(colors, dict) or set(colors.keys()) - COLOR_KEYS:
            raise HTTPException(status_code=400, detail="Couleurs personnalisées invalides.")
        for key, value in colors.items():
            if not isinstance(value, str) or not HEX_COLOR_RE.match(value):
                raise HTTPException(status_code=400, detail=f"Couleur invalide pour {key} (format #RRGGBB).")
        clean["custom_colors"] = colors
    if "language" in prefs:
        if prefs["language"] not in LANGUAGES:
            raise HTTPException(status_code=400, detail="Langue invalide.")
        clean["language"] = prefs["language"]
    if "font_size" in prefs:
        value = prefs["font_size"]
        if not isinstance(value, int) or isinstance(value, bool) or not (11 <= value <= 20):
            raise HTTPException(status_code=400, detail="Taille de police invalide (11 à 20).")
        clean["font_size"] = value
    if "notifications" in prefs:
        if not isinstance(prefs["notifications"], bool):
            raise HTTPException(status_code=400, detail="Préférence de notifications invalide.")
        clean["notifications"] = prefs["notifications"]
    if "auto_refresh_seconds" in prefs:
        value = prefs["auto_refresh_seconds"]
        if not isinstance(value, int) or isinstance(value, bool) or not (2 <= value <= 120):
            raise HTTPException(status_code=400, detail="Intervalle d'actualisation invalide (2 à 120 secondes).")
        clean["auto_refresh_seconds"] = value
    if "dashboard_compact" in prefs:
        if not isinstance(prefs["dashboard_compact"], bool):
            raise HTTPException(status_code=400, detail="Préférence invalide.")
        clean["dashboard_compact"] = prefs["dashboard_compact"]
    if "terminal" in prefs:
        term = prefs["terminal"]
        if not isinstance(term, dict) or set(term.keys()) - TERMINAL_KEYS:
            raise HTTPException(status_code=400, detail="Préférences terminal invalides.")
        cleaned_terminal: dict[str, Any] = {}
        if "font_size" in term:
            if not isinstance(term["font_size"], int) or isinstance(term["font_size"], bool) or not (10 <= term["font_size"] <= 24):
                raise HTTPException(status_code=400, detail="Taille de police du terminal invalide (10 à 24).")
            cleaned_terminal["font_size"] = term["font_size"]
        if "cursor_style" in term:
            if term["cursor_style"] not in ("block", "underline", "bar"):
                raise HTTPException(status_code=400, detail="Style de curseur invalide.")
            cleaned_terminal["cursor_style"] = term["cursor_style"]
        if "cursor_blink" in term:
            if not isinstance(term["cursor_blink"], bool):
                raise HTTPException(status_code=400, detail="Clignotement du curseur invalide.")
            cleaned_terminal["cursor_blink"] = term["cursor_blink"]
        if "scrollback" in term:
            if not isinstance(term["scrollback"], int) or isinstance(term["scrollback"], bool) or not (500 <= term["scrollback"] <= 20000):
                raise HTTPException(status_code=400, detail="Taille d'historique du terminal invalide (500 à 20000 lignes).")
            cleaned_terminal["scrollback"] = term["scrollback"]
        if "shell" in term:
            if not isinstance(term["shell"], str) or len(term["shell"]) > 64:
                raise HTTPException(status_code=400, detail="Shell invalide.")
            cleaned_terminal["shell"] = term["shell"]
        if "save_history" in term:
            if not isinstance(term["save_history"], bool):
                raise HTTPException(status_code=400, detail="Préférence d'historique invalide.")
            cleaned_terminal["save_history"] = term["save_history"]
        clean["terminal"] = cleaned_terminal
    return clean


def _load_preferences(db: Session, user_id: int) -> dict[str, Any]:
    row = db.get(UserPreference, user_id)
    if row is None:
        return {}
    try:
        data = json.loads(row.data)
        return data if isinstance(data, dict) else {}
    except (ValueError, TypeError):
        return {}


@router.get("/preferences")
async def get_preferences(auth: AuthContext = Depends(get_current_auth), db: Session = Depends(get_db)):
    return {"preferences": _load_preferences(db, auth.user.id)}


@router.put("/preferences")
async def put_preferences(
    payload: PreferencesRequest,
    auth: AuthContext = Depends(get_current_auth),
    db: Session = Depends(get_db),
):
    clean = _validate_preferences(payload.preferences)
    row = db.get(UserPreference, auth.user.id)
    if row is None:
        row = UserPreference(user_id=auth.user.id, data="{}")
        db.add(row)
    stored = json.dumps(clean, ensure_ascii=False)
    if len(stored.encode("utf-8")) > 16384:
        raise HTTPException(status_code=413, detail="Préférences trop volumineuses.")
    row.data = stored
    db.commit()
    return {"preferences": clean}


@router.get("/server-info")
async def server_info(auth: AuthContext = Depends(get_current_auth)):
    settings = get_settings()
    return {
        "app_name": settings.app_name,
        "version": __version__,
        "hostname": socket.gethostname(),
        "port": settings.port,
        "tls": bool(settings.ssl_certfile and settings.ssl_keyfile),
        "environment": settings.environment,
        "managed_units": settings.managed_units,
        "minecraft_label": settings.minecraft_label,
        "minecraft_unit": settings.minecraft_unit,
    }
