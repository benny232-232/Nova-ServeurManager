"""Gestion des projets NOVA AI Studio : création, import/export, Git, événements."""
from __future__ import annotations

import asyncio
import io
import json
import os
import re
import shutil
import stat
import tempfile
import zipfile
from pathlib import Path
from typing import Any

from app.ai.errors import AIError
from app.ai.paths import (
    INTERNAL_ANY_DIRS,
    INTERNAL_TOP_DIRS,
    atomic_write_text,
    compact_ts,
    copy_project_tree,
    dir_size_bytes,
    project_dir,
    projects_root,
    read_json,
    rel_from_root,
    slugify,
    utcnow_iso,
    validate_entry_name,
    validate_project_id,
    write_json,
)
from app.core.config import get_settings

TEMPLATES_DIR = Path(__file__).resolve().parent / "templates"
NAME_MAX = 60
GIT_MAX_OUTPUT = 60_000


# --------------------------------------------------------------------------- helpers
def _project_paths(base: Path) -> None:
    for sub in ("data", "models", "results", "logs", "docs", "src"):
        (base / sub).mkdir(parents=True, exist_ok=True)


def append_event(
    project_id: str,
    event_type: str,
    title: str,
    *,
    detail: str | None = None,
    username: str | None = None,
    data: dict[str, Any] | None = None,
) -> dict[str, Any]:
    """Ajoute un événement à la chronologie du projet (logs/ai-events.jsonl)."""
    event = {
        "ts": utcnow_iso(),
        "type": event_type,
        "title": title[:200],
        "detail": (detail or "")[:1000],
        "username": username,
        "data": data or {},
    }
    try:
        root = project_dir(project_id)
        logs_dir = root / "logs"
        logs_dir.mkdir(exist_ok=True)
        with open(logs_dir / "ai-events.jsonl", "a", encoding="utf-8") as handle:
            handle.write(json.dumps(event, ensure_ascii=False, default=str) + "\n")
    except (OSError, AIError):
        pass
    return event


def read_events(project_id: str, limit: int = 200) -> list[dict[str, Any]]:
    root = project_dir(project_id)
    path = root / "logs" / "ai-events.jsonl"
    if not path.is_file():
        return []
    events: list[dict[str, Any]] = []
    try:
        with open(path, "r", encoding="utf-8", errors="replace") as handle:
            for line in handle:
                line = line.strip()
                if not line:
                    continue
                try:
                    item = json.loads(line)
                except ValueError:
                    continue
                if isinstance(item, dict):
                    events.append(item)
    except OSError:
        return []
    limit = max(1, min(int(limit), 1000))
    return events[-limit:][::-1]


# --------------------------------------------------------------------------- Git
def git_available() -> bool:
    return shutil.which("git") is not None


def _git_env(project_path: Path) -> dict[str, str]:
    return {
        "PATH": "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
        "HOME": str(project_path),
        "LANG": "C.UTF-8",
        "LC_ALL": "C.UTF-8",
        "GIT_TERMINAL_PROMPT": "0",
        "GIT_AUTHOR_NAME": "NOVA AI Studio",
        "GIT_AUTHOR_EMAIL": "ai@nova.local",
        "GIT_COMMITTER_NAME": "NOVA AI Studio",
        "GIT_COMMITTER_EMAIL": "ai@nova.local",
    }


async def git_run(project_path: Path, args: list[str], timeout: float = 20.0) -> tuple[int, str, str]:
    binary = shutil.which("git")
    if not binary:
        return 127, "", "git n'est pas installé sur ce serveur."
    try:
        proc = await asyncio.create_subprocess_exec(
            binary,
            "-c",
            "core.quotepath=false",
            *args,
            cwd=str(project_path),
            env=_git_env(project_path),
            stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.PIPE,
        )
    except OSError as exc:
        return 127, "", f"Impossible de lancer git : {exc}"
    try:
        out, err = await asyncio.wait_for(proc.communicate(), timeout=timeout)
    except asyncio.TimeoutError:
        try:
            proc.kill()
        except ProcessLookupError:
            pass
        await proc.wait()
        return 124, "", "git a dépassé le délai autorisé."
    return (
        proc.returncode if proc.returncode is not None else 1,
        out.decode("utf-8", "replace")[:GIT_MAX_OUTPUT],
        err.decode("utf-8", "replace")[:GIT_MAX_OUTPUT],
    )


