"""Masquage des secrets dans les journaux et sorties affichées."""
from __future__ import annotations

import re
from collections.abc import Iterable

REDACTED = "[MASQUÉ]"

_PATTERNS: list[tuple[re.Pattern[str], str]] = [
    # 1) Clés/valeurs sensibles : password=..., token: ..., api_key=..., rcon.password=...
    #    (appliqué en premier pour éviter qu'un jeton soit partiellement masqué puis re-masqué)
    (
        re.compile(
            r"(?i)\b(password|passwd|pwd|token|secret|client[_-]?secret|api[_-]?key|access[_-]?key|"
            r"private[_-]?key|rcon\.password|rcon_password|auth[_-]?token|playit[_-]?(?:secret|key|token))\b"
            r"(\s*[=:]\s*)(\"[^\"]*\"|'[^']*'|\[[A-ZÀ-Ý ]+\]|[^\s,;\[\]]+)"
        ),
        r"\1\2[MASQUÉ]",
    ),
    # 2) En-tête Authorization
    (re.compile(r"(?i)\b(bearer|basic)\s+[A-Za-z0-9._~+/=-]{8,}"), r"\1 [MASQUÉ]"),
    # 3) Jetons Discord (trois segments séparés par des points, éventuellement préfixés mfa.)
    (
        re.compile(r"(?i)(mfa\.[A-Za-z0-9_-]{20,}|[A-Za-z0-9_-]{23,30}\.[A-Za-z0-9_-]{6,10}\.[A-Za-z0-9_-]{27,45})"),
        "[JETON MASQUÉ]",
    ),
    # 4) Jetons JWT
    (re.compile(r"\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\b"), "[JETON MASQUÉ]"),
    # 5) Clés hexadécimales longues (clés d'API, secrets Playit, etc.)
    (re.compile(r"\b[a-fA-F0-9]{40,}\b"), "[CLÉ MASQUÉE]"),
    # 6) Clés de type sk-...
    (re.compile(r"\bsk-[A-Za-z0-9_-]{16,}\b"), "[CLÉ MASQUÉE]"),
]


def redact_secrets(text: str, extra_secrets: Iterable[str] | None = None) -> str:
    """Remplace les secrets connus ou reconnaissables par un marqueur."""
    if not text:
        return text
    result = text
    for pattern, replacement in _PATTERNS:
        result = pattern.sub(replacement, result)
    for secret in extra_secrets or ():
        if secret and len(secret) >= 6:
            result = result.replace(secret, REDACTED)
    return result
