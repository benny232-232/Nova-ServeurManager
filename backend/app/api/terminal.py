"""API du terminal Linux (sessions PTY)."""
from __future__ import annotations

from fastapi import APIRouter, Depends, HTTPException, Request
from pydantic import BaseModel, Field

from app.core.config import get_settings
from app.core.deps import require_permission
from app.core.permissions import permissions_for
from app.core.security import AuthContext, client_ip, write_audit
from app.database.base import get_db
from app.terminal.manager import TerminalError, terminal_manager
from sqlalchemy.orm import Session

router = APIRouter(prefix="/api/terminal", tags=["terminal"])


class TerminalCreateRequest(BaseModel):
    shell: str | None = Field(default=None, max_length=64)
    cols: int = Field(default=120, ge=20, le=500)
    rows: int = Field(default=30, ge=5, le=300)


@router.get("/shells")
async def list_shells(auth: AuthContext = Depends(require_permission("terminal.view"))):
    settings = get_settings()
    shells = terminal_manager.available_shells()
    return {
        "enabled": settings.terminal_enabled,
        "shells": shells,
        "default_shell": settings.terminal_default_shell,
        "can_use": "terminal.use" in permissions_for(auth.user.role),
    }


@router.get("/sessions")
async def list_sessions(auth: AuthContext = Depends(require_permission("terminal.view"))):
    return {"sessions": terminal_manager.list_sessions(user_id=auth.user.id)}


@router.post("/sessions", status_code=201)
async def create_session(
    payload: TerminalCreateRequest,
    request: Request,
    auth: AuthContext = Depends(require_permission("terminal.use")),
    db: Session = Depends(get_db),
):
    try:
        session = await terminal_manager.create_session(
            auth.user.id, auth.user.username, shell=payload.shell, cols=payload.cols, rows=payload.rows
        )
    except TerminalError as exc:
        raise HTTPException(status_code=400, detail=str(exc))
    write_audit(
        db, "terminal.session.create", user=auth.user, target=session.id[:8],
        detail={"shell": session.shell}, ip_address=client_ip(request),
    )
    return session.meta()


@router.delete("/sessions/{session_id}")
async def close_session(
    session_id: str,
    request: Request,
    auth: AuthContext = Depends(require_permission("terminal.use")),
    db: Session = Depends(get_db),
):
    session = terminal_manager.get_session(session_id)
    if session is None:
        raise HTTPException(status_code=404, detail="Session introuvable ou déjà terminée.")
    if session.user_id != auth.user.id and auth.user.role != "admin":
        raise HTTPException(status_code=403, detail="Cette session appartient à un autre utilisateur.")
    ok = await terminal_manager.close_session(session_id, user_id=session.user_id if auth.user.role != "admin" else None)
    if not ok:
        raise HTTPException(status_code=404, detail="Session introuvable.")
    write_audit(db, "terminal.session.close", user=auth.user, target=session_id[:8], ip_address=client_ip(request))
    return {"ok": True}
