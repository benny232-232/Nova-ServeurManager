"""Hachage des mots de passe avec Argon2id."""
from __future__ import annotations

import re

from argon2 import PasswordHasher
from argon2.exceptions import InvalidHashError, VerificationError, VerifyMismatchError
from argon2.low_level import Type

# Paramètres OWASP recommandés pour Argon2id (19 Mio / 2 itérations) : ici 64 Mio / 3 itérations.
_hasher = PasswordHasher(
    time_cost=3,
    memory_cost=65536,
    parallelism=4,
    hash_len=32,
    salt_len=16,
    type=Type.ID,
)

COMMON_PASSWORDS = {
    "password", "password123", "motdepasse", "admin", "admin123", "nova", "nova123",
    "123456789", "1234567890", "qwertyuiop", "azertyuiop", "changeme", "letmein",
    "administrator", "root", "toor", "bonjour", "soleil", "1111111111",
}


def hash_password(password: str) -> str:
    return _hasher.hash(password)


def verify_password(password_hash: str, password: str) -> bool:
    try:
        return _hasher.verify(password_hash, password)
    except (VerifyMismatchError, VerificationError, InvalidHashError):
        return False


def needs_rehash(password_hash: str) -> bool:
    try:
        return _hasher.check_needs_rehash(password_hash)
    except InvalidHashError:
        return True


def validate_password_strength(password: str, username: str | None = None) -> list[str]:
    """Retourne la liste des problèmes ; vide si le mot de passe est acceptable."""
    issues: list[str] = []
    if len(password) < 10:
        issues.append("Le mot de passe doit contenir au moins 10 caractères.")
    if len(password) > 256:
        issues.append("Le mot de passe est trop long (256 caractères maximum).")
    if password.lower() in COMMON_PASSWORDS:
        issues.append("Ce mot de passe est trop courant.")
    if username and username.lower() in password.lower():
        issues.append("Le mot de passe ne doit pas contenir le nom d'utilisateur.")
    classes = sum(
        [
            bool(re.search(r"[a-z]", password)),
            bool(re.search(r"[A-Z]", password)),
            bool(re.search(r"\d", password)),
            bool(re.search(r"[^A-Za-z0-9]", password)),
        ]
    )
    if classes < 3:
        issues.append(
            "Utilisez au moins trois types de caractères (minuscules, majuscules, chiffres, symboles)."
        )
    return issues
