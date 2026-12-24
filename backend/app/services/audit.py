"""Journalisation d'audit des opérations administratives."""
from __future__ import annotations

import json
from datetime import datetime, timezone
from typing import Any

from sqlalchemy import select
from sqlalchemy.orm import Session

from app.database.models import AuditLog, User


def record(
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
                created_at=datetime.now(timezone.utc),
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
    except Exception:  # pragma: no cover
        db.rollback()


def list_entries(db: Session, limit: int = 100, offset: int = 0) -> list[AuditLog]:
    stmt = select(AuditLog).order_by(AuditLog.created_at.desc(), AuditLog.id.desc()).limit(limit).offset(offset)
    return list(db.scalars(stmt).all())