async def git_init(project_path: Path, message: str = "Initialisation du projet") -> bool:
    """Initialise un dépôt Git local et crée le premier commit si possible."""
    if not git_available():
        return False
    rc, _, _ = await git_run(project_path, ["rev-parse", "--is-inside-work-tree"])
    if rc == 0:
        return True
    rc, _, _ = await git_run(project_path, ["init", "-q"])
    if rc != 0:
        return False
    # Éléments internes exclus de Git (journal d'activité, historique de révisions, environnements).
    try:
        exclude_file = project_path / ".git" / "info" / "exclude"
        exclude_file.parent.mkdir(parents=True, exist_ok=True)
        existing_exclude = exclude_file.read_text(encoding="utf-8") if exclude_file.is_file() else ""
        patterns = ["logs/", ".history/", ".venv/", "__pycache__/", "*.pyc", ".ruff_cache/", ".pytest_cache/"]
        missing = [p for p in patterns if p not in existing_exclude.splitlines()]
        if missing:
            exclude_file.write_text(existing_exclude.rstrip("\n") + ("\n" if existing_exclude.strip() else "") + "\n".join(missing) + "\n", encoding="utf-8")
    except OSError:
        pass
    await git_run(project_path, ["config", "user.name", "NOVA AI Studio"])
    await git_run(project_path, ["config", "user.email", "ai@nova.local"])
    await git_run(project_path, ["add", "-A"])
    await git_run(project_path, ["commit", "-q", "-m", message])
    return True


async def git_status(project_id: str) -> dict[str, Any]:
    root = project_dir(project_id)
    if not (root / ".git").exists():
        return {"available": git_available(), "initialized": False, "branch": None, "clean": True, "changes": [], "last_commit": None}
    rc, out, err = await git_run(root, ["status", "--porcelain=v1", "-b"])
    if rc != 0:
        return {"available": True, "initialized": True, "branch": None, "clean": True, "changes": [], "error": err.strip() or "État Git indisponible."}
    branch: str | None = None
    changes: list[dict[str, str]] = []
    for line in out.splitlines():
        if line.startswith("## "):
            head = line[3:].strip()
            head = head.split("...")[0].strip()
            if head.startswith("No commits yet on "):
                branch = head[len("No commits yet on ") :].strip()
            elif head.startswith("Initial commit on "):
                branch = head[len("Initial commit on ") :].strip()
            else:
                branch = head.split()[0] if head else None
            if branch and branch.startswith("No commits yet on"):
                branch = branch[len("No commits yet on") :].strip() or None
            continue
        if len(line) >= 4:
            changes.append({"status": line[:2], "path": line[3:].strip()})
    last = None
    lrc, lout, _ = await git_run(root, ["log", "-1", "--pretty=format:%h%x1f%ad%x1f%s", "--date=iso"])
    if lrc == 0 and lout.strip():
        parts = lout.strip().split("\x1f")
        if len(parts) == 3:
            last = {"hash": parts[0], "date": parts[1], "subject": parts[2]}
    return {
        "available": True,
        "initialized": True,
        "branch": branch,
        "clean": len(changes) == 0,
        "changes": changes[:200],
        "last_commit": last,
    }


