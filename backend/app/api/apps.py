"""Pages Discord et Playit : statut, actions, journaux récents."""
from __future__ import annotations

from fastapi import APIRouter, Depends, HTTPException, Request
from pydantic import BaseModel
from sqlalchemy.orm import Session

from app.core.config import get_settings
from app.core.deps import require_permission
from app.core.security import AuthContext, client_ip, write_audit
from app.database.base import get_db
from app.discord.manager import get_discord_status
from app.playit.manager import get_playit_status
from app.services import systemd
from app.services.command_runner import error_summary
from app.services.secrets_filter import redact_secrets

router = APIRouter(prefix="/api/apps", tags=["apps"])


class AppActionRequest(BaseModel):
    action: str


async def _do_action(which: str, unit: str, action: str, auth: AuthContext, request: Request, db: Session) -> dict:
    if action not in ("start", "stop", "restart"):
        raise HTTPException(status_code=400, detail="Action non autorisée (start, stop ou restart).")
    res = await systemd.unit_action(unit, action)
    write_audit(
        db, f"{which}.action", user=auth.user, target=unit,
        detail={"action": action, "ok": res.ok}, ip_address=client_ip(request), success=res.ok,
    )
    if not res.ok:
        raise HTTPException(status_code=502, detail=redact_secrets(f"Échec de l'action {action} : {error_summary(res)}"))
    labels = {"start": "démarré", "stop": "arrêté", "restart": "redémarré"}
    return {"ok": True, "action": action, "message": f"Service {unit} {labels[action]}."}


@router.get("/discord/status")
async def discord_status(auth: AuthContext = Depends(require_permission("apps.view"))):
    return await get_discord_status()


@router.post("/discord/action")
async def discord_action(
    payload: AppActionRequest,
    request: Request,
    auth: AuthContext = Depends(require_permission("apps.manage")),
    db: Session = Depends(get_db),
):
    settings = get_settings()
    return await _do_action("discord", settings.discord_unit, payload.action.strip().lower(), auth, request, db)


@router.get("/playit/status")
async def playit_status(auth: AuthContext = Depends(require_permission("apps.view"))):
    return await get_playit_status()


@router.post("/playit/action")
async def playit_action(
    payload: AppActionRequest,
    request: Request,
    auth: AuthContext = Depends(require_permission("apps.manage")),
    db: Session = Depends(get_db),
):
    settings = get_settings()
    return await _do_action("playit", settings.playit_unit, payload.action.strip().lower(), auth, request, db)
