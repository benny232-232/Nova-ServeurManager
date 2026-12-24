"""Exécution de commandes système contrôlées.

Aucune commande n'est jamais passée par un shell (pas de shell=True).
Les commandes privilégiées passent par sudo -n (sans mot de passe) uniquement
sur les helpers et commandes explicitement autorisés dans /etc/sudoers.d/nova.
"""
from __future__ import annotations

import asyncio
import os
import shlex
import time
from dataclasses import dataclass

from app.core.config import get_settings


@dataclass
class CommandResult:
    args: list[str]
    returncode: int
    stdout: str
    stderr: str
    duration: float
    timed_out: bool = False

    @property
    def ok(self) -> bool:
        return self.returncode == 0 and not self.timed_out

    @property
    def output(self) -> str:
        return (self.stdout or "") + (("\n" + self.stderr) if self.stderr else "")


def sudo_prefix() -> list[str]:
    settings = get_settings()
    return ["sudo", "-n"] if settings.use_sudo else []


def helper_command(name: str, *args: str) -> list[str]:
    """Commande vers un helper root contrôlé (/usr/local/sbin/nova-*)."""
    settings = get_settings()
    path = os.path.join(settings.helper_dir, name)
    return [*sudo_prefix(), path, *args]


def privileged_command(*args: str) -> list[str]:
    return [*sudo_prefix(), *args]


def _base_env(extra: dict[str, str] | None = None) -> dict[str, str]:
    env = {
        "PATH": "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
        "LC_ALL": "C.UTF-8",
        "LANG": "C.UTF-8",
        "TERM": "dumb",
    }
    if os.environ.get("HOME"):
        env["HOME"] = os.environ["HOME"]
    if extra:
        env.update(extra)
    return env


def _render(args: list[str]) -> str:
    return " ".join(shlex.quote(a) for a in args)


async def run_command(
    args: list[str],
    *,
    timeout: float = 30.0,
    input_data: str | None = None,
    env: dict[str, str] | None = None,
) -> CommandResult:
    """Exécute une commande sans shell et retourne le résultat complet."""
    start = time.monotonic()
    if not args:
        return CommandResult([], 1, "", "Commande vide", 0.0)
    try:
        proc = await asyncio.create_subprocess_exec(
            *args,
            stdin=asyncio.subprocess.PIPE if input_data is not None else asyncio.subprocess.DEVNULL,
            stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.PIPE,
            env=_base_env(env),
        )
    except FileNotFoundError as exc:
        return CommandResult(args, 127, "", f"Commande introuvable : {exc}", time.monotonic() - start)
    except PermissionError as exc:
        return CommandResult(args, 126, "", f"Permission refusée : {exc}", time.monotonic() - start)
    try:
        stdout_b, stderr_b = await asyncio.wait_for(
            proc.communicate(input_data.encode("utf-8") if input_data is not None else None),
            timeout=timeout,
        )
        return CommandResult(
            args,
            proc.returncode if proc.returncode is not None else 1,
            stdout_b.decode("utf-8", "replace"),
            stderr_b.decode("utf-8", "replace"),
            time.monotonic() - start,
        )
    except asyncio.TimeoutError:
        try:
            proc.kill()
            await proc.wait()
        except ProcessLookupError:
            pass
        return CommandResult(args, 124, "", "Délai d'exécution dépassé", time.monotonic() - start, timed_out=True)


def run_command_sync(
    args: list[str],
    *,
    timeout: float = 30.0,
    input_data: str | None = None,
    env: dict[str, str] | None = None,
) -> CommandResult:
    """Version synchrone (utilisée par les collecteurs en thread)."""
    import subprocess

    start = time.monotonic()
    if not args:
        return CommandResult([], 1, "", "Commande vide", 0.0)
    try:
        completed = subprocess.run(
            args,
            input=input_data.encode("utf-8") if input_data is not None else None,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            timeout=timeout,
            env=_base_env(env),
            check=False,
        )
        return CommandResult(
            args,
            completed.returncode,
            completed.stdout.decode("utf-8", "replace"),
            completed.stderr.decode("utf-8", "replace"),
            time.monotonic() - start,
        )
    except FileNotFoundError as exc:
        return CommandResult(args, 127, "", f"Commande introuvable : {exc}", time.monotonic() - start)
    except subprocess.TimeoutExpired:
        return CommandResult(args, 124, "", "Délai d'exécution dépassé", time.monotonic() - start, timed_out=True)
    except PermissionError as exc:
        return CommandResult(args, 126, "", f"Permission refusée : {exc}", time.monotonic() - start)


def error_summary(result: CommandResult) -> str:
    """Message d'erreur court et lisible (sans exposer de secrets)."""
    text = (result.stderr or result.stdout or "").strip()
    first_lines = [line for line in text.splitlines() if line.strip()][:3]
    return " | ".join(first_lines) or f"Code de sortie {result.returncode}"