async def git_commit(project_id: str, message: str, username: str | None = None) -> dict[str, Any]:
    root = project_dir(project_id)
    if not git_available():
        raise AIError("Git n'est pas installé sur ce serveur.", 400)
    if not (root / ".git").exists():
        await git_init(root)
    clean_msg = (message or "").strip()[:200] or "Mise à jour du projet"
    await git_run(root, ["config", "user.name", "NOVA AI Studio"])
    await git_run(root, ["config", "user.email", "ai@nova.local"])
    await git_run(root, ["add", "-A"])
    rc, out, err = await git_run(root, ["commit", "-q", "-m", clean_msg])
    if rc != 0:
        combined = (out + "\n" + err).lower()
        if "nothing to commit" in combined or "rien à valider" in combined:
            raise AIError("Aucune modification à valider depuis le dernier commit.", 400)
        raise AIError(f"Échec du commit Git : {(err or out).strip()[:300]}", 400)
    _, log_out, _ = await git_run(root, ["log", "-1", "--pretty=format:%H%x1f%h%x1f%an%x1f%ad%x1f%s", "--date=iso"])
    parts = log_out.strip().split("\x1f")
    commit = {"hash": parts[0] if parts else "", "short": parts[1] if len(parts) > 1 else "", "author": parts[2] if len(parts) > 2 else "", "date": parts[3] if len(parts) > 3 else "", "subject": parts[4] if len(parts) > 4 else clean_msg}
    append_event(project_id, "git.commit", f"Commit Git : {clean_msg}", detail=f"{commit['short']} par {commit['author']}", username=username, data={"hash": commit["hash"]})
    return commit


async def git_log(project_id: str, limit: int = 30) -> list[dict[str, Any]]:
    root = project_dir(project_id)
    limit = max(1, min(int(limit), 100))
    if not (root / ".git").exists():
        return []
    rc, out, _ = await git_run(root, ["log", f"-n{limit}", "--pretty=format:%H%x1f%h%x1f%an%x1f%ad%x1f%s%x1e", "--date=iso"])
    if rc != 0:
        return []
    commits: list[dict[str, Any]] = []
    for chunk in out.split("\x1e"):
        chunk = chunk.strip()
        if not chunk:
            continue
        parts = chunk.split("\x1f")
        if len(parts) < 5:
            continue
        commits.append({"hash": parts[0], "short": parts[1], "author": parts[2], "date": parts[3], "subject": parts[4]})
    return commits


async def git_diff(project_id: str) -> dict[str, Any]:
    root = project_dir(project_id)
    if not (root / ".git").exists():
        return {"available": False, "stat": "", "patch": ""}
    _, stat_out, _ = await git_run(root, ["diff", "--stat"])
    _, patch_out, _ = await git_run(root, ["diff", "--no-color"])
    return {"available": True, "stat": stat_out.strip()[:8000], "patch": patch_out[:80_000]}


# --------------------------------------------------------------------------- métadonnées
def _meta_path(project_id: str) -> Path:
    return project_dir(project_id) / "project.json"


def load_meta(project_id: str) -> dict[str, Any]:
    root = project_dir(project_id)
    meta = read_json(root / "project.json")
    if not isinstance(meta, dict):
        raise AIError("Métadonnées du projet illisibles.", 500)
    return meta


def save_meta(project_id: str, meta: dict[str, Any]) -> dict[str, Any]:
    meta["updated_at"] = utcnow_iso()
    write_json(_meta_path(project_id), meta)
    return meta


def _unique_project_id(name: str) -> str:
    base = slugify(name, fallback="projet", max_len=32)
    candidate = base
    index = 2
    while (projects_root() / candidate).exists():
        candidate = f"{base[:28]}-{index}"
        index += 1
    return candidate


def _validate_project_name(name: str) -> str:
    clean = (name or "").strip()
    if not clean:
        raise AIError("Le nom du projet est requis.", 400)
    if len(clean) > NAME_MAX:
        raise AIError(f"Le nom du projet ne doit pas dépasser {NAME_MAX} caractères.", 400)
    if any(ch in clean for ch in "/\\\x00<>:\"|?*"):
        raise AIError("Le nom du projet contient des caractères interdits.", 400)
    return clean


def _project_stats(root: Path) -> dict[str, Any]:
    data_dir = root / "data"
    models_dir = root / "models"
    runs_dir = root / "results" / "runs"
    datasets = len([p for p in data_dir.glob("*.dataset.json")]) if data_dir.is_dir() else 0
    models = len([p for p in models_dir.glob("*.json") if not p.name.startswith(".")]) if models_dir.is_dir() else 0
    runs = len([p for p in runs_dir.glob("*.json")]) if runs_dir.is_dir() else 0
    src_files = 0
    for p in root.rglob("*.py"):
        if not any(part in INTERNAL_TOP_DIRS for part in p.relative_to(root).parts):
            src_files += 1
    return {
        "datasets_count": datasets,
        "models_count": models,
        "runs_count": runs,
        "python_files": src_files,
        "size_bytes": dir_size_bytes(root, skip=INTERNAL_TOP_DIRS),
    }


