"""Chemins, noms et écritures sécurisées pour NOVA AI Studio."""
from __future__ import annotations

import hashlib
import json
import os
import re
import shutil
import tempfile
import unicodedata
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

from app.ai.errors import AIError
from app.core.config import get_settings

PROJECT_ID_RE = re.compile(r"^[a-z0-9][a-z0-9-]{0,47}$")
ENTRY_NAME_RE = re.compile(r"^[A-Za-z0-9À-ÖØ-öø-ÿ_][A-Za-z0-9À-ÖØ-öø-ÿ_.\- ]{0,79}$")

# Éléments internes jamais exposés ni modifiables via l'explorateur.
INTERNAL_TOP_DIRS = {".venv", ".git", ".history", "__pycache__", ".pytest_cache", ".mypy_cache", ".ruff_cache"}
INTERNAL_ANY_DIRS = {"__pycache__", ".pytest_cache", ".mypy_cache", ".ruff_cache"}
DENIED_BASENAMES = {".git", ".history", ".venv"}
SECRET_SUFFIXES = (".pem", ".key", ".p12", ".pfx", ".crt", ".env")
SECRET_NAMES = {".env", ".env.local", ".env.production", "credentials.json", "secrets.json", "tokens.json", "token.json"}


def utcnow_iso() -> str:
    return datetime.now(timezone.utc).isoformat()


def compact_ts() -> str:
    return datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%S")


def slugify(value: str, fallback: str = "element", max_len: int = 48) -> str:
    text = unicodedata.normalize("NFKD", value or "").encode("ascii", "ignore").decode("ascii").lower()
    text = re.sub(r"[^a-z0-9]+", "-", text).strip("-")
    text = re.sub(r"-{2,}", "-", text)[:max_len].strip("-")
    return text or fallback


def ai_root() -> Path:
    root = get_settings().resolved_ai_dir
    (root / "projects").mkdir(parents=True, exist_ok=True)
    return root


def projects_root() -> Path:
    return ai_root() / "projects"


def validate_project_id(project_id: str) -> str:
    if not isinstance(project_id, str) or not PROJECT_ID_RE.match(project_id):
        raise AIError("Identifiant de projet invalide.", 400)
    return project_id


def project_dir(project_id: str) -> Path:
    pid = validate_project_id(project_id)
    path = (projects_root() / pid).resolve()
    root = projects_root().resolve()
    if path.parent != root or not path.is_dir():
        raise AIError("Projet introuvable.", 404)
    return path


def validate_entry_name(name: str) -> str:
    if not isinstance(name, str):
        raise AIError("Nom invalide.", 400)
    name = name.strip()
    if not name or name in (".", "..") or "/" in name or "\\" in name or "\x00" in name:
        raise AIError("Nom de fichier invalide.", 400)
    if name.startswith(".") and name not in (".gitignore", ".gitkeep"):
        raise AIError("Les fichiers cachés ne sont pas autorisés.", 400)
    if not ENTRY_NAME_RE.match(name):
        raise AIError("Nom invalide (lettres, chiffres, espaces, . _ - ; 80 caractères maximum).", 400)
    return name


def is_secret_name(name: str) -> bool:
    low = name.lower()
    if low in SECRET_NAMES or low.startswith(".env") or low.endswith(".env"):
        return True
    return low.endswith(SECRET_SUFFIXES)


def check_not_secret(name: str) -> None:
    if is_secret_name(name):
        raise AIError("Ce nom correspond à un fichier sensible et est refusé.", 400)


def normalize_rel(rel: str, *, allow_empty: bool = False) -> str:
    """Normalise un chemin relatif de projet en chemin POSIX sûr (sans '..')."""
    if rel is None:
        rel = ""
    if not isinstance(rel, str):
        raise AIError("Chemin invalide.", 400)
    raw = rel.replace("\\", "/").strip()
    if "\x00" in raw:
        raise AIError("Chemin invalide.", 400)
    while raw.startswith("./"):
        raw = raw[2:]
    raw = raw.strip("/")
    if raw in ("", "."):
        if allow_empty:
            return ""
        raise AIError("Chemin requis.", 400)
    text = unicodedata.normalize("NFC", raw)
    parts: list[str] = []
    for part in text.split("/"):
        if part in ("", "."):
            continue
        if part == "..":
            raise AIError("Chemin remontant interdit.", 400)
        if ":" in part or "\x00" in part:
            raise AIError("Chemin invalide.", 400)
        parts.append(part)
    if not parts:
        if allow_empty:
            return ""
        raise AIError("Chemin requis.", 400)
    return "/".join(parts)


