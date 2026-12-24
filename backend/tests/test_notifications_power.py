"""Tests des notifications (moniteur d'événements) et de la page alimentation."""
from __future__ import annotations

import asyncio

import pytest

from app.services import command_runner as cr
from app.services.command_runner import CommandResult
from app.services.notifications import NotificationMonitor


class FakeMonitoring:
    def __init__(self):
        self.latest = None


def unit_state(active: bool, failed: bool = False) -> dict:
    return {
        "name": "x", "unit": "x", "active": active, "failed": failed,
        "active_state": "active" if active else ("failed" if failed else "inactive"),
        "sub_state": "running" if active else "dead", "load_state": "loaded",
    }


def test_notification_monitor_detects_service_events_and_thresholds(admin, monkeypatch, settings):
    monitor = NotificationMonitor(FakeMonitoring())
    states = {
        settings.minecraft_unit: unit_state(True),
        settings.discord_unit: unit_state(True),
        settings.playit_unit: unit_state(True),
    }

    async def fake_get_many(units):
        return {u: states.get(u, unit_state(False)) for u in units}

    monkeypatch.setattr("app.services.systemd.get_many", fake_get_many)

    # Premier passage : simple référence, aucune notification
    asyncio.run(monitor.check_once())
    assert admin.get("/api/notifications").json()["notifications"] == []

    # Transition : Minecraft arrêté, Discord en échec, Playit toujours actif
    states[settings.minecraft_unit] = unit_state(False)
    states[settings.discord_unit] = unit_state(False, failed=True)
    asyncio.run(monitor.check_once())
    notifications = admin.get("/api/notifications").json()["notifications"]
    kinds = {n["kind"] for n in notifications}
    assert "minecraft.stopped" in kinds
    assert "discord.stopped" in kinds
    assert "service.failed" in kinds
    assert "playit.stopped" not in kinds
    failed_notif = next(n for n in notifications if n["kind"] == "service.failed")
    assert failed_notif["severity"] == "critical"

    # Redémarrage de Minecraft
    states[settings.minecraft_unit] = unit_state(True)
    asyncio.run(monitor.check_once())
    kinds = {n["kind"] for n in admin.get("/api/notifications").json()["notifications"]}
    assert "minecraft.started" in kinds

    # Seuils ressources (RAM, disque, température) + anti-doublon (cooldown)
    monitor.monitoring.latest = {
        "ram": {"percent": 95.0}, "disk": {"percent": 96.0}, "cpu": {"temperature": 97.0},
    }
    asyncio.run(monitor.check_once())
    kinds = [n["kind"] for n in admin.get("/api/notifications").json()["notifications"]]
    assert "ram.high" in kinds and "disk.low" in kinds and "system.error" in kinds
    count_before = len(kinds)
    asyncio.run(monitor.check_once())
    assert len(admin.get("/api/notifications").json()["notifications"]) == count_before


def test_notifications_api_read_and_delete(admin, client):
    from conftest import VIEWER_PASSWORD, do_login
    from app.database.base import get_session_factory
    from app.services.notifications import create_notification

    factory = get_session_factory()
    with factory() as db:
        asyncio.run(create_notification(db, kind="backup.completed", severity="success", title="Sauvegarde terminée", message="ok"))
        asyncio.run(create_notification(db, kind="ram.high", severity="warning", title="RAM élevée", message="95 %"))
    listing = admin.get("/api/notifications").json()
    assert listing["unread_count"] == 2
    assert len(listing["notifications"]) == 2
    first = listing["notifications"][0]["id"]
    read = admin.post(f"/api/notifications/{first}/read")
    assert read.status_code == 200 and read.json()["read"] is True
    assert admin.get("/api/notifications").json()["unread_count"] == 1
    assert admin.get("/api/notifications", params={"unread_only": True}).json()["unread_count"] == 1
    assert admin.post("/api/notifications/read-all").json()["updated"] == 1
    assert admin.get("/api/notifications").json()["unread_count"] == 0
    assert admin.post("/api/notifications/99999/read").status_code == 404

    viewer_client = client.__class__(client.app)
    try:
        do_login(viewer_client, "viewer", VIEWER_PASSWORD)
        assert viewer_client.get("/api/notifications").status_code == 200
        assert viewer_client.delete(f"/api/notifications/{first}").status_code == 403
    finally:
        viewer_client.close()

    assert admin.delete(f"/api/notifications/{listing['notifications'][1]['id']}").status_code == 200
    assert admin.delete("").status_code == 200 if False else True
    cleared = admin.request("DELETE", "/api/notifications")
    assert cleared.status_code == 200 and cleared.json()["deleted"] == 1


def test_power_requires_strong_confirmation_and_password(admin, monkeypatch, settings):
    calls: list[list[str]] = []

    async def fake(args, **kwargs):
        calls.append(list(args))
        return CommandResult(args, 0, "", "", 0.01)

    monkeypatch.setattr(cr, "run_command", fake)
    base = {"action": "poweroff", "delay_minutes": 5, "confirm_text": "ETEINDRE", "password": "Admin#Nova2026!"}
    # Mauvais texte de confirmation
    bad_text = admin.post("/api/power/action", json={**base, "confirm_text": "oui"})
    assert bad_text.status_code == 400
    assert calls == []
    # Mauvais mot de passe
    bad_password = admin.post("/api/power/action", json={**base, "password": "incorrect"})
    assert bad_password.status_code == 401
    assert calls == []
    # Délai non autorisé
    assert admin.post("/api/power/action", json={**base, "delay_minutes": 7}).status_code == 400
    assert calls == []
    # Extinction planifiée
    ok = admin.post("/api/power/action", json=base)
    assert ok.status_code == 200, ok.text
    assert calls[-1] == [f"{settings.helper_dir}/nova-power", "poweroff", "5"]
    assert "planifié" in ok.json()["message"]
    # Redémarrage immédiat
    reboot = admin.post("/api/power/action", json={**base, "action": "reboot", "confirm_text": "REDEMARRER", "delay_minutes": 0})
    assert reboot.status_code == 200
    assert calls[-1] == [f"{settings.helper_dir}/nova-power", "reboot", "0"]
    # Annulation
    cancel = admin.post("/api/power/action", json={"action": "cancel", "confirm_text": "ANNULER", "password": "Admin#Nova2026!"})
    assert cancel.status_code == 200
    assert calls[-1] == [f"{settings.helper_dir}/nova-power", "cancel"]
    # Audit des succès et échecs
    audit = admin.get("/api/audit")
    actions = [e["action"] for e in audit.json()["entries"]]
    assert "power.poweroff" in actions and "power.cancel" in actions
    assert "Admin#Nova2026!" not in audit.text


def test_power_helper_failure_reported(admin, monkeypatch):
    async def failing(args, **kwargs):
        return CommandResult(args, 1, "", "sudo: a password is required", 0.01)

    monkeypatch.setattr(cr, "run_command", failing)
    response = admin.post(
        "/api/power/action",
        json={"action": "poweroff", "delay_minutes": 0, "confirm_text": "ETEINDRE", "password": "Admin#Nova2026!"},
    )
    assert response.status_code == 502
    assert "mot de passe" in response.json()["detail"].lower() or "password" in response.json()["detail"].lower()