def _summarize(meta: dict[str, Any], root: Path) -> dict[str, Any]:
    stats = _project_stats(root)
    return {
        "id": meta.get("id"),
        "name": meta.get("name"),
        "slug": meta.get("slug", meta.get("id")),
        "description": meta.get("description", ""),
        "created_at": meta.get("created_at"),
        "updated_at": meta.get("updated_at"),
        "created_by": meta.get("created_by"),
        "archived": bool(meta.get("archived", False)),
        "default": bool(meta.get("default", False)),
        "template": meta.get("template", "blank"),
        "git": (root / ".git").exists(),
        **stats,
    }


def list_projects(include_archived: bool = True) -> list[dict[str, Any]]:
    items: list[dict[str, Any]] = []
    root = projects_root()
    for entry in sorted(root.iterdir()):
        if not entry.is_dir() or entry.name.startswith("."):
            continue
        meta = read_json(entry / "project.json")
        if not isinstance(meta, dict):
            continue
        if meta.get("archived") and not include_archived:
            continue
        items.append(_summarize(meta, entry))
    items.sort(key=lambda m: (not m.get("default"), bool(m.get("archived")), str(m.get("updated_at") or "")), reverse=False)
    # Tri final : par défaut d'abord, puis actifs, puis date de mise à jour décroissante.
    items.sort(key=lambda m: (0 if m.get("default") else 1, 1 if m.get("archived") else 0, _neg_str(m.get("updated_at"))))
    return items


def _neg_str(value: Any) -> str:
    # Astuce de tri décroissant simple sur chaîne ISO : inverser les codes de caractères.
    text = str(value or "")
    return "".join(chr(0x10FFFF - ord(c)) for c in text)


def get_project(project_id: str) -> dict[str, Any]:
    meta = load_meta(project_id)
    return _summarize(meta, project_dir(project_id))


def _copy_template(template: str, target: Path) -> None:
    if template == "nova":
        source = TEMPLATES_DIR / "nova"
        if not source.is_dir():
            raise AIError("Modèle de projet NOVA introuvable sur le serveur.", 500)
        for entry in source.iterdir():
            if entry.name in ("__pycache__",):
                continue
            dest = target / entry.name
            if entry.is_dir():
                shutil.copytree(entry, dest, ignore=shutil.ignore_patterns("__pycache__", "*.pyc"), dirs_exist_ok=True)
            else:
                shutil.copy2(entry, dest)
    else:
        (target / "main.py").write_text(
            '"""Projet NOVA AI Studio."""\n\n\ndef main() -> None:\n    print("Bonjour depuis NOVA AI Studio !")\n\n\nif __name__ == "__main__":\n    main()\n',
            encoding="utf-8",
        )
        (target / "requirements.txt").write_text("numpy>=1.26\n", encoding="utf-8")
        (target / "README.md").write_text(
            "# Projet NOVA AI Studio\n\nDécrivez ici l'objectif de votre expérience.\n",
            encoding="utf-8",
        )
        (target / ".gitignore").write_text(".venv/\n__pycache__/\n*.pyc\n.history/\nlogs/\n", encoding="utf-8")


def _touch_gitkeep(root: Path) -> None:
    for sub in ("data", "models", "results", "logs", "docs"):
        d = root / sub
        d.mkdir(exist_ok=True)
        if not any(d.iterdir()):
            (d / ".gitkeep").write_text("", encoding="utf-8")


def _seed_template_datasets(project_id: str, root: Path) -> None:
    """Convertit les CSV d'exemple du modèle NOVA en datasets prêts à l'entraînement.

    Les fichiers CSV restent la source lisible ; les datasets (data/*.dataset.json)
    permettent de lancer un entraînement ou une évaluation dès la création du projet.
    """
    from app.ai import datasets as datasets_service  # import local pour éviter un cycle de modules

    samples = (
        ("xor.csv", "XOR", "4 exemples : deux entrées numériques x1, x2 et la cible y (0 ou 1)."),
        ("points.csv", "Régression points", "Points (x, y) pour l'apprentissage de la régression."),
        ("phrases.csv", "Phrases", "Petites phrases étiquetées (texte, catégorie) pour le traitement du langage."),
    )
    data_dir = root / "data"
    for filename, name, description in samples:
        path = data_dir / filename
        if not path.is_file():
            continue
        try:
            datasets_service.import_dataset(project_id, filename, path.read_bytes(), name=name, description=description, author="système")
        except AIError:
            continue


