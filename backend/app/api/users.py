"""Gestion des comptes utilisateurs et journal d'audit (administrateurs)."""
from __future__ import annotations

import re
from datetime import datetime, timezone

from fastapi import APIRouter, Depends, HTTPException, Query, Request
from pydantic import BaseModel, Field
from sqlalchemy import func, select
from sqlalchemy.orm import Session

from app.core.deps import require_permission
from app.core.permissions import ROLES, permissions_for
from app.core.security import AuthContext, client_ip, revoke_all_user_sessions, utcnow, write_audit
from app.database.base import get_db
from app.database.models import AuditLog, User, UserSession
from app.security.passwords import hash_password, validate_password_strength

router = APIRouter(prefix="/api", tags=["users", "audit"])
USERNAME_RE = re.compile(r"^[A-Za-z0-9_.-]{3,32}$")


class UserCreateRequest(BaseModel):
    username: str = Field(min_length=3, max_length=32)
    password: str = Field(min_length=1, max_length=256)
    role: str = "viewer"


class UserUpdateRequest(BaseModel):
    role: str | None = None
    is_active: bool | None = None
    password: str | None = Field(default=None, max_length=256)


def _iso(dt: datetime | None):
    if dt is None:
        return None
    if dt.tzinfo is None:
        dt = dt.replace(tzinfo=timezone.utc)
    return dt.isoformat()


def _public(user: User) -> dict:
    return {
        "id": user.id,
        "username": user.username,
        "role": user.role,
        "is_active": user.is_active,
        "permissions": sorted(permissions_for(user.role)),
        "created_at": _iso(user.created_at),
        "last_login_at": _iso(user.last_login_at),
    }


def _active_admin_count(db: Session, exclude_id: int | None = None) -> int:
    stmt = select(func.count()).select_from(User).where(User.role == "admin", User.is_active.is_(True))
    if exclude_id is not None:
        stmt = stmt.where(User.id != exclude_id)
    return int(db.scalar(stmt) or 0)


@router.get("/users")
async def list_users(auth: AuthContext = Depends(require_permission("users.manage")), db: Session = Depends(get_db)):
    users = db.scalars(select(User).order_by(User.username.asc())).all()
    return {"users": [_public(u) for u in users]}


@router.post("/users", status_code=201)
async def create_user(
    payload: UserCreateRequest,
    request: Request,
    auth: AuthContext = Depends(require_permission("users.manage")),
    db: Session = Depends(get_db),
):
    username = payload.username.strip()
    if not USERNAME_RE.match(username):
        raise HTTPException(status_code=400, detail="Nom d'utilisateur invalide (3 à 32 caractères : lettres, chiffres, . _ -).")
    if payload.role not in ROLES:
        raise HTTPException(status_code=400, detail="Rôle invalide.")
    if db.scalar(select(User).where(User.username == username)):
        raise HTTPException(status_code=409, detail="Ce nom d'utilisateur existe déjà.")
    issues = validate_password_strength(payload.password, username)
    if issues:
        raise HTTPException(status_code=400, detail=" ".join(issues))
    user = User(username=username, password_hash=hash_password(payload.password), role=payload.role, is_active=True)
    db.add(user)
    db.commit()
    db.refresh(user)
    write_audit(db, "users.create", user=auth.user, target=username, detail={"role": payload.role}, ip_address=client_ip(request))
    return {"user": _public(user)}


@router.patch("/users/{user_id}")
async def update_user(
    user_id: int,
    payload: UserUpdateRequest,
    request: Request,
    auth: AuthContext = Depends(require_permission("users.manage")),
    db: Session = Depends(get_db),
):
    user = db.get(User, user_id)
    if user is None:
        raise HTTPException(status_code=404, detail="Utilisateur introuvable.")
    changes: dict = {}
    if payload.role is not None and payload.role != user.role:
        if payload.role not in ROLES:
            raise HTTPException(status_code=400, detail="Rôle invalide.")
        if user.role == "admin" and payload.role != "admin" and _active_admin_count(db, exclude_id=user.id) == 0:
            raise HTTPException(status_code=400, detail="Impossible de retirer le dernier administrateur actif.")
        user.role = payload.role
        changes["role"] = payload.role
    if payload.is_active is not None and payload.is_active != user.is_active:
        if not payload.is_active and user.id == auth.user.id:
            raise HTTPException(status_code=400, detail="Vous ne pouvez pas désactiver votre propre compte.")
        if not payload.is_active and user.role == "admin" and _active_admin_count(db, exclude_id=user.id) == 0:
            raise HTTPException(status_code=400, detail="Impossible de désactiver le dernier administrateur actif.")
        user.is_active = payload.is_active
        changes["is_active"] = payload.is_active
        if not payload.is_active:
            revoke_all_user_sessions(db, user.id)
    if payload.password is not None:
        issues = validate_password_strength(payload.password, user.username)
        if issues:
            raise HTTPException(status_code=400, detail=" ".join(issues))
        user.password_hash = hash_password(payload.password)
        changes["password"] = "modifié"
        if user.id != auth.user.id:
            revoke_all_user_sessions(db, user.id)
    user.updated_at = utcnow()
    db.commit()
    db.refresh(user)
    write_audit(db, "users.update", user=auth.user, target=user.username, detail=changes, ip_address=client_ip(request))
    return {"user": _public(user)}


@router.delete("/users/{user_id}")
async def delete_user(
    user_id: int,
    request: Request,
    auth: AuthContext = Depends(require_permission("users.manage")),
    db: Session = Depends(get_db),
):
    user = db.get(User, user_id)
    if user is None:
        raise HTTPException(status_code=404, detail="Utilisateur introuvable.")
    if user.id == auth.user.id:
        raise HTTPException(status_code=400, detail="Vous ne pouvez pas supprimer votre propre compte.")
    if user.role == "admin" and user.is_active and _active_admin_count(db, exclude_id=user.id) == 0:
        raise HTTPException(status_code=400, detail="Impossible de supprimer le dernier administrateur actif.")
    username = user.username
    db.delete(user)
    db.commit()
    write_audit(db, "users.delete", user=auth.user, target=username, ip_address=client_ip(request))
    return {"ok": True}


@router.get("/audit")
async def list_audit(
    limit: int = Query(default=100, ge=1, le=500),
    offset: int = Query(default=0, ge=0),
    action: str | None = Query(default=None, max_length=64),
    auth: AuthContext = Depends(require_permission("audit.view")),
    db: Session = Depends(get_db),
):
    stmt = select(AuditLog).order_by(AuditLog.created_at.desc(), AuditLog.id.desc()).limit(limit).offset(offset)
    if action:
        stmt = stmt.where(AuditLog.action == action)
    rows = db.scalars(stmt).all()
    total = int(db.scalar(select(func.count()).select_from(AuditLog)) or 0)
    return {
        "total": total,
        "entries": [
            {
                "id": r.id,
                "created_at": _iso(r.created_at),
                "username": r.username,
                "action": r.action,
                "target": r.target,
                "detail": r.detail,
                "ip_address": r.ip_address,
                "success": r.success,
            }
            for r in rows
        ],
    }
