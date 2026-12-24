"""Terminal IA : exécution contrôlée de scripts Python et pip dans l'environnement du projet.

- Aucun shell : découpage strict avec shlex, allowlist d'exécutables (python, python3, pip, pip3).
- Jamais root : le service tourne sous l'utilisateur "nova" (ou l'utilisateur de test).
- Environnement nettoyé (aucun secret NOVA_*), répertoire de travail = racine du projet.
- Limites de ressources : mémoire (RLIMIT_AS), temps CPU (RLIMIT_CPU), priorité (nice), threads BLAS.
- Sorties diffusées en direct (WebSocket + hub), horodatées, avec code de sortie et durée.
- Arrêt possible à tout moment (SIGTERM puis SIGKILL sur le groupe de processus).
"""
from __future__ import annotations

import asyncio
import os
import re
import shlex
import shutil
import signal
import sys
import time
import uuid
from dataclasses import dataclass, field
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

from app.ai.errors import AIError
from app.ai.paths import compact_ts, project_dir, utcnow_iso
from app.ai.projects import append_event
from app.core.config import get_settings

ALLOWED_PYTHON = {"python", "python3"}
ALLOWED_PIP = {"pip", "pip3"}
PIP_SUBCOMMANDS = {"install", "uninstall", "list", "show", "freeze", "check"}
PACKAGE_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._\-\[\]=<>,~!*+]{0,80}$")
FLAGS_WITH_VALUE = {"-W", "-X", "-m", "-c", "-Q"}
SHELL_OPERATORS = {"&&", "||", ";", "|", "&", ">", ">>", "<", "2>", "2>&1"}
OUTPUT_CAP = 400_000
ACTIVE_STATUSES = {"running"}
FINISHED_STATUSES = {"exited", "stopped", "error", "timeout"}


def _iso_now() -> str:
    return datetime.now(timezone.utc).isoformat()


@dataclass
class AIJob:
    id: str
    project_id: str
    kind: str
    command: str
    username: str | None
    user_id: int | None
    argv: list[str] = field(default_factory=list)
    steps: list[list[str]] = field(default_factory=list)
    status: str = "pending"
    pid: int | None = None
    exit_code: int | None = None
    error: str | None = None
    created_at: str = field(default_factory=_iso_now)
    started_at: str | None = None
    finished_at: str | None = None
    duration_seconds: float = 0.0
    output: str = ""
    truncated: bool = False
    venv_used: bool = False
    python_used: str | None = None
    stop_requested: bool = False
    timed_out: bool = False

    def summary(self, include_output: bool = False) -> dict[str, Any]:
        data: dict[str, Any] = {
            "id": self.id,
            "project_id": self.project_id,
            "kind": self.kind,
            "command": self.command,
            "status": self.status,
            "pid": self.pid,
            "exit_code": self.exit_code,
            "error": self.error,
            "created_at": self.created_at,
            "started_at": self.started_at,
            "finished_at": self.finished_at,
            "duration_seconds": round(self.duration_seconds, 3),
            "output_length": len(self.output),
            "truncated": self.truncated,
            "venv_used": self.venv_used,
            "python_used": self.python_used,
            "username": self.username,
        }
        if include_output:
            data["output"] = self.output
        return data


