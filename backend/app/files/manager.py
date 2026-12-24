"""Gestionnaire de fichiers sécurisé : racines autorisées, refus des traversées et des secrets."""
from __future__ import annotations

import grp
import os
import pwd
import re
import shutil
import stat as stat_mod
import tempfile
import time
from collections.abc import Callable
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, BinaryIO

from app.core.config import get_settings

# Noms de fichiers/dossiers interdits (secrets et données sensibles).
DENIED_EXACT = {
    ".ssh", ".gnupg", ".aws", ".kube", ".azure", ".password-store", ".docker", ".config",
    ".env", ".netrc", ".npmrc", ".pypirc", ".git-credentials", ".htpasswd", ".pgpass",
    "id_rsa", "id_dsa", "id_ecdsa", "id_ed25519", "authorized_keys", "known_hosts",
    "shadow", "shadow-", "gshadow", "gshadow-", "sudoers", "master.key",
    "credentials.json", "token.json", "tokens.json", "secrets.json", ".bash_history",
    ".zsh_history", ".python_history", ".mysql_history", ".psql_history",
}
DENIED_SUFFIXES = (".pem", ".key", ".p12", ".pfx", ".jks", ".keystore", ".kdbx", ".ppk")
DENIED_PREFIXES = (".env.", "credentials.", "secret.", "secrets.")
TEMP_PREFIX = ".nova-tmp-"
MAX_SEARCH_SECONDS = 4.0


class FileError(Exception):
    def __init__(self, message: str, status_code: int = 400) -> None:
        super().__init__(message)
        self.message = message
        self.status_code = status_code


def is_denied_name(name: str) -> bool:
    lowered = name.lower()
    if lowered in DENIED_EXACT:
        return True
    if lowered.startswith(DENIED_PREFIXES):
        return True
    if lowered.endswith(DENIED_SUFFIXES):
        return True
    return False


def _validate_new_name(name: str) -> str:
    if not isinstance(name, str):
        raise FileError("Nom invalide.")
    name = name.strip()
    if not name or name in (".", ".."):
        raise FileError("Nom de fichier invalide.")
    if "/" in name or "\\" in name or "\x00" in name:
        raise FileError("Le nom ne doit pas contenir de séparateur de dossier.")
    if len(name) > 255:
        raise FileError("Nom trop long.")
    if is_denied_name(name):
        raise FileError("Ce nom de fichier est protégé pour des raisons de sécurité.", 403)
    return name


def _owner_group(st: os.stat_result) -> tuple[str, str]:
    try:
        owner = pwd.getpwuid(st.st_uid).pw_name
    except KeyError:
        owner = str(st.st_uid)
    try:
        group = grp.getgrgid(st.st_gid).gr_name
    except KeyError:
        group = str(st.st_gid)
    return owner, group


def _iso(ts: float) -> str:
    return datetime.fromtimestamp(ts, timezone.utc).isoformat()


def default_roots() -> list[Path]:
    settings = get_settings()
    roots: list[Path] = []
    for root in settings.file_roots:
        try:
            real = Path(os.path.realpath(root))
        except OSError:
            continue
        if real not in roots:
            roots.append(real)
    return roots