def _create_project_sync(name: str, description: str, template: str, created_by: str | None, *, default: bool = False, project_id: str | None = None) -> dict[str, Any]:
    clean_name = _validate_project_name(name)
    desc = (description or "").strip()[:300]
    if template not in ("nova", "blank"):
        raise AIError("Modèle de projet inconnu (nova ou blank).", 400)
    pid = project_id or _unique_project_id(clean_name)
    root = projects_root() / pid
    root.mkdir(parents=True, exist_ok=False)
    _project_paths(root)
    _copy_template(template, root)
    _touch_gitkeep(root)
    if template == "nova":
        _seed_template_datasets(pid, root)
    now = utcnow_iso()
    meta = {
        "id": pid,
        "name": clean_name,
        "slug": pid,
        "description": desc,
        "created_at": now,
        "updated_at": now,
        "created_by": created_by,
        "archived": False,
        "default": default,
        "template": template,
        "format": "nova-ai-project",
        "version": 1,
    }
    write_json(root / "project.json", meta)
    append_event(pid, "project.created", f"Projet « {clean_name} » créé", detail="Modèle NOVA" if template == "nova" else "Projet vierge", username=created_by)
    return _summarize(meta, root)


async def create_project(name: str, description: str = "", template: str = "nova", created_by: str | None = None) -> dict[str, Any]:
    summary = _create_project_sync(name, description, template, created_by)
    root = project_dir(summary["id"])
    await git_init(root, f"Initialisation du projet {summary['name']}")
    return get_project(summary["id"])


async def ensure_default_project() -> dict[str, Any] | None:
    """Crée le projet « NOVA » au premier démarrage si aucun projet n'existe."""
    settings = get_settings()
    if not settings.ai_enabled or not settings.ai_seed_default_project:
        return None
    root = projects_root()
    existing = [p for p in root.iterdir() if p.is_dir() and (p / "project.json").is_file()]
    if existing:
        return None
    summary = await create_project("NOVA", "Projet personnel d'intelligence artificielle : neurone artificiel, apprentissage, réseau de neurones.", "nova", "système")
    meta = load_meta(summary["id"])
    meta["default"] = True
    save_meta(summary["id"], meta)
    return get_project(summary["id"])


async def update_project(project_id: str, *, name: str | None = None, description: str | None = None) -> dict[str, Any]:
    meta = load_meta(project_id)
    if name is not None:
        meta["name"] = _validate_project_name(name)
    if description is not None:
        meta["description"] = description.strip()[:300]
    save_meta(project_id, meta)
    append_event(project_id, "project.updated", "Informations du projet modifiées", username=None)
    return get_project(project_id)


async def duplicate_project(project_id: str, created_by: str | None = None) -> dict[str, Any]:
    meta = load_meta(project_id)
    base_name = f"Copie de {meta.get('name', project_id)}"[:NAME_MAX]
    new_id = _unique_project_id(base_name)
    src = project_dir(project_id)
    dst = projects_root() / new_id
    copy_project_tree(src, dst)
    now = utcnow_iso()
    new_meta = {
        **{k: v for k, v in meta.items() if k not in ("id", "slug", "name", "default", "created_at", "updated_at", "created_by", "archived")},
        "id": new_id,
        "slug": new_id,
        "name": base_name,
        "description": meta.get("description", ""),
        "created_at": now,
        "updated_at": now,
        "created_by": created_by,
        "archived": False,
        "default": False,
    }
    write_json(dst / "project.json", new_meta)
    _touch_gitkeep(dst)
    append_event(new_id, "project.duplicated", f"Projet dupliqué depuis « {meta.get('name')} »", username=created_by)
    await git_init(dst, f"Copie du projet {meta.get('name')}")
    return get_project(new_id)


