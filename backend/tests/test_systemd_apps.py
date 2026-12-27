"""Tests systemd, tableau de bord, pages Discord et Playit (adaptateurs simulés)."""
from __future__ import annotations

import pytest

from app.services import command_runner as cr
from app.services.command_runner import CommandResult

UNIT_DATA = {
    "celestech.service": {
        "Description": "Minecraft NeoForge Celestech", "LoadState": "loaded", "ActiveState": "active",
        "SubState": "running", "UnitFileState": "enabled", "MainPID": "1200", "mono": "600",
    },
    "discord-bot.service": {
        "Description": "Bot Discord", "LoadState": "loaded", "ActiveState": "active",
        "SubState": "running", "UnitFileState": "enabled", "MainPID": "4242", "mono": "300",
    },
    "playit.service": {
        "Description": "Playit tunnel", "LoadState": "loaded", "ActiveState": "inactive",
        "SubState": "dead", "UnitFileState": "enabled", "MainPID": "0", "mono": "0",
    },
    "nova.service": {
        "Description": "NOVA Server Manager", "LoadState": "loaded", "ActiveState": "active",
        "SubState": "running", "UnitFileState": "enabled", "MainPID": "80", "mono": "600",
    },
    "cron.service": {
        "Description": "Periodic Command Scheduler", "LoadState": "loaded", "ActiveState": "active",
        "SubState": "running", "UnitFileState": "enabled", "MainPID": "900", "mono": "900",
    },
    "broken.service": {
        "Description": "Service cassé", "LoadState": "loaded", "ActiveState": "failed",
        "SubState": "failed", "UnitFileState": "enabled", "MainPID": "0", "mono": "0",
    },
}


# Horloge monotone fixe : l'uptime lu ne doit pas dépendre de l'âge de la machine
# (un runner fraîchement démarré a une horloge monotone très basse).
FAKE_MONOTONIC = 10_000.0


def show_block(unit: str) -> str:
    data = UNIT_DATA[unit]
    mono = int((FAKE_MONOTONIC - float(data["mono"])) * 1_000_000) if data["mono"] != "0" else 0
    lines = [
        f"Id={unit}", f"Description={data['Description']}", f"LoadState={data['LoadState']}",
        f"ActiveState={data['ActiveState']}", f"SubState={data['SubState']}",
        f"UnitFileState={data['UnitFileState']}", f"MainPID={data['MainPID']}",
        f"ActiveEnterTimestampMonotonic={mono}", f"StateChangeTimestampMonotonic={mono}",
        f"FragmentPath=/etc/systemd/system/{unit}", "WorkingDirectory=/home/nova-admin",
        "MemoryCurrent=268435456", "TasksCurrent=12",
    ]
    return "\n".join(lines) + "\n"


def fake_handler(calls, *, failing_actions=False):
    async def fake(args, **kwargs):
        calls.append(list(args))
        joined = " ".join(args)
        if "list-units" in args:
            lines = ["UNIT LOAD ACTIVE SUB DESCRIPTION"]
            for unit, d in UNIT_DATA.items():
                lines.append(f"{unit} {d['LoadState']} {d['ActiveState']} {d['SubState']} {d['Description']}")
            return CommandResult(args, 0, "\n".join(lines), "", 0.01)
        if "show" in args:
            units = [a for a in args if a.endswith(".service")][:40]
            blocks = [show_block(u) for u in units if u in UNIT_DATA]
            return CommandResult(args, 0, "\n\n".join(blocks), "", 0.01)
        if "nova-ctl" in args[0]:
            if failing_actions:
                return CommandResult(args, 1, "", "Failed to restart celestech.service: Access denied", 0.01)
            return CommandResult(args, 0, "", "", 0.01)
        if "journalctl" in args[0]:
            text = (
                "2026-12-20T10:00:00+0000 host discord-bot[4242]: token=MTIzNDU2Nzg5MDEyMzQ1Njc4OTAxMjM0NTY3ODkwMTIzNDU2.ABCDEF.GhIjKlMnOpQrStUvWxYz1234567890abcdef\n"
                "2026-12-20T10:00:01+0000 host discord-bot[4242]: password=SuperSecret! connexion perdue\n"
                "2026-12-20T10:00:02+0000 host discord-bot[4242]: Error: ECONNRESET\n"
            )
            if "-p" in args:
                return CommandResult(args, 0, "\n".join(text.splitlines()[1:]), "", 0.01)
            return CommandResult(args, 0, text, "", 0.01)
        if args and args[0].endswith("/node") or args == ["node", "--version"]:
            return CommandResult(args, 0, "v22.11.0\n", "", 0.01)
        return CommandResult(args, 0, "", "", 0.01)

    return fake


def test_services_list_and_filters(admin, monkeypatch, settings):
    calls: list[list[str]] = []
    monkeypatch.setattr(cr, "run_command", fake_handler(calls))
    monkeypatch.setattr("app.services.systemd.time.monotonic", lambda: FAKE_MONOTONIC)
    response = admin.get("/api/services")
    assert response.status_code == 200, response.text
    data = response.json()
    assert data["count"] == 6
    assert data["active"] == 4
    assert data["failed"] == 1
    by_name = {u["name"]: u for u in data["units"]}
    minecraft = by_name["celestech.service"]
    assert minecraft["active"] is True
    assert minecraft["managed"] is True
    assert minecraft["main_pid"] == 1200
    assert 500 <= minecraft["uptime_seconds"] <= 700
    assert minecraft["description"] == "Minecraft NeoForge Celestech"
    assert by_name["cron.service"]["managed"] is False
    assert by_name["broken.service"]["failed"] is True
    # Détail d'un service
    detail = admin.get("/api/services/celestech.service")
    assert detail.status_code == 200
    assert detail.json()["unit_file_state"] == "enabled"
    assert admin.get("/api/services/pas-un-service;rm").status_code == 400


