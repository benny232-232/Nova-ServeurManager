#!/usr/bin/env python3
"""nova-broker — démon privilégié à liste blanche pour NOVA Server Manager.

Le backend NOVA n'appelle plus sudo : il envoie une requête JSON sur une socket
UNIX locale. Le broker vérifie l'identité de l'appelant (SO_PEERCRED), son rôle
(groupe nova-admin / nova-operator / nova-viewer), l'action demandée et ses
paramètres, puis exécute un programme à argv fixe, sans shell.

Bibliothèque standard uniquement. Aucun secret n'est journalisé.
"""

from __future__ import annotations

import argparse
import ctypes
import ctypes.util
import json
import logging
import os
import re
import shutil
import signal
import socket
import struct
import subprocess

try:
    import fcntl
except ImportError:  # pragma: no cover - Windows
    fcntl = None  # type: ignore[assignment]
try:
    import pty as _pty_mod
except ImportError:  # pragma: no cover - Windows
    _pty_mod = None  # type: ignore[assignment]
try:
    import termios as _termios_mod
except ImportError:  # pragma: no cover - Windows
    _termios_mod = None  # type: ignore[assignment]
import sys
import threading
import time
from collections import defaultdict, deque
from dataclasses import dataclass, field
from typing import Any, Callable, Iterable

try:  # Python 3.11+
    import tomllib
except ModuleNotFoundError:  # pragma: no cover - Python < 3.11
    tomllib = None  # type: ignore[assignment]

try:  # modules POSIX, absents sous Windows (tests locaux)
    import grp
    import pwd
except ImportError:  # pragma: no cover - Windows
    grp = None  # type: ignore[assignment]
    pwd = None  # type: ignore[assignment]

PROTOCOL_VERSION = 1
DEFAULT_SOCKET = "/run/nova/broker.sock"
DEFAULT_CONFIG = "/etc/nova/broker.toml"
DEFAULT_MANAGED_UNITS = "/etc/nova/managed-units"
DEFAULT_SOCKET_GROUP = "nova-admin"
MAX_LINE_BYTES = 8192
READ_TIMEOUT_SECONDS = 2.0
EXEC_TIMEOUT_MAX = 60.0
MAX_OUTPUT_BYTES = 65536
RATE_LIMIT_WINDOW = 60.0
RATE_LIMIT_MAX = 30
MIN_FAILURE_DELAY = 0.3

ROLE_RANK = {"viewer": 1, "operator": 2, "admin": 3}
ROLE_GROUPS = (("nova-admin", "admin"), ("nova-operator", "operator"), ("nova-viewer", "viewer"))

UNIT_RE = re.compile(r"^[A-Za-z0-9_.@:-]+\.service\Z")
TEXT_RE = re.compile(r"^[A-Za-z0-9_.:@/+ -]{1,128}$")
NAME_RE = re.compile(r"^[A-Za-z0-9._-]{1,32}$")


class BrokerError(Exception):
    """Erreur protocolaire renvoyée au client (jamais de traceback)."""

    def __init__(self, code: str, message: str, *, status: str = "error") -> None:
        super().__init__(message)
        self.code = code
        self.message = message
        self.status = status


class ConfigError(Exception):
    """Configuration invalide."""


# --------------------------------------------------------------------------
# Configuration
# --------------------------------------------------------------------------


@dataclass(frozen=True)
class ParamSpec:
    type: str  # unit | int | choice | pattern | text | secret
    minimum: int = 0
    maximum: int = 65535
    values: tuple[str, ...] = ()
    pattern: str = ""
    required: bool = True

    def validate(self, name: str, value: Any) -> str:
        if self.type in ("text", "secret"):
            if not isinstance(value, str) or not value:
                raise BrokerError("invalid_param", f"paramètre « {name} » : texte attendu")
            if self.type == "text" and not TEXT_RE.match(value):
                raise BrokerError("invalid_param", f"paramètre « {name} » : caractères refusés")
            if len(value) > 128:
                raise BrokerError("invalid_param", f"paramètre « {name} » : trop long")
            return value
        if self.type == "int":
            if isinstance(value, bool) or not isinstance(value, int):
                raise BrokerError("invalid_param", f"paramètre « {name} » : entier attendu")
            if value < self.minimum or value > self.maximum:
                raise BrokerError("invalid_param", f"paramètre « {name} » : hors bornes")
            return str(value)
        if self.type == "choice":
            if not isinstance(value, str) or value not in self.values:
                raise BrokerError("invalid_param", f"paramètre « {name} » : valeur refusée")
            return value
        if self.type == "pattern":
            if not isinstance(value, str) or not re.match(self.pattern, value):
                raise BrokerError("invalid_param", f"paramètre « {name} » : format refusé")
            return value
        if self.type == "unit":
            if not isinstance(value, str) or not UNIT_RE.match(value):
                raise BrokerError("invalid_param", f"paramètre « {name} » : nom d'unité refusé")
            return value
        raise BrokerError("invalid_config", f"paramètre « {name} » : type inconnu")


@dataclass(frozen=True)
class Action:
    name: str
    role: str
    handler: str  # exec | pam
    program: str
    argv: tuple[str, ...]
    timeout: float
    params: dict[str, ParamSpec] = field(default_factory=dict)

    @property
    def placeholders(self) -> tuple[str, ...]:
        found: list[str] = []
        for arg in self.argv:
            for _, field_name, _, _ in _FORMATTER.parse(arg):
                if field_name:
                    found.append(field_name)
        return tuple(found)


