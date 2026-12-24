"""API du moteur de langage local et de la base de connaissances (phase 3).

Routes réelles adossées à Ollama sur la boucle locale et à SQLite. Toutes les
actions de gestion sont journalisées. Aucune donnée ne quitte le serveur.
"""
from __future__ import annotations

import logging
import os
import sqlite3
from pathlib import Path
from typing import Any

from fastapi import APIRouter, Depends, HTTPException, status
from pydantic import BaseModel, Field

from app.ai import hardware as hardware_service
from app.ai.ollama_client import DEFAULT_BASE_URL, OllamaClient, OllamaError
from app.ai.rag import KnowledgeBase, RagError
from app.ai.secrets_exclusion import SecretRefused
from app.core.config import get_settings
from app.core.deps import require_permission
from app.core.permissions import has_permission
from app.core.security import AuthContext

logger = logging.getLogger("nova.ai.local")
audit = logging.getLogger("nova.audit")

router = APIRouter(prefix="/api/ai", tags=["ai-local"])

UseAuth = require_permission("ai.use")


class RagImportRequest(BaseModel):
    path: str = Field(min_length=1, max_length=500)


class RagSearchRequest(BaseModel):
    query: str = Field(min_length=1, max_length=2000)
    limit: int = Field(default=5, ge=1, le=20)
    min_score: float = Field(default=0.3, ge=0.0, le=1.0)


def _engine_url() -> str:
    return os.environ.get("NOVA_OLLAMA_URL", DEFAULT_BASE_URL)


def _engine_model() -> str:
    return os.environ.get("NOVA_OLLAMA_MODEL", "")


def _client() -> OllamaClient:
    return OllamaClient(_engine_url())


def _kb_path() -> Path:
    settings = get_settings()
    root = Path(str(getattr(settings, "resolved_ai_dir", settings.data_dir / "ai")))
    root.mkdir(parents=True, exist_ok=True)
    return root / "knowledge.sqlite3"


def _allowed_roots() -> list[Path]:
    settings = get_settings()
    roots: list[Path] = []
    for attribute in ("resolved_file_roots", "file_roots_raw"):
        value = getattr(settings, attribute, None)
        if isinstance(value, (list, tuple)):
            roots.extend(Path(str(item)) for item in value)
        elif isinstance(value, str) and value:
            roots.extend(Path(part) for part in value.split(":") if part)
    if not roots:
        roots.append(Path(str(getattr(settings, "minecraft_dir", "/srv"))))
    return roots


def _open_kb() -> KnowledgeBase:
    try:
        return KnowledgeBase(_kb_path())
    except (sqlite3.Error, OSError) as exc:
        raise HTTPException(status_code=500, detail=f"Base de connaissances inaccessible : {exc}") from exc


def _require_admin(auth: AuthContext) -> None:
    if not has_permission(auth.user.role, "settings.manage"):
        raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Permission refusée : ai.manage.")


def _embedder(model: str):
    client = _client()

    def embed(texts: list[str]) -> list[list[float]]:
        return client.embeddings(model, list(texts))

    return embed


# --------------------------------------------------------------------------- état
@router.get("/local/status")
def local_status(auth: AuthContext = Depends(UseAuth)) -> dict[str, Any]:
    """État réel du moteur : joignable ou non, version, modèles installés."""
    payload: dict[str, Any] = {
        "engine": "ollama",
        "url": _engine_url(),
        "default_model": _engine_model() or None,
        "available": False,
        "version": None,
        "models": [],
        "error": None,
    }
    try:
        client = _client()
        payload["version"] = client.version()
        payload["available"] = True
        payload["models"] = client.list_models()
    except OllamaError as exc:
        payload["error"] = {"code": exc.code, "message": str(exc)}
    return payload


@router.get("/hardware")
def hardware(auth: AuthContext = Depends(UseAuth)) -> dict[str, Any]:
    """Matériel réel et recommandation calculée à partir du catalogue installé."""
    try:
        snapshot = hardware_service.snapshot(str(getattr(get_settings(), "data_dir", "/var/lib/nova")))
    except hardware_service.HardwareError as exc:
        raise HTTPException(status_code=503, detail=str(exc)) from exc
    catalog: list[dict[str, Any]] = []
    try:
        catalog = _client().list_models()
    except OllamaError as exc:
        snapshot["catalog_error"] = {"code": exc.code, "message": str(exc)}
    available_mb = float(snapshot["memory"].get("available_mb") or 0.0)
    installed = {item["name"] for item in catalog if item.get("name")}
    recommendations = hardware_service.recommend_models(catalog, available_mb, installed=installed)
    snapshot["usable_memory_mb"] = hardware_service.usable_memory_mb(available_mb)
    snapshot["recommendations"] = [item.as_dict() for item in recommendations]
    return snapshot


# --------------------------------------------------------------------------- RAG
@router.get("/rag/documents")
def rag_documents(auth: AuthContext = Depends(UseAuth)) -> dict[str, Any]:
    with _open_kb() as kb:
        return {"documents": kb.list_documents(), "stats": kb.stats()}


@router.post("/rag/documents")
def rag_import(request: RagImportRequest, auth: AuthContext = Depends(UseAuth)) -> dict[str, Any]:
    model = _engine_model()
    if not model:
        raise HTTPException(
            status_code=409,
            detail="Aucun modèle d'embeddings configuré (NOVA_OLLAMA_MODEL).",
        )
    embed = _embedder(model)
    with _open_kb() as kb:
        try:
            result = kb.import_file(request.path, _allowed_roots(), embed, model=model)
        except SecretRefused as exc:
            audit.warning("RAG import refusé user=%s path=%s raison=%s", auth.user.username, request.path, exc.reason)
            raise HTTPException(status_code=422, detail=str(exc)) from exc
        except RagError as exc:
            raise HTTPException(status_code=400, detail=str(exc)) from exc
        except OllamaError as exc:
            raise HTTPException(status_code=503, detail=str(exc)) from exc
    audit.info("RAG import user=%s path=%s chunks=%s", auth.user.username, result["path"], result["chunks"])
    return result


@router.delete("/rag/documents")
def rag_clear(auth: AuthContext = Depends(UseAuth)) -> dict[str, Any]:
    _require_admin(auth)
    with _open_kb() as kb:
        removed = kb.clear()
    audit.warning("RAG purge totale user=%s documents=%s", auth.user.username, removed)
    return {"removed": removed}


@router.post("/rag/search")
def rag_search(request: RagSearchRequest, auth: AuthContext = Depends(UseAuth)) -> dict[str, Any]:
    model = _engine_model()
    if not model:
        raise HTTPException(status_code=409, detail="Aucun modèle d'embeddings configuré (NOVA_OLLAMA_MODEL).")
    with _open_kb() as kb:
        try:
            sources = kb.search(request.query, _embedder(model), limit=request.limit, min_score=request.min_score)
        except RagError as exc:
            raise HTTPException(status_code=400, detail=str(exc)) from exc
        except OllamaError as exc:
            raise HTTPException(status_code=503, detail=str(exc)) from exc
        context = kb.build_answer_context(sources)
    return {"sources": [source.as_dict() for source in sources], "context": context}
