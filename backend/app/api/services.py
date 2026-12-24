"""Page systemd : liste, détails, actions contrôlées et journaux."""
from __future__ import annotations

from typing import Any

from fastapi import APIRouter, Depends, HTTPException, Query, Request
from pydantic import BaseModel

from app.api.system import build_service_cards
from app.core.config import get_settings
from app.core.deps import require_permission
from app.core.security import AuthContext, client_ip, write_audit
from app.database.base import get_db
from app.services import systemd
from app.services.command_runner import error_summary
from app.services.secrets_filter import redact_secrets
from sqlalchemy.orm import Session

router = APIRouter(prefix="/api/services", tags=["services"])


class ServiceActionRequest(BaseModel):
    action: str


@router.get("")
async def list_services(auth: AuthContext = Depends(require_permission("services.view"))):
    settings = get_settings()
    try:
        units = await systemd.list_units()
    except systemd.SystemdError as exc:
        raise HTTPException(status_code=503, detail=str(exc))
    return {
        "units": units,
        "managed_units": settings.managed_units,
        "count": len(units),
        "active": len([u for u in units if u.get("active")]),
        "failed": len([u for u in units if u.get("failed")]),
    }


@router.get("/managed")
async def managed_services(auth: AuthContext = Depends(require_permission("services.view"))):
    return {"services": await build_service_cards()}


@router.get("/{unit}")
async def service_detail(unit: str, auth: AuthContext = Depends(require_permission("services.view"))):
    try:
        return await systemd.get_unit(unit)
    except systemd.SystemdError as exc:
        raise HTTPException(status_code=404 if "introuvable" in str(exc).lower() else 400, detail=str(exc))


@router.post("/{unit}/action")
async def service_action(
    unit: str,
    payload: ServiceActionRequest,
    request: Request,
    auth: AuthContext = Depends(require_permission("services.manage")),
    db: Session = Depends(get_db),
):
    settings = get_settings()
    action = payload.action.strip().lower()
    if action not in systemd.ALLOWED_ACTIONS:
        raise HTTPException(status_code=400, detail="Action non autorisée.")
    if unit not in settings.managed_units:
        write_audit(db, "services.action", user=auth.user, target=unit, detail={"action": action}, ip_address=client_ip(request), success=False)
        raise HTTPException(
            status_code=403,
            detail="Ce service n'est pas dans la liste des unités gérées par NOVA (NOVA_MANAGED_UNITS).",
        )
    try:
        res = await systemd.unit_action(unit, action)
    except systemd.SystemdError as exc:
        raise HTTPException(status_code=400, detail=str(exc))
    ok = res.ok
    write_audit(
        db, "services.action", user=auth.user, target=unit,
        detail={"action": action, "ok": ok, "returncode": res.returncode}, ip_address=client_ip(request), success=ok,
    )
    if not ok:
        detail = redact_secrets(error_summary(res))
        # sudo -n sans autorisation → 403 pour signaler un problème de permissions
        status = 403 if "password is required" in (res.stderr or "").lower() or "not allowed" in (res.stderr or "").lower() else 502
        raise HTTPException(status_code=status, detail=f"Échec de l'action {action} sur {unit} : {detail}")
    labels = {"start": "démarré", "stop": "arrêté", "restart": "redémarré", "enable": "activé au démarrage", "disable": "désactivé au démarrage"}
    return {"ok": True, "unit": unit, "action": action, "message": f"Service {unit} {labels.get(action, action)}."}


@router.get("/{unit}/logs")
async def service_logs(
    unit: str,
    lines: int = Query(default=200, ge=1, le=2000),
    since: str | None = Query(default=None, max_length=64),
    priority: str | None = Query(default=None, max_length=16),
    auth: AuthContext = Depends(require_permission("logs.view")),
):
    try:
        res = await systemd.journal_logs(unit, lines=lines, since=since, priority=priority)
    except systemd.SystemdError as exc:
        raise HTTPException(status_code=400, detail=str(exc))
    from app.minecraft.manager import read_rcon_password

    extra = [read_rcon_password() or ""]
    text = redact_secrets((res.stdout or "").rstrip(), extra)
    log_lines = text.splitlines() if text else []
    return {
        "unit": systemd.validate_unit(unit),
        "lines": log_lines,
        "text": text,
        "error": None if res.ok or log_lines else redact_secrets(error_summary(res)),
    }