@dataclass(frozen=True)
class Config:
    socket_path: str = DEFAULT_SOCKET
    socket_group: str = DEFAULT_SOCKET_GROUP
    managed_units_file: str = DEFAULT_MANAGED_UNITS
    rate_limit_per_minute: int = RATE_LIMIT_MAX
    actions: dict[str, Action] = field(default_factory=dict)


_FORMATTER = __import__("string").Formatter()


def _require_abs_program(program: str, action: str) -> str:
    if not isinstance(program, str) or not program.startswith("/") or ".." in program:
        raise ConfigError(f"action « {action} » : programme absolu attendu")
    if "\x00" in program:
        raise ConfigError(f"action « {action} » : programme invalide")
    return program


def parse_config(data: dict[str, Any]) -> Config:
    """Valide un document TOML déjà chargé."""
    if not isinstance(data, dict):
        raise ConfigError("racine TOML invalide")
    broker = data.get("broker", {})
    if not isinstance(broker, dict):
        raise ConfigError("section [broker] invalide")
    actions_raw = data.get("actions", {})
    if not isinstance(actions_raw, dict) or not actions_raw:
        raise ConfigError("aucune action déclarée")

    rate_limit = broker.get("rate_limit_per_minute", RATE_LIMIT_MAX)
    if isinstance(rate_limit, bool) or not isinstance(rate_limit, int) or rate_limit < 1:
        raise ConfigError("rate_limit_per_minute invalide")

    actions: dict[str, Action] = {}
    for name, body in actions_raw.items():
        if not isinstance(body, dict):
            raise ConfigError(f"action « {name} » invalide")
        if not NAME_RE.match(name.replace(".", "-")):
            raise ConfigError(f"action « {name} » : nom invalide")
        role = body.get("role", "")
        if role not in ROLE_RANK:
            raise ConfigError(f"action « {name} » : rôle inconnu")
        handler = body.get("handler", "exec")
        if handler not in ("exec", "pam", "pty"):
            raise ConfigError(f"action « {name} » : handler inconnu")
        timeout = body.get("timeout", 10)
        if isinstance(timeout, bool) or not isinstance(timeout, (int, float)):
            raise ConfigError(f"action « {name} » : délai invalide")
        if not 0 < float(timeout) <= EXEC_TIMEOUT_MAX:
            raise ConfigError(f"action « {name} » : délai hors bornes")
        program = body.get("program", "")
        argv = body.get("argv", [])
        if handler == "exec":
            program = _require_abs_program(program, name)
            if not isinstance(argv, list) or not all(isinstance(a, str) for a in argv):
                raise ConfigError(f"action « {name} » : argv invalide")
            for arg in argv:
                if "\x00" in arg or ".." in arg.replace("{", "").replace("}", ""):
                    raise ConfigError(f"action « {name} » : argument refusé")
        elif handler in ("pam", "pty"):
            program = ""
            argv = []

        params: dict[str, ParamSpec] = {}
        raw_params = body.get("params", {})
        if not isinstance(raw_params, dict):
            raise ConfigError(f"action « {name} » : params invalides")
        for pname, pspec in raw_params.items():
            if not isinstance(pspec, dict):
                raise ConfigError(f"action « {name} » : paramètre « {pname} » invalide")
            ptype = pspec.get("type", "")
            if ptype not in ("unit", "int", "choice", "pattern", "text", "secret"):
                raise ConfigError(f"action « {name} » : type de « {pname} » inconnu")
            if ptype == "pattern":
                try:
                    re.compile(str(pspec.get("pattern", "")))
                except re.error as exc:
                    raise ConfigError(f"action « {name} » : motif invalide ({exc})") from exc
            params[pname] = ParamSpec(
                type=ptype,
                minimum=int(pspec.get("min", 0)),
                maximum=int(pspec.get("max", 65535)),
                values=tuple(str(v) for v in pspec.get("values", ())),
                pattern=str(pspec.get("pattern", "")),
                required=bool(pspec.get("required", True)),
            )
        action = Action(
            name=name,
            role=role,
            handler=handler,
            program=program,
            argv=tuple(argv),
            timeout=float(timeout),
            params=params,
        )
        missing = [p for p in action.placeholders if p not in params]
        if missing:
            raise ConfigError(f"action « {name} » : substitution sans paramètre ({missing[0]})")
        actions[name] = action

    return Config(
        socket_path=str(broker.get("socket", DEFAULT_SOCKET)),
        socket_group=str(broker.get("socket_group", DEFAULT_SOCKET_GROUP)),
        managed_units_file=str(broker.get("managed_units_file", DEFAULT_MANAGED_UNITS)),
        rate_limit_per_minute=max(1, min(rate_limit, 600)),
        actions=actions,
    )


def load_config(path: str) -> Config:
    if tomllib is None:  # pragma: no cover
        raise ConfigError("tomllib indisponible (Python 3.11+ requis)")
    try:
        with open(path, "rb") as handle:
            data = tomllib.load(handle)
    except OSError as exc:
        raise ConfigError(f"lecture impossible de {path} : {exc.strerror}") from exc
    except Exception as exc:  # tomllib.TOMLDecodeError et autres
        raise ConfigError(f"TOML invalide : {exc}") from exc
    return parse_config(data)