class AIProcessRunner:
    def __init__(self) -> None:
        self._jobs: dict[str, AIJob] = {}
        self._procs: dict[str, asyncio.subprocess.Process] = {}
        self._tasks: dict[str, asyncio.Task] = {}
        self._subscribers: dict[str, set[asyncio.Queue]] = {}
        self.loop: asyncio.AbstractEventLoop | None = None

    # ------------------------------------------------------------------ événements
    def subscribe(self, job_id: str) -> asyncio.Queue:
        queue: asyncio.Queue = asyncio.Queue(maxsize=500)
        self._subscribers.setdefault(job_id, set()).add(queue)
        return queue

    def unsubscribe(self, job_id: str, queue: asyncio.Queue) -> None:
        subs = self._subscribers.get(job_id)
        if subs:
            subs.discard(queue)
            if not subs:
                self._subscribers.pop(job_id, None)

    def _publish(self, job: AIJob, payload: dict[str, Any]) -> None:
        event = {"type": "ai.job", "data": {"job_id": job.id, "project_id": job.project_id, **payload}}
        for queue in list(self._subscribers.get(job.id, ())):
            try:
                queue.put_nowait(event)
            except asyncio.QueueFull:
                pass
        try:
            from app.services.hub import hub

            loop = self.loop or asyncio.get_running_loop()
            if loop.is_running():
                loop.create_task(hub.broadcast(event))
        except Exception:
            pass

    # ------------------------------------------------------------------ informations
    def active_count(self) -> int:
        return sum(1 for job in self._jobs.values() if job.status in ACTIVE_STATUSES or job.status == "pending")

    def has_running(self, project_id: str) -> bool:
        return any(job.project_id == project_id and (job.status in ACTIVE_STATUSES or job.status == "pending") for job in self._jobs.values())

    def get_job(self, job_id: str) -> AIJob:
        job = self._jobs.get(job_id)
        if job is None:
            raise AIError("Tâche introuvable (elle a peut-être été oubliée après un redémarrage).", 404)
        return job

    def list_jobs(self, project_id: str, limit: int = 20) -> list[dict[str, Any]]:
        jobs = [job for job in self._jobs.values() if job.project_id == project_id]
        jobs.sort(key=lambda j: j.created_at, reverse=True)
        return [job.summary() for job in jobs[: max(1, min(limit, 100))]]

    # ------------------------------------------------------------------ commandes
    def venv_python(self, project_root: Path) -> Path | None:
        candidate = project_root / ".venv" / "bin" / "python"
        return candidate if candidate.is_file() and os.access(candidate, os.X_OK) else None

    def default_python(self, project_root: Path) -> str:
        venv = self.venv_python(project_root)
        return str(venv) if venv else sys.executable

    def _validate_script_args(self, project_root: Path, args: list[str]) -> None:
        skip_next = False
        for token in args:
            if skip_next:
                skip_next = False
                continue
            if token in FLAGS_WITH_VALUE:
                skip_next = True
                continue
            if token.startswith("-"):
                # Options combinées avec valeur inline (-Wignore, -Xutf8) : rien à vérifier.
                continue
            if token == "":
                continue
            # Argument positionnel : s'il ressemble à un chemin, il doit rester dans le projet.
            path_like = "/" in token or "\\" in token or token.endswith(".py") or token.startswith(".")
            if not path_like:
                continue
            if "\\" in token or "\x00" in token:
                raise AIError("Argument de chemin invalide (utilisez des chemins relatifs au projet).", 400)
            candidate = Path(token)
            resolved = (candidate if candidate.is_absolute() else project_root / candidate).resolve()
            root = project_root.resolve()
            if resolved != root and root not in resolved.parents:
                raise AIError(f"Chemin hors du projet interdit : {token}", 400)

    def parse_command(self, project_root: Path, command: str) -> tuple[list[str], str | None, bool, str | None]:
        """Retourne (argv, exécutable python utilisé, venv utilisé, erreur éventuelle)."""
        if not isinstance(command, str):
            raise AIError("Commande invalide.", 400)
        text = command.strip()
        if not text:
            raise AIError("Commande vide.", 400)
        if len(text) > 500:
            raise AIError("Commande trop longue (500 caractères maximum).", 400)
        if "\n" in text or "\r" in text or "\x00" in text:
            raise AIError("Une seule commande par ligne (pas de retour à la ligne).", 400)
        try:
            # ponctuation_chars sépare les opérateurs shell HORS guillemets ; le code Python
            # entre guillemets (ex. python -c "x = 3 > 2; print(x)") reste intact.
            lexer = shlex.shlex(text, posix=True, punctuation_chars=";&|<>`$")
            lexer.whitespace_split = True
            lexer.commenters = ""
            tokens = list(lexer)
        except ValueError as exc:
            raise AIError(f"Commande illisible : {exc}", 400) from exc
        if not tokens:
            raise AIError("Commande vide.", 400)
        forbidden_tokens = {";", "&&", "||", "|", "&", ">", ">>", "<", "<<", "`", "$"}
        if any(tok in forbidden_tokens or tok in SHELL_OPERATORS or tok.startswith("$") or "`" in tok for tok in tokens):
            raise AIError("Opérateurs shell (; | && > < ` $()) non autorisés dans le terminal IA. Lancez une commande Python à la fois.", 400)
        head, rest = tokens[0], tokens[1:]
        if head in ALLOWED_PYTHON:
            venv = self.venv_python(project_root)
            python = str(venv) if venv else sys.executable
            self._validate_script_args(project_root, rest)
            return [python, *rest], python, venv is not None, None
        if head in ALLOWED_PIP:
            venv = self.venv_python(project_root)
            if venv is None:
                raise AIError("Aucun environnement Python de projet. Cliquez sur « Créer l'environnement » pour créer le venv isolé, puis relancez pip.", 409)
            if not rest or rest[0] not in PIP_SUBCOMMANDS:
                raise AIError("Sous-commande pip non autorisée (install, uninstall, list, show, freeze, check).", 400)
            if rest[0] == "install":
                for arg in rest[1:]:
                    if arg.startswith("-"):
                        if not re.match(r"^--?(no-cache-dir|disable-pip-version-check|quiet|no-input|upgrade|user)?$", arg) and arg not in ("-q", "-U"):
                            raise AIError(f"Option pip non autorisée : {arg}", 400)
                    elif not PACKAGE_RE.match(arg):
                        raise AIError(f"Nom de paquet pip invalide : {arg[:40]}", 400)
            return [str(venv), "-m", "pip", *rest], str(venv), True, None
        raise AIError("Commande non autorisée. Le terminal IA accepte python, python3, pip et pip3 (ex. : python train.py, pip install numpy).", 400)

    def _build_env(self, project_root: Path, python_exe: str, venv_used: bool) -> dict[str, str]:
        settings = get_settings()
        threads = str(max(1, settings.ai_max_threads))
        env = {
            "PATH": "/usr/local/bin:/usr/bin:/bin",
            "HOME": str(project_root),
            "USER": os.environ.get("USER", "nova"),
            "LOGNAME": os.environ.get("LOGNAME", os.environ.get("USER", "nova")),
            "LANG": "C.UTF-8",
            "LC_ALL": "C.UTF-8",
            "PYTHONUNBUFFERED": "1",
            "PYTHONDONTWRITEBYTECODE": "1",
            "PYTHONIOENCODING": "utf-8",
            "MPLBACKEND": "Agg",
            "PIP_DISABLE_PIP_VERSION_CHECK": "1",
            "PIP_NO_INPUT": "1",
            "OMP_NUM_THREADS": threads,
            "OPENBLAS_NUM_THREADS": threads,
            "MKL_NUM_THREADS": threads,
            "NUMEXPR_NUM_THREADS": threads,
        }
        if venv_used:
            env["VIRTUAL_ENV"] = str(project_root / ".venv")
            env["PATH"] = f"{project_root / '.venv' / 'bin'}:/usr/local/bin:/usr/bin:/bin"
        _ = python_exe
        return env

    def _preexec(self) -> Any:
        settings = get_settings()

        def _apply() -> None:
            os.setsid()
            try:
                if settings.ai_nice > 0:
                    os.nice(settings.ai_nice)
            except OSError:
                pass
            try:
                import resource

                cpu = int(settings.ai_job_cpu_seconds) + 30
                if cpu > 0:
                    resource.setrlimit(resource.RLIMIT_CPU, (cpu, cpu + 5))
                mem_mb = int(settings.ai_max_memory_mb)
                if mem_mb > 0:
                    limit = mem_mb * 1024 * 1024
                    try:
                        resource.setrlimit(resource.RLIMIT_AS, (limit, limit))
                    except (ValueError, OSError):
                        pass
            except ImportError:
                pass
            # Filet de sécurité : le code utilisateur ne doit jamais tourner en root.
            # En production le service NOVA tourne déjà avec un utilisateur dédié (non root).
            if os.geteuid() == 0:
                try:
                    import pwd

                    try:
                        entry = pwd.getpwnam("nobody")
                        uid, gid = entry.pw_uid, entry.pw_gid
                    except KeyError:
                        uid, gid = 65534, 65534
                    os.setgroups([])
                    os.setgid(gid)
                    os.setuid(uid)
                    os.environ["HOME"] = "/tmp"
                    os.environ["USER"] = "nobody"
                    os.environ["LOGNAME"] = "nobody"
                except (OSError, ImportError):
                    pass

        return _apply

    def _capacity_check(self) -> None:
        from app.ai.training import training_manager

        settings = get_settings()
        total = self.active_count() + training_manager.active_count()
        if total >= settings.ai_max_concurrent_jobs:
            raise AIError(
                f"Limite de tâches simultanées atteinte ({settings.ai_max_concurrent_jobs}). "
                "Attendez la fin d'un entraînement ou d'un script, ou arrêtez-le.",
                429,
            )

    # ------------------------------------------------------------------ lancement
    async def start_job(self, project_id: str, command: str, *, username: str | None, user_id: int | None) -> AIJob:
        self.loop = asyncio.get_running_loop()
        root = project_dir(project_id)
        if not root.is_dir():
            raise AIError("Projet introuvable.", 404)
        self._capacity_check()
        argv, python_exe, venv_used, _ = self.parse_command(root, command)
        job_id = f"job-{compact_ts()}-{uuid.uuid4().hex[:6]}"
        job = AIJob(
            id=job_id,
            project_id=project_id,
            kind="run",
            command=command.strip()[:500],
            username=username,
            user_id=user_id,
            argv=argv,
            steps=[argv],
            venv_used=venv_used,
            python_used=python_exe,
        )
        self._jobs[job.id] = job
        task = asyncio.create_task(self._execute_steps(job), name=f"nova-ai-{job_id}")
        self._tasks[job.id] = task
        append_event(project_id, "terminal.started", f"Commande lancée : {job.command[:140]}", username=username, data={"job_id": job.id})
        return job

    async def create_venv(self, project_id: str, *, username: str | None, user_id: int | None, packages: list[str] | None = None) -> AIJob:
        self.loop = asyncio.get_running_loop()
        root = project_dir(project_id)
        if self.venv_python(root) is not None:
            raise AIError("L'environnement Python du projet existe déjà.", 409)
        self._capacity_check()
        install = packages if packages is not None else ["numpy>=1.26"]
        clean_packages: list[str] = []
        for pkg in install[:10]:
            if not isinstance(pkg, str) or not PACKAGE_RE.match(pkg):
                raise AIError(f"Nom de paquet invalide : {str(pkg)[:40]}", 400)
            clean_packages.append(pkg)
        venv_dir = root / ".venv"
        venv_python = venv_dir / "bin" / "python"
        steps: list[list[str]] = [[sys.executable, "-m", "venv", str(venv_dir)]]
        if clean_packages:
            steps.append([str(venv_python), "-m", "pip", "install", "--disable-pip-version-check", "--no-input", *clean_packages])
        job_id = f"venv-{compact_ts()}-{uuid.uuid4().hex[:6]}"
        label = "Créer l'environnement Python (.venv)" + (f" + pip install {' '.join(clean_packages)}" if clean_packages else "")
        job = AIJob(
            id=job_id,
            project_id=project_id,
            kind="venv",
            command=label,
            username=username,
            user_id=user_id,
            argv=steps[0],
            steps=steps,
            python_used=sys.executable,
        )
        self._jobs[job.id] = job
        task = asyncio.create_task(self._execute_steps(job), name=f"nova-ai-{job_id}")
        self._tasks[job.id] = task
        append_event(project_id, "venv.creating", "Création de l'environnement Python du projet", username=username, data={"job_id": job.id})
        return job

    # ------------------------------------------------------------------ exécution
    async def _execute_steps(self, job: AIJob) -> None:
        settings = get_settings()
        root = project_dir(job.project_id)
        env = self._build_env(root, job.python_used or sys.executable, job.venv_used)
        started = time.monotonic()
        job.started_at = _iso_now()
        job.status = "running"
        self._publish(job, {"event": "started", "job": job.summary(), "output": job.output})

        async def _append(text: str, stream: str) -> None:
            if not text:
                return
            if len(job.output) + len(text) > OUTPUT_CAP:
                keep = max(0, OUTPUT_CAP - len(text))
                job.output = job.output[-keep:] if keep else ""
                job.truncated = True
            job.output += text
            self._publish(job, {"event": "output", "stream": stream, "data": text})

        final_status = "exited"
        final_error: str | None = None
        exit_code: int | None = 0
        try:
            for step_index, argv in enumerate(job.steps):
                if job.stop_requested:
                    final_status = "stopped"
                    break
                try:
                    proc = await asyncio.create_subprocess_exec(
                        *argv,
                        cwd=str(root),
                        env=env,
                        stdin=asyncio.subprocess.DEVNULL,
                        stdout=asyncio.subprocess.PIPE,
                        stderr=asyncio.subprocess.PIPE,
                        preexec_fn=self._preexec(),
                    )
                except OSError as exc:
                    final_status = "error"
                    final_error = f"Impossible de lancer la commande : {exc}"
                    exit_code = 127
                    await _append(final_error + "\n", "stderr")
                    break
                self._procs[job.id] = proc
                job.pid = proc.pid

                async def _pump(stream: asyncio.StreamReader | None, name: str) -> None:
                    if stream is None:
                        return
                    while True:
                        chunk = await stream.read(4096)
                        if not chunk:
                            break
                        await _append(chunk.decode("utf-8", "replace"), name)

                pump_out = asyncio.create_task(_pump(proc.stdout, "stdout"))
                pump_err = asyncio.create_task(_pump(proc.stderr, "stderr"))
                timed_out = False
                try:
                    await asyncio.wait_for(proc.wait(), timeout=max(5, int(settings.ai_job_timeout_seconds)))
                except asyncio.TimeoutError:
                    timed_out = True
                    job.timed_out = True
                    self._kill_group(proc, signal.SIGKILL)
                    await proc.wait()
                await asyncio.gather(pump_out, pump_err, return_exceptions=True)
                self._procs.pop(job.id, None)
                exit_code = proc.returncode if proc.returncode is not None else -1
                if timed_out:
                    final_status = "timeout"
                    final_error = f"Délai maximal dépassé ({settings.ai_job_timeout_seconds} s) : processus arrêté."
                    await _append("\n" + final_error + "\n", "stderr")
                    break
                if job.stop_requested:
                    final_status = "stopped"
                    break
                if exit_code != 0:
                    final_status = "error"
                    final_error = f"Le processus s'est terminé avec le code de sortie {exit_code}."
                    if step_index < len(job.steps) - 1:
                        final_error = f"Étape {step_index + 1}/{len(job.steps)} en échec (code {exit_code})."
                    break
                job.pid = None
        except Exception as exc:  # noqa: BLE001
            final_status = "error"
            final_error = str(exc)[:400]
            await _append(f"\nErreur interne : {final_error}\n", "stderr")
        finally:
            self._procs.pop(job.id, None)
            if job.timed_out and final_status not in ("timeout",):
                final_status = "timeout"
            if job.stop_requested and final_status == "exited":
                final_status = "stopped"
            job.duration_seconds = round(time.monotonic() - started, 3)
            job.finished_at = _iso_now()
            job.exit_code = exit_code
            job.status = final_status
            job.error = final_error
            if final_status == "stopped":
                job.error = "Commande arrêtée par l'utilisateur."
            self._publish(job, {"event": "finished", "job": job.summary(include_output=True), "error": job.error})
            if job.kind == "venv":
                if final_status == "exited" and self.venv_python(root) is not None:
                    append_event(job.project_id, "venv.created", "Environnement Python du projet créé", detail=job.command[:200], username=job.username, data={"job_id": job.id})
                    await self._notify("success", "Environnement Python prêt", f"Le venv du projet a été créé ({job.command[:120]}).", job)
                else:
                    append_event(job.project_id, "venv.failed", "Échec de la création de l'environnement Python", detail=(job.error or "")[:300], username=job.username, data={"job_id": job.id})
                    await self._notify("warning", "Environnement Python incomplet", job.error or "La création du venv a échoué.", job)
            else:
                append_event(
                    job.project_id,
                    "terminal.finished" if final_status == "exited" else "terminal.error",
                    f"Commande terminée (code {job.exit_code}) : {job.command[:120]}",
                    detail=f"Durée {job.duration_seconds:.2f} s" + (f" — {job.error}" if job.error else ""),
                    username=job.username,
                    data={"job_id": job.id, "exit_code": job.exit_code, "duration_seconds": job.duration_seconds, "status": final_status},
                )
                if final_status not in ("exited", "stopped"):
                    await self._notify("warning", "Script Python en échec", f"{job.command[:120]} — {job.error or 'échec'}", job)
            self._tasks.pop(job.id, None)

    def _kill_group(self, proc: asyncio.subprocess.Process, sig: int) -> None:
        try:
            os.killpg(os.getpgid(proc.pid), sig)
        except (ProcessLookupError, PermissionError, OSError):
            try:
                proc.send_signal(sig)
            except (ProcessLookupError, OSError):
                pass

    async def _notify(self, severity: str, title: str, message: str, job: AIJob) -> None:
        try:
            from app.database.base import get_session_factory
            from app.services.notifications import create_notification

            factory = get_session_factory()
            db = factory()
            try:
                await create_notification(db, kind="ai.terminal", severity=severity, title=title[:200], message=message[:500], data={"project_id": job.project_id, "job_id": job.id})
            finally:
                db.close()
        except Exception:
            pass

    # ------------------------------------------------------------------ contrôle
    async def stop_job(self, job_id: str) -> AIJob:
        job = self.get_job(job_id)
        if job.status in FINISHED_STATUSES:
            return job
        job.stop_requested = True
        proc = self._procs.get(job_id)
        if proc is not None and proc.returncode is None:
            self._kill_group(proc, signal.SIGTERM)
            try:
                await asyncio.wait_for(proc.wait(), timeout=2.5)
            except asyncio.TimeoutError:
                self._kill_group(proc, signal.SIGKILL)
                try:
                    await asyncio.wait_for(proc.wait(), timeout=2.0)
                except asyncio.TimeoutError:
                    pass
        self._publish(job, {"event": "stopping", "job": job.summary()})
        return job

    async def stop_all(self, project_id: str | None = None) -> None:
        for job in list(self._jobs.values()):
            if job.status in ACTIVE_STATUSES and (project_id is None or job.project_id == project_id):
                try:
                    await self.stop_job(job.id)
                except Exception:
                    pass
        tasks = [task for job_id, task in self._tasks.items() if not task.done()]
        for task in tasks:
            task.cancel()
        if tasks:
            await asyncio.gather(*tasks, return_exceptions=True)

    def shutdown(self) -> None:
        for job_id, proc in list(self._procs.items()):
            if proc.returncode is None:
                self._kill_group(proc, signal.SIGKILL)
            self._publish(self._jobs.get(job_id, AIJob(id=job_id, project_id="", kind="run", command="", username=None, user_id=None)), {"event": "finished"})


runner = AIProcessRunner()

__all__ = ["AIJob", "AIProcessRunner", "runner"]
