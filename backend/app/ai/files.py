"""Gestion des fichiers, historique des versions, diagnostics et formatage Python."""
from __future__ import annotations

import ast
import asyncio
import json
import os
import re
import shutil
import sys
import unicodedata
import uuid
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

from app.ai.diff_utils import unified_diff
from app.ai.errors import AIError
from app.ai.paths import (
    INTERNAL_ANY_DIRS,
    INTERNAL_TOP_DIRS,
    atomic_write_text,
    check_not_secret,
    check_writable_rel,
    compact_ts,
    file_sha1,
    normalize_rel,
    project_dir,
    project_rel,
    read_json,
    rel_from_root,
    resolve_in,
    utcnow_iso,
    validate_entry_name,
    write_json,
)
from app.ai.projects import append_event
from app.core.config import get_settings

TEXT_EXTENSIONS: dict[str, str] = {
    ".py": "python",
    ".md": "markdown",
    ".txt": "plaintext",
    ".json": "json",
    ".csv": "plaintext",
    ".tsv": "plaintext",
    ".yaml": "yaml",
    ".yml": "yaml",
    ".toml": "ini",
    ".ini": "ini",
    ".cfg": "ini",
    ".conf": "ini",
    ".html": "html",
    ".css": "css",
    ".js": "javascript",
    ".ts": "typescript",
    ".sh": "shell",
    ".gitignore": "plaintext",
    ".gitkeep": "plaintext",
}
EDITABLE_EXTENSIONS = set(TEXT_EXTENSIONS) | {"", ".rst", ".env.example"}
CREATE_EXTENSIONS = {".py", ".md", ".txt", ".json", ".csv", ".yaml", ".yml", ".toml", ".ini", ".cfg", ".html", ".css", ".js", ".ts", ".sh"}
HISTORY_DIR = ".history"
MAX_REVISIONS_PER_FILE = 40
RUFF_TIMEOUT = 8.0


# --------------------------------------------------------------------------- arborescence
def _language_for(name: str) -> str:
    lower = name.lower()
    if lower in (".gitignore", ".gitkeep"):
        return "plaintext"
    return TEXT_EXTENSIONS.get(Path(lower).suffix, "plaintext")


def _is_hidden_entry(path: Path) -> bool:
    return any(part in INTERNAL_ANY_DIRS for part in path.parts)


def _is_editable(name: str) -> bool:
    lower = name.lower()
    if lower in (".gitignore", ".gitkeep"):
        return True
    suffix = Path(lower).suffix
    return suffix in EDITABLE_EXTENSIONS


def list_tree(project_id: str) -> list[dict[str, Any]]:
    root = project_dir(project_id)
    counter = {"n": 0}
    max_entries = 3000

    def build(directory: Path) -> list[dict[str, Any]]:
        nodes: list[dict[str, Any]] = []
        try:
            entries = sorted(directory.iterdir(), key=lambda p: (not p.is_dir(), p.name.lower()))
        except OSError:
            return nodes
        for entry in entries:
            if counter["n"] >= max_entries:
                break
            rel_parts = entry.relative_to(root).parts
            if entry.name in INTERNAL_TOP_DIRS or entry.name in INTERNAL_ANY_DIRS or entry.name.startswith(".nova-tmp-"):
                continue
            if entry.is_symlink() or _is_hidden_entry(Path(*rel_parts)):
                continue
            rel = entry.relative_to(root).as_posix()
            counter["n"] += 1
            if entry.is_dir():
                nodes.append(
                    {
                        "name": entry.name,
                        "path": rel,
                        "type": "dir",
                        "children": build(entry),
                    }
                )
            elif entry.is_file():
                try:
                    st = entry.stat()
                    size = st.st_size
                    modified = datetime.fromtimestamp(st.st_mtime, timezone.utc).isoformat()
                except OSError:
                    size, modified = 0, None
                protected = entry.name == "project.json" or entry.name in (".env", "")
                nodes.append(
                    {
                        "name": entry.name,
                        "path": rel,
                        "type": "file",
                        "size": size,
                        "modified_at": modified,
                        "editable": _is_editable(entry.name) and not protected and not check_secret_soft(entry.name),
                        "language": _language_for(entry.name),
                        "protected": protected,
                    }
                )
        return nodes

    return build(root)


