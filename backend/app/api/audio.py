"""Module Audio : choisir la sortie du son du serveur Fedora.

La liste des sorties est donnée par le moteur musical (nova-music.service), qui lit
les périphériques de lecture ALSA du serveur. Le choix est enregistré par le moteur
et appliqué à la piste suivante. Le moteur n'écoute que sur 127.0.0.1.
"""
from __future__ import annotations

import httpx
from fastapi import APIRouter, Body, Depends, HTTPException
from pydantic import BaseModel

from app.core.config import get_settings
from app.core.deps import require_permission
from app.core.security import AuthContext

router = APIRouter(prefix="/api/audio", tags=["audio"])

ENGINE_UNAVAILABLE = "Moteur musical indisponible. Vérifiez le service nova-music.service."


class OutputRequest(BaseModel):
    device: str = ""


def _engine_headers() -> dict[str, str]:
    token = get_settings().music_engine_token
    return {"X-Music-Token": token} if token else {}


async def _engine_json(method: str, path: str, *, json_body: dict | None = None) -> dict:
    settings = get_settings()
    if not settings.music_enabled:
        raise HTTPException(status_code=404, detail="Module Musique désactivé.")
    base = settings.music_engine_url.rstrip("/")
    try:
        async with httpx.AsyncClient(timeout=15.0, base_url=base, headers=_engine_headers()) as client:
            response = await client.request(method, path, json=json_body)
    except httpx.HTTPError:
        raise HTTPException(status_code=503, detail=ENGINE_UNAVAILABLE)
    if response.status_code >= 400:
        detail = "Erreur du moteur musical."
        try:
            payload = response.json()
            if isinstance(payload, dict) and isinstance(payload.get("detail"), str):
                detail = payload["detail"]
        except ValueError:
            pass
        status = response.status_code if response.status_code < 500 else 502
        raise HTTPException(status_code=status, detail=detail)
    try:
        data = response.json()
    except ValueError:
        raise HTTPException(status_code=502, detail="Réponse invalide du moteur musical.")
    if not isinstance(data, dict):
        raise HTTPException(status_code=502, detail="Réponse invalide du moteur musical.")
    return data


@router.get("/outputs")
async def audio_outputs(auth: AuthContext = Depends(require_permission("music.view"))):
    """Liste les sorties audio du serveur et la sortie choisie."""
    return await _engine_json("GET", "/output")


@router.post("/outputs")
async def audio_set_output(
    payload: OutputRequest = Body(...),
    auth: AuthContext = Depends(require_permission("music.manage")),
):
    """Choisit la sortie audio. Chaîne vide : sortie par défaut du système."""
    return await _engine_json("POST", "/output", json_body={"device": payload.device})
