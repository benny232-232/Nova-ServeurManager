"""Sauvegardes et restaurations (archives tar.gz vérifiées par empreinte SHA-256)."""
from __future__ import annotations

import asyncio
import hashlib
import json
import os
import re
import shutil
import sqlite3
import tarfile
import tempfile
import time
import uuid
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

from sqlalchemy import select
from sqlalchemy.orm import Session

from app.core.config import get_settings
from app.files.manager import FileError, FileManager, is_denied_name
from app.minecraft.manager import execute_console, read_rcon_password
from app.services import command_runner as cr
from app.services import systemd
from app.services.command_runner import error_summary

BACKUP_KINDS: dict[str, str] = {
    "minecraft_world": "Monde Minecraft",
    "minecraft_config": "Configuration Minecraft",
    "minecraft_mods": "Mods Minecraft",
    "discord_bot": "Bot Discord (sans secrets)",
    "nova_config": "Configuration NOVA",
    "custom": "Fichiers sélectionnés",
}

DISCORD_EXCLUDE_NAMES = {
    ".env", ".git", "node_modules", "logs", ".cache", ".npm", ".DS_Store",
    "tokens.json", "token.json", "credentials.json", "secrets.json", "auth.json",
}
DISCORD_EXCLUDE_PREFIXES = (".env.", "secret", "token", "credential")


class BackupError(Exception):
    def __init__(self, message: str, status_code: int = 400) -> None:
        super().__init__(message)
        self.message = message
        self.status_code = status_code


def _now_iso() -> str:
    return datetime.now(timezone.utc).isoformat()


def _safe_name(name: str) -> str:
    cleaned = re.sub(r"[^A-Za-z0-9À-ÿ _.-]+", "", name or "").strip().strip(".")
    return cleaned[:80] or "sauvegarde"


def _sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def serialize_backup(b: Any) -> dict[str, Any]:
    meta = {}
    try:
        meta = json.loads(b.meta) if b.meta else {}
    except (ValueError, TypeError):
        meta = {}
    return {
        "id": b.id,
        "name": b.name,
        "kind": b.kind,
        "kind_label": BACKUP_KINDS.get(b.kind, b.kind),
        "filename": b.filename,
        "size_bytes": b.size_bytes,
        "sha256": b.sha256,
        "created_at": (b.created_at.replace(tzinfo=timezone.utc) if b.created_at.tzinfo is None else b.created_at).isoformat(),
        "created_by": b.created_by,
        "notes": b.notes,
        "meta": meta,
    }


def _backup_dir() -> Path:
    settings = get_settings()
    settings.backups_dir.mkdir(parents=True, exist_ok=True)
    return settings.backups_dir


def _auto_dir() -> Path:
    path = _backup_dir() / "auto"
    path.mkdir(parents=True, exist_ok=True)
    return path


def _staging_dir() -> Path:
    path = _backup_dir() / "staging"
    path.mkdir(parents=True, exist_ok=True)
    return path


def _tar_add(tar: tarfile.TarFile, path: Path, arcname: str) -> None:
    if not path.exists() and not path.is_symlink():
        return
    tar.add(str(path), arcname=arcname, recursive=True)


# --------------------------------------------------------------------------- snapshots
def snapshot_paths_sync(paths: list[str], label: str = "modification") -> str:
    """Copie de sécurité rapide avant une modification ou suppression importante."""
    auto = _auto_dir()
    stamp = datetime.now(timezone.utc).strftime("%Y%m%d-%H%M%S")
    archive = auto / f"{stamp}-{_safe_name(label)}-{uuid.uuid4().hex[:6]}.tar.gz"
    used: set[str] = set()
    with tarfile.open(archive, "w:gz") as tar:
        for index, raw in enumerate(paths):
            src = Path(raw)
            if not (src.exists() or src.is_symlink()):
                continue
            name = src.name or f"element-{index}"
            arcname = name
            n = 1
            while arcname in used:
                n += 1
                arcname = f"{name}-{n}"
            used.add(arcname)
            try:
                tar.add(str(src), arcname=arcname, recursive=True)
            except (OSError, tarfile.TarError):
                continue
    try:
        os.chmod(archive, 0o600)
    except OSError:
        pass
    # Purge : conserver les 40 dernières copies automatiques.
    try:
        snapshots = sorted(auto.glob("*.tar.gz"), key=lambda p: p.stat().st_mtime, reverse=True)
        for old in snapshots[40:]:
            old.unlink(missing_ok=True)
    except OSError:
        pass
    return str(archive)