def check_secret_soft(name: str) -> bool:
    try:
        check_not_secret(name)
        return False
    except AIError:
        return True


# --------------------------------------------------------------------------- lecture / écriture
def _check_readable(target: Path, rel: str, root: Path) -> None:
    parts = Path(rel).parts
    if any(p in INTERNAL_TOP_DIRS or p in INTERNAL_ANY_DIRS for p in parts):
        raise AIError("Ce fichier interne est protégé.", 403)
    if root.resolve() not in target.resolve().parents:
        raise AIError("Chemin hors du projet.", 400)
    name = target.name
    if name == "project.json":
        raise AIError("Les métadonnées du projet ne sont pas modifiables ici.", 403)
    if check_secret_soft(rel):
        raise AIError("Fichier sensible refusé.", 403)
    if not _is_editable(name):
        raise AIError("Ce type de fichier n'est pas éditable dans NOVA AI Studio.", 415)


def read_file(project_id: str, rel: str) -> dict[str, Any]:
    settings = get_settings()
    root = project_dir(project_id)
    target, normalized = project_rel(project_id, rel)
    if not target.is_file():
        raise AIError("Fichier introuvable.", 404)
    _check_readable(target, normalized, root)
    try:
        size = target.stat().st_size
    except OSError as exc:
        raise AIError("Fichier illisible.", 500) from exc
    if size > settings.ai_max_file_kb * 1024:
        raise AIError(f"Fichier trop volumineux pour l'éditeur ({settings.ai_max_file_kb} Kio maximum).", 413)
    try:
        raw = target.read_bytes()
    except OSError as exc:
        raise AIError("Fichier illisible.", 500) from exc
    if b"\x00" in raw[:4096]:
        raise AIError("Fichier binaire non éditable.", 415)
    try:
        content = raw.decode("utf-8")
    except UnicodeDecodeError as exc:
        raise AIError("Le fichier n'est pas encodé en UTF-8.", 415) from exc
    return {
        "path": normalized,
        "content": content,
        "size": size,
        "modified_at": datetime.fromtimestamp(target.stat().st_mtime, timezone.utc).isoformat(),
        "language": _language_for(target.name),
        "editable": True,
        "sha1": file_sha1(content),
    }


def _validate_content_size(content: str) -> None:
    settings = get_settings()
    if not isinstance(content, str):
        raise AIError("Contenu invalide.", 400)
    if len(content.encode("utf-8")) > settings.ai_max_file_kb * 1024:
        raise AIError(f"Contenu trop volumineux pour l'éditeur ({settings.ai_max_file_kb} Kio maximum).", 413)


def write_file(project_id: str, rel: str, content: str, *, author: str | None = None, message: str | None = None) -> dict[str, Any]:
    root = project_dir(project_id)
    normalized = normalize_rel(rel)
    check_writable_rel(normalized)
    target = resolve_in(root, normalized)
    if target.exists() and target.is_dir():
        raise AIError("Ce chemin est un dossier.", 400)
    suffix = target.suffix.lower()
    if suffix and suffix not in CREATE_EXTENSIONS and target.name not in (".gitignore",):
        raise AIError("Type de fichier non autorisé (Python, Markdown, texte, JSON, CSV, YAML, TOML, INI, HTML, CSS, JS, TS, SH).", 415)
    _validate_content_size(content)
    existed = target.is_file()
    target.parent.mkdir(parents=True, exist_ok=True)
    # Vérifie que le dossier parent ne contient pas de dossier interne caché.
    parent_rel = rel_from_root(root, target.parent) if target.parent != root else ""
    if parent_rel:
        for part in parent_rel.split("/"):
            if part in INTERNAL_TOP_DIRS or part in INTERNAL_ANY_DIRS:
                raise AIError("Dossier interne protégé.", 403)
    atomic_write_text(target, content)
    revision = record_revision(project_id, normalized, content, author=author, message=message or ("Enregistrement" if existed else "Création"))
    append_event(
        project_id,
        "file.saved" if existed else "file.created",
        f"{'Fichier enregistré' if existed else 'Fichier créé'} : {normalized}",
        username=author,
        data={"path": normalized, "revision": revision["id"], "size": len(content.encode("utf-8"))},
    )
    return {
        "path": normalized,
        "size": len(content.encode("utf-8")),
        "modified_at": datetime.fromtimestamp(target.stat().st_mtime, timezone.utc).isoformat(),
        "revision": revision["id"],
        "sha1": file_sha1(content),
    }


