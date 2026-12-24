"""Module Musique : proxy authentifié vers le moteur audio local (nova-music.service).

Le moteur écoute uniquement sur 127.0.0.1 (port NOVA_MUSIC_ENGINE_PORT) et exige
l'en-tête partagé X-Music-Token. Toutes les routes NOVA ci-dessous vérifient la
session et la permission (music.view / music.manage) avant de relayer la requête.
"""
from __future__ import annotations

import asyncio
import json
import os
import re
import uuid
from pathlib import Path

import httpx
from fastapi import APIRouter, Body, Depends, File, HTTPException, Query, Request, UploadFile
from fastapi.responses import Response
from pydantic import BaseModel, ConfigDict, Field
from sqlalchemy.orm import Session

from app.core.config import get_settings
from app.core.deps import require_permission
from app.core.security import AuthContext, client_ip, write_audit
from app.database.base import get_db

router = APIRouter(prefix="/api/music", tags=["music"])

ALLOWED_EXTENSIONS = {".mp3", ".wav", ".flac", ".ogg", ".opus", ".m4a", ".aac"}
ENGINE_UNAVAILABLE = "Moteur musical indisponible. Vérifiez le service nova-music.service."
_SAFE_FOLDER_RE = re.compile(r"^[A-Za-z0-9À-ÿ._ /-]+$")


class QueueAddRequest(BaseModel):
    path: str | None = None
    paths: list[str] | None = None


class QueueRemoveRequest(BaseModel):
    index: int = Field(ge=0)


class QueueReorderRequest(BaseModel):
    model_config = ConfigDict(populate_by_name=True)

    from_index: int = Field(alias="from", ge=0)
    to: int = Field(ge=0)


class PlayRequest(BaseModel):
    path: str | None = None
    index: int | None = Field(default=None, ge=0)


class VolumeRequest(BaseModel):
    volume: int = Field(ge=0, le=100)


class RepeatRequest(BaseModel):
    mode: str = Field(pattern="^(off|one|all)$")


class ShuffleRequest(BaseModel):
    enabled: bool


class OnlineResolveRequest(BaseModel):
    input: str = Field(min_length=1, max_length=300)


class _UploadTooLarge(Exception):
    pass


# --------------------------------------------------------------------------- Moteur


def _require_enabled() -> None:
    if not get_settings().music_enabled:
        raise HTTPException(status_code=404, detail="Module Musique désactivé.")


def _engine_headers() -> dict[str, str]:
    settings = get_settings()
    if settings.music_engine_token:
        return {"X-Music-Token": settings.music_engine_token}
    return {}


async def _engine_call(
    method: str,
    path: str,
    *,
    json_body: dict | None = None,
    params: dict[str, str] | None = None,
    timeout: float = 20.0,
) -> httpx.Response:
    """Envoie une requête au moteur local. Lève 424/503 si le moteur est indisponible."""
    _require_enabled()
    settings = get_settings()
    base = settings.music_engine_url.rstrip("/")
    try:
        async with httpx.AsyncClient(timeout=timeout, base_url=base, headers=_engine_headers()) as client:
            return await client.request(method, path, json=json_body, params=params)
    except httpx.HTTPError:
        raise HTTPException(status_code=503, detail=ENGINE_UNAVAILABLE)


def _engine_error(response: httpx.Response) -> HTTPException:
    detail = "Erreur du moteur musical."
    try:
        payload = response.json()
        if isinstance(payload, dict) and isinstance(payload.get("detail"), str):
            detail = payload["detail"]
    except ValueError:
        pass
    status = response.status_code
    if status < 400 or status >= 600:
        status = 502
    return HTTPException(status_code=status, detail=detail)


async def _engine_json(
    method: str,
    path: str,
    *,
    json_body: dict | None = None,
    params: dict[str, str] | None = None,
    timeout: float = 20.0,
) -> dict:
    response = await _engine_call(method, path, json_body=json_body, params=params, timeout=timeout)
    if not response.is_success:
        raise _engine_error(response)
    try:
        data = response.json()
    except ValueError:
        raise HTTPException(status_code=502, detail="Réponse invalide du moteur musical.")
    return data


async def engine_status() -> dict:
    """Statut complet du moteur (utilisé aussi par le WebSocket)."""
    return await _engine_json("GET", "/status")


# --------------------------------------------------------------------------- Statut / lecture


@router.get("/status")
async def music_status(auth: AuthContext = Depends(require_permission("music.view"))):
    return await engine_status()


@router.get("/queue")
async def get_queue(auth: AuthContext = Depends(require_permission("music.view"))):
    return await _engine_json("GET", "/queue")


