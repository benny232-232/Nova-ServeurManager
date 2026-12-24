"""Sessions, cookies, audit et contrôles d'accès."""
from __future__ import annotations

import hashlib
import hmac
import json
import secrets
from dataclasses import dataclass
from datetime import datetime, timedelta, timezone
from typing import Any

from fastapi import Request, Response
from sqlalchemy import select
from sqlalchemy.orm import Session

from app.core.config import get_settings
from app.database.models import AuditLog, User, UserSession, utcnow

SESSION_COOKIE = "nova_session"
CSRF_COOKIE = "nova_csrf"
CSRF_HEADER = "X-CSRF-Token"


def utcnow() -> datetime:
    return datetime.now(timezone.utc)


def as_utc(value: datetime | None) -> datetime | None:
    """SQLite renvoie des dates naïves : on les considère comme UTC."""
    if value is None:
        return None
    if value.tzinfo is None:
        return value.replace(tzinfo=timezone.utc)
    return value.astimezone(timezone.utc)


def generate_token(nbytes: int = 32) -> str:
    return secrets.token_urlsafe(nbytes)


def hash_token(token: str) -> str:
    return hashlib.sha256(token.encode("utf-8")).hexdigest()


def constant_time_equals(a: str | None, b: str | None) -> bool:
    if not a or not b:
        return False
    return hmac.compare_digest(a.encode("utf-8"), b.encode("utf-8"))


def client_ip(request: Request | None) -> str | None:
    if request is None or request.client is None:
        return None
    return request.client.host


def request_origin(request: Request) -> str | None:
    origin = request.headers.get("origin")
    if origin:
        return origin.rstrip("/")
    referer = request.headers.get("referer")
    if referer:
        # schéma://hôte[:port]
        parts = referer.split("/")
        if len(parts) >= 3:
            return f"{parts[0]}//{parts[2]}".rstrip("/")
    return None


def origin_is_allowed(origin: str | None, host: str | None, allowed_origins: list[str]) -> bool:
    """Vérifie l'origine d'une requête (protection CSRF supplémentaire)."""
    if not origin:
        # Requête non-navigateur (curl, tests) : pas d'origine à vérifier.
        return True
    normalized = origin.rstrip("/")
    if normalized in {o.rstrip("/") for o in allowed_origins}:
        return True
    if host:
        proto = "https" if normalized.startswith("https://") else "http://"
        if normalized == f"{proto}{host}".rstrip("/"):
            return True
        # Derrière un proxy inverse (Tailscale, Nginx) l'en-tête Host peut différer.
        if normalized.split("://", 1)[-1] == host:
            return True
    return False


def request_is_https(request: Request) -> bool:
    return request.url.scheme == "https" or request.headers.get("x-forwarded-proto") == "https"


def set_auth_cookies(response: Response, token: str, csrf_token: str) -> None:
    settings = get_settings()
    max_age = settings.session_ttl_hours * 3600
    secure = settings.cookie_secure_effective
    response.set_cookie(
        SESSION_COOKIE,
        token,
        max_age=max_age,
        httponly=True,
        secure=secure,
        samesite="lax",
        path="/",
    )
    response.set_cookie(
        CSRF_COOKIE,
        csrf_token,
        max_age=max_age,
        httponly=False,
        secure=secure,
        samesite="lax",
        path="/",
    )


def clear_auth_cookies(response: Response) -> None:
    settings = get_settings()
    secure = settings.cookie_secure_effective
    for name, httponly in ((SESSION_COOKIE, True), (CSRF_COOKIE, False)):
        response.delete_cookie(name, path="/", secure=secure, httponly=httponly, samesite="lax")


@dataclass
class AuthContext:
    user: User
    session: UserSession
    via: str = "cookie"


def create_session(
    db: Session,
    user: User,
    *,
    ip: str | None = None,
    user_agent: str | None = None,
) -> tuple[UserSession, str]:
    """Crée une session et retourne (session, jeton brut). Le jeton n'est jamais stocké en clair."""
    settings = get_settings()
    token = generate_token(32)
    csrf_token = generate_token(24)
    now = utcnow()
    session = UserSession(
        user_id=user.id,
        token_hash=hash_token(token),
        csrf_token=csrf_token,
        ip_address=ip,
        user_agent=(user_agent or "")[:255] or None,
        created_at=now,
        last_seen_at=now,
        expires_at=now + timedelta(hours=settings.session_ttl_hours),
    )
    db.add(session)
    db.flush()
    return session, token


def resolve_session(db: Session, raw_token: str | None) -> AuthContext | None:
    if not raw_token:
        return None
    settings = get_settings()
    session = db.scalar(select(UserSession).where(UserSession.token_hash == hash_token(raw_token)))
    if session is None or session.revoked_at is not None:
        return None
    now = utcnow()
    expires = as_utc(session.expires_at)
    last_seen = as_utc(session.last_seen_at) or now
    if expires is None or expires <= now:
        return None
    if now - last_seen > timedelta(minutes=settings.session_idle_minutes):
        return None
    user = db.get(User, session.user_id)
    if user is None or not user.is_active:
        return None
    # Mise à jour paresseuse de last_seen (au plus une écriture par minute).
    if now - last_seen > timedelta(seconds=60):
        session.last_seen_at = now
        db.commit()
    return AuthContext(user=user, session=session)


def revoke_session(db: Session, session: UserSession) -> None:
    session.revoked_at = utcnow()
    db.commit()


def revoke_all_user_sessions(db: Session, user_id: int, except_session_id: str | None = None) -> int:
    sessions = db.scalars(
        select(UserSession).where(UserSession.user_id == user_id, UserSession.revoked_at.is_(None))
    ).all()
    count = 0
    for s in sessions:
        if except_session_id and s.id == except_session_id:
            continue
        s.revoked_at = utcnow()
        count += 1
    db.commit()
    return count


def write_audit(
    db: Session,
    action: str,
    *,
    user: User | None = None,
    user_id: int | None = None,
    username: str | None = None,
    target: str | None = None,
    detail: Any = None,
    ip_address: str | None = None,
    success: bool = True,
) -> None:
    try:
        if detail is not None and not isinstance(detail, str):
            detail = json.dumps(detail, ensure_ascii=False, default=str)
        db.add(
            AuditLog(
                user_id=user.id if user else user_id,
                username=user.username if user else username,
                action=action,
                target=target,
                detail=detail[:4000] if detail else None,
                ip_address=ip_address,
                success=success,
            )
        )
        db.commit()
    except Exception:  # pragma: no cover - l'audit ne doit jamais casser une requête
        db.rollback()


def audit_from_request(
    db: Session,
    action: str,
    request: Request | None = None,
    *,
    auth: AuthContext | None = None,
    target: str | None = None,
    detail: Any = None,
    success: bool = True,
    username: str | None = None,
) -> None:
    write_audit(
        db,
        action,
        user=auth.user if auth else None,
        username=auth.user.username if auth else username,
        target=target,
        detail=detail,
        ip_address=client_ip(request),
        success=success,
    )
