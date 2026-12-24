"""Rôles et permissions NOVA."""
from __future__ import annotations

ROLES = ("admin", "operator", "viewer")

# Chaque rôle hérite des permissions des rôles listés dans ROLE_INHERITS.
ROLE_INHERITS: dict[str, tuple[str, ...]] = {
    "admin": ("operator",),
    "operator": ("viewer",),
    "viewer": (),
}

ROLE_PERMISSIONS: dict[str, set[str]] = {
    "viewer": {
        "system.view",
        "metrics.view",
        "services.view",
        "logs.view",
        "files.view",
        "apps.view",
        "network.view",
        "updates.view",
        "backups.view",
        "notifications.view",
        "minecraft.files.view",
        "terminal.view",  # voit la page, mais ne peut pas ouvrir de session
        "ai.view",
        "music.view",
    },
    "operator": {
        "terminal.use",
        "services.manage",
        "apps.manage",
        "minecraft.console",
        "minecraft.files.view",
        "minecraft.files.manage",
        "files.manage",
        "process.manage",
        "updates.manage",
        "backups.manage",
        "network.tools",
        "power.manage",
        "notifications.manage",
        "ai.use",
        "music.manage",
    },
    "admin": {
        "users.manage",
        "audit.view",
        "settings.manage",
    },
}


def permissions_for(role: str) -> set[str]:
    perms: set[str] = set()
    seen: set[str] = set()

    def collect(current: str) -> None:
        if current in seen:
            return
        seen.add(current)
        perms.update(ROLE_PERMISSIONS.get(current, set()))
        for parent in ROLE_INHERITS.get(current, ()):
            collect(parent)

    collect(role)
    return perms


def has_permission(role: str, permission: str) -> bool:
    return permission in permissions_for(role)