def resolve_in(root: Path, rel: str, *, allow_root: bool = False) -> Path:
    """Résout un chemin relatif dans root et vérifie qu'il ne sort pas de root."""
    base = root.resolve()
    normalized = normalize_rel(rel, allow_empty=allow_root)
    target = (base / normalized).resolve() if normalized else base
    if target != base and base not in target.parents:
        raise AIError("Chemin hors du périmètre autorisé.", 400)
    return target


def project_rel(project_id: str, rel: str, *, allow_empty: bool = False) -> tuple[Path, str]:
    root = project_dir(project_id)
    normalized = normalize_rel(rel, allow_empty=allow_empty)
    target = resolve_in(root, normalized, allow_root=allow_empty)
    if target == root and not allow_empty:
        raise AIError("Chemin requis.", 400)
    return target, normalized


def check_writable_rel(normalized: str) -> None:
    """Interdit l'écriture dans les dossiers internes et sur les fichiers sensibles."""
    if not normalized:
        raise AIError("Chemin requis.", 400)
    parts = normalized.split("/")
    if parts[0] in DENIED_BASENAMES or any(p in INTERNAL_ANY_DIRS for p in parts[:-1]):
        raise AIError("Ce dossier interne est protégé.", 403)
    if any(p.startswith(".") for p in parts[:-1]):
        raise AIError("Les dossiers cachés ne sont pas autorisés.", 400)
    if parts[0] == "project.json" or normalized == "project.json":
        raise AIError("Les métadonnées du projet sont protégées.", 403)
    check_not_secret(parts[-1])


def rel_from_root(root: Path, target: Path) -> str:
    return target.resolve().relative_to(root.resolve()).as_posix()


def human_size(num: int | float) -> str:
    value = float(num)
    for unit in ("o", "Kio", "Mio", "Gio", "Tio"):
        if value < 1024 or unit == "Tio":
            return f"{value:.0f} {unit}" if unit == "o" else f"{value:.1f} {unit}"
        value /= 1024
    return f"{value:.1f} Tio"


def atomic_write_text(path: Path, content: str) -> None:
    atomic_write_bytes(path, content.encode("utf-8"))


def atomic_write_bytes(path: Path, data: bytes) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp_name = tempfile.mkstemp(prefix=".nova-tmp-", dir=str(path.parent))
    try:
        with os.fdopen(fd, "wb") as handle:
            handle.write(data)
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(tmp_name, path)
    finally:
        if os.path.exists(tmp_name):
            try:
                os.unlink(tmp_name)
            except OSError:
                pass


def read_json(path: Path, default: Any = None) -> Any:
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError, TypeError):
        return default


def write_json(path: Path, data: Any) -> None:
    atomic_write_text(path, json.dumps(data, ensure_ascii=False, indent=2, default=str))


def dir_size_bytes(path: Path, *, skip: set[str] | None = None, max_files: int = 20000) -> int:
    skip = skip or set()
    total = 0
    count = 0
    if not path.exists():
        return 0
    for dirpath, dirnames, filenames in os.walk(path):
        dirnames[:] = [d for d in dirnames if d not in skip]
        for name in filenames:
            count += 1
            if count > max_files:
                return total
            try:
                total += (Path(dirpath) / name).stat().st_size
            except OSError:
                continue
    return total


def copy_project_tree(src: Path, dst: Path) -> None:
    """Copie un projet sans les éléments internes lourds."""
    skip = INTERNAL_TOP_DIRS | {"logs"}
    dst.mkdir(parents=True, exist_ok=True)
    for entry in src.iterdir():
        if entry.name in skip or entry.is_symlink():
            continue
        target = dst / entry.name
        if entry.is_dir():
            shutil.copytree(entry, target, ignore=shutil.ignore_patterns("__pycache__", "*.pyc", ".history", ".venv"), symlinks=False)
        elif entry.is_file():
            shutil.copy2(entry, target)
    logs = dst / "logs"
    logs.mkdir(exist_ok=True)


def file_sha1(text: str) -> str:
    return hashlib.sha1(text.encode("utf-8")).hexdigest()