async def set_archived(project_id: str, archived: bool, username: str | None = None) -> dict[str, Any]:
    meta = load_meta(project_id)
    if archived:
        _ensure_not_busy(project_id, "archiver")
    meta["archived"] = bool(archived)
    save_meta(project_id, meta)
    append_event(project_id, "project.archived" if archived else "project.unarchived", "Projet archivé" if archived else "Projet restauré", username=username)
    return get_project(project_id)


def _ensure_not_busy(project_id: str, action: str) -> None:
    try:
        from app.ai.runner import runner
        from app.ai.training import training_manager

        if runner.has_running(project_id):
            raise AIError(f"Impossible de {action} le projet : un script est en cours d'exécution. Arrêtez-le d'abord.", 409)
        if training_manager.has_running(project_id):
            raise AIError(f"Impossible de {action} le projet : un entraînement est en cours. Arrêtez-le d'abord.", 409)
    except ImportError:
        return


async def delete_project(project_id: str, username: str | None = None) -> None:
    meta = load_meta(project_id)
    if meta.get("default"):
        raise AIError("Le projet par défaut NOVA ne peut pas être supprimé. Vous pouvez le dupliquer ou l'archiver.", 400)
    _ensure_not_busy(project_id, "supprimer")
    root = project_dir(project_id)
    shutil.rmtree(root, ignore_errors=False)
    _ = username


# --------------------------------------------------------------------------- export / import
EXPORT_EXCLUDE_TOP = {".venv", ".git", ".history", "__pycache__", ".pytest_cache", ".mypy_cache", ".ruff_cache"}


