"""Erreurs du module NOVA AI Studio."""
from __future__ import annotations


class AIError(Exception):
    """Erreur métier avec code HTTP associé."""

    def __init__(self, message: str, status_code: int = 400) -> None:
        super().__init__(message)
        self.message = message
        self.status_code = status_code