# --------------------------------------------------------------------------
# Identité de l'appelant
# --------------------------------------------------------------------------


@dataclass(frozen=True)
class Peer:
    uid: int
    gid: int = 0


class Resolver:
    """Accès système (remplaçable dans les tests)."""

    def username(self, uid: int) -> str | None:
        if pwd is None:  # pragma: no cover - Windows
            raise RuntimeError("pwd indisponible hors Linux")
        try:
            return pwd.getpwuid(uid).pw_name
        except KeyError:
            return None

    def groups(self, username: str, gid: int) -> set[str]:
        if grp is None:  # pragma: no cover - Windows
            raise RuntimeError("grp indisponible hors Linux")
        names: set[str] = set()
        try:
            names.add(grp.getgrgid(gid).gr_name)
        except KeyError:
            pass
        try:
            for name in os.getgrouplist(username, gid):
                try:
                    names.add(grp.getgrgid(name).gr_name)
                except KeyError:
                    continue
        except OSError:
            pass
        try:
            for entry in grp.getgrall():
                if username in entry.gr_mem:
                    names.add(entry.gr_name)
        except OSError:
            pass
        return names


def role_for_groups(groups: Iterable[str]) -> str | None:
    present = set(groups)
    for group, role in ROLE_GROUPS:
        if group in present:
            return role
    return None


def peer_credentials(sock: socket.socket) -> Peer:
    """Lit SO_PEERCRED sur une socket UNIX Linux."""
    raw = sock.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, struct.calcsize("3i"))
    pid, uid, gid = struct.unpack("3i", raw)
    _ = pid
    return Peer(uid=uid, gid=gid)


# --------------------------------------------------------------------------
# Limitation de débit
# --------------------------------------------------------------------------


class RateLimiter:
    def __init__(self, maximum: int, window: float = RATE_LIMIT_WINDOW) -> None:
        self.maximum = maximum
        self.window = window
        self._hits: dict[int, deque[float]] = defaultdict(deque)
        self._lock = threading.Lock()

    def allow(self, uid: int, now: float) -> bool:
        with self._lock:
            hits = self._hits[uid]
            while hits and now - hits[0] > self.window:
                hits.popleft()
            if len(hits) >= self.maximum:
                return False
            hits.append(now)
            return True


# --------------------------------------------------------------------------
# PAM
# --------------------------------------------------------------------------

PAM_SUCCESS = 0
PAM_CONV_ERR = 19
PAM_PROMPT_ECHO_OFF = 1
PAM_PROMPT_ECHO_ON = 2
PAM_ERROR_MSG = 3
PAM_TEXT_INFO = 4
PAM_AUTH_ERR = 7
PAM_PERM_DENIED = 6
PAM_MAXTRIES = 11
PAM_ACCT_EXPIRED = 13
PAM_NEW_AUTHTOK_REQD = 12
PAM_USER_UNKNOWN = 10
PAM_SERVICE_ERR = 3


class _PamMessage(ctypes.Structure):
    _fields_ = [("msg_style", ctypes.c_int), ("msg", ctypes.c_char_p)]


class _PamResponse(ctypes.Structure):
    _fields_ = [("resp", ctypes.c_char_p), ("resp_retcode", ctypes.c_int)]


_CONV_FUNC = ctypes.CFUNCTYPE(
    ctypes.c_int,
    ctypes.c_int,
    ctypes.POINTER(ctypes.POINTER(_PamMessage)),
    ctypes.POINTER(ctypes.POINTER(_PamResponse)),
    ctypes.c_void_p,
)


class _PamConv(ctypes.Structure):
    _fields_ = [("conv", _CONV_FUNC), ("appdata_ptr", ctypes.c_void_p)]


class PamUnavailable(Exception):
    pass


