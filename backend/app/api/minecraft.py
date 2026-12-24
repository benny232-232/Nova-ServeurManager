"""Page Minecraft : statut, actions, console RCON, fichiers du serveur Celestech."""
from __future__ import annotations

import asyncio
from pathlib import Path

from fastapi import APIRouter, Depends, File, HTTPException, Query, Request, UploadFile
from fastapi.responses import FileResponse
from pydantic import BaseModel, Field
from sqlalchemy.orm import Session

from app.core.config import get_settings
from app.core.deps import require_permission
from app.core.security import AuthContext, client_ip, write_audit
from app.database.base import get_db
from app.files.manager import FileError, FileManager
from app.minecraft import registry
from app.minecraft.manager import (
    MinecraftError,
    execute_console,
    get_status,
    mask_server_properties,
    unmask_server_properties,
)
from app.services import systemd
from app.services.backups import snapshot_callback
from app.services.command_runner import error_summary
from app.services.secrets_filter import redact_secrets

router = APIRouter(prefix="/api/minecraft", tags=["minecraft"])


class ConsoleRequest(BaseModel):
    command: str = Field(min_length=1, max_length=1000)
    server_id: str | None = None


class ActionRequest(BaseModel):
    action: str
    server_id: str | None = None


class WriteFileRequest(BaseModel):
    path: str
    content: str = Field(max_length=3_000_000)
    server_id: str | None = None


class MkdirRequest(BaseModel):
    path: str
    server_id: str | None = None


def _mc_manager(server_id: str | None = None) -> FileManager:
    server = registry.resolve(server_id)
    directory = Path(server.directory)
    if not directory.is_dir():
        raise HTTPException(status_code=404, detail=f"Dossier Minecraft introuvable : {directory}")
    return FileManager(roots=[directory])


def _http_error(exc: FileError) -> HTTPException:
    return HTTPException(status_code=exc.status_code, detail=exc.message)


@router.get("/status")
async def minecraft_status(
    server_id: str | None = Query(default=None),
    auth: AuthContext = Depends(require_permission("apps.view")),
):
    return await get_status(server_id)


# --------------------------------------------------------------------------- serveurs (registre + détection)
@router.get("/servers")
async def list_minecraft_servers(auth: AuthContext = Depends(require_permission("apps.view"))):
    servers = [registry.default_server()] + registry.list_servers()
    return [
        {
            "id": s.id,
            "label": s.label,
            "directory": s.directory,
            "unit": s.unit,
            "rcon_host": s.rcon_host,
            "rcon_port": s.rcon_port,
            "minecraft_version": s.minecraft_version,
            "neoforge_version": s.neoforge_version,
            "java_version": s.java_version,
            "created_at": s.created_at,
        }
        for s in servers
    ]


class AddServerRequest(BaseModel):
    label: str = Field(min_length=1, max_length=80)
    directory: str = Field(min_length=1, max_length=500)
    unit: str | None = None
    rcon_host: str | None = None
    rcon_port: int | None = None
    minecraft_version: str | None = None
    neoforge_version: str | None = None
    java_version: str | None = None


@router.post("/servers", status_code=201)
async def add_minecraft_server(
    payload: AddServerRequest,
    request: Request,
    auth: AuthContext = Depends(require_permission("apps.manage")),
    db: Session = Depends(get_db),
):
    try:
        server = registry.add_server(
            label=payload.label,
            directory=payload.directory,
            unit=payload.unit,
            rcon_host=payload.rcon_host,
            rcon_port=payload.rcon_port,
            minecraft_version=payload.minecraft_version or "",
            neoforge_version=payload.neoforge_version or "",
            java_version=payload.java_version or "",
        )
    except (ValueError, OSError) as exc:
        raise HTTPException(status_code=400, detail=str(exc))
    write_audit(
        db, "minecraft.server.add", user=auth.user, target=server.id,
        detail={"label": server.label, "directory": server.directory}, ip_address=client_ip(request),
    )
    return {"ok": True, "id": server.id, "label": server.label}


@router.delete("/servers/{server_id}")
async def remove_minecraft_server(
    server_id: str,
    request: Request,
    auth: AuthContext = Depends(require_permission("apps.manage")),
    db: Session = Depends(get_db),
):
    if server_id == "default":
        raise HTTPException(status_code=400, detail="Le serveur par défaut ne peut pas être supprimé.")
    if not registry.remove_server(server_id):
        raise HTTPException(status_code=404, detail="Serveur inconnu.")
    write_audit(db, "minecraft.server.remove", user=auth.user, target=server_id, ip_address=client_ip(request))
    return {"ok": True}


