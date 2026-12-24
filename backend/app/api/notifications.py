"""Centre de notifications."""
from __future__ import annotations

from fastapi import APIRouter, Depends, HTTPException, Query
from sqlalchemy.orm import Session

from app.core.deps import require_permission
from app.core.security import AuthContext
from app.database.base import get_db
from app.services import notifications as notif_service
from app.services.notifications import NotificationError

router = APIRouter(prefix="/api/notifications", tags=["notifications"])


@router.get("")
async def list_notifications(
    unread_only: bool = Query(default=False),
    limit: int = Query(default=100, ge=1, le=300),
    auth: AuthContext = Depends(require_permission("notifications.view")),
    db: Session = Depends(get_db),
):
    return notif_service.list_notifications(db, unread_only=unread_only, limit=limit)


@router.post("/read-all")
async def read_all(
    auth: AuthContext = Depends(require_permission("notifications.view")),
    db: Session = Depends(get_db),
):
    updated = notif_service.mark_all_read(db)
    return {"ok": True, "updated": updated}


@router.post("/{notification_id}/read")
async def read_one(
    notification_id: int,
    auth: AuthContext = Depends(require_permission("notifications.view")),
    db: Session = Depends(get_db),
):
    try:
        return await notif_service.mark_read(db, notification_id)
    except NotificationError as exc:
        raise HTTPException(status_code=404, detail=str(exc))


@router.delete("/{notification_id}")
async def delete_one(
    notification_id: int,
    auth: AuthContext = Depends(require_permission("notifications.manage")),
    db: Session = Depends(get_db),
):
    if not notif_service.delete_notification(db, notification_id):
        raise HTTPException(status_code=404, detail="Notification introuvable.")
    return {"ok": True}


@router.delete("")
async def clear_all(
    auth: AuthContext = Depends(require_permission("notifications.manage")),
    db: Session = Depends(get_db),
):
    return {"ok": True, "deleted": notif_service.clear_notifications(db)}