class PamAuthenticator:
    """Authentification PAM via ctypes, service `nova`."""

    def __init__(self, service: str = "nova", library: str | None = None) -> None:
        self.service = service
        self._library_name = library
        self._lib: Any = None

    def _library(self) -> Any:
        if self._lib is not None:
            return self._lib
        name = self._library_name or ctypes.util.find_library("pam") or "libpam.so.0"
        try:
            lib = ctypes.CDLL(name, use_errno=True)
        except OSError as exc:
            raise PamUnavailable(str(exc)) from exc
        lib.pam_start.argtypes = [ctypes.c_char_p, ctypes.c_char_p, ctypes.c_void_p, ctypes.POINTER(ctypes.c_void_p)]
        lib.pam_start.restype = ctypes.c_int
        lib.pam_authenticate.argtypes = [ctypes.c_void_p, ctypes.c_int]
        lib.pam_authenticate.restype = ctypes.c_int
        lib.pam_acct_mgmt.argtypes = [ctypes.c_void_p, ctypes.c_int]
        lib.pam_acct_mgmt.restype = ctypes.c_int
        lib.pam_end.argtypes = [ctypes.c_void_p, ctypes.c_int]
        lib.pam_end.restype = ctypes.c_int
        lib.pam_strerror.argtypes = [ctypes.c_void_p, ctypes.c_int]
        lib.pam_strerror.restype = ctypes.c_char_p
        self._lib = lib
        return lib

    def authenticate(self, username: str, password: str) -> tuple[bool, str]:
        if not username or not password:
            return False, "pam_failed"
        lib = self._library()
        secret = bytearray(password.encode("utf-8"))
        handle = ctypes.c_void_p()

        def converse(
            num_msg: int,
            messages: Any,
            responses: Any,
            appdata: Any,
        ) -> int:
            _ = appdata
            if num_msg <= 0:
                return PAM_CONV_ERR
            size = ctypes.sizeof(_PamResponse) * num_msg
            buffer = ctypes.cast(ctypes.create_string_buffer(size), ctypes.POINTER(_PamResponse))
            for index in range(num_msg):
                message = messages[index]
                if not message:
                    return PAM_CONV_ERR
                if message.contents.msg_style == PAM_PROMPT_ECHO_OFF:
                    try:
                        buffer[index].resp = bytes(secret)
                    except Exception:
                        return PAM_CONV_ERR
                else:
                    return PAM_CONV_ERR
            responses[0] = buffer
            return PAM_SUCCESS

        callback = _CONV_FUNC(converse)
        conv = _PamConv(callback, None)
        self._callback_ref = callback  # garde la référence vivante

        try:
            status = lib.pam_start(
                self.service.encode("utf-8"),
                username.encode("utf-8"),
                ctypes.byref(conv),
                ctypes.byref(handle),
            )
            if status != PAM_SUCCESS:
                return False, "pam_failed"
            status = lib.pam_authenticate(handle, 0)
            if status == PAM_SUCCESS:
                status = lib.pam_acct_mgmt(handle, 0)
            ok = status == PAM_SUCCESS
            return ok, "" if ok else "pam_failed"
        except Exception:
            return False, "pam_failed"
        finally:
            try:
                if handle:
                    lib.pam_end(handle, PAM_SUCCESS)
            except Exception:
                pass
            for index in range(len(secret)):
                secret[index] = 0


# --------------------------------------------------------------------------
# PTY (sessions interactives sous l'identité de l'utilisateur)
# --------------------------------------------------------------------------


import uuid as _uuid


@dataclass
class PtySession:
    """Session PTY ouverte par le broker pour un utilisateur."""

    session_id: str
    uid: int
    user: str
    master_fd: int
    pid: int
    cols: int
    rows: int
    created_at: float
    last_activity: float
    shell: str = ""


class PtySpawner:
    """Ouvre un PTY et lance un shell sous l'identité d'un utilisateur.

    Implémentation par défaut : fork + setuid (aucune dépendance externe).
    Remplaçable dans les tests par un double.
    """

    def __init__(self, *, shells_reader: Callable[[], set[str]] | None = None) -> None:
        self._shells_reader = shells_reader or self._read_shells

    @staticmethod
    def _read_shells() -> set[str]:
        shells: set[str] = set()
        try:
            with open("/etc/shells", "r", encoding="utf-8") as handle:
                for line in handle:
                    entry = line.split("#", 1)[0].strip()
                    if entry:
                        shells.add(entry)
        except OSError:
            pass
        if not shells:
            shells = {"/bin/bash", "/bin/sh"}
        return shells

    def valid_shells(self) -> set[str]:
        return self._shells_reader()

    def user_shell(self, user: str) -> str:
        if pwd is None:  # pragma: no cover - Windows
            return "/bin/bash"
        try:
            return pwd.getpwnam(user).pw_shell or "/bin/bash"
        except KeyError:
            return "/bin/bash"

    def user_uid_gid(self, user: str) -> tuple[int, int]:
        if pwd is None:  # pragma: no cover - Windows
            raise RuntimeError("pwd indisponible")
        pw = pwd.getpwnam(user)
        return pw.pw_uid, pw.pw_gid

    def spawn(self, user: str, shell: str, cols: int, rows: int) -> tuple[int, int]:
        """Ouvre un PTY et lance `shell` sous l'identité de `user`.

        Renvoie (master_fd, pid). Lève OSError en cas d'échec.
        """
        if _pty_mod is None:  # pragma: no cover - Windows
            raise OSError("pty indisponible hors Linux")
        master_fd, slave_fd = _pty_mod.openpty()
        # Règle la taille initiale.
        if _termios_mod is not None and fcntl is not None:
            try:
                winsize = struct.pack("HHHH", rows, cols, 0, 0)
                fcntl.ioctl(master_fd, termios.TIOCSWINSZ, winsize)
            except OSError:
                pass
        pid = os.fork()
        if pid == 0:
            # Processus fils : détachement, redirection, privilèges, exec.
            try:
                os.close(master_fd)
                os.setsid()
                if hasattr(termios, "TIOCSCTTY") and fcntl is not None:
                    try:
                        fcntl.ioctl(slave_fd, termios.TIOCSCTTY, 0)
                    except OSError:
                        pass
                os.dup2(slave_fd, 0)
                os.dup2(slave_fd, 1)
                os.dup2(slave_fd, 2)
                if slave_fd > 2:
                    os.close(slave_fd)
                uid, gid = self.user_uid_gid(user)
                os.setgid(gid)
                os.setuid(uid)
                os.execvp(shell, [shell, "-l"] if shell.endswith("bash") else [shell])
            except Exception:
                os._exit(127)
        os.close(slave_fd)
        return master_fd, pid

    def resize(self, master_fd: int, cols: int, rows: int) -> None:
        if fcntl is None or _termios_mod is None:  # pragma: no cover
            raise OSError("termios indisponible")
        winsize = struct.pack("HHHH", rows, cols, 0, 0)
        fcntl.ioctl(master_fd, _termios_mod.TIOCSWINSZ, winsize)

    def close(self, master_fd: int, pid: int) -> None:
        try:
            os.kill(pid, signal.SIGHUP)
        except (OSError, ProcessLookupError):
            pass
        # Attente courte puis SIGKILL.
        for _ in range(50):
            try:
                waited, _ = os.waitpid(pid, os.WNOHANG)
                if waited:
                    break
            except ChildProcessError:
                break
            time.sleep(0.1)
        else:
            try:
                os.kill(pid, signal.SIGKILL)
            except (OSError, ProcessLookupError):
                pass
            try:
                os.waitpid(pid, 0)
            except ChildProcessError:
                pass
        try:
            os.close(master_fd)
        except OSError:
            pass