def test_service_actions_are_restricted_and_audited(admin, monkeypatch, settings):
    calls: list[list[str]] = []
    monkeypatch.setattr(cr, "run_command", fake_handler(calls))
    ok = admin.post("/api/services/celestech.service/action", json={"action": "restart"})
    assert ok.status_code == 200, ok.text
    assert ok.json()["ok"] is True
    helper_calls = [c for c in calls if "nova-ctl" in c[0]]
    assert helper_calls == [[f"{settings.helper_dir}/nova-ctl", "restart", "celestech.service"]]
    # Service non géré : refusé sans appel système
    calls.clear()
    denied = admin.post("/api/services/cron.service/action", json={"action": "stop"})
    assert denied.status_code == 403
    assert [c for c in calls if "nova-ctl" in c[0]] == []
    # Action inconnue
    assert admin.post("/api/services/celestech.service/action", json={"action": "mask"}).status_code == 400
    # Échec du helper remonté proprement
    calls.clear()
    monkeypatch.setattr(cr, "run_command", fake_handler(calls, failing_actions=True))
    failed = admin.post("/api/services/playit.service/action", json={"action": "start"})
    assert failed.status_code == 502
    assert "Access denied" in failed.json()["detail"]
    audit = admin.get("/api/audit?action=services.action").json()["entries"]
    assert any(e["target"] == "celestech.service" and e["success"] is True for e in audit)
    assert any(e["target"] == "cron.service" and e["success"] is False for e in audit)


def test_service_action_permissions(client, operator, monkeypatch, settings):
    from conftest import VIEWER_PASSWORD, do_login

    calls: list[list[str]] = []
    monkeypatch.setattr(cr, "run_command", fake_handler(calls))
    assert operator.post("/api/services/celestech.service/action", json={"action": "restart"}).status_code == 200
    other = client.__class__(client.app)
    try:
        do_login(other, "viewer", VIEWER_PASSWORD)
        denied = other.post("/api/services/celestech.service/action", json={"action": "restart"})
        assert denied.status_code == 403
    finally:
        other.close()


def test_service_logs_redact_secrets(admin, monkeypatch):
    calls: list[list[str]] = []
    monkeypatch.setattr(cr, "run_command", fake_handler(calls))
    response = admin.get("/api/services/discord-bot.service/logs", params={"lines": 50})
    assert response.status_code == 200
    body = response.json()
    text = body["text"]
    assert "token=[MASQUÉ]" in text
    assert "MTIzNDU2Nzg5MDEyMzQ1Njc4OTAxMjM0NTY3ODkwMTIzNDU2" not in text
    assert "GhIjKlMnOpQrStUvWxYz1234567890abcdef" not in text
    assert "SuperSecret!" not in text
    assert "password=[MASQUÉ]" in text
    assert body["error"] is None


def test_dashboard_overview(admin, monkeypatch):
    calls: list[list[str]] = []
    monkeypatch.setattr(cr, "run_command", fake_handler(calls))
    response = admin.get("/api/system/overview")
    assert response.status_code == 200, response.text
    data = response.json()
    assert data["info"]["hostname"]
    assert data["info"]["ram_total"] > 0
    assert data["info"]["cpu_cores_logical"] >= 1
    assert data["metrics"]["ram"]["total"] > 0
    cards = {c["key"]: c for c in data["services"]}
    assert set(cards) == {"minecraft", "discord", "playit", "nova"}
    assert cards["minecraft"]["name"] == "Minecraft · Celestech"
    assert cards["minecraft"]["active"] is True
    assert cards["minecraft"]["managed"] is True
    assert cards["playit"]["active"] is False
    assert cards["playit"]["managed"] is True
    assert cards["nova"]["href"].startswith("/services")


def test_discord_status_masks_secrets(admin, monkeypatch, discord_dir, settings):
    calls: list[list[str]] = []
    monkeypatch.setattr(cr, "run_command", fake_handler(calls))
    (discord_dir / ".env").write_text("DISCORD_TOKEN=ne-doit-jamais-fuiter\n", encoding="utf-8")
    (discord_dir / "index.js").write_text("console.log('bot')\n", encoding="utf-8")
    response = admin.get("/api/apps/discord/status")
    assert response.status_code == 200, response.text
    data = response.json()
    assert data["service"] == "discord-bot.service"
    assert data["active"] is True
    assert data["node"]["version"] == "v22.11.0"
    assert data["directory_exists"] is True
    errors_text = "\n".join(data["recent_errors"])
    assert "ECONNRESET" in errors_text
    assert "SuperSecret!" not in errors_text
    assert "MTIzNDU2Nzg5" not in errors_text
    assert "ne-doit-jamais-fuiter" not in response.text
    assert ".env" in data["secrets_policy"]


def test_discord_and_playit_actions(admin, monkeypatch, settings):
    calls: list[list[str]] = []
    monkeypatch.setattr(cr, "run_command", fake_handler(calls))
    assert admin.post("/api/apps/discord/action", json={"action": "restart"}).status_code == 200
    assert admin.post("/api/apps/playit/action", json={"action": "start"}).status_code == 200
    helper_calls = [c for c in calls if "nova-ctl" in c[0]]
    assert [f"{settings.helper_dir}/nova-ctl", "restart", "discord-bot.service"] in helper_calls
    assert [f"{settings.helper_dir}/nova-ctl", "start", "playit.service"] in helper_calls
    assert admin.post("/api/apps/playit/action", json={"action": "explode"}).status_code == 400
    playit = admin.get("/api/apps/playit/status")
    assert playit.status_code == 200
    assert playit.json()["active"] is False
    assert playit.json()["recent_logs"]