def list_snapshots(limit: int = 20) -> list[dict[str, Any]]:
    auto = _auto_dir()
    items = sorted(auto.glob("*.tar.gz"), key=lambda p: p.stat().st_mtime, reverse=True)[:limit]
    return [
        {"name": p.name, "size_bytes": p.stat().st_size, "created_at": datetime.fromtimestamp(p.stat().st_mtime, timezone.utc).isoformat()}
        for p in items
    ]


def snapshot_callback(label: str):
    def _cb(path: str) -> None:
        snapshot_paths_sync([path], label)

    return _cb


# --------------------------------------------------------------------------- helpers
def _add_tree_filtered(tar: tarfile.TarFile, base: Path, arcprefix: str, *, exclude_secrets: bool = False) -> int:
    count = 0
    if not base.exists():
        return 0
    for root, dirs, files in os.walk(base, followlinks=False):
        current = Path(root)
        rel_dir = current.relative_to(base)
        if exclude_secrets:
            dirs[:] = [
                d for d in dirs
                if d not in DISCORD_EXCLUDE_NAMES and not d.lower().startswith(DISCORD_EXCLUDE_PREFIXES) and not is_denied_name(d)
            ]
        for d in list(dirs):
            src = current / d
            if src.is_symlink():
                dirs.remove(d)
        for name in files:
            if exclude_secrets and (
                name in DISCORD_EXCLUDE_NAMES
                or name.lower().startswith(DISCORD_EXCLUDE_PREFIXES)
                or is_denied_name(name)
            ):
                continue
            src = current / name
            if src.is_symlink():
                continue
            arc = Path(arcprefix) / rel_dir / name
            try:
                tar.add(str(src), arcname=str(arc), recursive=False)
                count += 1
            except (OSError, tarfile.TarError):
                continue
        # Ajouter aussi les dossiers vides (sans secrets)
        for d in dirs:
            src = current / d
            arc = Path(arcprefix) / rel_dir / d
            try:
                tar.add(str(src), arcname=str(arc), recursive=False)
            except (OSError, tarfile.TarError):
                continue
    return count


def _archive_minecraft_world(tar: tarfile.TarFile) -> int:
    world = get_settings().minecraft_dir / "world"
    if not world.is_dir():
        raise BackupError("Le dossier 'world' de Minecraft est introuvable.", 404)
    count = 0
    for root, dirs, files in os.walk(world, followlinks=False):
        current = Path(root)
        rel = current.relative_to(world.parent)
        for name in files:
            src = current / name
            if src.is_symlink():
                continue
            try:
                tar.add(str(src), arcname=str(Path("world") / rel.relative_to("world") / name), recursive=False)
                count += 1
            except (OSError, tarfile.TarError):
                continue
        for d in dirs:
            src = current / d
            if src.is_symlink():
                continue
            try:
                tar.add(str(src), arcname=str(Path("world") / rel.relative_to("world") / d), recursive=False)
            except (OSError, tarfile.TarError):
                continue
    return count


def _archive_minecraft_config(tar: tarfile.TarFile) -> int:
    base = get_settings().minecraft_dir
    items = ["server.properties", "eula.txt", "user_jvm_args.txt", "defaultconfigs", "config"]
    count = 0
    for item in items:
        src = base / item
        if not src.exists():
            continue
        if src.is_dir():
            _add_tree_filtered(tar, src, item)
            count += 1
        else:
            tar.add(str(src), arcname=item, recursive=False)
            count += 1
    if count == 0:
        raise BackupError("Aucun fichier de configuration Minecraft trouvé.", 404)
    return count


def _archive_minecraft_mods(tar: tarfile.TarFile) -> int:
    mods = get_settings().minecraft_dir / "mods"
    if not mods.is_dir():
        raise BackupError("Le dossier 'mods' de Minecraft est introuvable.", 404)
    _add_tree_filtered(tar, mods, "mods")
    return 1


