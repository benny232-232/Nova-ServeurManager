"""Aide IA de NOVA : passe la question au service `nova-help-ai`.

L'IA ne vit pas dans NOVA. Le service (dépôt public `nova-help-ai`) est joint
par HTTP et garde tout le poids : routeur d'agents, guide et, si un jeton
GitHub Models est défini côté service, la rédaction des réponses.

Sans URL configurée, la route répond 503 avec un message clair : l'interface
affiche alors l'aide indisponible au lieu d'une erreur interne.
"""
from __future__ import annotations

import httpx
from fastapi import APIRouter, Depends, HTTPException
from pydantic import BaseModel, Field

from app.core.config import get_settings
from app.core.deps import require_permission
from app.core.security import AuthContext

router = APIRouter(prefix="/api/help", tags=["help"])

MAX_QUESTION = 500


class AskRequest(BaseModel):
    question: str = Field(min_length=1, max_length=MAX_QUESTION)
    lang: str = Field(default="fr", pattern="^(fr|en)$")


@router.post("/ask")
async def ask(payload: AskRequest, auth: AuthContext = Depends(require_permission("system.view"))):
    """Envoie la question au service d'aide et renvoie sa réponse telle quelle."""
    settings = get_settings()
    base = (settings.help_ai_url or "").strip().rstrip("/")
    if not base:
        raise HTTPException(
            status_code=503,
            detail="L'aide IA n'est pas configurée sur ce serveur (NOVA_HELP_AI_URL).",
        )

    headers = {"Content-Type": "application/json"}
    if settings.help_ai_key:
        headers["X-Api-Key"] = settings.help_ai_key

    try:
        async with httpx.AsyncClient(timeout=settings.help_ai_timeout_seconds) as client:
            response = await client.post(
                f"{base}/v1/chat",
                json={"question": payload.question, "lang": payload.lang},
                headers=headers,
            )
    except httpx.HTTPError:
        raise HTTPException(status_code=502, detail="Le service d'aide ne répond pas.") from None

    if response.status_code == 401:
        raise HTTPException(status_code=502, detail="Clé du service d'aide refusée (NOVA_HELP_AI_KEY).")
    if response.status_code >= 400:
        raise HTTPException(status_code=502, detail="Le service d'aide a renvoyé une erreur.")

    try:
        return response.json()
    except ValueError:
        raise HTTPException(status_code=502, detail="Réponse du service d'aide illisible.") from None