def _send_fd_scm_rights(master_fd: int, socket_path: str) -> bool:
    """Envoie un descripteur via SCM_RIGHTS sur un socket UNIX auxiliaire.

    Renvoie True si l'envoi a réussi. En cas d'échec, le descripteur reste
    ouvert côté broker (le backend se rabattra sur le terminal nova).
    """
    if not hasattr(socket, "AF_UNIX"):
        return False
    try:
        sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        sock.settimeout(5.0)
        sock.connect(socket_path)
        # Format SCM_RIGHTS : message vide + descripteur.
        sock.sendmsg(
            [b"\x00"],
            [(socket.SOL_SOCKET, socket.SCM_RIGHTS, struct.pack("i", master_fd))],
        )
        sock.close()
        return True
    except (OSError, socket.error):
        try:
            sock.close()
        except Exception:
            pass
        return False



@dataclass
class Decision:
    uid: int
    username: str
    action: str
    result: str
    duration: float


class Broker:
    def __init__(
        self,
        config: Config,
        *,
        resolver: Resolver | None = None,
        runner: Callable[[list[str], float], tuple[int, str, str]] | None = None,
        pam: PamAuthenticator | None = None,
        pty_spawner: PtySpawner | None = None,
        logger: logging.Logger | None = None,
        clock: Callable[[], float] = time.monotonic,
        managed_units: Callable[[str], bool] | None = None,
    ) -> None:
        self.config = config
        self.resolver = resolver or Resolver()
        self.runner = runner or default_runner
        self.pam = pam or PamAuthenticator()
        self.logger = logger or logging.getLogger("nova-broker")
        self.clock = clock
        self.limiter = RateLimiter(config.rate_limit_per_minute)
        self._managed_units = managed_units or self._read_managed_units
        self.pty_spawner = pty_spawner if pty_spawner is not None else PtySpawner()
        self.pty_sessions: dict[str, PtySession] = {}
        self.pty_lock = threading.Lock()
        self.pty_max_per_user = 4
        self.pty_idle_timeout = 900.0
        self.pty_socket_path = "/run/nova/pty.sock"
        self._shells_cache: set[str] | None = None

    # -- gestion des unités ------------------------------------------------
    def _read_managed_units(self, unit: str) -> bool:
        try:
            with open(self.config.managed_units_file, "r", encoding="utf-8") as handle:
                for line in handle:
                    entry = line.split("#", 1)[0].strip()
                    if entry == unit:
                        return True
        except OSError:
            return False
        return False

    # -- audit -------------------------------------------------------------
    def audit(self, decision: Decision) -> None:
        self.logger.info(
            "uid=%s user=%s action=%s result=%s duration=%.3fs",
            decision.uid,
            decision.username,
            decision.action,
            decision.result,
            decision.duration,
        )

    # -- autorisation ------------------------------------------------------
    def authorize(self, peer: Peer) -> tuple[str, str, str]:
        if peer.uid == 0:
            raise BrokerError("root_forbidden", "root ne peut pas utiliser le broker", status="denied")
        if peer.uid < 1000:
            raise BrokerError("uid_forbidden", "compte système refusé", status="denied")
        username = self.resolver.username(peer.uid)
        if not username:
            raise BrokerError("uid_forbidden", "compte inconnu", status="denied")
        groups = self.resolver.groups(username, peer.gid)
        role = role_for_groups(groups)
        if role is None:
            raise BrokerError("group_forbidden", "aucun groupe NOVA", status="denied")
        return username, role, username

    # -- requête -----------------------------------------------------------
    def handle_line(self, peer: Peer, raw: bytes) -> dict[str, Any]:
        started = self.clock()
        username = ""
        action_name = ""
        try:
            if len(raw) > MAX_LINE_BYTES:
                raise BrokerError("line_too_long", "requête trop longue")
            if not self.limiter.allow(peer.uid, started):
                raise BrokerError("rate_limited", "trop de requêtes, réessayez dans une minute")
            username, role, _ = self.authorize(peer)
            if not raw.strip():
                raise BrokerError("bad_request", "requête vide")
            try:
                payload = json.loads(raw.decode("utf-8"))
            except (UnicodeDecodeError, json.JSONDecodeError):
                raise BrokerError("bad_request", "JSON invalide") from None
            if not isinstance(payload, dict):
                raise BrokerError("bad_request", "objet JSON attendu")
            if payload.get("v") != PROTOCOL_VERSION:
                raise BrokerError("bad_request", "version de protocole non gérée")
            action_name = payload.get("action")
            if not isinstance(action_name, str) or not action_name:
                raise BrokerError("bad_request", "action manquante")
            action = self.config.actions.get(action_name)
            if action is None:
                raise BrokerError("unknown_action", f"action inconnue : {action_name}")
            if ROLE_RANK[role] < ROLE_RANK[action.role]:
                raise BrokerError("forbidden_role", f"rôle {action.role} requis")
            data = self.run_action(action, payload.get("params", {}), peer=peer, username=username, role=role)
            self.audit(Decision(peer.uid, username, action_name, "ok", self.clock() - started))
            return {"ok": True, "data": data}
        except BrokerError as exc:
            self.audit(
                Decision(peer.uid, username, action_name or "?", f"{exc.status}:{exc.code}", self.clock() - started)
            )
            return {"ok": False, "error": exc.code, "message": exc.message}
        except Exception:
            self.logger.error("uid=%s user=%s action=%s result=internal", peer.uid, username, action_name or "?")
            return {"ok": False, "error": "internal", "message": "erreur interne du broker"}

    def run_action(self, action: Action, raw_params: Any, peer: Peer | None = None, username: str = "", role: str = "") -> dict[str, Any]:
        if raw_params is None:
            raw_params = {}
        if not isinstance(raw_params, dict):
            raise BrokerError("invalid_param", "objet de paramètres attendu")
        unknown = [key for key in raw_params if key not in action.params]
        if unknown:
            raise BrokerError("invalid_param", f"paramètre inconnu : {unknown[0]}")
        values: dict[str, str] = {}
        for name, spec in action.params.items():
            if name not in raw_params:
                if not spec.required:
                    if spec.type in ("text", "secret"):
                        values[name] = ""
                    elif spec.type == "int":
                        values[name] = str(spec.minimum)
                    else:
                        raise BrokerError("invalid_param", f"paramètre « {name} » manquant")
                    continue
                raise BrokerError("invalid_param", f"paramètre « {name} » manquant")
            values[name] = spec.validate(name, raw_params[name])

        if action.handler == "pam":
            return self._run_pam(values)

        if action.handler == "pty":
            if peer is None:
                raise BrokerError("internal", "contexte d'appel manquant")
            if action.name == "spawn_pty":
                return self._run_spawn_pty(peer, username, role, values)
            if action.name == "resize_pty":
                return self._run_resize_pty(peer, username, role, values)
            if action.name == "close_pty":
                return self._run_close_pty(peer, username, role, values)
            raise BrokerError("unknown_action", f"action PTY inconnue : {action.name}")

        unit = values.get("unit")
        if "unit" in action.params and unit is not None and not self._managed_units(unit):
            raise BrokerError("forbidden_unit", "unité non gérée par NOVA")

        argv = [action.program]
        for template in action.argv:
            try:
                argv.append(template.format(**values))
            except (KeyError, IndexError):
                raise BrokerError("invalid_config", "substitution impossible") from None
        if any("\x00" in part for part in argv):
            raise BrokerError("invalid_param", "argument invalide")

        try:
            code, stdout, stderr = self.runner(argv, action.timeout)
        except subprocess.TimeoutExpired:
            raise BrokerError("timeout", "délai d'exécution dépassé") from None
        except OSError:
            raise BrokerError("exec_failed", "programme introuvable ou refusé") from None

        if code != 0:
            return {
                "status": "failed",
                "exit_code": code,
                "stderr": _truncate(stderr.strip()),
                "argv": argv[0],
            }
        return {"status": "ok", "exit_code": 0, "stdout": _truncate(stdout), "argv": argv[0]}

    def _run_pam(self, values: dict[str, str]) -> dict[str, Any]:
        username = values.get("username", "")
        password = values.get("password", "")
        started = self.clock()
        if not username or not password:
            raise BrokerError("invalid_param", "identifiants incomplets")
        try:
            ok, error = self.pam.authenticate(username, password)
        except PamUnavailable:
            raise BrokerError("pam_unavailable", "PAM indisponible sur ce serveur") from None
        except Exception:
            ok, error = False, "pam_failed"
        if not ok:
            elapsed = self.clock() - started
            if elapsed < MIN_FAILURE_DELAY:
                time.sleep(MIN_FAILURE_DELAY - elapsed)
            raise BrokerError(error or "pam_failed", "authentification refusée")
        return {"status": "ok", "user": username}

    # -- PTY ---------------------------------------------------------------
    def _valid_shells(self) -> set[str]:
        if self._shells_cache is None:
            self._shells_cache = self.pty_spawner.valid_shells()
        return self._shells_cache

    def _cleanup_idle_sessions(self, now: float | None = None) -> None:
        if now is None:
            now = self.clock()
        with self.pty_lock:
            expired = [
                sid for sid, sess in self.pty_sessions.items()
                if now - sess.last_activity > self.pty_idle_timeout
            ]
            for sid in expired:
                sess = self.pty_sessions.pop(sid)
                try:
                    self.pty_spawner.close(sess.master_fd, sess.pid)
                except Exception:
                    pass
                self.logger.info("uid=%s user=%s action=close_pty result=timeout session=%s", sess.uid, sess.user, sid)

    def _run_spawn_pty(self, peer: Peer, username: str, role: str, values: dict[str, str]) -> dict[str, Any]:
        user = values.get("user", "")
        cols = int(values.get("cols", 80))
        rows = int(values.get("rows", 24))
        shell = values.get("shell", "")

        if not user or user == "root":
            raise BrokerError("invalid_param", "utilisateur cible refusé")
        if pwd is not None:
            try:
                pw = pwd.getpwnam(user)
            except KeyError:
                raise BrokerError("invalid_param", "utilisateur inconnu") from None
            if pw.pw_uid < 1000:
                raise BrokerError("invalid_param", "compte système refusé")
            if pw.pw_uid == 0:
                raise BrokerError("invalid_param", "root refusé")
        if not shell:
            shell = self.pty_spawner.user_shell(user)
        if shell not in self._valid_shells():
            raise BrokerError("invalid_param", "shell non autorisé")
        if cols < 1 or cols > 512 or rows < 1 or rows > 512:
            raise BrokerError("invalid_param", "dimensions invalides")

        self._cleanup_idle_sessions()

        with self.pty_lock:
            user_sessions = [s for s in self.pty_sessions.values() if s.uid == peer.uid]
            if len(user_sessions) >= self.pty_max_per_user:
                raise BrokerError("session_limit", "trop de sessions PTY ouvertes")

        try:
            master_fd, pid = self.pty_spawner.spawn(user, shell, cols, rows)
        except (OSError, RuntimeError) as exc:
            raise BrokerError("pty_failed", f"ouverture du PTY impossible : {exc}") from None

        session_id = _uuid.uuid4().hex
        now = self.clock()
        session = PtySession(
            session_id=session_id,
            uid=peer.uid,
            user=user,
            master_fd=master_fd,
            pid=pid,
            cols=cols,
            rows=rows,
            created_at=now,
            last_activity=now,
            shell=shell,
        )
        with self.pty_lock:
            self.pty_sessions[session_id] = session

        transferred = _send_fd_scm_rights(master_fd, self.pty_socket_path)

        self.logger.info(
            "uid=%s user=%s action=spawn_pty result=ok session=%s target=%s shell=%s transferred=%s",
            peer.uid,
            username,
            session_id,
            user,
            shell,
            transferred,
        )
        return {
            "status": "ok",
            "session_id": session_id,
            "user": user,
            "shell": shell,
            "cols": cols,
            "rows": rows,
            "transferred": transferred,
        }

    def _run_resize_pty(self, peer: Peer, username: str, role: str, values: dict[str, str]) -> dict[str, Any]:
        session_id = values.get("session_id", "")
        cols = int(values.get("cols", 80))
        rows = int(values.get("rows", 24))
        if not session_id:
            raise BrokerError("invalid_param", "session_id manquant")
        if cols < 1 or cols > 512 or rows < 1 or rows > 512:
            raise BrokerError("invalid_param", "dimensions invalides")
        with self.pty_lock:
            session = self.pty_sessions.get(session_id)
        if session is None:
            raise BrokerError("unknown_session", "session PTY inconnue")
        if session.uid != peer.uid:
            raise BrokerError("forbidden_session", "session PTY d'un autre utilisateur")
        try:
            self.pty_spawner.resize(session.master_fd, cols, rows)
        except (OSError, RuntimeError) as exc:
            raise BrokerError("pty_failed", f"redimensionnement impossible : {exc}") from None
        session.cols = cols
        session.rows = rows
        session.last_activity = self.clock()
        return {"status": "ok", "session_id": session_id, "cols": cols, "rows": rows}

    def _run_close_pty(self, peer: Peer, username: str, role: str, values: dict[str, str]) -> dict[str, Any]:
        session_id = values.get("session_id", "")
        if not session_id:
            raise BrokerError("invalid_param", "session_id manquant")
        with self.pty_lock:
            session = self.pty_sessions.pop(session_id, None)
        if session is None:
            return {"status": "ok", "session_id": session_id, "already_closed": True}
        if session.uid != peer.uid:
            with self.pty_lock:
                self.pty_sessions[session_id] = session
            raise BrokerError("forbidden_session", "session PTY d'un autre utilisateur")
        try:
            self.pty_spawner.close(session.master_fd, session.pid)
        except Exception:
            pass
        self.logger.info(
            "uid=%s user=%s action=close_pty result=ok session=%s", peer.uid, username, session_id
        )
        return {"status": "ok", "session_id": session_id}

    def touch_session(self, session_id: str, uid: int) -> bool:
        with self.pty_lock:
            session = self.pty_sessions.get(session_id)
            if session is None or session.uid != uid:
                return False
            session.last_activity = self.clock()
            return True