def _archive_nova_config(tar: tarfile.TarFile) -> int:
    settings = get_settings()
    count = 0
    if settings.config_dir.is_dir():
        for item in settings.config_dir.iterdir():
            if item.is_file() and not item.is_symlink():
                tar.add(str(item), arcname=f"config/{item.name}", recursive=False)
                count += 1
    # Copie cohérente de la base SQLite via l'API backup de sqlite3.
    db_file = settings.data_dir / "nova.db"
    if db_file.exists():
        tmp_fd, tmp_name = tempfile.mkstemp(prefix="nova-db-", suffix=".sqlite", dir=str(_staging_dir()))
        os.close(tmp_fd)
        try:
            src = sqlite3.connect(f"file:{db_file}?mode=ro", uri=True)
            dst = sqlite3.connect(tmp_name)
            with dst:
                src.backup(dst)
            src.close()
            dst.close()
            tar.add(tmp_name, arcname="nova.db", recursive=False)
            count += 1
        finally:
            try:
                os.unlink(tmp_name)
            except OSError:
                pass
    if count == 0:
        raise BackupError("Aucune configuration NOVA trouvée.", 404)
    return count


async def _archive_discord_bot(archive_path: Path) -> int:
    settings = get_settings()
    helper = Path(settings.helper_dir) / "nova-backup-discord"
    if settings.use_sudo and helper.exists():
        res = await cr.run_command(cr.helper_command("nova-backup-discord"), timeout=600)
        if not res.ok:
            raise BackupError(f"Échec de la sauvegarde du bot Discord : {error_summary(res)}", 500)
        produced = None
        for line in reversed(res.stdout.strip().splitlines()):
            candidate = line.strip()
            if candidate and Path(candidate).is_file():
                produced = Path(candidate)
                break
        if produced is None:
            raise BackupError("Le helper de sauvegarde Discord n'a produit aucune archive.", 500)
        try:
            shutil.move(str(produced), str(archive_path))
        except OSError as exc:
            raise BackupError(f"Impossible de récupérer l'archive Discord : {exc}", 500) from exc
        return 1
    # Repli (développement / tests) : archive interne sans secrets.
    if not settings.discord_dir.is_dir():
        raise BackupError("Le dossier du bot Discord est introuvable.", 404)
    with tarfile.open(archive_path, "w:gz") as tar:
        count = _add_tree_filtered(tar, settings.discord_dir, ".", exclude_secrets=True)
    if count == 0:
        raise BackupError("Le dossier du bot Discord ne contient aucun fichier sauvegardable.", 404)
    return count


