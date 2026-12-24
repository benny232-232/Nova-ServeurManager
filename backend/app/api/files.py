"""Gestionnaire de fichiers : navigation, opérations, envoi et téléchargement."""
from __future__ import annotations

import asyncio

from fastapi import APIRouter, Depends, File, HTTPException, Query, Request, UploadFile
from fastapi.responses import FileResponse
from pydantic import BaseModel, Field
from sqlalchemy.orm import Session

from app.core.config import get_settings
from app.core.deps import require_permission
from app.core.security import AuthContext, client_ip, write_audit
from app.database.base import get_db
from app.files.manager import FileError, FileManager, default_roots, is_denied_name
from app.services.backups import snapshot_callback

router = APIRouter(prefix="/api/files", tags=["files"])


class WriteRequest(BaseModel):
    path: str
    content: str = Field(max_length=4_000_000)


class PathRequest(BaseModel):
    path: str


class RenameRequest(BaseModel):
    path: str
    new_name: str = Field(min_length=1, max_length=255)


class TransferRequest(BaseModel):
    source: str
    destination: str


def _http(exc: FileError) -> HTTPException:
    return HTTPException(status_code=exc.status_code, detail=exc.message)


@router.get("/roots")
async def list_roots(auth: AuthContext = Depends(require_permission("files.view"))):
    roots = []
    for root in await asyncio.to_thread(default_roots):
        roots.append({"path": str(root), "name": str(root), "exists": root.exists()})
    return {"roots": roots}


@router.get("")
async def list_files(
    path: str = Query(default="/"),
    show_hidden: bool = Query(default=False),
    sort: str = Query(default="name", pattern="^(name|modified|size|type)$"),
    order: str = Query(default="asc", pattern="^(asc|desc)$"),
    q: str | None = Query(default=None, max_length=100),
    auth: AuthContext = Depends(require_permission("files.view")),
):
    manager = FileManager()
    try:
        listing = await asyncio.to_thread(
            manager.list_dir, path, show_hidden=show_hidden, sort=sort, order=order, search=q if q else None
        )
    except FileError as exc:
        raise _http(exc)
    return listing


@router.get("/stat")
async def stat_file(path: str = Query(...), auth: AuthContext = Depends(require_permission("files.view"))):
    try:
        return await asyncio.to_thread(FileManager().stat_path, path)
    except FileError as exc:
        raise _http(exc)


@router.get("/read")
async def read_file(path: str = Query(...), auth: AuthContext = Depends(require_permission("files.view"))):
    try:
        return await asyncio.to_thread(FileManager().read_text, path)
    except FileError as exc:
        raise _http(exc)


@router.put("/write")
async def write_file(
    payload: WriteRequest,
    request: Request,
    auth: AuthContext = Depends(require_permission("files.manage")),
    db: Session = Depends(get_db),
):
    try:
        result = await asyncio.to_thread(
            FileManager().write_text, payload.path, payload.content, backup_callback=snapshot_callback("file-edit")
        )
    except FileError as exc:
        raise _http(exc)
    write_audit(db, "files.write", user=auth.user, target=payload.path, detail={"size": result.get("size")}, ip_address=client_ip(request))
    return {"ok": True, **result}


@router.post("/mkdir", status_code=201)
async def make_directory(
    payload: PathRequest,
    request: Request,
    auth: AuthContext = Depends(require_permission("files.manage")),
    db: Session = Depends(get_db),
):
    try:
        entry = await asyncio.to_thread(FileManager().create_dir, payload.path)
    except FileError as exc:
        raise _http(exc)
    write_audit(db, "files.mkdir", user=auth.user, target=payload.path, ip_address=client_ip(request))
    return {"ok": True, "entry": entry}


@router.post("/upload", status_code=201)
async def upload_file(
    request: Request,
    path: str = Query(..., description="Dossier de destination"),
    file: UploadFile = File(...),
    auth: AuthContext = Depends(require_permission("files.manage")),
    db: Session = Depends(get_db),
):
    try:
        entry = await asyncio.to_thread(
            FileManager().save_upload, path, file.filename or "fichier", file.file, backup_callback=snapshot_callback("upload")
        )
    except FileError as exc:
        raise _http(exc)
    finally:
        await file.close()
    write_audit(db, "files.upload", user=auth.user, target=entry["path"], detail={"size": entry.get("size")}, ip_address=client_ip(request))
    return {"ok": True, "entry": entry}


@router.get("/download")
async def download_file(
    request: Request,
    path: str = Query(...),
    auth: AuthContext = Depends(require_permission("files.view")),
    db: Session = Depends(get_db),
):
    try:
        real, name = await asyncio.to_thread(FileManager().download_path, path)
    except FileError as exc:
        raise _http(exc)
    write_audit(db, "files.download", user=auth.user, target=path, ip_address=client_ip(request))
    return FileResponse(real, filename=name, media_type="application/octet-stream")


@router.delete("")
async def delete_file(
    request: Request,
    path: str = Query(...),
    auth: AuthContext = Depends(require_permission("files.manage")),
    db: Session = Depends(get_db),
):
    try:
        await asyncio.to_thread(FileManager().delete, path, backup_callback=snapshot_callback("file-delete"))
    except FileError as exc:
        raise _http(exc)
    write_audit(db, "files.delete", user=auth.user, target=path, ip_address=client_ip(request))
    return {"ok": True, "message": "Élément supprimé (copie de sécurité créée)."}


@router.post("/rename")
async def rename_file(
    payload: RenameRequest,
    request: Request,
    auth: AuthContext = Depends(require_permission("files.manage")),
    db: Session = Depends(get_db),
):
    try:
        entry = await asyncio.to_thread(FileManager().rename, payload.path, payload.new_name)
    except FileError as exc:
        raise _http(exc)
    write_audit(db, "files.rename", user=auth.user, target=payload.path, detail={"new_name": payload.new_name}, ip_address=client_ip(request))
    return {"ok": True, "entry": entry}


@router.post("/copy")
async def copy_file(
    payload: TransferRequest,
    request: Request,
    auth: AuthContext = Depends(require_permission("files.manage")),
    db: Session = Depends(get_db),
):
    try:
        entry = await asyncio.to_thread(FileManager().copy, payload.source, payload.destination)
    except FileError as exc:
        raise _http(exc)
    write_audit(db, "files.copy", user=auth.user, target=payload.source, detail={"destination": payload.destination}, ip_address=client_ip(request))
    return {"ok": True, "entry": entry}


@router.post("/move")
async def move_file(
    payload: TransferRequest,
    request: Request,
    auth: AuthContext = Depends(require_permission("files.manage")),
    db: Session = Depends(get_db),
):
    try:
        entry = await asyncio.to_thread(FileManager().move, payload.source, payload.destination)
    except FileError as exc:
        raise _http(exc)
    write_audit(db, "files.move", user=auth.user, target=payload.source, detail={"destination": payload.destination}, ip_address=client_ip(request))
    return {"ok": True, "entry": entry}
