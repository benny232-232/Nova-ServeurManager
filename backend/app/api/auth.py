"""Authentification : connexion, sessions, mot de passe."""
from __future__ import annotations

from datetime import datetime, timezone

from fastapi import APIRouter, Depends, HTTPException, Request, Response, status
from pydantic import BaseModel, Field
from sqlalchemy import select
from sqlalchemy.orm import Session

from app.core.config import get_settings
from app.core.deps import get_current_auth
from app.core.permissions import permissions_for
from app.core.rate_limit import login_limiter
from app.core.security import (
    AuthContext,
    clear_auth_cookies,
    client_ip,
    constant_time_equals,
    create_session,
    origin_is_allowed,
    request_origin,
    revoke_all_user_sessions,
    revoke_session,
    set_auth_cookies,
    utcnow,
    write_audit,
)
from app.database.base import get_db
from app.database.models import User, UserSession
from app.security.passwords import hash_password, needs_rehash, validate_password_strength, verify_password

router = APIRouter(prefix="/api/auth", tags=["auth"])

# Hachage factice pour égaliser le temps de réponse quand l'utilisateur n'existe pas.
_DUMMY_HASH = hash_password("nova-dummy-password-for-timing-only")


class LoginRequest(BaseModel):
    username: str = Field(min_length=1, max_length=64)
    password: str = Field(min_length=1, max_length=256)


class PasswordChangeRequest(BaseModel):
    current_password: str = Field(min_length=1, max_length=256)
    new_password: str = Field(min_length=1, max_length=256)


def _user_public(user: User) -> dict:
    return {
        "id": user.id,
        "username": user.username,
        "role": user.role,
        "is_active": user.is_active,
        "permissions": sorted(permissions_for(user.role)),
        "last_login_at": user.last_login_at.isoformat() if user.last_login_at else None,
        "created_at": user.created_at.isoformat() if user.created_at else None,
    }


def _iso(dt: datetime | None) -> str | None:
    if dt is None:
        return None
    if dt.tzinfo is None:
        dt = dt.replace(tzinfo=timezone.utc)
    return dt.isoformat()


@router.post("/login")
async def login(payload: LoginRequest, request: Request, response: Response, db: Session = Depends(get_db)):
    settings = get_settings()
    if not origin_is_allowed(request_origin(request), request.headers.get("host"), settings.cors_origins):
        raise HTTPException(status_code=403, detail="Origine non autorisée.")
    username = payload.username.strip()
    ip = client_ip(request)
    key = f"{ip or 'unknown'}|{username.lower()}"
    retry = login_limiter.retry_after(key, settings.login_window_seconds)
    if retry > 0:
        write_audit(db, "auth.login", username=username, ip_address=ip, success=False, detail="Trop de tentatives")
        raise HTTPException(
            status_code=status.HTTP_429_TOO_MANY_REQUESTS,
            detail=f"Trop de tentatives. Réessayez dans {retry} secondes.",
            headers={"Retry-After": str(retry)},
        )
    user = db.scalar(select(User).where(User.username == username))
    valid = False
    if user is not None:
        valid = verify_password(user.password_hash, payload.password)
    else:
        verify_password(_DUMMY_HASH, payload.password)
    if user is None or not valid or not user.is_active:
        lock = login_limiter.record_failure(
            key, settings.login_max_attempts, settings.login_window_seconds, settings.login_lockout_seconds
        )
        write_audit(db, "auth.login", user=user, username=username, ip_address=ip, success=False)
        detail = "Identifiants invalides."
        if lock:
            detail = f"Identifiants invalides. Compte temporairement bloqué pendant {lock} secondes."
            raise HTTPException(status_code=status.HTTP_429_TOO_MANY_REQUESTS, detail=detail, headers={"Retry-After": str(lock)})
        raise HTTPException(status_code=status.HTTP_401_UNAUTHORIZED, detail=detail)

    login_limiter.reset(key)
    if needs_rehash(user.password_hash):
        user.password_hash = hash_password(payload.password)
    user.last_login_at = utcnow()
    session, token = create_session(db, user, ip=ip, user_agent=request.headers.get("user-agent"))
    db.commit()
    db.refresh(session)
    set_auth_cookies(response, token, session.csrf_token)
    write_audit(db, "auth.login", user=user, ip_address=ip, success=True)
    return {"user": _user_public(user), "csrf_token": session.csrf_token}