# --------------------------------------------------------------------------- création
async def create_backup(
    db: Session,
    kind: str,
    *,
    name: str | None = None,
    created_by: str | None = None,
    notes: str = "",
    paths: list[str] | None = None,
) -> dict[str, Any]:
    if kind not in BACKUP_KINDS:
        raise BackupError("Type de sauvegarde inconnu.")
    settings = get_settings()
    backups_dir = _backup_dir()
    stamp = datetime.now(timezone.utc).strftime("%Y%m%d-%H%M%S")
    display = _safe_name(name or f"{BACKUP_KINDS[kind]} {stamp}")
    filename = f"{kind}-{stamp}-{uuid.uuid4().hex[:8]}.tar.gz"
    archive_path = backups_dir / filename
    meta: dict[str, Any] = {"kind": kind}

    try:
        if kind == "custom":
            if not paths:
                raise BackupError("Aucun fichier sélectionné pour la sauvegarde personnalisée.")
            manager = FileManager()
            roots_used: list[dict[str, str]] = []
            entries: list[tuple[Path, str]] = []
            for raw in paths[:200]:
                try:
                    real, root = manager.resolve(raw, allow_root=False)
                except FileError as exc:
                    raise BackupError(exc.message, exc.status_code) from exc
                if not real.exists():
                    raise BackupError(f"Élément introuvable : {raw}", 404)
                prefix = f"root-{len(roots_used)}"
                roots_used.append({"arcname": prefix, "path": str(root)})
                entries.append((real, f"{prefix}/{real.relative_to(root)}"))
            with tarfile.open(archive_path, "w:gz") as tar:
                for src, arc in entries:
                    if src.is_dir():
                        _add_tree_filtered(tar, src, arc)
                    elif not src.is_symlink():
                        tar.add(str(src), arcname=arc, recursive=False)
            meta["roots"] = roots_used
            meta["paths"] = [str(p) for p, _ in entries]
            meta["file_count"] = len(entries)
        elif kind == "discord_bot":
            await _archive_discord_bot(archive_path)
            meta["excludes"] = "Fichiers de secrets (.env, jetons) exclus"
        elif kind == "nova_config":
            with tarfile.open(archive_path, "w:gz") as tar:
                _archive_nova_config(tar)
        else:
            quiesce = False
            rcon_used = False
            if kind == "minecraft_world":
                # Sauvegarde cohérente : suspension de l'écriture du monde via RCON.
                unit = (await systemd.get_many([settings.minecraft_unit])).get(settings.minecraft_unit, {})
                if unit.get("active"):
                    try:
                        await execute_console("save-off")
                        await execute_console("save-all flush")
                        await asyncio.sleep(0.5)
                        quiesce = True
                        rcon_used = True
                    except Exception:
                        quiesce = False
            try:
                with tarfile.open(archive_path, "w:gz") as tar:
                    if kind == "minecraft_world":
                        _archive_minecraft_world(tar)
                    elif kind == "minecraft_config":
                        _archive_minecraft_config(tar)
                    elif kind == "minecraft_mods":
                        _archive_minecraft_mods(tar)
            finally:
                if rcon_used:
                    try:
                        await execute_console("save-on")
                    except Exception:
                        pass
            meta["quiesced"] = quiesce
            meta["consistent"] = bool(quiesce) if kind == "minecraft_world" else True
        if not archive_path.exists():
            raise BackupError("L'archive n'a pas été créée.", 500)
        os.chmod(archive_path, 0o600)
        size = archive_path.stat().st_size
        sha = await asyncio.to_thread(_sha256_file, archive_path)
    except BackupError:
        archive_path.unlink(missing_ok=True)
        raise
    except Exception as exc:
        archive_path.unlink(missing_ok=True)
        raise BackupError(f"Sauvegarde impossible : {exc}", 500) from exc

    from app.database.models import Backup

    record = Backup(
        id=str(uuid.uuid4()),
        name=display,
        kind=kind,
        filename=filename,
        size_bytes=size,
        sha256=sha,
        created_by=created_by,
        notes=(notes or "")[:2000],
        meta=json.dumps(meta, ensure_ascii=False),
    )
    db.add(record)
    db.commit()
    db.refresh(record)
    return serialize_backup(record)


def list_backups(db: Session) -> list[dict[str, Any]]:
    from app.database.models import Backup

    rows = db.scalars(select(Backup).order_by(Backup.created_at.desc())).all()
    return [serialize_backup(r) for r in rows]


def get_backup(db: Session, backup_id: str) -> Any:
    from app.database.models import Backup

    record = db.get(Backup, backup_id)
    if record is None:
        raise BackupError("Sauvegarde introuvable.", 404)
    return record


def backup_file_path(record: Any) -> Path:
    path = _backup_dir() / record.filename
    if not path.is_file():
        raise BackupError("Le fichier de sauvegarde est absent du disque.", 404)
    return path


# --------------------------------------------------------------------------- restauration
def _safe_extract(archive: Path, destination: Path) -> None:
    destination.mkdir(parents=True, exist_ok=True)
    dest_real = destination.resolve()
    try:
        with tarfile.open(archive, "r:gz") as tar:
            for member in tar.getmembers():
                name = member.name.replace("\\", "/")
                if name.startswith("/") or name.startswith("../") or "/../" in name or name in ("..", "."):
                    raise BackupError("Archive refusée : chemin dangereux détecté.", 400)
                target = (destination / name).resolve()
                if target != dest_real and dest_real not in target.parents:
                    raise BackupError("Archive refusée : tentative de traversée de répertoire.", 400)
                if member.issym() or member.islnk():
                    raise BackupError("Archive refusée : liens symboliques non pris en charge.", 400)
                if member.isdir():
                    target.mkdir(parents=True, exist_ok=True)
                elif member.isfile():
                    target.parent.mkdir(parents=True, exist_ok=True)
                    source = tar.extractfile(member)
                    if source is None:
                        continue
                    with target.open("wb") as out:
                        shutil.copyfileobj(source, out)
                    try:
                        os.chmod(target, member.mode & 0o777)
                    except OSError:
                        pass
                else:
                    raise BackupError("Archive refusée : type d'élément non pris en charge.", 400)
    except tarfile.TarError as exc:
        raise BackupError(f"Archive corrompue ou illisible : {exc}", 400) from exc