@router.post("/queue/add")
async def queue_add(
    payload: QueueAddRequest,
    auth: AuthContext = Depends(require_permission("music.manage")),
):
    paths: list[str] = []
    if payload.paths:
        paths.extend(payload.paths)
    if payload.path:
        paths.append(payload.path)
    paths = [p for p in paths if isinstance(p, str) and p.strip()]
    if not paths:
        raise HTTPException(status_code=400, detail="Aucun fichier à ajouter.")
    if len(paths) > 500:
        raise HTTPException(status_code=400, detail="Trop de fichiers ajoutés en une seule fois (500 maximum).")
    return await _engine_json("POST", "/queue/add", json_body={"paths": paths})


@router.post("/queue/remove")
async def queue_remove(
    payload: QueueRemoveRequest,
    auth: AuthContext = Depends(require_permission("music.manage")),
):
    return await _engine_json("POST", "/queue/remove", json_body={"index": payload.index})


@router.post("/queue/reorder")
async def queue_reorder(
    payload: QueueReorderRequest,
    auth: AuthContext = Depends(require_permission("music.manage")),
):
    return await _engine_json(
        "POST", "/queue/reorder", json_body={"from": payload.from_index, "to": payload.to}
    )


@router.delete("/queue")
async def queue_clear(auth: AuthContext = Depends(require_permission("music.manage"))):
    return await _engine_json("DELETE", "/queue")


@router.post("/play")
async def play(
    auth: AuthContext = Depends(require_permission("music.manage")),
    payload: PlayRequest | None = Body(default=None),
):
    body: dict = {}
    if payload is not None:
        if payload.path is not None:
            body["path"] = payload.path
        if payload.index is not None:
            body["index"] = payload.index
    return await _engine_json("POST", "/play", json_body=body)


@router.post("/pause")
async def pause(auth: AuthContext = Depends(require_permission("music.manage"))):
    return await _engine_json("POST", "/pause")


@router.post("/next")
async def next_track(auth: AuthContext = Depends(require_permission("music.manage"))):
    return await _engine_json("POST", "/next")


@router.post("/previous")
async def previous_track(auth: AuthContext = Depends(require_permission("music.manage"))):
    return await _engine_json("POST", "/previous")


@router.post("/stop")
async def stop(auth: AuthContext = Depends(require_permission("music.manage"))):
    return await _engine_json("POST", "/stop")


@router.post("/volume")
async def set_volume(
    payload: VolumeRequest,
    auth: AuthContext = Depends(require_permission("music.manage")),
):
    return await _engine_json("POST", "/volume", json_body={"volume": payload.volume})


@router.post("/repeat")
async def set_repeat(
    payload: RepeatRequest,
    auth: AuthContext = Depends(require_permission("music.manage")),
):
    return await _engine_json("POST", "/repeat", json_body={"mode": payload.mode})


@router.post("/shuffle")
async def set_shuffle(
    payload: ShuffleRequest,
    auth: AuthContext = Depends(require_permission("music.manage")),
):
    return await _engine_json("POST", "/shuffle", json_body={"enabled": payload.enabled})


# --------------------------------------------------------------------------- Sources en ligne


@router.get("/online")
async def online_list(auth: AuthContext = Depends(require_permission("music.view"))):
    return await _engine_json("GET", "/online")


@router.post("/online/resolve")
async def online_resolve(
    payload: OnlineResolveRequest,
    auth: AuthContext = Depends(require_permission("music.manage")),
):
    text = payload.input.strip()
    if not text:
        raise HTTPException(status_code=400, detail="Recherche ou lien requis.")
    if any(ord(ch) < 32 or ord(ch) == 127 for ch in text):
        raise HTTPException(status_code=400, detail="Texte invalide.")
    return await _engine_json("POST", "/online/resolve", json_body={"input": text}, timeout=120.0)


# --------------------------------------------------------------------------- Bibliothèque


@router.get("/library")
async def library(
    path: str = Query(default="", max_length=512),
    q: str | None = Query(default=None, max_length=120),
    artist: str | None = Query(default=None, max_length=200),
    sort: str = Query(default="title", pattern="^(title|artist|album|path|modified)$"),
    order: str = Query(default="asc", pattern="^(asc|desc)$"),
    auth: AuthContext = Depends(require_permission("music.view")),
):
    params: dict[str, str] = {"sort": sort, "order": order}
    if path:
        params["path"] = path
    if q:
        params["q"] = q
    if artist:
        params["artist"] = artist
    return await _engine_json("GET", "/library", params=params)


