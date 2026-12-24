#!/usr/bin/env python3
"""NOVA Music Engine — moteur de lecture audio autonome pour NOVA Server Manager.

Démon sans interface graphique, bibliothèque standard Python uniquement.
- Scanne le dossier musical autorisé (NOVA_MUSIC_ROOT).
- Lit les métadonnées via ffprobe et les pochettes via ffmpeg.
- Lit l'audio via un processus ffmpeg (liste d'arguments, jamais de shell).
- Maintient la file d'attente, l'historique, le volume, la répétition et l'aléatoire.
- Persiste son état dans NOVA_MUSIC_DATA_DIR/state.json (survit aux redémarrages).
- Expose une API HTTP locale (127.0.0.1) protégée par un jeton partagé.

Ce démon n'est jamais exposé directement : le backend NOVA relaie /api/music/*.
Lancer avec : python3 nova_music_engine.py
"""
from __future__ import annotations

import hashlib
import hmac
import json
import logging
import mimetypes
import os
import random
import shutil
import signal
import subprocess
import sys
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from datetime import datetime, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlsplit

ENGINE_NAME = "nova-music"
ENGINE_VERSION = "1.0.0"
APP_TITLE = "NOVA Music Engine"

AUDIO_EXTENSIONS = {"mp3", "wav", "flac", "ogg", "opus", "m4a", "aac"}
COVER_NAMES = (
    "cover.jpg", "cover.jpeg", "cover.png", "cover.webp",
    "folder.jpg", "folder.jpeg", "folder.png", "folder.webp",
)
LIBRARY_LIMIT = 5000
HISTORY_LIMIT = 200
MAX_BODY_BYTES = 2_000_000
MAX_QUEUE_ADD = 500
LIBRARY_SORT_FIELDS = ("title", "artist", "album", "path", "modified")

log = logging.getLogger("nova-music")


def iso_now() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="seconds")


class EngineError(Exception):
    """Erreur métier retournée en JSON {"detail": ...} avec un code HTTP."""

    def __init__(self, status: int, detail: str):
        super().__init__(detail)
        self.status = status
        self.detail = detail


# --------------------------------------------------------------------------- Configuration

@dataclass
class Config:
    root: Path
    data_dir: Path
    host: str = "127.0.0.1"
    port: int = 8787
    token: str = ""
    ffmpeg: str = "ffmpeg"
    ffprobe: str = "ffprobe"
    output: str = "auto"

    @classmethod
    def from_env(cls) -> "Config":
        def env(name: str, default: str) -> str:
            value = os.environ.get(name)
            return value if value not in (None, "") else default

        try:
            port = int(env("NOVA_MUSIC_ENGINE_PORT", "8787"))
        except ValueError:
            port = 8787
        host = env("NOVA_MUSIC_HOST", "127.0.0.1").strip()
        # Sécurité : le moteur n'écoute que sur la boucle locale.
        if host not in ("127.0.0.1", "localhost", "::1"):
            log.warning("NOVA_MUSIC_HOST=%s refusé : écoute forcée sur 127.0.0.1.", host)
            host = "127.0.0.1"
        output = env("NOVA_MUSIC_OUTPUT", "auto").strip().lower()
        if output not in ("auto", "alsa", "pulse", "null"):
            output = "auto"
        return cls(
            root=Path(env("NOVA_MUSIC_ROOT", "/home/nova-admin/Musique")),
            data_dir=Path(env("NOVA_MUSIC_DATA_DIR", "/var/lib/nova/music")),
            host=host,
            port=max(1, min(65535, port)),
            token=env("NOVA_MUSIC_ENGINE_TOKEN", ""),
            ffmpeg=env("NOVA_MUSIC_FFMPEG", "ffmpeg"),
            ffprobe=env("NOVA_MUSIC_FFPROBE", "ffprobe"),
            output=output,
        )


def detect_output(preference: str) -> str:
    """Choisit la sortie audio réelle : pulse, alsa, ou null (pas de carte son)."""
    if preference in ("pulse", "alsa", "null"):
        return preference
    pulse_server = os.environ.get("PULSE_SERVER", "")
    if pulse_server:
        return "pulse"
    runtime_dir = os.environ.get("XDG_RUNTIME_DIR", "")
    if runtime_dir and os.path.exists(os.path.join(runtime_dir, "pulse", "native")):
        return "pulse"
    if os.path.isdir("/dev/snd"):
        return "alsa"
    return "null"


def binary_available(path: str) -> bool:
    if not path:
        return False
    found = shutil.which(path)
    if found:
        return True
    return os.path.isfile(path) and os.access(path, os.X_OK)


def normalize_rel(raw: object, field: str = "path") -> str:
    """Normalise un chemin relatif dans la racine musicale. Refuse tout ce qui sort."""
    if not isinstance(raw, str):
        raise EngineError(400, f"Paramètre '{field}' invalide.")
    if "\x00" in raw or "\\" in raw:
        raise EngineError(400, f"Paramètre '{field}' invalide.")
    text = raw.strip()
    if text.startswith("/"):
        if text.strip("/") == "":
            return ""
        raise EngineError(400, f"Paramètre '{field}' invalide : chemin absolu interdit.")
    text = text.rstrip("/")
    if not text:
        return ""
    parts = text.split("/")
    for part in parts:
        if part in ("", ".", ".."):
            raise EngineError(400, f"Paramètre '{field}' invalide.")
    return "/".join(parts)


def audio_extension(rel: str) -> str:
    base = rel.rsplit("/", 1)[-1]
    if "." not in base:
        return ""
    return base.rsplit(".", 1)[-1].lower()