@router.get("/servers/detect")
async def detect_minecraft_servers(auth: AuthContext = Depends(require_permission("apps.view"))):
    return {"candidates": registry.detect_candidates()}


@router.post("/action")
async def minecraft_action(
    payload: ActionRequest,
    request: Request,
    auth: AuthContext = Depends(require_permission("apps.manage")),
    db: Session = Depends(get_db),
):
    settings = get_settings()
    server = registry.resolve(payload.server_id if hasattr(payload, 'server_id') else None)
    action = payload.action.strip().lower()
    if action not in ("start", "stop", "restart"):
        raise HTTPException(status_code=400, detail="Action non autorisée (start, stop ou restart).")
    unit = server.unit or settings.minecraft_unit
    res = await systemd.unit_action(unit, action, allow_unmanaged=True)
    write_audit(
        db, "minecraft.action", user=auth.user, target=unit,
        detail={"action": action, "ok": res.ok, "server": server.id}, ip_address=client_ip(request), success=res.ok,
    )
    if not res.ok:
        raise HTTPException(status_code=502, detail=redact_secrets(f"Échec de l'action {action} : {error_summary(res)}"))
    labels = {"start": "démarré", "stop": "arrêté", "restart": "redémarré"}
    return {"ok": True, "action": action, "message": f"Serveur Minecraft {server.label} {labels[action]}."}


@router.post("/console")
async def minecraft_console(
    payload: ConsoleRequest,
    request: Request,
    auth: AuthContext = Depends(require_permission("minecraft.console")),
    db: Session = Depends(get_db),
):
    command = payload.command.strip()
    server = registry.resolve(payload.server_id)
    target_unit = server.unit or settings.minecraft_unit
    try:
        output = await execute_console(command, payload.server_id)
    except MinecraftError as exc:
        write_audit(
            db, "minecraft.console", user=auth.user, target=target_unit,
            detail={"command": command[:200], "ok": False, "server": server.id}, ip_address=client_ip(request), success=False,
        )
        raise HTTPException(status_code=400, detail=redact_secrets(str(exc)))
    write_audit(
        db, "minecraft.console", user=auth.user, target=target_unit,
        detail={"command": command[:200], "ok": True, "server": server.id}, ip_address=client_ip(request),
    )
    return {"ok": True, "command": command, "output": redact_secrets(output)}


def settings_unit() -> str:
    return get_settings().minecraft_unit


# --------------------------------------------------------------------------- fichiers
@router.get("/files")
async def mc_files(
    path: str | None = Query(default=None),
    show_hidden: bool = Query(default=True),
    server_id: str | None = Query(default=None),
    auth: AuthContext = Depends(require_permission("minecraft.files.view")),
):
    settings = get_settings()
    server = registry.resolve(server_id)
    mc_dir = Path(server.directory)
    manager = _mc_manager(server_id)
    target = path or str(mc_dir)
    try:
        listing = await asyncio.to_thread(manager.list_dir, target, show_hidden=show_hidden)
    except FileError as exc:
        raise _http_error(exc)
    listing["directory"] = str(mc_dir)
    for entry in listing["entries"]:
        try:
            entry["relative"] = str(Path(entry["path"]).relative_to(mc_dir))
        except ValueError:
            entry["relative"] = entry["name"]
    return listing


@router.get("/files/stat")
async def mc_file_stat(path: str = Query(...), server_id: str | None = Query(default=None), auth: AuthContext = Depends(require_permission("minecraft.files.view"))):
    manager = _mc_manager(server_id)
    try:
        return await asyncio.to_thread(manager.stat_path, path)
    except FileError as exc:
        raise _http_error(exc)


@router.get("/files/read")
async def mc_file_read(path: str = Query(...), server_id: str | None = Query(default=None), auth: AuthContext = Depends(require_permission("minecraft.files.view"))):
    manager = _mc_manager(server_id)
    try:
        info = await asyncio.to_thread(manager.read_text, path)
    except FileError as exc:
        raise _http_error(exc)
    if Path(info["path"]).name == "server.properties":
        info["content"] = mask_server_properties(info["content"])
        info["masked"] = True
    else:
        info["masked"] = False
    return info


