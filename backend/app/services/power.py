"""Actions d'alimentation contrôlées via le helper root nova-power."""
from __future__ import annotations

from app.services import command_runner as cr
from app.services.command_runner import CommandResult, error_summary

ALLOWED_DELAYS = {0, 1, 5, 10, 15, 30, 60}
CONFIRM_TEXTS = {"poweroff": "ETEINDRE", "reboot": "REDEMARRER", "cancel": "ANNULER"}
ACTION_LABELS = {"poweroff": "extinction", "reboot": "redémarrage", "cancel": "annulation"}


class PowerError(Exception):
    def __init__(self, message: str, status_code: int = 400) -> None:
        super().__init__(message)
        self.message = message
        self.status_code = status_code


async def execute_power_action(action: str, delay_minutes: int = 0) -> dict:
    if action not in CONFIRM_TEXTS:
        raise PowerError("Action d'alimentation inconnue.")
    if action == "cancel":
        args = cr.helper_command("nova-power", "cancel")
        res: CommandResult = await cr.run_command(args, timeout=20)
        if not res.ok:
            raise PowerError(f"Impossible d'annuler l'opération planifiée : {error_summary(res)}", 502)
        return {"ok": True, "action": "cancel", "message": "Opération planifiée annulée."}
    try:
        delay = int(delay_minutes)
    except (TypeError, ValueError) as exc:
        raise PowerError("Délai invalide.") from exc
    if delay not in ALLOWED_DELAYS:
        raise PowerError("Délai non autorisé (0, 1, 5, 10, 15, 30 ou 60 minutes).")
    args = cr.helper_command("nova-power", action, str(delay))
    res = await cr.run_command(args, timeout=20)
    if not res.ok:
        raise PowerError(f"Échec de l'opération : {error_summary(res)}", 502)
    label = ACTION_LABELS[action]
    if delay == 0:
        message = f"Le {label} du serveur est lancé immédiatement."
    else:
        message = f"Le {label} du serveur est planifié dans {delay} minute(s)."
    return {"ok": True, "action": action, "delay_minutes": delay, "message": message}