# --------------------------------------------------------------------------- opérations
def create_entry(project_id: str, rel: str, kind: str, *, content: str = "", author: str | None = None) -> dict[str, Any]:
    root = project_dir(project_id)
    if kind not in ("file", "dir"):
        raise AIError("Type d'élément invalide.", 400)
    normalized = normalize_rel(rel)
    parent_part, _, name = normalized.rpartition("/")
    validate_entry_name(name)
    check_writable_rel(normalized)
    target = resolve_in(root, normalized)
    if target.exists():
        raise AIError("Un élément de ce nom existe déjà.", 409)
    if kind == "dir":
        target.mkdir(parents=True, exist_ok=False)
        append_event(project_id, "folder.created", f"Dossier créé : {normalized}", username=author, data={"path": normalized})
        return {"path": normalized, "type": "dir"}
    suffix = target.suffix.lower()
    if suffix not in CREATE_EXTENSIONS and target.name != ".gitignore":
        raise AIError("Extension non autorisée pour un nouveau fichier.", 415)
    _validate_content_size(content)
    if not content and suffix == ".py":
        content = ""
    target.parent.mkdir(parents=True, exist_ok=True)
    atomic_write_text(target, content)
    revision = record_revision(project_id, normalized, content, author=author, message="Création")
    append_event(project_id, "file.created", f"Fichier créé : {normalized}", username=author, data={"path": normalized, "revision": revision["id"]})
    return {"path": normalized, "type": "file", "revision": revision["id"], "size": len(content.encode("utf-8"))}


def rename_entry(project_id: str, rel: str, new_name: str, *, author: str | None = None) -> dict[str, Any]:
    root = project_dir(project_id)
    normalized = normalize_rel(rel)
    check_writable_rel(normalized)
    target = resolve_in(root, normalized)
    if not target.exists():
        raise AIError("Élément introuvable.", 404)
    if target == root or normalized == "project.json":
        raise AIError("Cet élément est protégé.", 403)
    top_protected = {"data", "models", "results", "logs", "docs", "src"} if "/" not in normalized else set()
    if normalized in top_protected:
        raise AIError("Les dossiers standards du projet ne peuvent pas être renommés.", 403)
    clean_name = validate_entry_name(new_name)
    if target.is_file():
        check_writable_rel(f"{normalized.rpartition('/')[0]}/{clean_name}" if "/" in normalized else clean_name)
    new_rel = (normalized.rpartition("/")[0] + "/" + clean_name) if "/" in normalized else clean_name
    new_target = resolve_in(root, new_rel)
    if new_target.exists():
        raise AIError("Un élément de ce nom existe déjà.", 409)
    os.rename(target, new_target)
    append_event(project_id, "file.renamed", f"Renommé : {normalized} → {new_rel}", username=author, data={"from": normalized, "to": new_rel})
    return {"from": normalized, "to": new_rel}


