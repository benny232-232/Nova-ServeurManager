"""Exclusion des fichiers sensibles lors de l'indexation de la base de connaissances.

Règles (voir docs/NEON-PROMPT.md, phase 3, point 4) : un fichier sensible n'est
JAMAIS lu, découpé, vectorisé ni stocké. Toute décision est explicite et
journalisable : la fonction renvoie la raison du refus, jamais un booléen muet.
"""
from __future__ import annotations

import re
from pathlib import Path

# Suffixes refusés (comparaison insensible à la casse).
DENIED_SUFFIXES: tuple[str, ...] = (
    ".env",
    ".pem",
    ".key",
    ".p12",
    ".pfx",
    ".p8",
    ".jks",
    ".sqlite",
    ".sqlite3",
    ".db",
    ".kdbx",
    ".htpasswd",
)

# Noms de fichiers refusés, quelle que soit l'extension visible.
DENIED_BASENAMES: frozenset[str] = frozenset(
    {
        ".env",
        ".env.local",
        ".env.production",
        ".env.development",
        ".netrc",
        ".pgpass",
        "auth.json",
        "credentials.json",
        "secrets.json",
        "tokens.json",
        "token.json",
        "id_rsa",
        "id_ed25519",
        "shadow",
        ".htaccess",
    }
)

# Dossiers refusés à l'import (nom du dossier, comparé tel quel).
DENIED_DIRS: frozenset[str] = frozenset(
    {
        ".git",
        ".svn",
        ".hg",
        "node_modules",
        "__pycache__",
        ".venv",
        "venv",
        ".history",
        ".cache",
    }
)

# Fragments de nom qui suffisent à refuser un fichier.
DENIED_NAME_TOKENS: tuple[str, ...] = ("secret", "credential", "token", "password", "passwd", "apikey", "api-key")

# Motifs de contenu refusés : une clé privée ne doit jamais entrer dans l'index.
PRIVATE_KEY_MARKERS: tuple[str, ...] = (
    "-----BEGIN PRIVATE KEY-----",
    "-----BEGIN RSA PRIVATE KEY-----",
    "-----BEGIN DSA PRIVATE KEY-----",
    "-----BEGIN EC PRIVATE KEY-----",
    "-----BEGIN OPENSSH PRIVATE KEY-----",
    "-----BEGIN PGP PRIVATE KEY BLOCK-----",
    "-----BEGIN ENCRYPTED PRIVATE KEY-----",
)

# Motifs de contenu supplémentaires (jetons longs à préfixe connu).
_CONTENT_PATTERNS: tuple[re.Pattern[str], ...] = (
    re.compile(r"(?i)\baws_secret_access_key\s*="),
    re.compile(r"(?i)\b(client_secret|api_key|apikey|access_token)\s*[:=]\s*['\"]?[A-Za-z0-9_\-]{16,}"),
    re.compile(r"\bghp_[A-Za-z0-9]{20,}"),
    re.compile(r"\bxox[baprs]-[A-Za-z0-9\-]{10,}"),
    re.compile(r"\bsk-[A-Za-z0-9]{20,}"),
)

MAX_CONTENT_SCAN_BYTES = 256 * 1024


class SecretRefused(Exception):
    """Fichier ou contenu refusé par la politique d'exclusion."""

    def __init__(self, reason: str, path: str | None = None):
        self.reason = reason
        self.path = path
        message = f"Refusé : {reason}"
        if path:
            message = f"Refusé ({path}) : {reason}"
        super().__init__(message)


def _lower(value: str) -> str:
    return value.lower()


def name_exclusion_reason(path: str | Path) -> str | None:
    """Raison d'exclure ce chemin d'après son nom, ou ``None`` s'il est accepté."""
    candidate = Path(str(path))
    parts = [p for p in candidate.parts if p not in ("", "/")]
    for directory in parts[:-1]:
        if _lower(directory) in DENIED_DIRS:
            return f"dossier exclu « {directory} »"
    name = candidate.name
    lowered = _lower(name)
    if lowered in DENIED_BASENAMES:
        return "nom de fichier réservé aux secrets"
    if lowered.startswith(".env"):
        return "fichier d'environnement"
    for suffix in DENIED_SUFFIXES:
        if lowered.endswith(suffix):
            return f"suffixe exclu « {suffix} »"
    for token in DENIED_NAME_TOKENS:
        if token in lowered:
            return f"nom contenant « {token} »"
    return None


def content_exclusion_reason(text: str) -> str | None:
    """Raison d'exclure un contenu déjà lu, ou ``None`` s'il est accepté."""
    sample = text[:MAX_CONTENT_SCAN_BYTES]
    for marker in PRIVATE_KEY_MARKERS:
        if marker in sample:
            return "clé privée détectée dans le contenu"
    for pattern in _CONTENT_PATTERNS:
        if pattern.search(sample):
            return "identifiant ou jeton détecté dans le contenu"
    return None


def ensure_importable(path: str | Path, allowed_roots: list[str | Path] | tuple[str | Path, ...]) -> Path:
    """Valide un chemin à importer : dans une racine autorisée, pas de secret.

    Lève ``SecretRefused`` avec une raison en français. Le chemin retourné est résolu.
    """
    resolved = Path(str(path)).expanduser()
    try:
        resolved = resolved.resolve(strict=False)
    except OSError as exc:  # pragma: no cover - dépend du système
        raise SecretRefused(f"chemin illisible ({exc})", str(path)) from exc

    roots: list[Path] = []
    for root in allowed_roots:
        try:
            roots.append(Path(str(root)).expanduser().resolve(strict=False))
        except OSError:  # pragma: no cover
            continue
    if not any(resolved == root or root in resolved.parents for root in roots):
        raise SecretRefused("chemin hors des racines autorisées", str(resolved))

    reason = name_exclusion_reason(resolved)
    if reason:
        raise SecretRefused(reason, str(resolved))
    return resolved


def is_importable(path: str | Path, allowed_roots: list[str | Path] | tuple[str | Path, ...]) -> bool:
    try:
        ensure_importable(path, allowed_roots)
    except SecretRefused:
        return False
    return True
