"""Rapport de diagnostic NOVA : agrège tout le serveur en un document portable.

Une seule route en lecture seule (`GET /api/diagnostic/report`) rassemble
l'état du système, des services, du réseau et de la mise à jour applicative,
puis calcule une note de santé et des recommandations.

Le module est volontairement tolérant : une sous-collecte qui échoue ne fait
jamais échouer le rapport (elle est simplement absente ou marquée en erreur).
"""
from __future__ import annotations

import asyncio
from datetime import datetime, timezone
from typing import Any

from fastapi import APIRouter, Depends, Request

from app import __version__
from app.core.deps import require_permission
from app.core.security import AuthContext
from app.services.maintenance import read_state as read_maintenance_state

router = APIRouter(prefix="/api/diagnostic", tags=["diagnostic"])


async def _safe(coro, default: Any) -> Any:
    """Attend un coroutine en avalant toute erreur (diagnostic non bloquant)."""
    try:
        return await coro
    except Exception:  # noqa: BLE001 - le diagnostic ne doit jamais planter
        return default


def _safe_call(fn, default: Any) -> Any:
    try:
        return fn()
    except Exception:  # noqa: BLE001
        return default


def _round(value: Any, digits: int = 1) -> Any:
    try:
        return round(float(value), digits)
    except (TypeError, ValueError):
        return value


def _health(
    system: dict[str, Any],
    services: list[dict[str, Any]],
    network: dict[str, Any],
    app_update: dict[str, Any] | None,
    metrics: dict[str, Any] | None,
) -> dict[str, Any]:
    """Note de santé 0-100 + niveau + recommandations lisibles."""
    score = 100.0
    recommendations: list[str] = []

    # --- Services gérés
    failed = [s for s in services if s.get("failed")]
    inactive_managed = [s for s in services if s.get("managed") and not s.get("active") and not s.get("failed")]
    if failed:
        score -= min(40, 20 * len(failed))
        for svc in failed:
            recommendations.append(
                f"Le service « {svc.get('name') or svc.get('unit')} » est en échec : consultez ses journaux puis redémarrez-le."
            )
    if inactive_managed:
        score -= min(15, 5 * len(inactive_managed))
        names = ", ".join(str(s.get("name") or s.get("unit")) for s in inactive_managed)
        recommendations.append(f"Service(s) géré(s) arrêté(s) : {names}. Démarrez-les si nécessaire.")

    # --- Mémoire
    ram_percent = _round(system.get("ram_percent"), 1)
    if isinstance(ram_percent, (int, float)):
        if ram_percent >= 90:
            score -= 15
            recommendations.append(f"Mémoire saturée ({ram_percent} %) : identifiez les processus gourmands ou ajoutez de la RAM.")
        elif ram_percent >= 80:
            score -= 8
            recommendations.append(f"Mémoire élevée ({ram_percent} %) : surveillez les processus les plus consommateurs.")

    # --- Disque
    disk_percent = _round(system.get("disk_percent"), 1)
    if isinstance(disk_percent, (int, float)):
        if disk_percent >= 90:
            score -= 20
            recommendations.append(f"Disque presque plein ({disk_percent} %) : nettoyez les journaux, caches et anciennes sauvegardes.")
        elif disk_percent >= 80:
            score -= 10
            recommendations.append(f"Espace disque faible ({disk_percent} %) : prévoyez un nettoyage.")

    # --- CPU / température (métriques en direct si disponibles)
    cpu_percent = None
    temperature = system.get("temperature")
    if isinstance(metrics, dict):
        cpu = metrics.get("cpu") or {}
        cpu_percent = _round(cpu.get("percent"), 1)
        temperature = cpu.get("temperature", temperature)
    if isinstance(cpu_percent, (int, float)) and cpu_percent >= 90:
        score -= 8
        recommendations.append(f"Charge CPU très élevée ({cpu_percent} %) : vérifiez les tâches en cours.")
    temp = _round(temperature, 1)
    if isinstance(temp, (int, float)) and temp >= 85:
        score -= 8
        recommendations.append(f"Température CPU élevée ({temp} °C) : vérifiez le refroidissement.")

    # --- Réseau / pare-feu
    firewall = (network or {}).get("firewall") or {}
    if firewall.get("available") and not firewall.get("running"):
        score -= 5
        recommendations.append("Le pare-feu (firewalld) n'est pas actif : activez-le si le serveur est exposé.")

    # --- Mise à jour applicative (git)
    if isinstance(app_update, dict) and app_update.get("is_git_repo"):
        behind = app_update.get("behind_count") or app_update.get("commits_behind") or 0
        try:
            behind = int(behind)
        except (TypeError, ValueError):
            behind = 0
        if behind > 0:
            recommendations.append(f"{behind} nouvelle(s) version(s) de NOVA disponible(s) : utilisez l'onglet « Mise à jour ».")

    score = max(0, min(100, round(score)))
    if score >= 85:
        level = "excellent"
    elif score >= 70:
        level = "bon"
    elif score >= 50:
        level = "moyen"
    else:
        level = "critique"

    if not recommendations:
        recommendations.append("Aucun problème détecté : le serveur est en bonne santé.")

    return {"score": score, "level": level, "recommendations": recommendations}


