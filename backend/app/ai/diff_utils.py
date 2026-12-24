"""Utilitaires de différence de texte (hormis tests) pour l'historique NOVA AI Studio."""
from __future__ import annotations

import difflib

MAX_DIFF_CHARS = 120_000


def unified_diff(old: str, new: str, fromfile: str = "avant", tofile: str = "après", context: int = 3) -> str:
    lines = list(
        difflib.unified_diff(
            old.splitlines(),
            new.splitlines(),
            fromfile=fromfile,
            tofile=tofile,
            lineterm="",
            n=context,
        )
    )
    text = "\n".join(lines)
    if len(text) > MAX_DIFF_CHARS:
        text = text[:MAX_DIFF_CHARS] + "\n… (différence tronquée)"
    return text
