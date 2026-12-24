"""Mise à jour de l'application NOVA depuis le dépôt git."""
from __future__ import annotations

from fastapi import APIRouter, Depends, HTTPException, Query, Request
from sqlalchemy.orm import Session

from app.core.deps import require_permission
from app.core.security import AuthContext, client_ip, write_audit
from app.database.base import get_db
from app.services import app_update as app_update_service
from app.services.tasks import TaskConflict, task_manager

router = APIRouter(prefix="/api/app-update", tags=["app-update"])


@router.get("/status")
async def status(auth: AuthContext = Depends(require_permission("updates.view"))):
    return await app_update_service.get_status()


@router.post("/update")
async def update(
    request: Request,
    auth: AuthContext = Depends(require_permission("updates.manage")),
    db: Session = Depends(get_db),
):
    try:
        task = await task_manager.start_app_update_task(created_by=auth.user.username)
    except TaskConflict as exc:
        raise HTTPException(status_code=409, detail=str(exc))
    write_audit(db, "app_update.start", user=auth.user, target="nova-update", detail={"task_id": task.id}, ip_address=client_ip(request))
    return {"task": task.meta()}


@router.get("/tasks")
async def list_tasks(
    kind: str | None = Query(default=None),
    auth: AuthContext = Depends(require_permission("updates.view")),
):
    tasks = task_manager.list()
    if kind:
        tasks = [t for t in tasks if t.get("kind") == kind or t.get("kind", "").startswith(kind)]
    return {"tasks": tasks, "busy": task_manager.busy}


@router.get("/tasks/{task_id}")
async def get_task(task_id: str, auth: AuthContext = Depends(require_permission("updates.view"))):
    task = task_manager.get(task_id)
    if task is None:
        raise HTTPException(status_code=404, detail="Tâche introuvable.")
    return task.detail()