@router.get("/report")
async def report(request: Request, auth: AuthContext = Depends(require_permission("metrics.view"))):
    """Construit le rapport de diagnostic complet (lecture seule)."""
    # Import local : ces modules existent déjà, mais on reste tolérant.
    system: dict[str, Any] = {}
    services: list[dict[str, Any]] = []
    network: dict[str, Any] = {}
    app_update: dict[str, Any] | None = None
    metrics: dict[str, Any] | None = None

    try:
        from app.monitoring.collector import get_system_info

        system = await _safe(asyncio.to_thread(get_system_info), {}) or {}
    except Exception:  # noqa: BLE001
        system = {}

    try:
        from app.api.system import build_service_cards

        services = await _safe(build_service_cards(), []) or []
    except Exception:  # noqa: BLE001
        services = []

    try:
        from app.services.network import get_network_overview

        network = await _safe(get_network_overview(), {}) or {}
    except Exception:  # noqa: BLE001
        network = {}

    try:
        from app.services.app_update import get_status as get_app_update_status

        app_update = await _safe(get_app_update_status(), None)
    except Exception:  # noqa: BLE001
        app_update = None

    try:
        monitoring = getattr(request.app.state, "monitoring", None)
        if monitoring is not None:
            metrics = await _safe(monitoring.get_latest(), None)
    except Exception:  # noqa: BLE001
        metrics = None

    service_rows = [
        {
            "name": s.get("name") or s.get("unit"),
            "unit": s.get("unit"),
            "active": bool(s.get("active")),
            "failed": bool(s.get("failed")),
            "state": s.get("state") or "unknown",
            "managed": bool(s.get("managed")),
            "uptime_seconds": s.get("uptime_seconds"),
        }
        for s in services
        if isinstance(s, dict)
    ]

    interfaces = network.get("ethernet") or []
    firewall = network.get("firewall") or {}

    maintenance = read_maintenance_state()
    health = _health(system, service_rows, network, app_update, metrics)
    if maintenance["enabled"]:
        health["recommendations"].insert(
            0,
            "Le serveur est en mode maintenance : les alertes automatiques sont en pause.",
        )

    return {
        "generated_at": datetime.now(timezone.utc).isoformat(),
        "version": __version__,
        "hostname": system.get("hostname") or (network.get("hostname") if isinstance(network, dict) else None),
        "os": system.get("os"),
        "kernel": system.get("kernel"),
        "architecture": system.get("architecture"),
        "uptime_seconds": system.get("uptime_seconds"),
        "cpu": {
            "model": system.get("cpu_model"),
            "cores_physical": system.get("cpu_cores_physical"),
            "cores_logical": system.get("cpu_cores_logical"),
            "temperature": system.get("temperature"),
        },
        "memory": {
            "total": system.get("ram_total"),
            "used": system.get("ram_used"),
            "available": system.get("ram_available"),
            "percent": system.get("ram_percent"),
            "swap_total": system.get("swap_total"),
            "swap_used": system.get("swap_used"),
        },
        "disk": {
            "total": system.get("disk_total"),
            "used": system.get("disk_used"),
            "free": system.get("disk_available"),
            "percent": system.get("disk_percent"),
        },
        "services": service_rows,
        "network": {
            "ipv4": network.get("ipv4"),
            "gateway": network.get("gateway"),
            "dns": network.get("dns"),
            "interfaces_up": [i.get("name") for i in interfaces if i.get("is_up")],
            "listening_ports": network.get("listening_ports"),
            "firewall": {
                "available": bool(firewall.get("available")),
                "running": bool(firewall.get("running")),
                "state": firewall.get("state"),
            },
        },
        "app_update": app_update if isinstance(app_update, dict) else None,
        "metrics": metrics,
        "maintenance": maintenance,
        "health": health,
    }