def track_id(rel: str) -> str:
    return hashlib.sha1(rel.encode("utf-8")).hexdigest()[:16]


# --------------------------------------------------------------------------- Bibliothèque

class Library:
    """Indexe les fichiers audio du dossier autorisé et leurs métadonnées."""

    def __init__(self, config: Config):
        self.root = config.root
        self.root_real = os.path.realpath(str(config.root))
        self.data_dir = config.data_dir
        self.ffprobe = config.ffprobe
        self.ffmpeg = config.ffmpeg
        self.has_ffprobe = binary_available(config.ffprobe)
        self.has_ffmpeg = binary_available(config.ffmpeg)
        self.lock = threading.RLock()
        self.files: dict[str, tuple[float, int]] = {}
        self.cache: dict[str, dict] = {}
        self.id_map: dict[str, str] = {}
        self._last_check: float | None = None
        self.cache_path = config.data_dir / "library.json"
        self._load_cache()

    # --- Cache disque
    def _load_cache(self) -> None:
        try:
            data = json.loads(self.cache_path.read_text(encoding="utf-8"))
            if isinstance(data, dict):
                for rel, entry in data.items():
                    if (
                        isinstance(rel, str)
                        and isinstance(entry, dict)
                        and isinstance(entry.get("meta"), dict)
                        and isinstance(entry.get("mtime"), (int, float))
                        and isinstance(entry.get("size"), int)
                    ):
                        self.cache[rel] = entry
        except FileNotFoundError:
            pass
        except (OSError, ValueError) as exc:
            log.warning("Cache bibliothèque illisible (%s) : reconstruit.", exc)

    def _save_cache_locked(self) -> None:
        try:
            self.data_dir.mkdir(parents=True, exist_ok=True)
            tmp = self.cache_path.with_suffix(".tmp")
            tmp.write_text(json.dumps(self.cache, ensure_ascii=False), encoding="utf-8")
            os.replace(tmp, self.cache_path)
        except OSError as exc:
            log.warning("Cache bibliothèque non enregistré : %s", exc)

    # --- Sécurité des chemins
    def inside_root(self, full: str) -> bool:
        try:
            return os.path.commonpath([self.root_real, full]) == self.root_real
        except ValueError:
            return False

    def resolve_path(self, rel: object) -> tuple[str, str]:
        """Valide un chemin relatif audio et retourne (rel normalisé, chemin réel)."""
        norm = normalize_rel(rel)
        if not norm:
            raise EngineError(400, "Chemin de fichier requis.")
        ext = audio_extension(norm)
        if ext not in AUDIO_EXTENSIONS:
            raise EngineError(400, "Format audio non pris en charge.")
        full = os.path.realpath(os.path.join(self.root_real, *norm.split("/")))
        if full == self.root_real or not self.inside_root(full):
            raise EngineError(400, "Chemin non autorisé.")
        if not os.path.isfile(full):
            raise EngineError(404, "Fichier audio introuvable.")
        return norm, full

    # --- Scan
    def _walk_files(self) -> dict[str, tuple[float, int]]:
        files: dict[str, tuple[float, int]] = {}
        root = self.root_real
        if not os.path.isdir(root):
            return files
        for dirpath, dirnames, filenames in os.walk(root, followlinks=False):
            dirnames[:] = [d for d in dirnames if not d.startswith(".")]
            for name in filenames:
                if name.startswith("."):
                    continue
                if audio_extension(name) not in AUDIO_EXTENSIONS:
                    continue
                real = os.path.realpath(os.path.join(dirpath, name))
                if not self.inside_root(real):
                    continue
                try:
                    st = os.stat(real)
                except OSError:
                    continue
                rel = os.path.relpath(real, root).replace(os.sep, "/")
                files[rel] = (float(st.st_mtime), int(st.st_size))
        return files

    def ensure_scanned(self, force: bool = False, min_interval: float = 2.0) -> None:
        with self.lock:
            now = time.monotonic()
            if not force and self._last_check is not None and (now - self._last_check) < min_interval:
                return
            files = self._walk_files()
            self._last_check = now
            changed = files.keys() != self.files.keys()
            if not changed:
                for rel, meta in files.items():
                    if self.files.get(rel) != meta:
                        changed = True
                        break
            if changed or force:
                self.files = files
                self.id_map = {track_id(rel): rel for rel in files}
                for rel in list(self.cache.keys()):
                    if rel not in files:
                        self.cache.pop(rel, None)

    # --- Métadonnées
    def _find_folder_cover(self, rel: str) -> str | None:
        dir_rel = rel.rsplit("/", 1)[0] if "/" in rel else ""
        dir_full = os.path.join(self.root_real, *dir_rel.split("/")) if dir_rel else self.root_real
        try:
            names = os.listdir(dir_full)
        except OSError:
            return None
        lookup = {name.lower(): name for name in names}
        for candidate in COVER_NAMES:
            actual = lookup.get(candidate)
            if not actual:
                continue
            full = os.path.realpath(os.path.join(dir_full, actual))
            if not self.inside_root(full) or not os.path.isfile(full):
                continue
            return f"{dir_rel}/{actual}" if dir_rel else actual
        return None

    def _probe(self, rel: str, full: str) -> dict:
        base = rel.rsplit("/", 1)[-1]
        stem = base.rsplit(".", 1)[0] if "." in base else base
        meta: dict = {
            "title": stem.replace("_", " ").strip() or base,
            "artist": None,
            "album": None,
            "duration": 0.0,
            "format": audio_extension(rel),
            "cover_kind": None,
        }
        if self.has_ffprobe:
            try:
                proc = subprocess.run(
                    [
                        self.ffprobe, "-v", "quiet", "-print_format", "json",
                        "-show_format", "-show_streams", full,
                    ],
                    capture_output=True,
                    timeout=20,
                    text=True,
                    stdin=subprocess.DEVNULL,
                )
                if proc.returncode == 0 and proc.stdout:
                    data = json.loads(proc.stdout)
                    fmt = data.get("format") or {}
                    tags = {
                        str(k).strip().lower(): str(v).strip()
                        for k, v in (fmt.get("tags") or {}).items()
                    }
                    if tags.get("title"):
                        meta["title"] = tags["title"]
                    artist = tags.get("artist") or tags.get("album_artist") or tags.get("albumartist")
                    if artist:
                        meta["artist"] = artist
                    if tags.get("album"):
                        meta["album"] = tags["album"]
                    duration: float | None = None
                    try:
                        duration = float(fmt.get("duration")) if fmt.get("duration") else None
                    except (TypeError, ValueError):
                        duration = None
                    streams = data.get("streams") or []
                    if duration is None:
                        for stream in streams:
                            if stream.get("codec_type") == "audio" and stream.get("duration"):
                                try:
                                    duration = float(stream["duration"])
                                    break
                                except (TypeError, ValueError):
                                    continue
                    if duration is not None and duration > 0:
                        meta["duration"] = round(duration, 3)
                    if any(s.get("codec_type") == "video" for s in streams):
                        meta["cover_kind"] = "embedded"
            except (OSError, subprocess.SubprocessError, ValueError) as exc:
                log.debug("ffprobe a échoué pour %s : %s", rel, exc)
        if meta["cover_kind"] is None:
            folder_cover = self._find_folder_cover(rel)
            if folder_cover:
                meta["cover_kind"] = "folder"
                meta["cover_rel"] = folder_cover
        return meta

    def _ensure_probed(self, only: set[str] | None = None) -> None:
        with self.lock:
            pending: list[tuple[str, float, int]] = []
            for rel, (mtime, size) in self.files.items():
                if only is not None and rel not in only:
                    continue
                cached = self.cache.get(rel)
                if cached and cached.get("mtime") == mtime and cached.get("size") == size:
                    continue
                pending.append((rel, mtime, size))
        if not pending:
            return

        def work(item: tuple[str, float, int]) -> tuple[str, dict]:
            rel, mtime, size = item
            full = os.path.join(self.root_real, *rel.split("/"))
            return rel, {"mtime": mtime, "size": size, "meta": self._probe(rel, full)}

        with ThreadPoolExecutor(max_workers=4, thread_name_prefix="music-probe") as pool:
            results = list(pool.map(work, pending))
        with self.lock:
            for rel, entry in results:
                if self.files.get(rel) == (entry["mtime"], entry["size"]):
                    self.cache[rel] = entry
            self._save_cache_locked()

    def _track_locked(self, rel: str) -> dict:
        entry = self.cache.get(rel) or {}
        meta = entry.get("meta") or {}
        mtime, size = self.files.get(rel, (0.0, 0))
        modified = None
        if mtime:
            modified = datetime.fromtimestamp(mtime, tz=timezone.utc).isoformat(timespec="seconds")
        return {
            "id": track_id(rel),
            "path": rel,
            "title": meta.get("title") or rel.rsplit("/", 1)[-1],
            "artist": meta.get("artist") or None,
            "album": meta.get("album") or None,
            "duration": float(meta.get("duration") or 0.0),
            "format": meta.get("format") or audio_extension(rel),
            "size": size,
            "modified": modified,
            "cover": meta.get("cover_kind") is not None,
        }

    def get_track(self, rel: object) -> dict:
        norm, _full = self.resolve_path(rel)
        self.ensure_scanned()
        with self.lock:
            if norm not in self.files:
                self._last_check = None
        self.ensure_scanned(force=True)
        with self.lock:
            if norm not in self.files:
                raise EngineError(404, "Fichier audio introuvable.")
        self._ensure_probed({norm})
        with self.lock:
            return self._track_locked(norm)

    # --- Listing / recherche
    def list_library(self, query: dict[str, str]) -> dict:
        path = normalize_rel(query.get("path", "") or "")
        q = (query.get("q", "") or "").strip().casefold()
        artist = (query.get("artist", "") or "").strip().casefold()
        sort = (query.get("sort", "title") or "title").strip().lower()
        order = (query.get("order", "asc") or "asc").strip().lower()
        if sort not in LIBRARY_SORT_FIELDS:
            raise EngineError(400, "Paramètre 'sort' invalide.")
        if order not in ("asc", "desc"):
            raise EngineError(400, "Paramètre 'order' invalide.")
        if len(q) > 200:
            raise EngineError(400, "Recherche trop longue (200 caractères maximum).")
        self.ensure_scanned()
        root_exists = os.path.isdir(self.root_real)
        dir_full = self.root_real
        if path:
            dir_full = os.path.realpath(os.path.join(self.root_real, *path.split("/")))
            if not self.inside_root(dir_full) or not os.path.isdir(dir_full):
                raise EngineError(404, "Dossier introuvable.")
        self._ensure_probed()
        with self.lock:
            all_rels = list(self.files.keys())
            artists = sorted(
                {
                    self.cache[rel]["meta"]["artist"]
                    for rel in all_rels
                    if self.cache.get(rel) and self.cache[rel]["meta"].get("artist")
                },
                key=str.casefold,
            )
            folders: list[dict] = []
            if path:
                prefix = path + "/"
                rels: list[str] = []
                seen_folders: dict[str, str] = {}
                for rel in all_rels:
                    if not rel.startswith(prefix):
                        continue
                    rest = rel[len(prefix):]
                    if "/" in rest:
                        name = rest.split("/", 1)[0]
                        seen_folders[name] = prefix + name
                    else:
                        rels.append(rel)
                folders = [
                    {"name": name, "path": seen_folders[name]}
                    for name in sorted(seen_folders, key=str.casefold)
                ]
                parent: str | None = path.rsplit("/", 1)[0] if "/" in path else ""
            else:
                rels = all_rels
                top: dict[str, str] = {}
                for rel in all_rels:
                    if "/" in rel:
                        name = rel.split("/", 1)[0]
                        top[name] = name
                folders = [
                    {"name": name, "path": top[name]} for name in sorted(top, key=str.casefold)
                ]
                parent = None
            tracks = [self._track_locked(rel) for rel in rels]

        if q:
            def matches(track: dict) -> bool:
                filename = track["path"].rsplit("/", 1)[-1]
                haystack = " ".join(
                    part for part in (track["title"], track["artist"], track["album"], filename) if part
                ).casefold()
                return q in haystack

            tracks = [t for t in tracks if matches(t)]
        if artist:
            tracks = [t for t in tracks if (t["artist"] or "").casefold() == artist]

        def sort_key(track: dict) -> object:
            if sort == "modified":
                return track["modified"] or ""
            value = track.get(sort) or ""
            return str(value).casefold()

        tracks.sort(key=sort_key, reverse=(order == "desc"))
        total = len(tracks)
        limit_hit = total > LIBRARY_LIMIT
        if limit_hit:
            tracks = tracks[:LIBRARY_LIMIT]
        return {
            "root": str(self.root),
            "root_exists": root_exists,
            "path": path,
            "parent": parent,
            "entries": tracks,
            "folders": folders,
            "artists": artists,
            "total": total,
            "limit_hit": limit_hit,
        }

    # --- Pochettes
    def cover(self, tid: str) -> tuple[bytes, str]:
        if not isinstance(tid, str) or not tid or len(tid) > 64:
            raise EngineError(400, "Identifiant de musique invalide.")
        self.ensure_scanned()
        with self.lock:
            rel = self.id_map.get(tid)
        if rel is None:
            self.ensure_scanned(force=True)
            with self.lock:
                rel = self.id_map.get(tid)
        if rel is None:
            raise EngineError(404, "Pochette introuvable.")
        self._ensure_probed({rel})
        with self.lock:
            entry = self.cache.get(rel) or {}
            meta = entry.get("meta") or {}
        kind = meta.get("cover_kind")
        if kind == "folder":
            cover_rel = normalize_rel(meta.get("cover_rel", ""), "cover")
            full = os.path.realpath(os.path.join(self.root_real, *cover_rel.split("/")))
            if cover_rel and self.inside_root(full) and os.path.isfile(full):
                ctype = mimetypes.guess_type(full)[0] or "image/jpeg"
                return Path(full).read_bytes(), ctype
        if kind == "embedded" and self.has_ffmpeg:
            covers_dir = self.data_dir / "covers"
            try:
                covers_dir.mkdir(parents=True, exist_ok=True)
            except OSError as exc:
                log.warning("Dossier des pochettes indisponible : %s", exc)
                raise EngineError(404, "Pochette indisponible.")
            for ext, mime, codec in (("jpg", "image/jpeg", "mjpeg"), ("png", "image/png", "png")):
                out = covers_dir / f"{tid}.{ext}"
                if out.is_file() and out.stat().st_size > 0:
                    return out.read_bytes(), mime
            try:
                _norm, full = self.resolve_path(rel)
            except EngineError:
                raise EngineError(404, "Pochette introuvable.")
            for ext, mime, codec in (("jpg", "image/jpeg", "mjpeg"), ("png", "image/png", "png")):
                out = covers_dir / f"{tid}.{ext}"
                tmp = covers_dir / f".{tid}.tmp.{ext}"
                cmd = [
                    self.ffmpeg, "-hide_banner", "-loglevel", "error", "-y", "-nostdin",
                    "-i", full, "-map", "0:v:0", "-frames:v", "1", "-an",
                    "-c:v", codec, "-f", "image2", str(tmp),
                ]
                try:
                    proc = subprocess.run(
                        cmd, capture_output=True, timeout=30, stdin=subprocess.DEVNULL
                    )
                    if proc.returncode == 0 and tmp.is_file() and tmp.stat().st_size > 0:
                        os.replace(tmp, out)
                        return out.read_bytes(), mime
                except (OSError, subprocess.SubprocessError) as exc:
                    log.debug("Extraction pochette impossible pour %s : %s", rel, exc)
                finally:
                    try:
                        if tmp.exists():
                            tmp.unlink()
                    except OSError:
                        pass
        raise EngineError(404, "Aucune pochette pour cette musique.")