# --------------------------------------------------------------------------
# Exécution
# --------------------------------------------------------------------------


def default_runner(argv: list[str], timeout: float) -> tuple[int, str, str]:
    completed = subprocess.run(
        argv,
        shell=False,
        timeout=timeout,
        capture_output=True,
        cwd="/",
        env={"PATH": "/usr/sbin:/usr/bin:/sbin:/bin", "LANG": "C.UTF-8", "LC_ALL": "C.UTF-8"},
        check=False,
    )
    stdout = completed.stdout[:MAX_OUTPUT_BYTES].decode("utf-8", "replace")
    stderr = completed.stderr[:MAX_OUTPUT_BYTES].decode("utf-8", "replace")
    return completed.returncode, stdout, stderr


def _truncate(text: str, limit: int = MAX_OUTPUT_BYTES) -> str:
    return text if len(text) <= limit else text[:limit] + "\n[…tronqué]"


# --------------------------------------------------------------------------
# Broker
# --------------------------------------------------------------------------


@dataclass(frozen=True)


# --------------------------------------------------------------------------
# Serveur
# --------------------------------------------------------------------------


class BrokerServer:
    def __init__(self, broker: Broker, logger: logging.Logger | None = None) -> None:
        self.broker = broker
        self.logger = logger or broker.logger
        self._stop = threading.Event()

    def stop(self) -> None:
        self._stop.set()

    def serve(self, socket_path: str | None = None) -> None:
        path = socket_path or self.broker.config.socket_path
        if getattr(os, "geteuid", lambda: -1)() != 0:
            raise SystemExit("nova-broker doit tourner sous root")
        if grp is None:  # pragma: no cover - Windows
            raise SystemExit("grp indisponible : Linux requis")
        try:
            group_id = grp.getgrnam(self.broker.config.socket_group).gr_gid
        except KeyError:
            raise SystemExit(f"groupe {self.broker.config.socket_group} introuvable") from None
        directory = os.path.dirname(path)
        if not os.path.isdir(directory):
            raise SystemExit(f"dossier {directory} absent (créé par tmpfiles.d)")
        if os.path.exists(path):
            os.unlink(path)
        old_umask = os.umask(0o007)
        server = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        try:
            server.bind(path)
            os.chmod(path, 0o660)
            os.chown(path, 0, group_id)
            server.listen(16)
            server.settimeout(0.5)
            for sig in (signal.SIGTERM, signal.SIGINT):
                signal.signal(sig, lambda *_: self.stop())
            self.logger.info("nova-broker démarré sur %s", path)
            while not self._stop.is_set():
                try:
                    connection, _ = server.accept()
                except socket.timeout:
                    continue
                except OSError:
                    break
                threading.Thread(target=self._handle, args=(connection,), daemon=True).start()
        finally:
            server.close()
            try:
                os.unlink(path)
            except OSError:
                pass
            os.umask(old_umask)
            self.logger.info("nova-broker arrêté")

    def _handle(self, connection: socket.socket) -> None:
        try:
            connection.settimeout(READ_TIMEOUT_SECONDS)
            peer = peer_credentials(connection)
            chunks = bytearray()
            while len(chunks) <= MAX_LINE_BYTES:
                try:
                    block = connection.recv(4096)
                except socket.timeout:
                    break
                if not block:
                    break
                chunks.extend(block)
                if b"\n" in block:
                    break
            raw = bytes(chunks).split(b"\n", 1)[0]
            response = self.broker.handle_line(peer, raw)
            connection.sendall(json.dumps(response, ensure_ascii=False).encode("utf-8") + b"\n")
        except OSError:
            pass
        finally:
            try:
                connection.close()
            except OSError:
                pass