@router.put("/files/write")
async def mc_file_write(
    payload: WriteFileRequest,
    request: Request,
    auth: AuthContext = Depends(require_permission("minecraft.files.manage")),
    db: Session = Depends(get_db),
):
    manager = _mc_manager(payload.server_id)
    content = payload.content
    target_name = Path(payload.path).name
    if target_name == "server.properties":
        content = unmask_server_properties(content, payload.server_id)
    try:
        result = await asyncio.to_thread(
            manager.write_text, payload.path, content, backup_callback=snapshot_callback("minecraft-edit")
        )
    except FileError as exc:
        raise _http_error(exc)
    write_audit(
        db, "minecraft.file.write", user=auth.user, target=payload.path,
        detail={"size": result.get("size")}, ip_address=client_ip(request),
    )
    return {"ok": True, **result}


@router.post("/files/mkdir", status_code=201)
async def mc_file_mkdir(
    payload: MkdirRequest,
    request: Request,
    auth: AuthContext = Depends(require_permission("minecraft.files.manage")),
    db: Session = Depends(get_db),
):
    manager = _mc_manager(payload.server_id)
    try:
        entry = await asyncio.to_thread(manager.create_dir, payload.path)
    except FileError as exc:
        raise _http_error(exc)
    write_audit(db, "minecraft.file.mkdir", user=auth.user, target=payload.path, ip_address=client_ip(request))
    return {"ok": True, "entry": entry}


@router.post("/files/upload", status_code=201)
async def mc_file_upload(
    request: Request,
    path: str = Query(..., description="Dossier de destination"),
    file: UploadFile = File(...),
    server_id: str | None = Query(default=None),
    auth: AuthContext = Depends(require_permission("minecraft.files.manage")),
    db: Session = Depends(get_db),
):
    manager = _mc_manager(server_id)
    try:
        entry = await asyncio.to_thread(
            manager.save_upload, path, file.filename or "fichier", file.file, backup_callback=snapshot_callback("minecraft-upload")
        )
    except FileError as exc:
        raise _http_error(exc)
    finally:
        await file.close()
    write_audit(
        db, "minecraft.file.upload", user=auth.user, target=entry["path"],
        detail={"size": entry.get("size")}, ip_address=client_ip(request),
    )
    return {"ok": True, "entry": entry}


@router.delete("/files")
async def mc_file_delete(
    request: Request,
    path: str = Query(...),
    server_id: str | None = Query(default=None),
    auth: AuthContext = Depends(require_permission("minecraft.files.manage")),
    db: Session = Depends(get_db),
):
    manager = _mc_manager(server_id)
    try:
        await asyncio.to_thread(manager.delete, path, backup_callback=snapshot_callback("minecraft-delete"))
    except FileError as exc:
        raise _http_error(exc)
    write_audit(db, "minecraft.file.delete", user=auth.user, target=path, ip_address=client_ip(request))
    return {"ok": True, "message": "Élément supprimé (une copie de sécurité a été créée)."}


@router.get("/files/download")
async def mc_file_download(
    request: Request,
    path: str = Query(...),
    server_id: str | None = Query(default=None),
    auth: AuthContext = Depends(require_permission("minecraft.files.view")),
    db: Session = Depends(get_db),
):
    manager = _mc_manager(server_id)
    try:
        real, name = manager.download_path(path)
    except FileError as exc:
        raise _http_error(exc)
    write_audit(db, "minecraft.file.download", user=auth.user, target=path, ip_address=client_ip(request))
    return FileResponse(real, filename=name, media_type="application/octet-stream")


@router.get("/files/search")
async def mc_file_search(
    q: str = Query(..., min_length=1, max_length=100),
    path: str | None = Query(default=None),
    server_id: str | None = Query(default=None),
    auth: AuthContext = Depends(require_permission("minecraft.files.view")),
):
    from app.minecraft import registry as _reg
    server = _reg.resolve(server_id)
    mc_dir = Path(server.directory)
    manager = _mc_manager(server_id)
    try:
        listing = await asyncio.to_thread(
            manager.list_dir, path or str(mc_dir), show_hidden=True, search=q
        )
    except FileError as exc:
        raise _http_error(exc)
    for entry in listing["entries"]:
        try:
            entry["relative"] = str(Path(entry["path"]).relative_to(mc_dir))
        except ValueError:
            entry["relative"] = entry["name"]
    return listing
