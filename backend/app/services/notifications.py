"""Centre de notifications : stockage SQLite + diffusion WebSocket."""
from __future__ import annotations

import asyncio
import json
import time
from datetime import datetime, timezone
from typing import Any

from sqlalchemy import delete, func, select, update
from sqlalchemy.orm import Session

from app.core.config import get_settings
from app.database.models import Notification
from app.services import systemd
from app.services.hub import hub


class NotificationError(Exception):
    pass


def _iso(dt: datetime | None) -> str | None:
    if dt is None:
        return None
    if dt.tzinfo is None:
        dt = dt.replace(tzinfo=timezone.utc)
    return dt.isoformat()


def serialize(n: Notification) -> dict[str, Any]:
    data = None
    try:
        data = json.loads(n.data) if n.data else None
    except (ValueError, TypeError):
        data = None
    return {
        "id": n.id,
        "created_at": _iso(n.created_at),
        "kind": n.kind,
        "severity": n.severity,
        "title": n.title,
        "message": n.message,
        "data": data,
        "read": n.read_at is not None,
        "read_at": _iso(n.read_at),
    }


async def create_notification(
    db: Session,
    *,
    kind: str,
    severity: str,
    title: str,
    message: str = "",
    data: dict[str, Any] | None = None,
    broadcast: bool = True,
) -> dict[str, Any]:
    notification = Notification(
        created_at=datetime.now(timezone.utc),
        kind=kind,
        severity=severity if severity in ("info", "success", "warning", "critical") else "info",
        title=title[:200],
        message=message[:4000],
        data=json.dumps(data, ensure_ascii=False, default=str) if data else None,
    )
    db.add(notification)
    db.commit()
    db.refresh(notification)
    payload = serialize(notification)
    if broadcast:
        try:
            await hub.broadcast({"type": "notification", "data": payload})
        except Exception:
            pass
    return payload


def unread_count(db: Session) -> int:
    return int(db.scalar(select(func.count()).select_from(Notification).where(Notification.read_at.is_(None))) or 0)


def list_notifications(db: Session, *, unread_only: bool = False, limit: int = 100) -> dict[str, Any]:
    limit = max(1, min(int(limit), 300))
    stmt = select(Notification).order_by(Notification.created_at.desc(), Notification.id.desc()).limit(limit)
    if unread_only:
        stmt = stmt.where(Notification.read_at.is_(None))
    rows = db.scalars(stmt).all()
    return {"notifications": [serialize(n) for n in rows], "unread_count": unread_count(db)}


async def mark_read(db: Session, notification_id: int) -> dict[str, Any]:
    n = db.get(Notification, notification_id)
    if n is None:
        raise NotificationError("Notification introuvable.")
    if n.read_at is None:
        n.read_at = datetime.now(timezone.utc)
        db.commit()
        db.refresh(n)
    return serialize(n)


def mark_all_read(db: Session) -> int:
    result = db.execute(
        update(Notification).where(Notification.read_at.is_(None)).values(read_at=datetime.now(timezone.utc))
    )
    db.commit()
    return int(result.rowcount or 0)


def delete_notification(db: Session, notification_id: int) -> bool:
    n = db.get(Notification, notification_id)
    if n is None:
        return False
    db.delete(n)
    db.commit()
    return True


def clear_notifications(db: Session) -> int:
    result = db.execute(delete(Notification))
    db.commit()
    return int(result.rowcount or 0)