# --------------------------------------------------------------------------
# Journalisation
# --------------------------------------------------------------------------


def build_logger(name: str = "nova-broker") -> logging.Logger:
    logger = logging.getLogger(name)
    logger.setLevel(logging.INFO)
    if logger.handlers:
        return logger
    try:
        from logging.handlers import SysLogHandler

        handler: logging.Handler = SysLogHandler(address="/dev/log", facility=SysLogHandler.LOG_AUTH)
    except OSError:
        handler = logging.StreamHandler(stream=sys.stderr)
    handler.setFormatter(logging.Formatter("nova-broker[%(process)d]: %(message)s"))
    logger.addHandler(handler)
    return logger


# --------------------------------------------------------------------------
# CLI
# --------------------------------------------------------------------------


def describe(config: Config) -> str:
    lines = [f"socket      : {config.socket_path}", f"groupe      : {config.socket_group}"]
    lines.append(f"unités      : {config.managed_units_file}")
    lines.append(f"débit       : {config.rate_limit_per_minute}/min")
    lines.append("actions     :")
    for name in sorted(config.actions):
        action = config.actions[name]
        if action.handler == "pam":
            lines.append(f"  {name:<24} rôle={action.role:<9} PAM service=nova")
        else:
            lines.append(f"  {name:<24} rôle={action.role:<9} {action.program} {' '.join(action.argv)}".rstrip())
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Broker privilégié de NOVA Server Manager")
    parser.add_argument("--config", default=DEFAULT_CONFIG)
    parser.add_argument("--socket", default=None)
    parser.add_argument("--check-config", action="store_true")
    parser.add_argument("--print-actions", action="store_true")
    args = parser.parse_args(argv)

    try:
        config = load_config(args.config)
    except ConfigError as exc:
        print(f"configuration invalide : {exc}", file=sys.stderr)
        return 2

    if args.check_config or args.print_actions:
        print(describe(config))
        return 0

    logger = build_logger()
    broker = Broker(config, logger=logger)
    BrokerServer(broker, logger).serve(args.socket)
    return 0


if __name__ == "__main__":
    sys.exit(main())
