"""Registre des serveurs Minecraft geres par NOVA (ajout / detection)."""

from __future__ import annotations

import json
import os
import re
import uuid
from dataclasses import asdict, dataclass, field
from pathlib import Path
from typing import Any

from app.core.config import get_settings
from app.services import command_runner as cr


@dataclass
class MinecraftServer:
    id: str
    label: str
    directory: str
    unit: str | None = None
    rcon_host: str = "127.0.0.1"
    rcon_port: int = 25575
    rcon_password: str | None = None
    minecraft_version: str = ""
    neoforge_version: str = ""
    java_version: str = ""
    created_at: str = ""


_UNIT_RE = re.compile(r"^[A-Za-z0-9_.@:\\-]+\.service$")


def _path() -> Path:
    return get_settings().data_dir / "minecraft_servers.json"


def _load_raw() -> list[dict[str, Any]]:
    p = _path()
    if not p.exists():
        return []
    try:
        data = json.loads(p.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return []
    if not isinstance(data, list):
        return []
    return [x for x in data if isinstance(x, dict)]


def _save_raw(items: list[dict[str, Any]]) -> None:
    p = _path()
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text(json.dumps(items, indent=2, ensure_ascii=False), encoding="utf-8")


def _from_dict(d: dict[str, Any]) -> MinecraftServer:
    return MinecraftServer(
        id=str(d.get("id") or uuid.uuid4().hex),
        label=str(d.get("label") or "Minecraft"),
        directory=str(d.get("directory") or ""),
        unit=(str(d["unit"]) if d.get("unit") else None),
        rcon_host=str(d.get("rcon_host") or "127.0.0.1"),
        rcon_port=int(d.get("rcon_port") or 25575),
        rcon_password=(str(d["rcon_password"]) if d.get("rcon_password") else None),
        minecraft_version=str(d.get("minecraft_version") or ""),
        neoforge_version=str(d.get("neoforge_version") or ""),
        java_version=str(d.get("java_version") or ""),
        created_at=str(d.get("created_at") or ""),
    )


def list_servers() -> list[MinecraftServer]:
    return [_from_dict(d) for d in _load_raw()]


def get_server(server_id: str) -> MinecraftServer | None:
    for d in _load_raw():
        if str(d.get("id")) == str(server_id):
            return _from_dict(d)
    return None


def add_server(
    *,
    label: str,
    directory: str,
    unit: str | None = None,
    rcon_host: str | None = None,
    rcon_port: int | None = None,
    minecraft_version: str = "",
    neoforge_version: str = "",
    java_version: str = "",
) -> MinecraftServer:
    label = (label or "").strip()
    directory = (directory or "").strip()
    if not label:
        raise ValueError("Libelle requis.")
    if not directory:
        raise ValueError("Dossier requis.")
    path = Path(directory).expanduser()
    if not path.is_dir():
        raise ValueError(f"Dossier introuvable : {directory}")
    directory = str(path.resolve())
    if unit:
        unit = unit.strip()
        if not _UNIT_RE.match(unit):
            raise ValueError(f"Unite systemd invalide : {unit}")
    if rcon_port is not None and not (1 <= int(rcon_port) <= 65535):
        raise ValueError("Port RCON invalide.")
    from datetime import datetime, timezone

    entry = MinecraftServer(
        id=uuid.uuid4().hex,
        label=label,
        directory=directory,
        unit=unit or None,
        rcon_host=(rcon_host or "127.0.0.1"),
        rcon_port=int(rcon_port or 25575),
        minecraft_version=minecraft_version or "",
        neoforge_version=neoforge_version or "",
        java_version=java_version or "",
        created_at=datetime.now(timezone.utc).isoformat(),
    )
    items = _load_raw()
    items.append(asdict(entry))
    _save_raw(items)
    return entry


def remove_server(server_id: str) -> bool:
    items = _load_raw()
    new = [d for d in items if str(d.get("id")) != str(server_id)]
    if len(new) == len(items):
        return False
    _save_raw(new)
    return True


def default_server() -> MinecraftServer:
    s = get_settings()
    return MinecraftServer(
        id="default",
        label=s.minecraft_label,
        directory=str(s.minecraft_dir),
        unit=s.minecraft_unit,
        rcon_host=s.rcon_host,
        rcon_port=s.rcon_port,
        rcon_password=s.rcon_password,
        minecraft_version=s.minecraft_version,
        neoforge_version=s.minecraft_neoforge_version,
        java_version=s.minecraft_java_version,
    )




def _is_minecraft_dir(path: Path) -> bool:
    try:
        if (path / "server.properties").is_file():
            return True
        if (path / "eula.txt").is_file():
            return True
        if (path / "mods").is_dir() and (path / "config").is_dir():
            return True
    except OSError:
        return False
    return False


async def detect_candidates() -> list[dict[str, Any]]:
    """Detecte des serveurs Minecraft existants (systeme de fichiers + systemd)."""
    results: list[dict[str, Any]] = []
    seen: set[str] = set()

    def add(directory: str, unit: str | None, source: str, label_hint: str = ""):
        try:
            rp = str(Path(directory).resolve())
        except OSError:
            rp = directory
        key = (rp, unit or "")
        if key in seen:
            return
        seen.add(key)
        name = label_hint.strip() or Path(rp).name or "Minecraft"
        results.append({
            "label": name,
            "directory": rp,
            "unit": unit,
            "source": source,
        })

    # --- Systeme de fichiers ---
    roots = ["/home", "/opt", "/srv", "/var/lib", "/root", "/mnt", "/data", "/opt/minecraft"]
    for root in roots:
        base = Path(root)
        if not base.exists() or not base.is_dir():
            continue
        # BFS jusqu'a profondeur 3
        level = [base]
        for depth in range(3):
            next_level: list[Path] = []
            for d in level:
                try:
                    for child in d.iterdir():
                        if not child.is_dir():
                            continue
                        # eviter les dossiers systeme lourds
                        if child.name.startswith("."):
                            continue
                        if _is_minecraft_dir(child):
                            add(str(child), None, "filesystem")
                        if len(results) >= 60:
                            break
                        next_level.append(child)
                except (PermissionError, OSError):
                    continue
            level = next_level
            if len(results) >= 60:
                break

    # --- systemd ---
    try:
        res = await cr.run_command(
            [get_settings().systemctl_bin, "list-units", "--type=service", "--all", "--plain", "--no-legend", "--no-pager"],
            timeout=20,
        )
    except Exception:
        res = None
    if res is not None and res.ok:
        for line in res.stdout.splitlines():
            line = line.strip().lstrip("●").strip()
            if not line:
                continue
            parts = line.split(None, 4)
            if len(parts) < 1 or not parts[0].endswith(".service"):
                continue
            unit = parts[0]
            desc = parts[4] if len(parts) > 4 else ""
            text = (unit + " " + desc).lower()
            if not any(k in text for k in ("minecraft", "forge", "neoforge", "fabric", "paper", "spigot", "mcserver")):
                continue
            # obtenir WorkingDirectory
            wdir = None
            try:
                show = await cr.run_command(
                    [get_settings().systemctl_bin, "show", unit, "--property=WorkingDirectory,Description", "--no-pager"],
                    timeout=10,
                )
                if show.ok:
                    for l in show.stdout.splitlines():
                        if l.startswith("WorkingDirectory="):
                            wdir = l.split("=", 1)[1].strip() or None
                        if l.startswith("Description=") and not desc:
                            desc = l.split("=", 1)[1].strip()
            except Exception:
                pass
            if wdir and Path(wdir).is_dir():
                add(wdir, unit, "systemd", desc or unit.replace(".service", ""))
            else:
                # unite sans dossier connu : on ne cree pas de faux chemin
                pass

    # dedup final par (directory, unit)
    uniq: list[dict[str, Any]] = []
    seen2: set[tuple[str, str | None]] = set()
    for c in results:
        key = (c["directory"], c.get("unit"))
        if key in seen2:
            continue
        seen2.add(key)
        uniq.append(c)
    return uniq[:80]


def resolve(server_id: str | None) -> MinecraftServer:
    if not server_id or server_id == "default":
        return default_server()
    found = get_server(server_id)
    if found is None:
        raise KeyError(f"Serveur inconnu : {server_id}")
    return found
