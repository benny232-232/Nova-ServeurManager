"""Page alimentation : extinction, redémarrage, annulation (confirmation forte + mot de passe)."""
from __future__ import annotations

from fastapi import APIRouter, Depends, HTTPException, Request
from pydantic import BaseModel, Field
from sqlalchemy.orm import Session

from app.core.deps import require_permission
from app.core.security import AuthContext, client_ip, write_audit
from app.database.base import get_db
from app.database.models import User
from app.security.passwords import verify_password
from app.services import power as power_service
from app.services.power import CONFIRM_TEXTS, PowerError, execute_power_action

router = APIRouter(prefix="/api/power", tags=["power"])


class PowerRequest(BaseModel):
    action: str = Field(pattern="^(poweroff|reboot|cancel)$")
    delay_minutes: int = 0
    confirm_text: str = Field(max_length=32)
    password: str = Field(min_length=1, max_length=256)


@router.post("/action")
async def power_action(
    payload: PowerRequest,
    request: Request,
    auth: AuthContext = Depends(require_permission("power.manage")),
    db: Session = Depends(get_db),
):
    ip = client_ip(request)
    expected = CONFIRM_TEXTS[payload.action]
    if payload.confirm_text.strip().upper() != expected:
        raise HTTPException(
            status_code=400,
            detail=f"Texte de confirmation incorrect. Saisissez « {expected} » pour confirmer.",
        )
    user = db.get(User, auth.user.id)
    if user is None or not verify_password(user.password_hash, payload.password):
        write_audit(
            db, f"power.{payload.action}", user=auth.user, target=payload.action,
            detail={"reason": "mot de passe incorrect"}, ip_address=ip, success=False,
        )
        raise HTTPException(status_code=401, detail="Mot de passe incorrect. Opération annulée.")
    try:
        result = await execute_power_action(payload.action, payload.delay_minutes)
    except PowerError as exc:
        write_audit(
            db, f"power.{payload.action}", user=auth.user, target=payload.action,
            detail={"error": exc.message}, ip_address=ip, success=False,
        )
        raise HTTPException(status_code=exc.status_code, detail=exc.message)
    write_audit(
        db, f"power.{payload.action}", user=auth.user, target=payload.action,
        detail={"delay_minutes": payload.delay_minutes}, ip_address=ip, success=True,
    )
    return result