# --------------------------------------------------------------------------- Lecteur

class Player:
    """Moteur de lecture : processus ffmpeg, file d'attente, état persistant."""

    def __init__(self, library: Library, config: Config):
        self.library = library
        self.config = config
        self.lock = threading.RLock()
        self.state_path = config.data_dir / "state.json"
        self.output_mode = detect_output(config.output)
        self.has_ffmpeg = binary_available(config.ffmpeg)
        self.state = "stopped"
        self.current: dict | None = None
        self.position_base = 0.0
        self.play_started: float | None = None
        self.queue: list[dict] = []
        self.history: list[dict] = []
        self.volume = 80
        self.repeat = "off"
        self.shuffle = False
        self.proc: subprocess.Popen | None = None
        self.error: str | None = None
        self.fail_count = 0
        self.spawned_at = 0.0
        self._stop_event = threading.Event()
        self._monitor = threading.Thread(target=self._monitor_loop, name="music-monitor", daemon=True)
        self._load_state()

    # --- Cycle de vie
    def start(self) -> None:
        if not self._monitor.is_alive():
            self._monitor.start()

    def shutdown(self) -> None:
        self._stop_event.set()
        with self.lock:
            self._kill_locked()
            self._save_state_locked()

    # --- Persistance
    def _load_state(self) -> None:
        try:
            data = json.loads(self.state_path.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            return
        if not isinstance(data, dict):
            return
        try:
            volume = int(data.get("volume", 80))
        except (TypeError, ValueError):
            volume = 80
        self.volume = max(0, min(100, volume))
        repeat = data.get("repeat")
        self.repeat = repeat if repeat in ("off", "one", "all") else "off"
        self.shuffle = bool(data.get("shuffle", False))

        def restore(raw_paths: object) -> list[dict]:
            tracks: list[dict] = []
            if not isinstance(raw_paths, list):
                return tracks
            for item in raw_paths[:1000]:
                if not isinstance(item, str):
                    continue
                try:
                    tracks.append(self.library.get_track(item))
                except EngineError:
                    continue
            return tracks

        current_raw = data.get("current")
        if isinstance(current_raw, str):
            try:
                self.current = self.library.get_track(current_raw)
            except EngineError:
                self.current = None
        elif isinstance(current_raw, dict) and isinstance(current_raw.get("path"), str):
            try:
                self.current = self.library.get_track(current_raw["path"])
            except EngineError:
                self.current = None
        self.queue = restore(data.get("queue"))
        self.history = restore(data.get("history"))[-HISTORY_LIMIT:]

    def _save_state_locked(self) -> None:
        data = {
            "current": self.current["path"] if self.current else None,
            "queue": [t["path"] for t in self.queue],
            "history": [t["path"] for t in self.history][-HISTORY_LIMIT:],
            "volume": self.volume,
            "repeat": self.repeat,
            "shuffle": self.shuffle,
        }
        try:
            self.state_path.parent.mkdir(parents=True, exist_ok=True)
            tmp = self.state_path.with_suffix(".tmp")
            tmp.write_text(json.dumps(data, ensure_ascii=False, indent=1), encoding="utf-8")
            os.replace(tmp, self.state_path)
        except OSError as exc:
            log.warning("État musical non enregistré : %s", exc)

    # --- Statut
    def _current_position_locked(self) -> float:
        if self.state == "playing" and self.play_started is not None:
            pos = self.position_base + (time.monotonic() - self.play_started)
        else:
            pos = self.position_base
        duration = float((self.current or {}).get("duration") or 0.0)
        if duration > 0:
            pos = min(pos, duration)
        return max(0.0, pos)

    def status(self) -> dict:
        with self.lock:
            duration = float((self.current or {}).get("duration") or 0.0)
            return {
                "state": self.state,
                "current": dict(self.current) if self.current else None,
                "position": round(self._current_position_locked(), 2),
                "duration": duration,
                "volume": self.volume,
                "repeat": self.repeat,
                "shuffle": self.shuffle,
                "queue": [dict(t) for t in self.queue],
                "queue_length": len(self.queue),
                "next": dict(self.queue[0]) if self.queue else None,
                "history_length": len(self.history),
                "engine": {"output": self.output_mode, "error": self.error},
                "updated_at": iso_now(),
            }

    def queue_view(self) -> dict:
        with self.lock:
            return {
                "current": dict(self.current) if self.current else None,
                "queue": [dict(t) for t in self.queue],
                "next": dict(self.queue[0]) if self.queue else None,
            }

    # --- Processus ffmpeg
    def _kill_locked(self) -> None:
        proc = self.proc
        self.proc = None
        if proc is None:
            return
        try:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=2)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    try:
                        proc.wait(timeout=2)
                    except subprocess.TimeoutExpired:
                        pass
        except OSError:
            pass

    def _spawn_locked(self, start_pos: float = 0.0) -> None:
        self._kill_locked()
        self.position_base = max(0.0, start_pos)
        self.play_started = None
        if self.current is None:
            self.state = "stopped"
            self.position_base = 0.0
            return
        if not self.has_ffmpeg:
            self.error = "ffmpeg est introuvable sur le serveur."
            self.state = "stopped"
            self.position_base = 0.0
            self._save_state_locked()
            return
        try:
            _norm, full = self.library.resolve_path(self.current["path"])
        except EngineError as exc:
            self.error = exc.detail
            self.state = "stopped"
            self.position_base = 0.0
            self._save_state_locked()
            return
        out = self.output_mode
        volume = max(0, min(100, int(self.volume))) / 100.0
        cmd = [self.config.ffmpeg, "-hide_banner", "-loglevel", "error", "-nostdin"]
        if out == "null":
            cmd.append("-re")
        if start_pos > 0.05:
            cmd += ["-ss", f"{start_pos:.3f}"]
        cmd += [
            "-i", full, "-map", "0:a:0", "-vn",
            "-af", f"volume={volume:.2f}",
        ]
        if out == "pulse":
            cmd += ["-f", "pulse", "default"]
        elif out == "alsa":
            cmd += ["-f", "alsa", "default"]
        else:
            cmd += ["-f", "null", "-"]
        try:
            self.proc = subprocess.Popen(
                cmd,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
        except OSError as exc:
            self.proc = None
            self.error = f"Impossible de lancer ffmpeg : {exc}"
            self.state = "stopped"
            self.position_base = 0.0
            self.play_started = None
            self._save_state_locked()
            return
        self.state = "playing"
        self.play_started = time.monotonic()
        self.spawned_at = self.play_started
        self.error = None
        self._save_state_locked()

    def _push_history_locked(self, track: dict | None) -> None:
        if track is None:
            return
        self.history.append(track)
        if len(self.history) > HISTORY_LIMIT:
            self.history = self.history[-HISTORY_LIMIT:]

    # --- Commandes
    def play(self, body: dict) -> dict:
        with self.lock:
            path = body.get("path")
            index = body.get("index")
            if path is not None:
                track = self.library.get_track(path)
                self._push_history_locked(self.current)
                self.current = track
                self.fail_count = 0
                self.position_base = 0.0
                self._spawn_locked(0.0)
            elif index is not None:
                if isinstance(index, bool) or not isinstance(index, int):
                    raise EngineError(400, "Index invalide.")
                if index < 0 or index >= len(self.queue):
                    raise EngineError(404, "Musique introuvable dans la file d'attente.")
                track = self.queue.pop(index)
                self._push_history_locked(self.current)
                self.current = track
                self.fail_count = 0
                self.position_base = 0.0
                self._spawn_locked(0.0)
            else:
                if self.state == "paused":
                    self._resume_locked()
                elif self.state == "playing":
                    pass
                elif self.current is not None:
                    self.fail_count = 0
                    self._spawn_locked(0.0)
                elif self.queue:
                    self.current = self.queue.pop(0)
                    self.fail_count = 0
                    self._spawn_locked(0.0)
                else:
                    raise EngineError(409, "Aucune musique à lire.")
            self._save_state_locked()
            return self.status()

    def _resume_locked(self) -> None:
        proc = self.proc
        if os.name == "posix" and proc is not None and proc.poll() is None:
            try:
                os.kill(proc.pid, signal.SIGCONT)
            except OSError:
                self._spawn_locked(self.position_base)
                return
            self.play_started = time.monotonic()
            self.state = "playing"
            self.error = None
            self._save_state_locked()
        else:
            self._spawn_locked(self.position_base)

    def pause(self) -> dict:
        with self.lock:
            if self.state != "playing":
                return self.status()
            pos = self._current_position_locked()
            proc = self.proc
            if proc is not None and proc.poll() is None:
                if os.name == "posix":
                    try:
                        os.kill(proc.pid, signal.SIGSTOP)
                    except OSError:
                        pass
                else:
                    # Windows : pas de SIGSTOP, on arrête le processus et on reprendra à la position.
                    self._kill_locked()
            self.position_base = pos
            self.play_started = None
            self.state = "paused"
            self._save_state_locked()
            return self.status()

    def stop(self) -> dict:
        with self.lock:
            self._kill_locked()
            self.state = "stopped"
            self.position_base = 0.0
            self.play_started = None
            self.error = None
            self.fail_count = 0
            self._save_state_locked()
            return self.status()

    def _advance_locked(self, reset_fail: bool = False) -> None:
        track = self.current
        if track is not None:
            self._push_history_locked(track)
        nxt: dict | None = None
        if self.queue:
            nxt = self.queue.pop(0)
        elif self.repeat == "all" and self.history:
            candidates = list(self.history)
            self.history = []
            if self.shuffle:
                random.shuffle(candidates)
            self.queue.extend(candidates)
            if self.queue:
                nxt = self.queue.pop(0)
        if reset_fail:
            self.fail_count = 0
        if nxt is None:
            self._kill_locked()
            self.state = "stopped"
            self.position_base = 0.0
            self.play_started = None
            self._save_state_locked()
            return
        self.current = nxt
        self.position_base = 0.0
        self._spawn_locked(0.0)

    def next(self) -> dict:
        with self.lock:
            self._advance_locked(reset_fail=True)
            self._save_state_locked()
            return self.status()

    def previous(self) -> dict:
        with self.lock:
            if self.history:
                prev = self.history.pop()
                if self.current is not None:
                    self.queue.insert(0, self.current)
                self.current = prev
                self.fail_count = 0
                self.position_base = 0.0
                self._spawn_locked(0.0)
            elif self.current is not None:
                self.fail_count = 0
                self.position_base = 0.0
                self._spawn_locked(0.0)
            self._save_state_locked()
            return self.status()

    def set_volume(self, body: dict) -> dict:
        with self.lock:
            raw = body.get("volume")
            if isinstance(raw, bool) or not isinstance(raw, (int, float)):
                raise EngineError(400, "Volume invalide (nombre entre 0 et 100).")
            try:
                value = int(round(float(raw)))
            except (TypeError, ValueError, OverflowError):
                raise EngineError(400, "Volume invalide (nombre entre 0 et 100).")
            value = max(0, min(100, value))
            if value == self.volume:
                return self.status()
            if self.state == "playing":
                pos = self._current_position_locked()
                self.volume = value
                self._spawn_locked(pos)
            elif self.state == "paused":
                pos = self._current_position_locked()
                self._kill_locked()
                self.volume = value
                self.position_base = pos
            else:
                self.volume = value
            self._save_state_locked()
            return self.status()

    def set_repeat(self, body: dict) -> dict:
        with self.lock:
            mode = body.get("mode")
            if mode not in ("off", "one", "all"):
                raise EngineError(400, "Mode de répétition invalide (off, one ou all).")
            self.repeat = mode
            self._save_state_locked()
            return self.status()

    def set_shuffle(self, body: dict) -> dict:
        with self.lock:
            enabled = body.get("enabled")
            if not isinstance(enabled, bool):
                raise EngineError(400, "Paramètre 'enabled' invalide (booléen attendu).")
            if enabled and not self.shuffle:
                random.shuffle(self.queue)
            self.shuffle = enabled
            self._save_state_locked()
            return self.status()

    # --- File d'attente
    def queue_add(self, body: dict) -> dict:
        with self.lock:
            paths = body.get("paths")
            if paths is None and "path" in body:
                paths = [body.get("path")]
            if not isinstance(paths, list) or not paths:
                raise EngineError(400, "Aucune musique à ajouter.")
            if len(paths) > MAX_QUEUE_ADD:
                raise EngineError(400, f"Trop de musiques ajoutées d'un coup ({MAX_QUEUE_ADD} maximum).")
            added: list[dict] = []
            for item in paths:
                added.append(self.library.get_track(item))
            self.queue.extend(added)
            self._save_state_locked()
            return self.status()

    def queue_remove(self, body: dict) -> dict:
        with self.lock:
            index = body.get("index")
            if isinstance(index, bool) or not isinstance(index, int):
                raise EngineError(400, "Index invalide.")
            if index < 0 or index >= len(self.queue):
                raise EngineError(404, "Musique introuvable dans la file d'attente.")
            self.queue.pop(index)
            self._save_state_locked()
            return self.status()

    def queue_reorder(self, body: dict) -> dict:
        with self.lock:
            source = body.get("from")
            target = body.get("to")
            for name, value in (("from", source), ("to", target)):
                if isinstance(value, bool) or not isinstance(value, int):
                    raise EngineError(400, f"Paramètre '{name}' invalide.")
            count = len(self.queue)
            if source < 0 or source >= count or target < 0 or target >= count:
                raise EngineError(404, "Position invalide dans la file d'attente.")
            if source != target:
                track = self.queue.pop(source)
                self.queue.insert(target, track)
                self._save_state_locked()
            return self.status()

    def queue_clear(self) -> dict:
        with self.lock:
            self.queue = []
            self._save_state_locked()
            return self.status()

    # --- Surveillance du processus ffmpeg
    def _monitor_loop(self) -> None:
        while not self._stop_event.wait(0.2):
            try:
                self._tick()
            except Exception:  # noqa: BLE001 - le moniteur ne doit jamais mourir
                log.exception("Erreur du moniteur musical")

    def _tick(self) -> None:
        with self.lock:
            if self.state != "playing" or self.proc is None:
                return
            returncode = self.proc.poll()
            if returncode is None:
                return
            elapsed_playing = time.monotonic() - self.spawned_at
            self.proc = None
            if returncode != 0 and elapsed_playing < 1.5:
                self.fail_count += 1
                self.error = f"Lecture impossible (ffmpeg code {returncode})."
                if self.fail_count >= 3:
                    self.state = "stopped"
                    self.position_base = 0.0
                    self.play_started = None
                    self._save_state_locked()
                    return
            else:
                self.fail_count = 0
            self.position_base = 0.0
            self.play_started = None
            if self.repeat == "one" and self.current is not None:
                self._spawn_locked(0.0)
            else:
                self._advance_locked()
            self._save_state_locked()


# --------------------------------------------------------------------------- Façade et HTTP

class MusicEngine:
    """Assemble bibliothèque + lecteur et expose les opérations de l'API interne."""

    def __init__(self, config: Config):
        config.data_dir.mkdir(parents=True, exist_ok=True)
        self.config = config
        self.library = Library(config)
        self.player = Player(self.library, config)

    def start(self) -> None:
        self.player.start()

    def shutdown(self) -> None:
        self.player.shutdown()

    def health(self) -> dict:
        return {
            "ok": True,
            "engine": ENGINE_NAME,
            "version": ENGINE_VERSION,
            "root": str(self.config.root),
            "root_exists": os.path.isdir(self.library.root_real),
            "ffmpeg": self.library.has_ffmpeg,
            "ffprobe": self.library.has_ffprobe,
        }

    def rescan(self) -> dict:
        self.library.ensure_scanned(force=True)
        self.library._ensure_probed()
        with self.library.lock:
            count = len(self.library.files)
        return {"ok": True, "count": count}

    def library_list(self, query: dict[str, str]) -> dict:
        return self.library.list_library(query)

    def cover(self, tid: str) -> tuple[bytes, str]:
        return self.library.cover(tid)

    def post(self, path: str, body: dict) -> dict:
        player = self.player
        routes = {
            "/play": player.play,
            "/pause": lambda _body: player.pause(),
            "/next": lambda _body: player.next(),
            "/previous": lambda _body: player.previous(),
            "/stop": lambda _body: player.stop(),
            "/volume": player.set_volume,
            "/repeat": player.set_repeat,
            "/shuffle": player.set_shuffle,
            "/queue/add": player.queue_add,
            "/queue/remove": player.queue_remove,
            "/queue/reorder": player.queue_reorder,
        }
        handler = routes.get(path)
        if handler is None:
            raise EngineError(404, "Ressource introuvable.")
        return handler(body)

    def delete(self, path: str) -> dict:
        if path == "/queue":
            return self.player.queue_clear()
        raise EngineError(404, "Ressource introuvable.")


class MusicHandler(BaseHTTPRequestHandler):
    server_version = "NovaMusic/1.0"
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt: str, *args: object) -> None:  # noqa: A003
        log.debug("%s - %s", self.address_string(), fmt % args)

    # --- Utilitaires
    @property
    def engine(self) -> MusicEngine:
        return self.server.engine  # type: ignore[attr-defined]

    def _authorized(self) -> bool:
        token = self.engine.config.token
        if not token:
            return True
        provided = self.headers.get("X-Music-Token", "")
        return hmac.compare_digest(provided, token)

    def _send_json(self, status: int, payload: dict) -> None:
        data = json.dumps(payload, ensure_ascii=False).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        try:
            self.wfile.write(data)
        except (BrokenPipeError, ConnectionResetError):
            pass

    def _send_bytes(self, status: int, data: bytes, content_type: str) -> None:
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Cache-Control", "private, max-age=3600")
        self.end_headers()
        try:
            self.wfile.write(data)
        except (BrokenPipeError, ConnectionResetError):
            pass

    def _read_json(self) -> dict:
        try:
            length = int(self.headers.get("Content-Length") or 0)
        except ValueError:
            raise EngineError(400, "Longueur de requête invalide.")
        if length < 0 or length > MAX_BODY_BYTES:
            raise EngineError(413, "Requête trop volumineuse.")
        if length == 0:
            return {}
        raw = self.rfile.read(length)
        try:
            data = json.loads(raw.decode("utf-8"))
        except (UnicodeDecodeError, ValueError):
            raise EngineError(400, "Corps JSON invalide.")
        if not isinstance(data, dict):
            raise EngineError(400, "Corps JSON invalide (objet attendu).")
        return data

    def _dispatch(self, method: str) -> None:
        parsed = urlsplit(self.path)
        route = parsed.path.rstrip("/") or "/"
        query = {k: v[-1] for k, v in parse_qs(parsed.query, keep_blank_values=True).items()}
        if not self._authorized():
            self._send_json(401, {"detail": "Jeton du moteur musical manquant ou invalide."})
            return
        try:
            if method == "GET":
                if route == "/health":
                    self._send_json(200, self.engine.health())
                elif route == "/status":
                    self._send_json(200, self.engine.player.status())
                elif route == "/queue":
                    self._send_json(200, self.engine.player.queue_view())
                elif route == "/library":
                    self._send_json(200, self.engine.library_list(query))
                elif route == "/cover":
                    data, ctype = self.engine.cover(query.get("id", ""))
                    self._send_bytes(200, data, ctype)
                else:
                    raise EngineError(404, "Ressource introuvable.")
            elif method == "POST":
                body = self._read_json()
                if route == "/rescan":
                    self._send_json(200, self.engine.rescan())
                else:
                    self._send_json(200, self.engine.post(route, body))
            elif method == "DELETE":
                self._send_json(200, self.engine.delete(route))
            else:
                raise EngineError(405, "Méthode non autorisée.")
        except EngineError as exc:
            self._send_json(exc.status, {"detail": exc.detail})
        except (BrokenPipeError, ConnectionResetError):
            pass
        except Exception:  # noqa: BLE001
            log.exception("Erreur interne du moteur musical sur %s %s", method, route)
            self._send_json(500, {"detail": "Erreur interne du moteur musical."})

    def do_GET(self) -> None:  # noqa: N802
        self._dispatch("GET")

    def do_POST(self) -> None:  # noqa: N802
        self._dispatch("POST")

    def do_DELETE(self) -> None:  # noqa: N802
        self._dispatch("DELETE")