def duplicate_entry(project_id: str, rel: str, *, author: str | None = None) -> dict[str, Any]:
    root = project_dir(project_id)
    normalized = normalize_rel(rel)
    check_writable_rel(normalized)
    target = resolve_in(root, normalized)
    if not target.exists():
        raise AIError("Élément introuvable.", 404)
    parent_rel, _, name = normalized.rpartition("/")
    if target.is_dir():
        base_new = f"{name}-copie"
        candidate_rel = f"{parent_rel}/{base_new}" if parent_rel else base_new
        index = 2
        while resolve_in(root, candidate_rel).exists():
            candidate_rel = f"{parent_rel}/{name}-copie-{index}" if parent_rel else f"{name}-copie-{index}"
            index += 1
        shutil.copytree(target, resolve_in(root, candidate_rel), ignore=shutil.ignore_patterns("__pycache__", "*.pyc"))
        new_rel = candidate_rel
    else:
        stem, suffix = Path(name).stem, Path(name).suffix
        index = 1
        while True:
            new_name = f"{stem}-copie{suffix}" if index == 1 else f"{stem}-copie-{index}{suffix}"
            candidate_rel = f"{parent_rel}/{new_name}" if parent_rel else new_name
            if not resolve_in(root, candidate_rel).exists():
                break
            index += 1
        new_target = resolve_in(root, candidate_rel)
        shutil.copy2(target, new_target)
        new_rel = candidate_rel
        if _is_editable(target.name) and not check_secret_soft(target.name) and target.stat().st_size <= get_settings().ai_max_file_kb * 1024:
            try:
                content = new_target.read_text(encoding="utf-8")
            except (OSError, UnicodeDecodeError):
                content = None
            if content is not None:
                record_revision(project_id, new_rel, content, author=author, message=f"Copie de {normalized}")
    append_event(project_id, "file.duplicated", f"Copié : {normalized} → {new_rel}", username=author, data={"from": normalized, "to": new_rel})
    return {"from": normalized, "to": new_rel}


def delete_entry(project_id: str, rel: str, *, author: str | None = None) -> None:
    root = project_dir(project_id)
    normalized = normalize_rel(rel)
    check_writable_rel(normalized)
    target = resolve_in(root, normalized)
    if not target.exists():
        raise AIError("Élément introuvable.", 404)
    if normalized in {"data", "models", "results", "logs", "docs", "src"}:
        raise AIError("Les dossiers standards du projet ne peuvent pas être supprimés.", 403)
    if target.is_dir():
        shutil.rmtree(target)
    else:
        target.unlink()
    append_event(project_id, "file.deleted", f"Supprimé : {normalized}", username=author, data={"path": normalized})


# --------------------------------------------------------------------------- historique
def _history_dir(project_id: str, normalized: str) -> Path:
    return project_dir(project_id) / HISTORY_DIR / file_sha1(normalized)[:20]


def _revision_meta(path: Path) -> dict[str, Any] | None:
    data = read_json(path)
    if not isinstance(data, dict):
        return None
    return {
        "id": path.stem,
        "path": data.get("path"),
        "created_at": data.get("created_at"),
        "author": data.get("author"),
        "message": data.get("message", ""),
        "size": data.get("size", 0),
        "sha1": data.get("sha1", ""),
    }


def record_revision(project_id: str, normalized: str, content: str, *, author: str | None, message: str) -> dict[str, Any]:
    directory = _history_dir(project_id, normalized)
    directory.mkdir(parents=True, exist_ok=True)
    revision_id = f"{datetime.now(timezone.utc).strftime('%Y%m%dT%H%M%S%f')}-{uuid.uuid4().hex[:6]}"
    revision = {
        "id": revision_id,
        "path": normalized,
        "created_at": utcnow_iso(),
        "author": author,
        "message": (message or "")[:160],
        "size": len(content.encode("utf-8")),
        "sha1": file_sha1(content),
        "content": content,
    }
    write_json(directory / f"{revision_id}.json", revision)
    # Purge : conserve les dernières révisions de ce fichier.
    files = sorted(directory.glob("*.json"))
    for old in files[:-MAX_REVISIONS_PER_FILE]:
        try:
            old.unlink()
        except OSError:
            pass
    meta = {k: v for k, v in revision.items() if k != "content"}
    return meta


