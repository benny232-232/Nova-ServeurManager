"""Composants du PC : route de lecture seule pour la page Matériel."""
from __future__ import annotations

from fastapi import APIRouter, Depends

from app.core.deps import require_permission
from app.core.security import AuthContext
from app.services.hardware import collect

router = APIRouter(prefix="/api/hardware", tags=["hardware"])


@router.get("")
async def hardware(auth: AuthContext = Depends(require_permission("system.view"))):
    """Processeur, mémoire, carte mère, disques, cartes graphiques et réseau."""
    return collect()