class EngineServer(ThreadingHTTPServer):
    daemon_threads = True
    allow_reuse_address = True

    def __init__(self, address: tuple[str, int], engine: MusicEngine):
        super().__init__(address, MusicHandler)
        self.engine = engine


def create_server(engine: MusicEngine, host: str | None = None, port: int | None = None) -> EngineServer:
    bind_host = host if host is not None else engine.config.host
    bind_port = port if port is not None else engine.config.port
    return EngineServer((bind_host, bind_port), engine)


def main() -> int:
    logging.basicConfig(
        level=os.environ.get("NOVA_MUSIC_LOG_LEVEL", "INFO").upper(),
        format="%(asctime)s %(levelname)s [%(name)s] %(message)s",
    )
    config = Config.from_env()
    try:
        engine = MusicEngine(config)
    except OSError as exc:
        log.error("Initialisation impossible (%s).", exc)
        return 1
    engine.start()
    try:
        server = create_server(engine)
    except OSError as exc:
        engine.shutdown()
        log.error("Écoute impossible sur %s:%s (%s).", config.host, config.port, exc)
        return 1
    stop_lock = threading.Lock()
    stopping = {"value": False}

    def request_shutdown(signum: int, _frame: object) -> None:
        with stop_lock:
            if stopping["value"]:
                return
            stopping["value"] = True
        log.info("Signal %s reçu : arrêt du moteur musical.", signum)
        threading.Thread(target=server.shutdown, daemon=True).start()

    for sig_name in ("SIGTERM", "SIGINT"):
        sig = getattr(signal, sig_name, None)
        if sig is not None:
            try:
                signal.signal(sig, request_shutdown)
            except (ValueError, OSError):
                pass

    actual_host, actual_port = server.server_address[0], server.server_address[1]
    log.info(
        "%s %s — racine %s, écoute http://%s:%s, sortie %s (ffmpeg=%s, ffprobe=%s).",
        APP_TITLE, ENGINE_VERSION, config.root, actual_host, actual_port,
        engine.player.output_mode, engine.library.has_ffmpeg, engine.library.has_ffprobe,
    )
    if not config.token and config.host == "127.0.0.1":
        log.warning("NOVA_MUSIC_ENGINE_TOKEN vide : moteur local sans jeton (développement uniquement).")
    try:
        server.serve_forever(poll_interval=0.3)
    finally:
        server.server_close()
        engine.shutdown()
        log.info("Moteur musical arrêté.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
