"""Terminal Linux interactif : vraies sessions PTY (bash, etc.) via WebSocket.

Chaque session conserve son répertoire courant, ses variables d'environnement et
son historique tant qu'elle est vivante. Le shell tourne sous l'utilisateur du
service NOVA (jamais root) avec un environnement nettoyé (aucun secret NOVA).
"""
from __future__ import annotations

import asyncio
import fcntl
import json
import os
import pwd
import select
import signal
import struct
import subprocess
import termios
import time
import uuid
from dataclasses import dataclass, field
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

from fastapi import WebSocket, WebSocketDisconnect

from app.core.config import get_settings


class TerminalError(Exception):
    pass


@dataclass
class TerminalSession:
    id: str
    user_id: int
    username: str
    shell: str
    cwd: str
    proc: subprocess.Popen
    master_fd: int
    cols: int = 120
    rows: int = 30
    created_at: datetime = field(default_factory=lambda: datetime.now(timezone.utc))
    last_activity: float = field(default_factory=time.monotonic)
    alive: bool = True
    exit_code: int | None = None
    buffer: bytearray = field(default_factory=bytearray)
    clients: set[WebSocket] = field(default_factory=set)
    wait_task: asyncio.Task | None = None

    def meta(self) -> dict[str, Any]:
        return {
            "id": self.id,
            "shell": self.shell,
            "cwd": self.cwd,
            "cols": self.cols,
            "rows": self.rows,
            "created_at": self.created_at.isoformat(),
            "alive": self.alive,
            "exit_code": self.exit_code,
            "attached_clients": len(self.clients),
            "busy": bool(self.clients),
        }


def _system_locale() -> str:
    """Langue du système (Fedora : /etc/locale.conf), pour un terminal identique à celui du bureau."""
    try:
        for line in Path("/etc/locale.conf").read_text(encoding="utf-8", errors="replace").splitlines():
            line = line.strip()
            if line.startswith("LANG="):
                value = line.split("=", 1)[1].strip().strip('"').strip("'")
                if value:
                    return value
    except OSError:
        pass
    return "C.UTF-8"


# Shells qui acceptent -l (shell de connexion : /etc/profile, ~/.bash_profile, ~/.bashrc).
_LOGIN_SHELLS = {"bash", "sh", "zsh", "fish", "ksh", "dash", "mksh", "tcsh"}
# Lanceur sudo qui ouvre le shell sous un compte Linux choisi (install.sh --terminal-runas).
_RUNAS_WRAPPER = "nova-terminal-shell"
# Lanceur qui ouvre le shell sous le compte du service (choix « nova » dans l'interface).
_NOVA_WRAPPER = "nova-terminal-shell-nova"


def _shell_label(path: str) -> str:
    """Nom lisible du shell dans l'interface : compte Fedora, compte nova, ou nom du binaire."""
    name = Path(path).name
    if name == _RUNAS_WRAPPER:
        return get_settings().terminal_runas_user.strip() or name
    if name == _NOVA_WRAPPER:
        return "nova"
    return name


def _shell_argv(shell: str) -> list[str]:
    """Comme un terminal ouvert sur la machine : shell de connexion interactif."""
    name = Path(shell).name
    if name in (_RUNAS_WRAPPER, _NOVA_WRAPPER):
        # Lanceurs installés par install.sh (--terminal-runas) : ils fixent eux-mêmes -il.
        return [shell]
    if name in _LOGIN_SHELLS:
        return [shell, "-l"]
    return [shell, "-i"]


def _safe_int(value: Any, default: int, minimum: int, maximum: int) -> int:
    try:
        return max(minimum, min(maximum, int(value)))
    except (TypeError, ValueError):
        return default


