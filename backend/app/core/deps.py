"""Dépendances FastAPI : authentification, permissions, CSRF."""
from __future__ import annotations

from collections.abc import Callable

from fastapi import Depends, HTTPException, Request, status
from sqlalchemy.orm import Session

from app.core.permissions import has_permission
from app.core.security import AuthContext, SESSION_COOKIE, resolve_session
from app.database.base import get_db


def get_auth_optional(request: Request, db: Session = Depends(get_db)) -> AuthContext | None:
    ctx = resolve_session(db, request.cookies.get(SESSION_COOKIE))
    if ctx is not None:
        request.state.auth = ctx
    return ctx


def get_current_auth(auth: AuthContext | None = Depends(get_auth_optional)) -> AuthContext:
    if auth is None:
        raise HTTPException(
            status_code=status.HTTP_401_UNAUTHORIZED,
            detail="Authentification requise.",
            headers={"WWW-Authenticate": "Session"},
        )
    return auth


class require_permission:  # noqa: N801 - utilisable comme dépendance FastAPI
    """Fabrique de dépendance : exige une permission (rôle vérifié à chaque requête)."""

    def __init__(self, permission: str):
        self.permission = permission

    def __call__(self, auth: AuthContext = Depends(get_current_auth)) -> AuthContext:
        if not has_permission(auth.user.role, self.permission):
            raise HTTPException(
                status_code=status.HTTP_403_FORBIDDEN,
                detail=f"Permission refusée : {self.permission}.",
            )
        return auth


def require_any_permission(*permissions: str) -> Callable[..., AuthContext]:
    def _dep(auth: AuthContext = Depends(get_current_auth)) -> AuthContext:
        if not any(has_permission(auth.user.role, p) for p in permissions):
            raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="Permission refusée.")
        return auth

    return _dep


require_admin = require_permission("users.manage")
