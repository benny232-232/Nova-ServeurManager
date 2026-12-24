"""Gestion du serveur Minecraft Celestech (service systemd + RCON + fichiers)."""
from __future__ import annotations

import asyncio
import os
import re
from pathlib import Path
from typing import Any

from app.core.config import get_settings
from app.monitoring.collector import get_process_tree_usage
from app.minecraft.rcon import RconError, rcon_execute
from app.minecraft import registry
from app.services import systemd
from app.services.secrets_filter import redact_secrets

PASSWORD_MASK = "••••••••"
_PLAYERS_RE = re.compile(r"There are\s+(\d+)\s*(?:of a max of|/)\s*(\d+)\s+players online:?\s*(.*)", re.IGNORECASE)
_COLOR_RE = re.compile(r"§.")


class MinecraftError(Exception):
    pass


def properties_path(server_id: str | None = None) -> Path:
    server = registry.resolve(server_id)
    return Path(server.directory) / "server.properties"


def read_server_properties(server_id: str | None = None) -> dict[str, str]:
    props: dict[str, str] = {}
    path = properties_path(server_id)
    try:
        for line in path.read_text(encoding="utf-8", errors="replace").splitlines():
            stripped = line.strip()
            if not stripped or stripped.startswith("#") or "=" not in stripped:
                continue
            key, value = stripped.split("=", 1)
            props[key.strip()] = value.strip()
    except OSError:
        pass
    return props


def read_rcon_config(server_id: str | None = None) -> dict[str, Any]:
    settings = get_settings()
    server = registry.resolve(server_id)
    props = read_server_properties(server_id)
    if server.rcon_password:
        return {
            "configured": True,
            "enabled": True,
            "host": server.rcon_host,
            "port": server.rcon_port,
            "password": server.rcon_password,
            "source": "env" if server.id == "default" else "registry",
            "reason": None,
        }
    enabled = str(props.get("enable-rcon", "false")).lower() == "true"
    password = props.get("rcon.password", "") or ""
    try:
        port = int(props.get("rcon.port", server.rcon_port))
    except ValueError:
        port = server.rcon_port
    host = server.rcon_host
    reason = None
    if not enabled:
        reason = "RCON est désactivé dans server.properties (enable-rcon=false)."
    elif not password:
        reason = "Aucun mot de passe RCON n'est défini dans server.properties."
    configured = enabled and bool(password)
    return {
        "configured": configured,
        "enabled": enabled,
        "host": host,
        "port": port,
        "password": password,
        "source": "server.properties",
        "reason": reason,
    }


def read_rcon_password(server_id: str | None = None) -> str | None:
    cfg = read_rcon_config(server_id)
    return cfg["password"] if cfg["password"] else None


def rcon_public_config(server_id: str | None = None) -> dict[str, Any]:
    cfg = read_rcon_config(server_id)
    return {
        "configured": cfg["configured"],
        "enabled": cfg["enabled"],
        "host": cfg["host"],
        "port": cfg["port"],
        "password_configured": bool(cfg["password"]),
        "source": cfg["source"],
        "reason": cfg["reason"],
    }


def mask_server_properties(content: str) -> str:
    lines: list[str] = []
    for line in content.splitlines(keepends=True):
        if re.match(r"^\s*rcon\.password\s*=", line):
            newline = "\n" if line.endswith("\n") else ""
            lines.append(f"rcon.password={PASSWORD_MASK}{newline}")
        else:
            lines.append(line)
    return "".join(lines)


def unmask_server_properties(content: str, server_id: str | None = None) -> str:
    """Si le masque n'a pas été modifié, restaure le vrai mot de passe RCON."""
    password = read_server_properties(server_id).get("rcon.password", "")
    if not password:
        return content
    lines: list[str] = []
    for line in content.splitlines(keepends=True):
        match = re.match(r"^(\s*rcon\.password\s*=\s*)(.*?)(\r?\n)?$", line)
        if match and match.group(2).strip() == PASSWORD_MASK:
            lines.append(f"{match.group(1)}{password}{match.group(3) or ''}")
        else:
            lines.append(line)
    return "".join(lines)


def allowed_commands_help() -> list[str]:
    return [
        "list", "say <message>", "time set day", "weather clear", "save-all", "difficulty <niveau>",
        "gamemode <mode> <joueur>", "whitelist list|add|remove", "op <joueur>", "deop <joueur>",
        "ban <joueur> <raison>", "pardon <joueur>", "stop", "status",
    ]


def _parse_players(output: str, default_max: int | None = None) -> dict[str, Any]:
    match = _PLAYERS_RE.search(output or "")
    if match:
        online = int(match.group(1))
        maximum = int(match.group(2))
        raw_names = match.group(3) or ""
        names = [n.strip() for n in raw_names.split(",") if n.strip()]
        return {"available": True, "online": online, "max": maximum, "names": names, "error": None}
    return {
        "available": False,
        "online": None,
        "max": default_max,
        "names": [],
        "error": "Réponse du serveur Minecraft non reconnue.",
    }


