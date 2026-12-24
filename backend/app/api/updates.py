"""Page mises à jour Fedora : état DNF, historique, recherche, tâches de mise à jour."""
from __future__ import annotations

from fastapi import APIRouter, Depends, HTTPException, Query, Request
from pydantic import BaseModel
from sqlalchemy.orm import Session

from app.core.deps import require_permission
from app.core.security import AuthContext, client_ip, write_audit
from app.database.base import get_db
from app.services import updates as updates_service
from app.services.tasks import TaskConflict, task_manager

router = APIRouter(prefix="/api/updates", tags=["updates"])


class AutoremoveRequest(BaseModel):
    confirm: bool = False


@router.get("/status")
async def status(
    refresh: bool = Query(default=False),
    auth: AuthContext = Depends(require_permission("updates.view")),
):
    return await updates_service.get_status(force=refresh)


@router.post("/check")
async def check(auth: AuthContext = Depends(require_permission("updates.view"))):
    updates_service.invalidate_cache()
    return await updates_service.get_status(force=True)


@router.get("/history")
async def history(
    refresh: bool = Query(default=False),
    auth: AuthContext = Depends(require_permission("updates.view")),
):
    return await updates_service.get_history(force=refresh)


@router.get("/search")
async def search(
    q: str = Query(..., min_length=1, max_length=64),
    auth: AuthContext = Depends(require_permission("updates.view")),
):
    try:
        return await updates_service.search_packages(q)
    except updates_service.UpdatesError as exc:
        raise HTTPException(status_code=exc.status_code, detail=exc.message)


@router.post("/upgrade")
async def upgrade(
    request: Request,
    auth: AuthContext = Depends(require_permission("updates.manage")),
    db: Session = Depends(get_db),
):
    try:
        task = await task_manager.start_package_task("upgrade", created_by=auth.user.username)
    except TaskConflict as exc:
        raise HTTPException(status_code=409, detail=str(exc))
    updates_service.invalidate_cache()
    write_audit(db, "updates.upgrade.start", user=auth.user, target="dnf upgrade", detail={"task_id": task.id}, ip_address=client_ip(request))
    return {"task": task.meta()}


@router.post("/autoremove")
async def autoremove(
    payload: AutoremoveRequest,
    request: Request,
    auth: AuthContext = Depends(require_permission("updates.manage")),
    db: Session = Depends(get_db),
):
    if not payload.confirm:
        raise HTTPException(status_code=400, detail="Confirmation requise pour supprimer les paquets inutilisés.")
    try:
        task = await task_manager.start_package_task("autoremove", created_by=auth.user.username)
    except TaskConflict as exc:
        raise HTTPException(status_code=409, detail=str(exc))
    write_audit(db, "updates.autoremove.start", user=auth.user, target="dnf autoremove", detail={"task_id": task.id}, ip_address=client_ip(request))
    return {"task": task.meta()}


@router.get("/tasks")
async def list_tasks(auth: AuthContext = Depends(require_permission("updates.view"))):
    return {"tasks": task_manager.list(), "busy": task_manager.busy}


@router.get("/tasks/{task_id}")
async def get_task(task_id: str, auth: AuthContext = Depends(require_permission("updates.view"))):
    task = task_manager.get(task_id)
    if task is None:
        raise HTTPException(status_code=404, detail="Tâche introuvable.")
    return task.detail()