def _iter_revision_files(project_id: str, path_filter: str | None = None) -> list[Path]:
    root = project_dir(project_id) / HISTORY_DIR
    if not root.is_dir():
        return []
    if path_filter:
        directory = _history_dir(project_id, path_filter)
        return sorted(directory.glob("*.json"), reverse=True) if directory.is_dir() else []
    files: list[Path] = []
    for directory in root.iterdir():
        if directory.is_dir():
            files.extend(directory.glob("*.json"))
    files.sort(key=lambda p: p.name, reverse=True)
    return files


def list_history(project_id: str, path: str | None = None, limit: int = 60) -> list[dict[str, Any]]:
    normalized_filter = normalize_rel(path) if path else None
    limit = max(1, min(int(limit), 300))
    items: list[dict[str, Any]] = []
    for file in _iter_revision_files(project_id, normalized_filter):
        meta = _revision_meta(file)
        if meta is not None:
            items.append(meta)
        if len(items) >= limit:
            break
    return items


def _find_revision(project_id: str, revision_id: str) -> tuple[Path, dict[str, Any]]:
    if not re.match(r"^[0-9T-]+-[0-9a-f]{6}$", revision_id or ""):
        raise AIError("Révision invalide.", 400)
    root = project_dir(project_id) / HISTORY_DIR
    if root.is_dir():
        for directory in root.iterdir():
            candidate = directory / f"{revision_id}.json"
            if candidate.is_file():
                data = read_json(candidate)
                if isinstance(data, dict) and isinstance(data.get("content"), str):
                    return candidate, data
    raise AIError("Révision introuvable.", 404)


def get_revision(project_id: str, revision_id: str) -> dict[str, Any]:
    _, data = _find_revision(project_id, revision_id)
    return {k: v for k, v in data.items() if k != "content"} | {"content": data["content"]}


def restore_revision(project_id: str, revision_id: str, *, author: str | None = None) -> dict[str, Any]:
    _, data = _find_revision(project_id, revision_id)
    rel = str(data.get("path") or "")
    result = write_file(project_id, rel, data["content"], author=author, message=f"Restauration de la révision {revision_id}")
    append_event(project_id, "file.restored", f"Révision restaurée : {rel}", detail=revision_id, username=author, data={"path": rel, "revision": revision_id})
    return result


def diff_revisions(project_id: str, from_id: str, to_id: str = "current") -> dict[str, Any]:
    _, old = _find_revision(project_id, from_id)
    rel = str(old.get("path") or "")
    old_content = old["content"]
    if to_id in ("", "current"):
        current = read_file(project_id, rel)
        new_content = current["content"]
        new_label = "actuel"
    else:
        _, new = _find_revision(project_id, to_id)
        new_content = str(new.get("content") or "")
        new_label = to_id
    return {
        "path": rel,
        "from": from_id,
        "to": to_id or "current",
        "diff": unified_diff(old_content, new_content, f"{rel} @ {from_id}", f"{rel} @ {new_label}"),
    }


# --------------------------------------------------------------------------- diagnostics / formatage / symboles
async def _run_tool(args: list[str], *, input_data: bytes | None = None, timeout: float = RUFF_TIMEOUT) -> tuple[int, str, str]:
    try:
        proc = await asyncio.create_subprocess_exec(
            *args,
            stdin=asyncio.subprocess.PIPE if input_data is not None else asyncio.subprocess.DEVNULL,
            stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.PIPE,
        )
    except OSError as exc:
        return 127, "", f"Outil indisponible : {exc}"
    try:
        out, err = await asyncio.wait_for(proc.communicate(input=input_data), timeout=timeout)
    except asyncio.TimeoutError:
        try:
            proc.kill()
        except ProcessLookupError:
            pass
        await proc.wait()
        return 124, "", "Analyse dépassée dans le temps."
    return proc.returncode if proc.returncode is not None else 1, out.decode("utf-8", "replace"), err.decode("utf-8", "replace")


