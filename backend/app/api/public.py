"""Statut public : la page `/statut` de NOVA, sans connexion.

La route ne renvoie que des informations déjà visibles sur le serveur :
version, état actif des services gérés et mode maintenance. Aucun chemin, IP
ni identifiant de compte n'est exposé.
"""
from __future__ import annotations

from datetime import datetime, timezone

from fastapi import APIRouter, HTTPException

from app import __version__
from app.api.system import build_service_cards
from app.core.config import get_settings
from app.services.maintenance import read_state as read_maintenance_state

router = APIRouter(prefix="/api/public", tags=["public"])


@router.get("/status")
async def status() -> dict:
    """État condensé du serveur pour la page de statut publique.

    Désactivé par défaut : il faut `NOVA_PUBLIC_STATUS=true` sur le serveur.
    """
    if not get_settings().public_status:
        raise HTTPException(status_code=404, detail="Le statut public est désactivé.")

    try:
        cards = await build_service_cards()
    except Exception:  # noqa: BLE001 - la page publique ne doit jamais planter
        cards = []

    services = [
        {
            "key": card.get("key"),
            "name": card.get("name"),
            "active": bool(card.get("active")),
            "failed": bool(card.get("failed")),
        }
        for card in cards
        if isinstance(card, dict)
    ]
    maintenance = read_maintenance_state()
    down = [s for s in services if not s["active"]]

    return {
        "app": "NOVA Server Manager",
        "version": __version__,
        "time": datetime.now(timezone.utc).isoformat(),
        "maintenance": maintenance,
        "services": services,
        "healthy": not down or maintenance["enabled"],
    }
