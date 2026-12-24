"""Sauvegardes et restaurations."""
from __future__ import annotations

from fastapi import APIRouter, Depends, HTTPException, Request
from fastapi.responses import FileResponse
from pydantic import BaseModel, Field
from sqlalchemy.orm import Session

from app.core.deps import require_permission
from app.core.security import AuthContext, client_ip, write_audit
from app.database.base import get_db
from app.services import backups as backups_service
from app.services.backups import BACKUP_KINDS, BackupError
from app.services.notifications import create_notification

router = APIRouter(prefix="/api/backups", tags=["backups"])


class BackupCreateRequest(BaseModel):
    kind: str
    name: str | None = Field(default=None, max_length=80)
    notes: str = Field(default="", max_length=500)
    paths: list[str] | None = None


class RestoreRequest(BaseModel):
    confirm: bool = False


@router.get("/kinds")
async def kinds(auth: AuthContext = Depends(require_permission("backups.view"))):
    return {"kinds": [{"kind": k, "label": v} for k, v in BACKUP_KINDS.items()]}


@router.get("")
async def list_backups(auth: AuthContext = Depends(require_permission("backups.view")), db: Session = Depends(get_db)):
    return {"backups": backups_service.list_backups(db), "kinds": [{"kind": k, "label": v} for k, v in BACKUP_KINDS.items()]}


@router.post("", status_code=201)
async def create_backup(
    payload: BackupCreateRequest,
    request: Request,
    auth: AuthContext = Depends(require_permission("backups.manage")),
    db: Session = Depends(get_db),
):
    try:
        record = await backups_service.create_backup(
            db, payload.kind, name=payload.name, created_by=auth.user.username, notes=payload.notes, paths=payload.paths
        )
    except BackupError as exc:
        write_audit(db, "backups.create", user=auth.user, target=payload.kind, detail={"ok": False, "error": exc.message}, ip_address=client_ip(request), success=False)
        await create_notification(
            db, kind="backup.failed", severity="critical", title="Sauvegarde en échec",
            message=f"La sauvegarde « {payload.name or payload.kind} » a échoué : {exc.message}",
        )
        raise HTTPException(status_code=exc.status_code, detail=exc.message)
    write_audit(db, "backups.create", user=auth.user, target=record["id"], detail={"kind": payload.kind, "size": record["size_bytes"]}, ip_address=client_ip(request))
    await create_notification(
        db, kind="backup.completed", severity="success", title="Sauvegarde terminée",
        message=f"La sauvegarde « {record['name']} » est terminée ({record['size_bytes']} octets).",
        data={"backup_id": record["id"]},
    )
    return record


@router.post("/{backup_id}/restore")
async def restore_backup(
    backup_id: str,
    payload: RestoreRequest,
    request: Request,
    auth: AuthContext = Depends(require_permission("backups.manage")),
    db: Session = Depends(get_db),
):
    if not payload.confirm:
        raise HTTPException(status_code=400, detail="Confirmation requise pour restaurer une sauvegarde.")
    try:
        result = await backups_service.restore_backup(db, backup_id, created_by=auth.user.username)
    except BackupError as exc:
        write_audit(db, "backups.restore", user=auth.user, target=backup_id, detail={"ok": False, "error": exc.message}, ip_address=client_ip(request), success=False)
        raise HTTPException(status_code=exc.status_code, detail=exc.message)
    write_audit(db, "backups.restore", user=auth.user, target=backup_id, detail=result, ip_address=client_ip(request))
    await create_notification(
        db, kind="backup.restored", severity="success", title="Restauration terminée",
        message=result.get("message", "Restauration terminée."), data={"backup_id": backup_id},
    )
    return result


@router.delete("/{backup_id}")
async def delete_backup(
    backup_id: str,
    request: Request,
    auth: AuthContext = Depends(require_permission("backups.manage")),
    db: Session = Depends(get_db),
):
    try:
        backups_service.delete_backup(db, backup_id)
    except BackupError as exc:
        raise HTTPException(status_code=exc.status_code, detail=exc.message)
    write_audit(db, "backups.delete", user=auth.user, target=backup_id, ip_address=client_ip(request))
    return {"ok": True}


@router.get("/{backup_id}/download")
async def download_backup(
    backup_id: str,
    request: Request,
    auth: AuthContext = Depends(require_permission("backups.manage")),
    db: Session = Depends(get_db),
):
    try:
        record = backups_service.get_backup(db, backup_id)
        path = backups_service.backup_file_path(record)
    except BackupError as exc:
        raise HTTPException(status_code=exc.status_code, detail=exc.message)
    write_audit(db, "backups.download", user=auth.user, target=backup_id, ip_address=client_ip(request))
    return FileResponse(path, filename=record.filename, media_type="application/gzip")