def _replace_entry(extracted: Path, target: Path, old_store: Path) -> None:
    if target.exists() or target.is_symlink():
        old_store.mkdir(parents=True, exist_ok=True)
        backup_old = old_store / f"{target.name}-{uuid.uuid4().hex[:6]}"
        shutil.move(str(target), str(backup_old))
    try:
        shutil.move(str(extracted), str(target))
    except Exception:
        # Tentative de rollback
        try:
            olds = sorted(old_store.glob(f"{target.name}-*"), key=lambda p: p.stat().st_mtime, reverse=True)
            if olds and not target.exists():
                shutil.move(str(olds[0]), str(target))
        finally:
            raise


def _restore_config_dir(extracted_config: Path) -> None:
    settings = get_settings()
    settings.config_dir.mkdir(parents=True, exist_ok=True)
    old_store = _auto_dir() / f"rollback-config-{uuid.uuid4().hex[:6]}"
    for item in extracted_config.iterdir():
        if item.is_file():
            _replace_entry(item, settings.config_dir / item.name, old_store)
    shutil.rmtree(old_store, ignore_errors=True)


async def _wait_unit_state(unit: str, want_active: bool, timeout: float = 30.0) -> bool:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        info = (await systemd.get_many([unit])).get(unit, {})
        if bool(info.get("active")) == want_active:
            return True
        await asyncio.sleep(1.0)
    return False