class NotificationMonitor:
    """Surveille les services gérés et les seuils ressources pour émettre des alertes."""

    def __init__(self, monitoring: Any = None) -> None:
        self.monitoring = monitoring
        self._task: asyncio.Task | None = None
        self._stop = asyncio.Event()
        self.last_states: dict[str, str] = {}
        self.cooldowns: dict[str, float] = {}

    async def start(self) -> None:
        self._stop = asyncio.Event()
        self._task = asyncio.create_task(self._loop(), name="nova-notifications")

    async def stop(self) -> None:
        self._stop.set()
        if self._task:
            self._task.cancel()
            try:
                await self._task
            except (asyncio.CancelledError, Exception):
                pass
            self._task = None

    async def _loop(self) -> None:
        while not self._stop.is_set():
            try:
                await self.check_once()
            except asyncio.CancelledError:
                raise
            except Exception:
                pass
            interval = max(5.0, get_settings().monitor_interval_seconds)
            try:
                await asyncio.wait_for(self._stop.wait(), timeout=interval)
            except asyncio.TimeoutError:
                continue

    def _app_info(self, unit: str) -> tuple[str, str]:
        settings = get_settings()
        if unit == settings.minecraft_unit:
            return "minecraft", f"Serveur Minecraft {settings.minecraft_label}"
        if unit == settings.discord_unit:
            return "discord", "Bot Discord"
        if unit == settings.playit_unit:
            return "playit", "Playit"
        return "service", unit

    async def check_once(self) -> None:
        from app.database.base import get_session_factory

        settings = get_settings()
        # Pendant une maintenance planifiée, on suit les états mais on n'alerte pas.
        from app.services.maintenance import is_active as maintenance_active

        paused = maintenance_active()
        try:
            units = await systemd.get_many(settings.managed_units)
        except Exception:
            units = {}
        factory = get_session_factory()
        db = factory()
        try:
            for unit in settings.managed_units:
                info = units.get(unit)
                if not info or info.get("active_state") in (None, "unknown"):
                    continue
                state = "active" if info.get("active") else ("failed" if info.get("failed") else "inactive")
                previous = self.last_states.get(unit)
                self.last_states[unit] = state
                if paused:
                    continue
                if previous is None or previous == state:
                    continue
                app_key, label = self._app_info(unit)
                if state == "active":
                    await create_notification(
                        db, kind=f"{app_key}.started", severity="success",
                        title=f"{label} démarré", message=f"Le service {unit} est actif.",
                        data={"unit": unit, "state": state},
                    )
                elif state == "failed":
                    await create_notification(
                        db, kind=f"{app_key}.stopped", severity="warning",
                        title=f"{label} arrêté", message=f"Le service {unit} s'est arrêté en échec.",
                        data={"unit": unit, "state": state},
                    )
                    await create_notification(
                        db, kind="service.failed", severity="critical",
                        title="Service en échec", message=f"Le service {unit} est en état d'échec (failed).",
                        data={"unit": unit, "state": state},
                    )
                else:
                    await create_notification(
                        db, kind=f"{app_key}.stopped", severity="warning",
                        title=f"{label} arrêté", message=f"Le service {unit} n'est plus actif.",
                        data={"unit": unit, "state": state},
                    )
            if not paused:
                await self._check_thresholds(db, settings)
        finally:
            db.close()

    def _cooldown_ok(self, kind: str, cooldown: float) -> bool:
        now = time.monotonic()
        # Aucun envoi précédent : la première alerte part toujours, même si
        # l'horloge monotone est plus jeune que le délai anti-doublon.
        last = self.cooldowns.get(kind)
        if last is not None and now - last < cooldown:
            return False
        self.cooldowns[kind] = now
        return True

    async def _check_thresholds(self, db: Session, settings: Any) -> None:
        if self.monitoring is None or self.monitoring.latest is None:
            return
        metrics = self.monitoring.latest
        cooldown = float(settings.alert_cooldown_seconds)
        ram = float(metrics.get("ram", {}).get("percent", 0.0))
        if ram >= settings.threshold_ram_percent and self._cooldown_ok("ram.high", cooldown):
            await create_notification(
                db, kind="ram.high", severity="warning",
                title="Utilisation mémoire élevée",
                message=f"La RAM est utilisée à {ram:.1f} % (seuil {settings.threshold_ram_percent:.0f} %).",
                data={"percent": ram},
            )
        disk = float(metrics.get("disk", {}).get("percent", 0.0))
        if disk >= settings.threshold_disk_percent and self._cooldown_ok("disk.low", cooldown):
            await create_notification(
                db, kind="disk.low", severity="warning",
                title="Espace disque faible",
                message=f"Le disque principal est utilisé à {disk:.1f} % (seuil {settings.threshold_disk_percent:.0f} %).",
                data={"percent": disk},
            )
        temp = metrics.get("cpu", {}).get("temperature")
        if temp is not None and float(temp) >= 90.0 and self._cooldown_ok("cpu.temperature", cooldown):
            await create_notification(
                db, kind="system.error", severity="warning",
                title="Température CPU élevée",
                message=f"La température du processeur atteint {temp:.0f} °C.",
                data={"temperature": temp},
            )