async def export_project(project_id: str) -> tuple[bytes, str]:
    _ensure_not_busy(project_id, "exporter")
    root = project_dir(project_id)
    meta = load_meta(project_id)
    buffer = io.BytesIO()
    total = 0
    max_total = 300 * 1024 * 1024
    with zipfile.ZipFile(buffer, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as zf:
        for dirpath, dirnames, filenames in os.walk(root):
            current = Path(dirpath)
            rel_dir = current.relative_to(root)
            if rel_dir == Path("."):
                dirnames[:] = [d for d in dirnames if d not in EXPORT_EXCLUDE_TOP and not (current / d).is_symlink()]
            else:
                dirnames[:] = [d for d in dirnames if d not in INTERNAL_ANY_DIRS and not (current / d).is_symlink()]
            for name in sorted(filenames):
                file_path = current / name
                if file_path.is_symlink() or "__pycache__" in rel_dir.parts:
                    continue
                if name == "project.json":
                    info = zipfile.ZipInfo("project.json")
                    payload = json.dumps(meta, ensure_ascii=False, indent=2).encode("utf-8")
                else:
                    try:
                        payload = file_path.read_bytes()
                    except OSError:
                        continue
                    info = zipfile.ZipInfo.from_file(file_path, file_path.relative_to(root).as_posix())
                total += len(payload)
                if total > max_total:
                    raise AIError("Projet trop volumineux pour l'export (300 Mio maximum).", 413)
                info.compress_type = zipfile.ZIP_DEFLATED
                zf.writestr(info, payload)
    filename = f"{slugify(meta.get('name', project_id), fallback='projet')}-{compact_ts()}.novaproject.zip"
    return buffer.getvalue(), filename


def _safe_zip_entries(zf: zipfile.ZipFile, max_total: int) -> list[zipfile.ZipInfo]:
    infos = zf.infolist()
    if len(infos) > 5000:
        raise AIError("Archive refusée : trop de fichiers (5000 maximum).", 400)
    total = 0
    for info in infos:
        name = info.filename
        if name.startswith("/") or "\\" in name or "\x00" in name:
            raise AIError("Archive refusée : chemin invalide.", 400)
        if ".." in name.split("/"):
            raise AIError("Archive refusée : chemin remontant détecté.", 400)
        mode = (info.external_attr >> 16) & 0xFFFF
        if stat.S_ISLNK(mode):
            raise AIError("Archive refusée : lien symbolique détecté.", 400)
        total += info.file_size
        if total > max_total:
            raise AIError(f"Archive trop volumineuse (limite {max_total // (1024 * 1024)} Mio décompressés).", 413)
    return infos


async def import_project(data: bytes, filename: str, created_by: str | None = None) -> dict[str, Any]:
    settings = get_settings()
    max_total = settings.ai_project_import_max_mb * 1024 * 1024
    if not data:
        raise AIError("Fichier vide.", 400)
    if len(data) > max_total:
        raise AIError(f"Archive trop volumineuse ({settings.ai_project_import_max_mb} Mio maximum).", 413)
    try:
        zf = zipfile.ZipFile(io.BytesIO(data))
    except zipfile.BadZipFile as exc:
        raise AIError("Archive invalide : fichier ZIP attendu (.novaproject.zip).", 400) from exc
    with zf:
        _safe_zip_entries(zf, max_total)
        names = [i.filename for i in zf.infolist() if not i.is_dir()]
        if "project.json" in names:
            prefix = ""
        else:
            tops = {n.split("/", 1)[0] for n in names if n.endswith("/project.json") and n.count("/") == 1}
            if len(tops) != 1:
                raise AIError("Archive invalide : fichier project.json introuvable.", 400)
            prefix = tops.pop() + "/"
        try:
            meta_raw = json.loads(zf.read(prefix + "project.json").decode("utf-8"))
        except (KeyError, ValueError, UnicodeDecodeError) as exc:
            raise AIError("Archive invalide : métadonnées du projet illisibles.", 400) from exc
        if not isinstance(meta_raw, dict) or meta_raw.get("format") not in (None, "nova-ai-project"):
            raise AIError("Archive invalide : ce n'est pas un projet NOVA AI Studio.", 400)
        original_name = str(meta_raw.get("name") or Path(filename).stem or "Projet importé")[:NAME_MAX]
        new_id = _unique_project_id(original_name)

        temp_dir = Path(tempfile.mkdtemp(prefix="nova-ai-import-"))
        try:
            extracted_root = temp_dir / "content"
            extracted_root.mkdir()
            top_blocked = {".venv", ".git", ".history"} | INTERNAL_ANY_DIRS
            for info in zf.infolist():
                if info.is_dir():
                    continue
                rel = info.filename[len(prefix):] if prefix and info.filename.startswith(prefix) else info.filename
                if not rel or rel == "project.json":
                    continue
                parts = [p for p in rel.split("/") if p]
                if not parts or any(p in ("..", ".venv", ".git", ".history") or p in INTERNAL_ANY_DIRS for p in parts):
                    continue
                dest = extracted_root / Path(*parts)
                if extracted_root.resolve() not in dest.resolve().parents:
                    continue
                dest.parent.mkdir(parents=True, exist_ok=True)
                with zf.open(info) as src, open(dest, "wb") as dst:
                    shutil.copyfileobj(src, dst, length=1024 * 1024)
            target = projects_root() / new_id
            shutil.move(str(extracted_root), str(target))
        finally:
            shutil.rmtree(temp_dir, ignore_errors=True)

    _project_paths(target)
    now = utcnow_iso()
    base_name = original_name
    new_meta = {
        "id": new_id,
        "name": base_name,
        "slug": new_id,
        "description": str(meta_raw.get("description") or "")[:300],
        "created_at": now,
        "updated_at": now,
        "created_by": created_by,
        "archived": False,
        "default": False,
        "template": meta_raw.get("template") if meta_raw.get("template") in ("nova", "blank") else "blank",
        "format": "nova-ai-project",
        "version": 1,
        "imported_from": Path(filename).name[:120],
    }
    write_json(target / "project.json", new_meta)
    _touch_gitkeep(target)
    append_event(new_id, "project.imported", f"Projet importé depuis « {Path(filename).name} »", username=created_by)
    await git_init(target, f"Import du projet {base_name}")
    return get_project(new_id)


__all__ = [
    "append_event",
    "create_project",
    "delete_project",
    "duplicate_project",
    "ensure_default_project",
    "export_project",
    "get_project",
    "git_available",
    "git_commit",
    "git_diff",
    "git_init",
    "git_log",
    "git_status",
    "import_project",
    "list_projects",
    "load_meta",
    "read_events",
    "save_meta",
    "set_archived",
    "update_project",
    "validate_entry_name",
]