@router.post("/logout")
async def logout(
    request: Request,
    response: Response,
    auth: AuthContext = Depends(get_current_auth),
    db: Session = Depends(get_db),
):
    revoke_session(db, auth.session)
    clear_auth_cookies(response)
    write_audit(db, "auth.logout", user=auth.user, ip_address=client_ip(request))
    return {"ok": True}


@router.get("/me")
async def me(auth: AuthContext = Depends(get_current_auth)):
    return {"user": _user_public(auth.user), "csrf_token": auth.session.csrf_token}


@router.post("/password")
async def change_password(
    payload: PasswordChangeRequest,
    request: Request,
    auth: AuthContext = Depends(get_current_auth),
    db: Session = Depends(get_db),
):
    ip = client_ip(request)
    user = db.get(User, auth.user.id)
    if user is None:
        raise HTTPException(status_code=401, detail="Utilisateur introuvable.")
    if not verify_password(user.password_hash, payload.current_password):
        write_audit(db, "auth.password.change", user=user, ip_address=ip, success=False)
        raise HTTPException(status_code=400, detail="Mot de passe actuel incorrect.")
    issues = validate_password_strength(payload.new_password, user.username)
    if issues:
        raise HTTPException(status_code=400, detail=" ".join(issues))
    if payload.new_password == payload.current_password:
        raise HTTPException(status_code=400, detail="Le nouveau mot de passe doit être différent de l'actuel.")
    user.password_hash = hash_password(payload.new_password)
    user.updated_at = utcnow()
    db.commit()
    revoked = revoke_all_user_sessions(db, user.id, except_session_id=auth.session.id)
    write_audit(db, "auth.password.change", user=user, ip_address=ip, detail={"revoked_sessions": revoked})
    return {"ok": True, "message": "Mot de passe modifié. Les autres sessions ont été déconnectées.", "revoked_sessions": revoked}


@router.get("/sessions")
async def list_own_sessions(auth: AuthContext = Depends(get_current_auth), db: Session = Depends(get_db)):
    now = utcnow()
    rows = db.scalars(
        select(UserSession)
        .where(UserSession.user_id == auth.user.id, UserSession.revoked_at.is_(None))
        .order_by(UserSession.created_at.desc())
    ).all()
    settings = get_settings()
    sessions = []
    for s in rows:
        expires = s.expires_at if s.expires_at.tzinfo else s.expires_at.replace(tzinfo=timezone.utc)
        last_seen = s.last_seen_at if s.last_seen_at.tzinfo else s.last_seen_at.replace(tzinfo=timezone.utc)
        if expires <= now:
            continue
        if (now - last_seen).total_seconds() > settings.session_idle_minutes * 60:
            continue
        sessions.append(
            {
                "id": s.id,
                "current": s.id == auth.session.id,
                "ip_address": s.ip_address,
                "user_agent": s.user_agent,
                "created_at": _iso(s.created_at),
                "last_seen_at": _iso(s.last_seen_at),
                "expires_at": _iso(s.expires_at),
            }
        )
    return {"sessions": sessions}


@router.delete("/sessions/{session_id}")
async def revoke_own_session(
    session_id: str,
    request: Request,
    response: Response,
    auth: AuthContext = Depends(get_current_auth),
    db: Session = Depends(get_db),
):
    session = db.get(UserSession, session_id)
    if session is None or session.user_id != auth.user.id or session.revoked_at is not None:
        raise HTTPException(status_code=404, detail="Session introuvable.")
    session.revoked_at = utcnow()
    db.commit()
    write_audit(db, "auth.session.revoke", user=auth.user, target=session_id[:8], ip_address=client_ip(request))
    if session.id == auth.session.id:
        clear_auth_cookies(response)
    return {"ok": True}