async def restore_backup(db: Session, backup_id: str, *, created_by: str | None = None) -> dict[str, Any]:
    settings = get_settings()
    record = get_backup(db, backup_id)
    archive = backup_file_path(record)
    actual_sha = await asyncio.to_thread(_sha256_file, archive)
    if actual_sha != record.sha256:
        raise BackupError("Empreinte SHA-256 invalide : l'archive a été modifiée ou corrompue.", 400)
    kind = record.kind
    try:
        meta = json.loads(record.meta) if record.meta else {}
    except ValueError:
        meta = {}

    # 1) Sauvegarde de sécurité avant restauration (si les cibles existent).
    safety_id: str | None = None
    try:
        if kind == "custom":
            existing = [p for p in meta.get("paths", []) if Path(p).exists()]
            if existing:
                safety = await create_backup(
                    db, "custom", name=f"Avant restauration - {record.name}", created_by=created_by,
                    notes="Sauvegarde automatique avant restauration", paths=existing,
                )
                safety_id = safety["id"]
        elif kind in ("minecraft_world", "minecraft_config", "minecraft_mods"):
            src = settings.minecraft_dir / ("world" if kind == "minecraft_world" else "mods")
            if kind == "minecraft_world" and src.exists():
                safety = await create_backup(db, kind, name=f"Avant restauration - {record.name}", created_by=created_by)
                safety_id = safety["id"]
            elif kind == "minecraft_mods" and src.exists():
                safety = await create_backup(db, kind, name=f"Avant restauration - {record.name}", created_by=created_by)
                safety_id = safety["id"]
            elif kind == "minecraft_config":
                safety = await create_backup(db, kind, name=f"Avant restauration - {record.name}", created_by=created_by)
                safety_id = safety["id"]
        elif kind == "discord_bot":
            safety = await create_backup(db, "discord_bot", name=f"Avant restauration - {record.name}", created_by=created_by)
            safety_id = safety["id"]
        elif kind == "nova_config":
            safety = await create_backup(db, "nova_config", name=f"Avant restauration - {record.name}", created_by=created_by)
            safety_id = safety["id"]
    except BackupError:
        safety_id = None  # rien à sauvegarder (cible absente)

    # 2) Extraction sécurisée dans un dossier temporaire.
    tmp_dir = Path(tempfile.mkdtemp(prefix="nova-restore-", dir=str(_staging_dir())))
    service_restarted = False
    unit_was_active = False
    try:
        await asyncio.to_thread(_safe_extract, archive, tmp_dir)
        if kind == "custom":
            roots = meta.get("roots", [])
            root_map = {r["arcname"]: Path(r["path"]) for r in roots if "arcname" in r and "path" in r}
            for entry in tmp_dir.iterdir():
                if entry.name not in root_map:
                    continue
                dest_root = root_map[entry.name]
                if not dest_root.is_dir():
                    raise BackupError(f"Dossier de destination introuvable : {dest_root}", 404)
                for sub in list(entry.iterdir()):
                    if is_denied_name(sub.name):
                        continue
                    old_store = _auto_dir() / f"rollback-{uuid.uuid4().hex[:6]}"
                    _replace_entry(sub, dest_root / sub.name, old_store)
                    shutil.rmtree(old_store, ignore_errors=True)
        elif kind in ("minecraft_world", "minecraft_config", "minecraft_mods"):
            target_base = settings.minecraft_dir
            if not target_base.is_dir():
                raise BackupError("Le dossier Minecraft est introuvable sur ce serveur.", 404)
            unit = (await systemd.get_many([settings.minecraft_unit])).get(settings.minecraft_unit, {})
            unit_was_active = bool(unit.get("active"))
            if kind == "minecraft_world" and unit_was_active:
                res = await systemd.unit_action(settings.minecraft_unit, "stop")
                if not res.ok:
                    raise BackupError(f"Impossible d'arrêter Minecraft avant restauration : {error_summary(res)}", 500)
                if not await _wait_unit_state(settings.minecraft_unit, False, 45):
                    raise BackupError("Le serveur Minecraft ne s'est pas arrêté à temps.", 500)
            old_store = _auto_dir() / f"rollback-{uuid.uuid4().hex[:6]}"
            for sub in list(tmp_dir.iterdir()):
                _replace_entry(sub, target_base / sub.name, old_store)
            shutil.rmtree(old_store, ignore_errors=True)
        elif kind == "nova_config":
            # La configuration (/etc/nova) est restaurée. La base SQLite contenue dans
            # l'archive n'est pas écrasée pendant l'exécution (sessions et audit en cours) :
            # elle reste disponible dans l'archive pour une restauration hors ligne.
            extracted_config = tmp_dir / "config"
            if extracted_config.is_dir():
                await asyncio.to_thread(_restore_config_dir, extracted_config)
        elif kind == "discord_bot":
            helper = Path(settings.helper_dir) / "nova-restore-discord"
            if settings.use_sudo and helper.exists():
                res = await cr.run_command(cr.helper_command("nova-restore-discord", str(archive)), timeout=600)
                if not res.ok:
                    raise BackupError(f"Échec de la restauration Discord : {error_summary(res)}", 500)
            else:
                if not settings.discord_dir.is_dir():
                    raise BackupError("Le dossier du bot Discord est introuvable.", 404)
                old_store = _auto_dir() / f"rollback-{uuid.uuid4().hex[:6]}"
                for sub in list(tmp_dir.iterdir()):
                    if sub.name in DISCORD_EXCLUDE_NAMES or is_denied_name(sub.name):
                        continue
                    _replace_entry(sub, settings.discord_dir / sub.name, old_store)
                shutil.rmtree(old_store, ignore_errors=True)
    finally:
        # Redémarrer Minecraft s'il était actif avant la restauration du monde.
        if kind == "minecraft_world" and unit_was_active:
            try:
                res = await systemd.unit_action(settings.minecraft_unit, "start")
                service_restarted = res.ok
            except Exception:
                service_restarted = False
        shutil.rmtree(tmp_dir, ignore_errors=True)

    message = "Restauration terminée."
    if kind == "nova_config":
        message += " La configuration a été restaurée. La base de données n'est pas remplacée pendant l'exécution ; elle reste dans l'archive."
    if kind == "minecraft_world" and unit_was_active:
        message += " Le serveur Minecraft a été redémarré." if service_restarted else " Attention : le redémarrage de Minecraft a échoué."
    return {"restored": True, "backup_id": backup_id, "safety_backup_id": safety_id, "service_restarted": service_restarted, "message": message}


def delete_backup(db: Session, backup_id: str) -> None:
    record = get_backup(db, backup_id)
    path = _backup_dir() / record.filename
    try:
        if path.is_file():
            path.unlink()
    except OSError as exc:
        raise BackupError(f"Impossible de supprimer le fichier : {exc}", 500) from exc
    db.delete(record)
    db.commit()