class TerminalManager:
    def __init__(self) -> None:
        self._sessions: dict[str, TerminalSession] = {}
        self._cleanup_task: asyncio.Task | None = None

    # ------------------------------------------------------------------ shells
    def available_shells(self) -> list[dict[str, str]]:
        settings = get_settings()
        shells: list[dict[str, str]] = []
        for path in settings.terminal_shells:
            if os.path.isfile(path) and os.access(path, os.X_OK):
                shells.append({"path": path, "name": _shell_label(path)})
        return shells

    def _pick_shell(self, requested: str | None) -> str:
        settings = get_settings()
        available = {s["path"] for s in self.available_shells()}
        if not available:
            raise TerminalError("Aucun shell disponible sur ce serveur.")
        if requested:
            if requested not in available:
                raise TerminalError("Shell non autorisé ou introuvable.")
            return requested
        if settings.terminal_default_shell in available:
            return settings.terminal_default_shell
        if "/bin/bash" in available:
            return "/bin/bash"
        return sorted(available)[0]

    def _clean_env(self, shell: str) -> dict[str, str]:
        try:
            pw = pwd.getpwuid(os.getuid())
            home = pw.pw_dir
            user = pw.pw_name
        except KeyError:  # pragma: no cover
            home = os.environ.get("HOME", "/tmp")
            user = os.environ.get("USER", "nova")
        env = {
            "HOME": home,
            "USER": user,
            "LOGNAME": user,
            "SHELL": shell,
            "TERM": "xterm-256color",
            "COLORTERM": "truecolor",
            # Même langue que le terminal de la machine (LC_ALL laisserait LANG sans effet).
            "LANG": _system_locale(),
            "PATH": "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
        }
        name = Path(shell).name
        if name == "zsh":
            env.update({"HISTFILE": os.path.join(home, ".zsh_history"), "HISTSIZE": "10000", "SAVEHIST": "10000"})
        elif name in ("bash", "sh", "ksh", "dash", "mksh"):
            env.update({"HISTFILE": os.path.join(home, ".bash_history"), "HISTSIZE": "10000"})
        return env

    def _resolve_cwd(self) -> str:
        settings = get_settings()
        candidates = [settings.terminal_cwd]
        try:
            candidates.append(pwd.getpwuid(os.getuid()).pw_dir)
        except KeyError:
            pass
        candidates.append("/")
        for candidate in candidates:
            if candidate and os.path.isdir(candidate):
                return candidate
        return "/"

    # ------------------------------------------------------------------ creation
    async def create_session(
        self,
        user_id: int,
        username: str,
        shell: str | None = None,
        cols: int = 120,
        rows: int = 30,
    ) -> TerminalSession:
        settings = get_settings()
        if not settings.terminal_enabled:
            raise TerminalError("Le terminal est désactivé dans la configuration.")
        own = [s for s in self._sessions.values() if s.user_id == user_id and s.alive]
        if len(own) >= settings.terminal_max_sessions_per_user:
            raise TerminalError(
                f"Nombre maximal de sessions simultanées atteint ({settings.terminal_max_sessions_per_user})."
            )
        shell_path = self._pick_shell(shell)
        cols = _safe_int(cols, 120, 20, 500)
        rows = _safe_int(rows, 30, 5, 300)
        master_fd, slave_fd = os.openpty()
        try:
            fcntl.ioctl(slave_fd, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
        except OSError:
            pass
        env = self._clean_env(shell_path)
        cwd = self._resolve_cwd()
        try:
            proc = subprocess.Popen(
                _shell_argv(shell_path),
                stdin=slave_fd,
                stdout=slave_fd,
                stderr=slave_fd,
                cwd=cwd,
                env=env,
                start_new_session=True,
                close_fds=True,
                preexec_fn=None,
            )
        except Exception as exc:
            os.close(master_fd)
            os.close(slave_fd)
            raise TerminalError(f"Impossible de démarrer le shell : {exc}") from exc
        os.close(slave_fd)
        os.set_blocking(master_fd, False)
        session = TerminalSession(
            id=uuid.uuid4().hex,
            user_id=user_id,
            username=username,
            shell=shell_path,
            cwd=cwd,
            proc=proc,
            master_fd=master_fd,
            cols=cols,
            rows=rows,
        )
        self._sessions[session.id] = session
        loop = asyncio.get_running_loop()
        try:
            loop.add_reader(master_fd, self._on_readable, session)
        except Exception:
            self._sessions.pop(session.id, None)
            self._kill_proc(proc)
            os.close(master_fd)
            raise
        session.wait_task = asyncio.create_task(self._wait_child(session), name=f"pty-wait-{session.id[:8]}")
        return session

    def get_session(self, session_id: str) -> TerminalSession | None:
        return self._sessions.get(session_id)

    def list_sessions(self, user_id: int | None = None) -> list[dict[str, Any]]:
        return [s.meta() for s in self._sessions.values() if user_id is None or s.user_id == user_id]

    # ------------------------------------------------------------------ I/O
    def _append_buffer(self, session: TerminalSession, data: bytes) -> None:
        session.buffer.extend(data)
        limit = get_settings().terminal_scrollback_kb * 1024
        if len(session.buffer) > limit:
            del session.buffer[: len(session.buffer) - limit]

    def _on_readable(self, session: TerminalSession) -> None:
        if not session.alive:
            return
        try:
            while True:
                try:
                    data = os.read(session.master_fd, 65536)
                except BlockingIOError:
                    return
                except OSError:
                    self._finalize(session, session.proc.poll())
                    return
                if not data:
                    self._finalize(session, session.proc.poll())
                    return
                self._append_buffer(session, data)
                if session.clients:
                    loop = asyncio.get_running_loop()
                    loop.create_task(self._broadcast_bytes(session, data))
                if len(data) < 65536:
                    return
        except Exception:
            self._finalize(session, session.proc.poll())

    async def _broadcast_bytes(self, session: TerminalSession, data: bytes) -> None:
        for ws in list(session.clients):
            try:
                await ws.send_bytes(data)
            except Exception:
                session.clients.discard(ws)

    async def _broadcast_json(self, session: TerminalSession, payload: dict[str, Any]) -> None:
        for ws in list(session.clients):
            try:
                await ws.send_json(payload)
            except Exception:
                session.clients.discard(ws)

    async def _wait_child(self, session: TerminalSession) -> None:
        try:
            rc = await asyncio.to_thread(session.proc.wait)
        except Exception:
            rc = None
        await asyncio.sleep(0.05)
        self._finalize(session, rc)

    def _finalize(self, session: TerminalSession, exit_code: int | None = None) -> None:
        if not session.alive:
            return
        session.alive = False
        session.exit_code = exit_code if exit_code is not None else session.proc.poll()
        try:
            asyncio.get_running_loop().remove_reader(session.master_fd)
        except Exception:
            pass
        try:
            os.close(session.master_fd)
        except OSError:
            pass
        self._sessions.pop(session.id, None)
        if session.clients:
            try:
                asyncio.get_running_loop().create_task(
                    self._broadcast_json(session, {"type": "exit", "code": session.exit_code})
                )
            except RuntimeError:
                pass

    def write_input(self, session: TerminalSession, data: str) -> None:
        if not session.alive:
            raise TerminalError("Session terminée.")
        raw = data.encode("utf-8", "replace")
        deadline = time.monotonic() + 2.0
        view = memoryview(raw)
        while view:
            try:
                written = os.write(session.master_fd, view)
                view = view[written:]
            except BlockingIOError:
                if time.monotonic() > deadline:
                    return
                try:
                    select.select([], [session.master_fd], [], 0.05)
                except (OSError, ValueError):
                    return
            except OSError as exc:
                raise TerminalError(f"Écriture impossible dans le terminal : {exc}") from exc
        session.last_activity = time.monotonic()

    def resize(self, session: TerminalSession, cols: int, rows: int) -> None:
        cols = _safe_int(cols, session.cols, 20, 500)
        rows = _safe_int(rows, session.rows, 5, 300)
        session.cols, session.rows = cols, rows
        if not session.alive:
            return
        try:
            fcntl.ioctl(session.master_fd, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
            os.killpg(os.getpgid(session.proc.pid), signal.SIGWINCH)
        except (OSError, ProcessLookupError):
            pass

    @staticmethod
    def _kill_proc(proc: subprocess.Popen, force: bool = False) -> None:
        if proc.poll() is not None:
            return
        try:
            pgid = os.getpgid(proc.pid)
            os.killpg(pgid, signal.SIGKILL if force else signal.SIGTERM)
        except (ProcessLookupError, PermissionError, OSError):
            try:
                proc.terminate()
            except Exception:
                pass

    async def close_session(self, session_id: str, user_id: int | None = None) -> bool:
        session = self._sessions.get(session_id)
        if session is None:
            return False
        if user_id is not None and session.user_id != user_id:
            return False
        self._kill_proc(session.proc)
        try:
            await asyncio.wait_for(asyncio.to_thread(session.proc.wait), timeout=1.5)
        except Exception:
            self._kill_proc(session.proc, force=True)
        self._finalize(session, session.proc.poll())
        return True

    # ------------------------------------------------------------------ WebSocket
    async def attach(self, session: TerminalSession, websocket: WebSocket, user_id: int) -> None:
        if session.user_id != user_id:
            await websocket.close(code=4403)
            return
        if not session.alive:
            await websocket.close(code=4404)
            return
        await websocket.accept()
        session.clients.add(websocket)
        session.last_activity = time.monotonic()
        try:
            if session.buffer:
                await websocket.send_bytes(bytes(session.buffer))
            while session.alive:
                try:
                    message = await websocket.receive_text()
                except WebSocketDisconnect:
                    break
                try:
                    payload = json.loads(message)
                except (ValueError, TypeError):
                    continue
                if not isinstance(payload, dict):
                    continue
                msg_type = payload.get("type")
                if msg_type == "input":
                    data = payload.get("data")
                    if isinstance(data, str):
                        try:
                            self.write_input(session, data)
                        except TerminalError as exc:
                            await self._safe_send_error(websocket, str(exc))
                            break
                elif msg_type == "resize":
                    self.resize(session, payload.get("cols", session.cols), payload.get("rows", session.rows))
                elif msg_type == "ping":
                    try:
                        await websocket.send_json({"type": "pong"})
                    except Exception:
                        break
        finally:
            session.clients.discard(websocket)

    @staticmethod
    async def _safe_send_error(websocket: WebSocket, message: str) -> None:
        try:
            await websocket.send_json({"type": "error", "message": message})
        except Exception:
            pass

    # ------------------------------------------------------------------ nettoyage
    def start_cleanup(self) -> None:
        if self._cleanup_task is None or self._cleanup_task.done():
            self._cleanup_task = asyncio.create_task(self._cleanup_loop(), name="terminal-cleanup")

    async def _cleanup_loop(self) -> None:
        while True:
            try:
                await asyncio.sleep(60)
                settings = get_settings()
                timeout = settings.terminal_idle_timeout_minutes * 60
                now = time.monotonic()
                for session in list(self._sessions.values()):
                    # Session sans client ET inactive depuis longtemps → fermeture
                    if not session.clients and (now - session.last_activity) > timeout:
                        await self.close_session(session.id)
                    elif not session.alive or session.proc.poll() is not None:
                        self._finalize(session, session.proc.poll())
            except asyncio.CancelledError:
                raise
            except Exception:
                continue

    async def close_all(self) -> None:
        if self._cleanup_task:
            self._cleanup_task.cancel()
            try:
                await self._cleanup_task
            except (asyncio.CancelledError, Exception):
                pass
            self._cleanup_task = None
        for session_id in list(self._sessions.keys()):
            await self.close_session(session_id)


terminal_manager = TerminalManager()