class FileManager:
    """Opérations fichiers limitées à une liste de racines réelles."""

    def __init__(self, roots: list[Path] | None = None) -> None:
        self._explicit_roots = roots is not None
        self._roots = [Path(os.path.realpath(r)) for r in (roots if roots is not None else default_roots())]

    def roots(self) -> list[Path]:
        if self._explicit_roots:
            return list(self._roots)
        return default_roots()

    # ------------------------------------------------------------------ validation
    def _check_components(self, path: Path, root: Path) -> None:
        try:
            rel = path.relative_to(root)
        except ValueError as exc:
            raise FileError("Accès refusé : chemin hors des dossiers autorisés.", 403) from exc
        for part in rel.parts:
            if is_denied_name(part):
                raise FileError("Accès refusé : fichier ou dossier sensible.", 403)
            if part == "..":
                raise FileError("Accès refusé : traversée de répertoire interdite.", 403)

    def _match_root(self, real_path: str) -> Path:
        for root in self.roots():
            root_str = str(root)
            if real_path == root_str or real_path.startswith(root_str.rstrip("/") + "/"):
                return root
        raise FileError("Accès refusé : chemin hors des dossiers autorisés.", 403)

    def resolve(self, path: str, *, must_exist: bool = True, allow_root: bool = True) -> tuple[Path, Path]:
        """Résout un chemin et vérifie qu'il reste dans une racine autorisée.

        Retourne (chemin réel, racine). Lève FileError sinon.
        """
        if not isinstance(path, str) or not path.strip() or "\x00" in path:
            raise FileError("Chemin invalide.")
        if not os.path.isabs(path):
            raise FileError("Le chemin doit être absolu.")
        real = Path(os.path.realpath(path))
        root = self._match_root(str(real))
        if not allow_root and real == root:
            raise FileError("Opération interdite sur la racine elle-même.", 403)
        self._check_components(real, root)
        if must_exist and not os.path.exists(real):
            # realpath d'un chemin inexistant peut avoir perdu le nom : vérifier le parent
            if not os.path.lexists(path):
                raise FileError("Fichier ou dossier introuvable.", 404)
        if not must_exist:
            # Pour une création : le parent réel doit rester dans la racine.
            parent = real.parent
            parent_root = self._match_root(str(parent))
            self._check_components(parent, parent_root)
            if real != parent_root:
                self._check_components(real, parent_root)
        return real, root

    def resolve_new(self, path: str) -> Path:
        """Valide un chemin de destination qui n'existe pas encore."""
        if not isinstance(path, str) or "\x00" in path or not os.path.isabs(path):
            raise FileError("Chemin invalide.")
        raw = Path(path)
        name = _validate_new_name(raw.name)
        parent_real = Path(os.path.realpath(str(raw.parent)))
        parent_root = self._match_root(str(parent_real))
        self._check_components(parent_real, parent_root)
        target = parent_real / name
        self._check_components(target, parent_root)
        return target

    # ------------------------------------------------------------------ métadonnées
    def _entry(self, path: Path, *, virtual_path: str | None = None) -> dict[str, Any]:
        lst = os.lstat(path)
        is_link = stat_mod.S_ISLNK(lst.st_mode)
        is_dir = stat_mod.S_ISDIR(lst.st_mode)
        is_file = stat_mod.S_ISREG(lst.st_mode)
        resolved = Path(os.path.realpath(path))
        link_target = None
        link_valid = True
        if is_link:
            try:
                link_target = os.readlink(path)
            except OSError:
                link_target = None
            try:
                self._match_root(str(resolved))
                if resolved.exists():
                    self._check_components(resolved, self._match_root(str(resolved)))
            except FileError:
                link_valid = False
        st = lst
        if is_link and resolved.exists():
            try:
                st = os.stat(resolved)
            except OSError:
                st = lst
        owner, group = _owner_group(lst)
        return {
            "name": path.name,
            "path": virtual_path or str(path),
            "real_path": str(resolved),
            "type": "dir" if is_dir else ("symlink" if is_link else ("file" if is_file else "other")),
            "is_dir": is_dir or (is_link and resolved.is_dir()),
            "size": st.st_size if not is_dir else 0,
            "modified": _iso(st.st_mtime),
            "modified_ts": st.st_mtime,
            "created": _iso(lst.st_ctime),
            "permissions": stat_mod.filemode(lst.st_mode),
            "mode": oct(lst.st_mode & 0o7777),
            "owner": owner,
            "group": group,
            "is_hidden": path.name.startswith("."),
            "is_symlink": is_link,
            "link_target": link_target,
            "link_valid": link_valid,
        }

    def stat_path(self, path: str) -> dict[str, Any]:
        real, root = self.resolve(path)
        entry = self._entry(real)
        entry["root"] = str(root)
        entry["readable"] = os.access(real, os.R_OK)
        entry["writable"] = os.access(real, os.W_OK)
        return entry

    # ------------------------------------------------------------------ listing
    def _virtual_roots(self, show_hidden: bool = True) -> list[dict[str, Any]]:
        entries: list[dict[str, Any]] = []
        for root in self.roots():
            if not root.exists():
                continue
            try:
                e = self._entry(root, virtual_path=str(root))
            except OSError:
                continue
            e["name"] = str(root)
            e["virtual"] = True
            entries.append(e)
        return entries

    def list_dir(
        self,
        path: str | None = None,
        *,
        show_hidden: bool = False,
        sort: str = "name",
        order: str = "asc",
        search: str | None = None,
    ) -> dict[str, Any]:
        if not path or path == "/":
            entries = self._virtual_roots()
            entries.sort(key=lambda e: e["name"])
            return {
                "path": "/",
                "virtual": True,
                "parent": None,
                "roots": [str(r) for r in self.roots()],
                "entries": entries,
                "total": len(entries),
                "search": None,
            }
        real, root = self.resolve(path)
        if not real.exists():
            raise FileError("Dossier introuvable.", 404)
        if not real.is_dir():
            raise FileError("Ce chemin n'est pas un dossier.", 400)
        if search:
            entries = self._search_entries(real, root, search.strip(), show_hidden)
            parent = str(real.parent) if real != root else "/"
            return {
                "path": str(real),
                "virtual": False,
                "parent": parent,
                "roots": [str(r) for r in self.roots()],
                "entries": entries,
                "total": len(entries),
                "search": search.strip(),
            }
        entries = []
        try:
            with os.scandir(real) as it:
                for item in it:
                    name = item.name
                    if name.startswith(TEMP_PREFIX):
                        continue
                    if not show_hidden and name.startswith("."):
                        continue
                    if is_denied_name(name):
                        continue
                    try:
                        entry = self._entry(Path(item.path))
                    except OSError:
                        continue
                    if entry["is_symlink"] and not entry["link_valid"]:
                        # Lien symbolique hors racine : visible mais non navigable.
                        entry["type"] = "symlink"
                    entries.append(entry)
        except PermissionError as exc:
            raise FileError("Permission refusée pour lire ce dossier.", 403) from exc
        except OSError as exc:
            raise FileError(f"Impossible de lire le dossier : {exc}", 400) from exc

        reverse = order.lower() == "desc"
        sort_key = sort if sort in ("name", "modified", "size", "type") else "name"
        if sort_key == "name":
            key_fn = lambda e: (not e["is_dir"], e["name"].lower())  # noqa: E731
        elif sort_key == "modified":
            key_fn = lambda e: (not e["is_dir"], e["modified_ts"])  # noqa: E731
        elif sort_key == "size":
            key_fn = lambda e: (not e["is_dir"], e["size"])  # noqa: E731
        else:
            key_fn = lambda e: (not e["is_dir"], e["type"], e["name"].lower())  # noqa: E731
        # Les dossiers restent en tête ; on inverse uniquement le critère interne.
        if reverse:
            def key_wrapper(e: dict[str, Any]):
                k = key_fn(e)
                return (k[0], tuple(_Neg(v) for v in k[1:]))  # type: ignore[arg-type]

            entries.sort(key=key_wrapper)
        else:
            entries.sort(key=key_fn)
        parent = str(real.parent) if real != root else "/"
        return {
            "path": str(real),
            "virtual": False,
            "parent": parent,
            "roots": [str(r) for r in self.roots()],
            "entries": entries,
            "total": len(entries),
            "search": None,
        }

    def _search_entries(self, base: Path, root: Path, query: str, show_hidden: bool) -> list[dict[str, Any]]:
        settings = get_settings()
        max_results = settings.file_search_max_results
        needle = query.lower()
        results: list[dict[str, Any]] = []
        started = time.monotonic()
        for dirpath, dirnames, filenames in os.walk(base, followlinks=False):
            if time.monotonic() - started > MAX_SEARCH_SECONDS or len(results) >= max_results:
                break
            current = Path(dirpath)
            # Filtrer les dossiers interdits / cachés
            dirnames[:] = [
                d
                for d in dirnames
                if not is_denied_name(d) and (show_hidden or not d.startswith(".")) and d != "__pycache__"
            ]
            for name in [*dirnames, *filenames]:
                if len(results) >= max_results:
                    break
                if not show_hidden and name.startswith("."):
                    continue
                if is_denied_name(name):
                    continue
                if needle in name.lower():
                    try:
                        results.append(self._entry(current / name))
                    except OSError:
                        continue
        results.sort(key=lambda e: (not e["is_dir"], e["path"].lower()))
        return results

    # ------------------------------------------------------------------ lecture / écriture
    def read_text(self, path: str, *, max_bytes: int | None = None) -> dict[str, Any]:
        real, _root = self.resolve(path)
        if not real.exists():
            raise FileError("Fichier introuvable.", 404)
        if not real.is_file():
            raise FileError("Ce chemin n'est pas un fichier.", 400)
        settings = get_settings()
        limit = max_bytes if max_bytes is not None else settings.file_text_max_mb * 1024 * 1024
        size = real.stat().st_size
        if size > limit:
            raise FileError(
                f"Fichier trop volumineux pour l'éditeur ({size // 1024} Kio, limite {limit // (1024 * 1024) or 1} Mio). Téléchargez-le à la place.",
                413,
            )
        try:
            raw = real.read_bytes()
        except PermissionError as exc:
            raise FileError("Permission refusée pour lire ce fichier.", 403) from exc
        if b"\x00" in raw[:8192]:
            raise FileError("Ce fichier semble binaire et ne peut pas être édité comme du texte.", 415)
        try:
            content = raw.decode("utf-8")
        except UnicodeDecodeError:
            content = raw.decode("latin-1")
        st = real.stat()
        return {
            "path": str(real),
            "name": real.name,
            "content": content,
            "size": size,
            "encoding": "utf-8",
            "modified": _iso(st.st_mtime),
            "permissions": stat_mod.filemode(st.st_mode),
        }

    def write_text(
        self,
        path: str,
        content: str,
        *,
        backup_callback: Callable[[str], None] | None = None,
    ) -> dict[str, Any]:
        if not isinstance(content, str):
            raise FileError("Contenu invalide.")
        settings = get_settings()
        limit = settings.file_text_max_mb * 1024 * 1024
        raw = content.encode("utf-8")
        if len(raw) > limit:
            raise FileError("Contenu trop volumineux.", 413)
        if os.path.lexists(path) and not os.path.islink(path):
            real, _root = self.resolve(path)
            if not real.exists():
                real = self.resolve_new(path)
            elif real.is_dir():
                raise FileError("Impossible d'écrire : ce chemin est un dossier.", 400)
        else:
            real = self.resolve_new(path)
            if os.path.islink(path):
                raise FileError("Écriture à travers un lien symbolique interdite.", 403)
        if not real.parent.is_dir():
            raise FileError("Le dossier parent n'existe pas.", 404)
        if not os.access(real.parent, os.W_OK):
            raise FileError("Permission refusée pour écrire dans ce dossier.", 403)
        existed = real.exists()
        if existed and backup_callback:
            backup_callback(str(real))
        mode = stat_mod.S_IMODE(real.stat().st_mode) if existed else 0o640
        tmp_fd, tmp_name = tempfile.mkstemp(prefix=TEMP_PREFIX, dir=str(real.parent))
        try:
            with os.fdopen(tmp_fd, "wb") as fh:
                fh.write(raw)
                fh.flush()
                os.fsync(fh.fileno())
            os.chmod(tmp_name, mode)
            os.replace(tmp_name, real)
        except Exception:
            try:
                os.unlink(tmp_name)
            except OSError:
                pass
            raise
        st = real.stat()
        return {"path": str(real), "name": real.name, "size": st.st_size, "modified": _iso(st.st_mtime)}

    def create_dir(self, path: str) -> dict[str, Any]:
        target = self.resolve_new(path)
        if target.exists():
            raise FileError("Un fichier ou dossier porte déjà ce nom.", 409)
        if not target.parent.is_dir():
            raise FileError("Le dossier parent n'existe pas.", 404)
        try:
            target.mkdir()
        except PermissionError as exc:
            raise FileError("Permission refusée pour créer ce dossier.", 403) from exc
        except OSError as exc:
            raise FileError(f"Impossible de créer le dossier : {exc}", 400) from exc
        return self._entry(target)

    def delete(self, path: str, *, backup_callback: Callable[[str], None] | None = None) -> None:
        real, root = self.resolve(path, allow_root=False)
        if not os.path.lexists(real):
            raise FileError("Fichier ou dossier introuvable.", 404)
        if backup_callback:
            backup_callback(str(real))
        try:
            if os.path.islink(real) or real.is_file():
                real.unlink()
            elif real.is_dir():
                shutil.rmtree(real)
            else:
                real.unlink()
        except PermissionError as exc:
            raise FileError("Permission refusée pour supprimer cet élément.", 403) from exc
        except OSError as exc:
            raise FileError(f"Suppression impossible : {exc}", 400) from exc

    def rename(self, path: str, new_name: str) -> dict[str, Any]:
        real, root = self.resolve(path, allow_root=False)
        if not os.path.lexists(real):
            raise FileError("Fichier ou dossier introuvable.", 404)
        clean = _validate_new_name(new_name)
        target = real.parent / clean
        self._check_components(target, root)
        self.resolve_new(str(target))
        if target.exists():
            raise FileError("Un fichier ou dossier porte déjà ce nom.", 409)
        try:
            os.rename(real, target)
        except PermissionError as exc:
            raise FileError("Permission refusée pour renommer cet élément.", 403) from exc
        return self._entry(target)

    def copy(self, source: str, destination: str) -> dict[str, Any]:
        src, _src_root = self.resolve(source, allow_root=False)
        if not os.path.lexists(src):
            raise FileError("Source introuvable.", 404)
        dst = self.resolve_new(destination)
        if dst.exists() or os.path.lexists(dst):
            raise FileError("La destination existe déjà.", 409)
        src_real = Path(os.path.realpath(src))
        dst_real = dst  # parent déjà résolu
        if src_real == dst_real or str(dst_real).startswith(str(src_real).rstrip("/") + "/"):
            raise FileError("Impossible de copier un dossier dans lui-même.", 400)
        try:
            if src.is_dir() and not src.is_symlink():
                shutil.copytree(src, dst, symlinks=True)
            else:
                shutil.copy2(src, dst, follow_symlinks=False)
        except PermissionError as exc:
            raise FileError("Permission refusée pour copier cet élément.", 403) from exc
        except (OSError, shutil.Error) as exc:
            raise FileError(f"Copie impossible : {exc}", 400) from exc
        return self._entry(dst)

    def move(self, source: str, destination: str) -> dict[str, Any]:
        src, _src_root = self.resolve(source, allow_root=False)
        if not os.path.lexists(src):
            raise FileError("Source introuvable.", 404)
        dst = self.resolve_new(destination)
        if dst.exists() or os.path.lexists(dst):
            raise FileError("La destination existe déjà.", 409)
        src_real = Path(os.path.realpath(src))
        if src_real == dst or str(dst).startswith(str(src_real).rstrip("/") + "/"):
            raise FileError("Impossible de déplacer un dossier dans lui-même.", 400)
        try:
            shutil.move(str(src), str(dst))
        except PermissionError as exc:
            raise FileError("Permission refusée pour déplacer cet élément.", 403) from exc
        except (OSError, shutil.Error) as exc:
            raise FileError(f"Déplacement impossible : {exc}", 400) from exc
        return self._entry(dst)

    def save_upload(
        self,
        directory: str,
        filename: str,
        stream: BinaryIO,
        *,
        backup_callback: Callable[[str], None] | None = None,
    ) -> dict[str, Any]:
        real_dir, _root = self.resolve(directory)
        if not real_dir.is_dir():
            raise FileError("Le dossier de destination est invalide.", 400)
        # Ne garder que le nom de base, jamais de chemin fourni par le client.
        base_name = os.path.basename(filename.replace("\\", "/"))
        clean = _validate_new_name(base_name)
        if not os.access(real_dir, os.W_OK):
            raise FileError("Permission refusée pour écrire dans ce dossier.", 403)
        target = real_dir / clean
        limit = get_settings().file_upload_max_mb * 1024 * 1024
        if target.exists() and backup_callback:
            backup_callback(str(target))
        tmp_fd, tmp_name = tempfile.mkstemp(prefix=TEMP_PREFIX, dir=str(real_dir))
        total = 0
        try:
            with os.fdopen(tmp_fd, "wb") as fh:
                while True:
                    chunk = stream.read(1024 * 256)
                    if not chunk:
                        break
                    total += len(chunk)
                    if total > limit:
                        raise FileError(
                            f"Fichier trop volumineux (limite {get_settings().file_upload_max_mb} Mio).", 413
                        )
                    fh.write(chunk)
                fh.flush()
                os.fsync(fh.fileno())
            os.chmod(tmp_name, 0o640)
            os.replace(tmp_name, target)
        except Exception:
            try:
                os.unlink(tmp_name)
            except OSError:
                pass
            raise
        return self._entry(target)

    def download_path(self, path: str) -> tuple[Path, str]:
        real, _root = self.resolve(path)
        if not real.exists():
            raise FileError("Fichier introuvable.", 404)
        if real.is_dir():
            raise FileError("Impossible de télécharger un dossier. Sélectionnez un fichier.", 400)
        return real, real.name


class _Neg:
    """Inverseur de comparaison pour trier en ordre décroissant tout en gardant les dossiers en tête."""

    __slots__ = ("value",)

    def __init__(self, value: Any) -> None:
        self.value = value

    def __lt__(self, other: "_Neg") -> bool:
        return self.value > other.value

    def __eq__(self, other: object) -> bool:
        return isinstance(other, _Neg) and self.value == other.value
