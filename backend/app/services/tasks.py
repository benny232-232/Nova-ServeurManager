"""Tâches longues en arrière-plan (mises à jour DNF) avec progression en direct."""
from __future__ import annotations

import asyncio
import os
import time
import uuid
from dataclasses import dataclass, field
from datetime import datetime, timezone

from app.core.config import get_settings
from app.services import command_runner as cr
from app.services.hub import hub
from app.services.notifications import create_notification
from app.services.secrets_filter import redact_secrets


class TaskConflict(Exception):
    pass


def _iso_now() -> str:
    return datetime.now(timezone.utc).isoformat()


@dataclass
class TaskState:
    id: str
    kind: str
    title: str
    status: str = "running"
    lines: list[str] = field(default_factory=list)
    returncode: int | None = None
    created_at: str = field(default_factory=_iso_now)
    finished_at: str | None = None
    created_by: str | None = None
    error: str | None = None

    def meta(self) -> dict:
        return {
            "id": self.id,
            "kind": self.kind,
            "title": self.title,
            "status": self.status,
            "returncode": self.returncode,
            "created_at": self.created_at,
            "finished_at": self.finished_at,
            "created_by": self.created_by,
            "error": self.error,
            "line_count": len(self.lines),
        }

    def detail(self) -> dict:
        data = self.meta()
        data["lines"] = list(self.lines)
        return data


class TaskManager:
    def __init__(self) -> None:
        self.tasks: dict[str, TaskState] = {}
        self._lock = asyncio.Lock()

    @property
    def busy(self) -> bool:
        return self._lock.locked()

    def running_task(self) -> TaskState | None:
        for task in self.tasks.values():
            if task.status == "running":
                return task
        return None

    def get(self, task_id: str) -> TaskState | None:
        return self.tasks.get(task_id)

    def list(self) -> list[dict]:
        return [t.meta() for t in sorted(self.tasks.values(), key=lambda t: t.created_at, reverse=True)]

    def _trim(self) -> None:
        if len(self.tasks) > 40:
            finished = sorted(
                (t for t in self.tasks.values() if t.status != "running"), key=lambda t: t.created_at
            )
            for old in finished[: len(self.tasks) - 40]:
                self.tasks.pop(old.id, None)

    async def start_app_update_task(self, created_by: str | None = None) -> TaskState:
        if self._lock.locked():
            raise TaskConflict("Une opération est déjà en cours. Attendez sa fin.")
        task = TaskState(id=uuid.uuid4().hex, kind="app.update", title="Mise à jour de NOVA", created_by=created_by)
        self.tasks[task.id] = task
        self._trim()
        asyncio.create_task(self._run_app_update(task), name=f"task-app-update")
        return task

    async def _run_app_update(self, task: TaskState) -> None:
        async with self._lock:
            args = cr.helper_command("nova-update")
            await hub.broadcast({"type": "task", "data": task.meta()})
            proc: asyncio.subprocess.Process | None = None
            try:
                proc = await asyncio.create_subprocess_exec(
                    *args,
                    stdin=asyncio.subprocess.DEVNULL,
                    stdout=asyncio.subprocess.PIPE,
                    stderr=asyncio.subprocess.STDOUT,
                    env=cr._base_env(),
                )
                assert proc.stdout is not None
                while True:
                    raw = await proc.stdout.readline()
                    if not raw:
                        break
                    line = redact_secrets(raw.decode("utf-8", "replace").rstrip("\r\n"))
                    task.lines.append(line)
                    if len(task.lines) > 5000:
                        del task.lines[:1000]
                    await hub.broadcast({"type": "task", "data": task.meta()})
                task.returncode = await proc.wait()
                task.status = "success" if task.returncode == 0 else "failed"
                if task.status == "failed":
                    task.error = f"La mise à jour s'est terminée avec le code {task.returncode}."
            except FileNotFoundError as exc:
                task.status = "failed"
                task.returncode = 127
                task.error = f"Commande introuvable : {exc}"
            except Exception as exc:  # pragma: no cover
                task.status = "failed"
                task.returncode = 1
                task.error = str(exc)
            finally:
                task.finished_at = _iso_now()
                await hub.broadcast({"type": "task", "data": task.meta()})
                try:
                    from app.database.base import get_session_factory

                    db = get_session_factory()()
                    try:
                        await create_notification(
                            db,
                            kind="app_update.completed",
                            severity="success" if task.status == "success" else "critical",
                            title="Mise à jour de NOVA terminée" if task.status == "success" else "Mise à jour de NOVA en échec",
                            message=(
                                "La mise à jour de l'application s'est terminée avec succès. NOVA va redémarrer."
                                if task.status == "success"
                                else (task.error or "La mise à jour a échoué.")
                            ),
                            data={"task_id": task.id, "status": task.status},
                        )
                    finally:
                        db.close()
                except Exception:
                    pass

    async def start_package_task(self, action: str, created_by: str | None = None) -> TaskState:
        if action not in ("upgrade", "autoremove"):
            raise ValueError("Action DNF non autorisée.")
        if self._lock.locked():
            raise TaskConflict("Une opération DNF est déjà en cours. Attendez sa fin.")
        title = "Mise à jour des paquets Fedora" if action == "upgrade" else "Nettoyage des paquets (autoremove)"
        task = TaskState(id=uuid.uuid4().hex, kind=f"dnf.{action}", title=title, created_by=created_by)
        self.tasks[task.id] = task
        self._trim()
        asyncio.create_task(self._run(task, action), name=f"task-{action}")
        return task

    async def _run(self, task: TaskState, action: str) -> None:
        async with self._lock:
            settings = get_settings()
            args = cr.helper_command("nova-dnf", action)
            await hub.broadcast({"type": "task", "data": task.meta()})
            proc: asyncio.subprocess.Process | None = None
            try:
                proc = await asyncio.create_subprocess_exec(
                    *args,
                    stdin=asyncio.subprocess.DEVNULL,
                    stdout=asyncio.subprocess.PIPE,
                    stderr=asyncio.subprocess.STDOUT,
                    env=cr._base_env(),
                )
                assert proc.stdout is not None
                while True:
                    raw = await proc.stdout.readline()
                    if not raw:
                        break
                    line = redact_secrets(raw.decode("utf-8", "replace").rstrip("\r\n"))
                    task.lines.append(line)
                    if len(task.lines) > 5000:
                        del task.lines[:1000]
                    await hub.broadcast({"type": "task", "data": task.meta()})
                task.returncode = await proc.wait()
                task.status = "success" if task.returncode == 0 else "failed"
                if task.status == "failed":
                    task.error = f"La commande DNF s'est terminée avec le code {task.returncode}."
            except FileNotFoundError as exc:
                task.status = "failed"
                task.returncode = 127
                task.error = f"Commande introuvable : {exc}"
            except Exception as exc:  # pragma: no cover
                task.status = "failed"
                task.returncode = 1
                task.error = str(exc)
            finally:
                task.finished_at = _iso_now()
                await hub.broadcast({"type": "task", "data": task.meta()})
                try:
                    from app.database.base import get_session_factory

                    db = get_session_factory()()
                    try:
                        await create_notification(
                            db,
                            kind="update.completed",
                            severity="success" if task.status == "success" else "critical",
                            title=f"{task.title} terminée" if task.status == "success" else f"{task.title} en échec",
                            message=(
                                "L'opération DNF s'est terminée avec succès."
                                if task.status == "success"
                                else (task.error or "L'opération DNF a échoué.")
                            ),
                            data={"task_id": task.id, "status": task.status},
                        )
                    finally:
                        db.close()
                except Exception:
                    pass


task_manager = TaskManager()