def _syntax_diagnostics(code: str) -> list[dict[str, Any]]:
    try:
        ast.parse(code)
        return []
    except SyntaxError as exc:
        line = exc.lineno or 1
        col = exc.offset or 1
        end_line = getattr(exc, "end_lineno", None) or line
        end_col = getattr(exc, "end_offset", None) or col + 1
        return [
            {
                "source": "python",
                "code": "SyntaxError",
                "severity": "error",
                "message": exc.msg or "Erreur de syntaxe",
                "line": line,
                "column": max(1, col),
                "end_line": end_line,
                "end_column": max(1, end_col),
                "fixable": False,
            }
        ]
    except (ValueError, MemoryError) as exc:
        return [{"source": "python", "code": "SyntaxError", "severity": "error", "message": str(exc), "line": 1, "column": 1, "end_line": 1, "end_column": 1, "fixable": False}]


def _ruff_path() -> list[str]:
    return [sys.executable, "-m", "ruff"]


async def diagnostics(project_id: str, path: str, code: str | None = None) -> dict[str, Any]:
    root = project_dir(project_id)
    target, normalized = project_rel(project_id, path)
    if target.suffix.lower() != ".py":
        return {"path": normalized, "diagnostics": [], "ok": True}
    if code is None:
        if not target.is_file():
            raise AIError("Fichier introuvable.", 404)
        _check_readable(target, normalized, root)
        code = target.read_text(encoding="utf-8", errors="replace")
    else:
        _validate_content_size(code)
    rc, out, err = await _run_tool([*_ruff_path(), "check", "--no-cache", "--output-format", "json", "--stdin-filename", normalized, "-"], input_data=code.encode("utf-8"))
    items: list[dict[str, Any]] = []
    if rc in (0, 1) and out.strip().startswith("["):
        try:
            data = json.loads(out)
        except ValueError:
            data = []
        for entry in data[:200]:
            if not isinstance(entry, dict):
                continue
            code_name = str(entry.get("code") or "lint")
            location = entry.get("location") or {}
            end = entry.get("end_location") or {}
            message = str(entry.get("message") or "Avertissement").replace("`", "")
            # Ruff >= 0.6 signale les erreurs de syntaxe avec le code « invalid-syntax ».
            if code_name in ("invalid-syntax", "syntax-error") or code_name.startswith("E9") or code_name in {"F821", "F822", "F823", "F811", "F406", "F701", "F702"}:
                severity = "error"
            else:
                severity = "warning"
            items.append(
                {
                    "source": "ruff",
                    "code": code_name,
                    "severity": severity,
                    "message": message[:300],
                    "line": int(location.get("row") or 1),
                    "column": int(location.get("column") or 1),
                    "end_line": int(end.get("row") or location.get("row") or 1),
                    "end_column": int(end.get("column") or (int(location.get("column") or 1) + 1)),
                    "fixable": bool(entry.get("fix")),
                }
            )
    if not items:
        items = _syntax_diagnostics(code)
    if not items and rc not in (0, 1):
        # Ruff indisponible : le contrôle de syntaxe Python reste fiable.
        items = _syntax_diagnostics(code)
    return {"path": normalized, "diagnostics": items, "ok": not any(d["severity"] == "error" for d in items), "ruff": rc in (0, 1)}


async def format_code(project_id: str, path: str, code: str) -> dict[str, Any]:
    _, normalized = project_rel(project_id, path)
    if not normalized.endswith(".py"):
        raise AIError("Le formatage Python ne s'applique qu'aux fichiers .py.", 415)
    _validate_content_size(code)
    syntax = _syntax_diagnostics(code)
    if syntax:
        raise AIError("Formatage impossible : erreur de syntaxe ligne " + str(syntax[0]["line"]) + " (" + str(syntax[0]["message"]) + ").", 422)
    rc, out, err = await _run_tool([*_ruff_path(), "format", "--no-cache", "--stdin-filename", normalized, "-"], input_data=code.encode("utf-8"))
    if rc != 0:
        detail = (err or out).strip().splitlines()
        raise AIError("Formatage impossible : " + (detail[0][:200] if detail else "outil Ruff indisponible."), 422)
    return {"path": normalized, "content": out, "changed": out != code}