@router.get("/cover")
async def cover(
    id: str = Query(..., min_length=1, max_length=64),
    auth: AuthContext = Depends(require_permission("music.view")),
):
    response = await _engine_call("GET", "/cover", params={"id": id})
    if not response.is_success:
        raise _engine_error(response)
    media_type = response.headers.get("content-type", "image/jpeg").split(";")[0].strip() or "image/jpeg"
    return Response(
        content=response.content,
        media_type=media_type,
        headers={"Cache-Control": "private, max-age=3600"},
    )


@router.post("/library/rescan")
async def library_rescan(auth: AuthContext = Depends(require_permission("music.manage"))):
    return await _engine_json("POST", "/rescan")


def _sanitize_filename(name: str) -> str:
    base = os.path.basename((name or "").replace("\\", "/")).strip()
    base = "".join(ch for ch in base if ch >= " " and ch not in '<>:"|?*')
    base = base.lstrip(".").strip()
    if not base:
        base = "musique"
    stem, ext = os.path.splitext(base)
    if len(stem) > 180:
        stem = stem[:180]
    return f"{stem}{ext.lower()}"


def _resolve_folder(root: Path, folder: str | None) -> Path:
    """Valide un sous-dossier relatif de la racine musicale (aucune traversée)."""
    if not folder:
        return root
    if not isinstance(folder, str) or len(folder) > 256:
        raise HTTPException(status_code=400, detail="Dossier de destination invalide.")
    if folder.startswith("/") or "\\" in folder or "\x00" in folder or not _SAFE_FOLDER_RE.match(folder):
        raise HTTPException(status_code=400, detail="Dossier de destination invalide.")
    parts = [p for p in folder.split("/") if p]
    if any(p in (".", "..") for p in parts):
        raise HTTPException(status_code=400, detail="Dossier de destination invalide.")
    target = (root / Path(*parts)).resolve() if parts else root
    if target != root and root not in target.parents:
        raise HTTPException(status_code=400, detail="Dossier de destination hors de la bibliothèque.")
    return target


def _relative_to_root(root: Path, path: Path) -> str:
    rel = path.resolve().relative_to(root)
    return rel.as_posix()


def _save_upload(upload: UploadFile, directory: Path, filename: str, max_bytes: int) -> str:
    directory.mkdir(parents=True, exist_ok=True)
    stem, ext = os.path.splitext(filename)
    candidate = filename
    counter = 1
    while (directory / candidate).exists():
        candidate = f"{stem}-{counter}{ext}"
        counter += 1
    temp = directory / f".{uuid.uuid4().hex}.part"
    total = 0
    try:
        with temp.open("wb") as out:
            while True:
                chunk = upload.file.read(1024 * 1024)
                if not chunk:
                    break
                total += len(chunk)
                if total > max_bytes:
                    raise _UploadTooLarge()
                out.write(chunk)
        os.replace(temp, directory / candidate)
    except Exception:
        try:
            temp.unlink()
        except OSError:
            pass
        raise
    return candidate


@router.post("/library/import", status_code=201)
async def library_import(
    request: Request,
    folder: str | None = Query(default=None, max_length=256),
    file: UploadFile = File(...),
    auth: AuthContext = Depends(require_permission("music.manage")),
    db: Session = Depends(get_db),
):
    _require_enabled()
    settings = get_settings()
    filename = _sanitize_filename(file.filename or "")
    ext = os.path.splitext(filename)[1].lower()
    try:
        if ext not in ALLOWED_EXTENSIONS:
            raise HTTPException(
                status_code=400,
                detail="Format audio non pris en charge. Formats autorisés : MP3, WAV, FLAC, OGG, OPUS, M4A, AAC.",
            )
        root = await asyncio.to_thread(lambda: settings.music_root.resolve())
        target_dir = await asyncio.to_thread(_resolve_folder, root, folder)
        max_bytes = max(1, settings.music_upload_max_mb) * 1024 * 1024
        saved_name = await asyncio.to_thread(_save_upload, file, target_dir, filename, max_bytes)
        relative = await asyncio.to_thread(_relative_to_root, root, target_dir / saved_name)
    except _UploadTooLarge:
        raise HTTPException(
            status_code=413,
            detail=f"Fichier trop volumineux ({settings.music_upload_max_mb} Mo maximum).",
        )
    except ValueError:
        raise HTTPException(status_code=400, detail="Dossier de destination invalide.")
    finally:
        await file.close()

    try:
        await _engine_json("POST", "/rescan")
    except HTTPException:
        # Le fichier est enregistré ; on le signale tout de même pour ne pas le perdre.
        pass
    write_audit(
        db,
        "music.import",
        user=auth.user,
        target=relative,
        detail={"filename": saved_name},
        ip_address=client_ip(request),
    )
    return {"ok": True, "path": relative}