async def execute_console(command: str, server_id: str | None = None) -> str:
    if not isinstance(command, str):
        raise MinecraftError("Commande invalide.")
    cmd = command.strip()
    if not cmd:
        raise MinecraftError("La commande est vide.")
    if len(cmd) > 1000:
        raise MinecraftError("Commande trop longue (1000 caractères maximum).")
    if any(ch in cmd for ch in ("\n", "\r", "\x00")):
        raise MinecraftError("La commande ne doit pas contenir de saut de ligne.")
    cfg = read_rcon_config(server_id)
    if not cfg["configured"]:
        raise MinecraftError(
            "La console Minecraft n'est pas disponible : "
            + (cfg["reason"] or "RCON n'est pas configuré.")
            + " Activez RCON dans server.properties (enable-rcon=true, rcon.password, rcon.port=25575) "
            "puis redémarrez le service celestech."
        )
    try:
        return await rcon_execute(
            cfg["host"], cfg["port"], cfg["password"], cmd, timeout=get_settings().rcon_timeout_seconds
        )
    except RconError as exc:
        raise MinecraftError(str(exc)) from exc


async def get_status(server_id: str | None = None) -> dict[str, Any]:
    settings = get_settings()
    server = registry.resolve(server_id)
    unit_name = server.unit or settings.minecraft_unit
    units = await systemd.get_many([unit_name])
    unit = units[unit_name]
    usage = await asyncio.to_thread(get_process_tree_usage, unit.get("main_pid"))
    rcon_server_id = None if server.id == "default" else server.id
    rcon_cfg = rcon_public_config(rcon_server_id)
    props = read_server_properties(rcon_server_id)
    try:
        default_max = int(props.get("max-players", "")) if props.get("max-players") else None
    except ValueError:
        default_max = None
    players: dict[str, Any] = {"available": False, "online": None, "max": default_max, "names": [], "error": None}
    if not rcon_cfg["configured"]:
        players["error"] = rcon_cfg["reason"] or "RCON non configuré."
    elif not unit.get("active"):
        players["error"] = "Serveur arrêté."
    else:
        try:
            output = await execute_console("list", rcon_server_id)
            players = _parse_players(output, default_max)
        except MinecraftError as exc:
            pw = read_rcon_password(rcon_server_id)
            players["error"] = redact_secrets(str(exc), [pw or ""])

    directory = Path(server.directory)
    key_paths = [
        "mods", "config", "world", "logs", "defaultconfigs",
        "server.properties", "eula.txt", "user_jvm_args.txt",
    ]
    files = [{"name": name, "path": str(directory / name), "exists": (directory / name).exists()} for name in key_paths]

    # Détection facultative de la version Java dans les arguments JVM.
    java_version = server.java_version or settings.minecraft_java_version
    mem_mb = None
    try:
        jvm_args = (directory / "user_jvm_args.txt").read_text(encoding="utf-8", errors="replace")
        m = re.search(r"-Xmx(\d+)([mMgG])", jvm_args)
        if m:
            mem_mb = int(m.group(1)) * (1024 if m.group(2).lower() == "g" else 1)
    except OSError:
        pass

    mc_version = server.minecraft_version or settings.minecraft_version
    nf_version = server.neoforge_version or settings.minecraft_neoforge_version
    label = server.label or settings.minecraft_label

    return {
        "name": label,
        "service": unit_name,
        "directory": str(directory),
        "directory_exists": directory.is_dir(),
        "version": {"minecraft": mc_version, "neoforge": nf_version, "java": java_version},
        "max_memory_mb": mem_mb,
        "unit": unit,
        "status": unit.get("active_state", "unknown"),
        "active": bool(unit.get("active")),
        "failed": bool(unit.get("failed")),
        "uptime_seconds": unit.get("uptime_seconds"),
        "last_start": unit.get("active_since"),
        "last_activity": unit.get("last_change"),
        "main_pid": unit.get("main_pid"),
        "cpu": usage.get("cpu", 0.0),
        "ram_used": usage.get("memory", 0),
        "ram_percent": usage.get("memory_percent", 0.0),
        "process_count": usage.get("process_count", 0),
        "players": players,
        "rcon": rcon_cfg,
        "files": files,
        "console_help": allowed_commands_help(),
    }


def missing_key_paths() -> list[str]:
    settings = get_settings()
    names = ["mods", "config", "world", "logs", "defaultconfigs", "server.properties", "eula.txt", "user_jvm_args.txt"]
    return [n for n in names if not (settings.minecraft_dir / n).exists()]
