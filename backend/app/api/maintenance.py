"""Route du mode maintenance : lecture pour tous, changement pour les admins.

Un seul interrupteur global : bandeau dans l'interface, alertes en pause et
note dans le diagnostic.
"""
from __future__ import annotations

from fastapi import APIRouter, Depends
from pydantic import BaseModel, Field

from app.core.deps import require_permission
from app.core.security import AuthContext
from app.services.maintenance import MAX_MESSAGE, read_state, write_state

router = APIRouter(prefix="/api/maintenance", tags=["maintenance"])


class MaintenanceRequest(BaseModel):
    enabled: bool
    message: str = Field(default="", max_length=MAX_MESSAGE)
    minutes: int | None = Field(default=None, ge=0, le=10080)


@router.get("")
async def status(auth: AuthContext = Depends(require_permission("system.view"))):
    """État courant du mode maintenance (lecture seule)."""
    return read_state()


@router.post("")
async def set_status(
    payload: MaintenanceRequest,
    auth: AuthContext = Depends(require_permission("settings.manage")),
):
    """Active ou coupe le mode maintenance. `minutes` fixe la fin automatique."""
    return write_state(enabled=payload.enabled, message=payload.message, minutes=payload.minutes)
