"""Tests du terminal Linux interactif (vrai PTY + WebSocket)."""
from __future__ import annotations

import json
import time

import pytest


def _receive_until(ws, needle: str, timeout: float = 8.0) -> str:
    """Lit les trames WebSocket (binaires = sortie PTY) jusqu'à trouver `needle`."""
    collected = ""
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            message = ws.receive()
        except Exception as exc:  # pragma: no cover
            raise AssertionError(f"WebSocket fermé avant réception de {needle!r}: {exc}; reçu={collected!r}")
        if message.get("type") == "websocket.close":
            raise AssertionError(f"WebSocket fermé (code {message.get('code')}) ; reçu={collected!r}")
        if message.get("bytes") is not None:
            collected += message["bytes"].decode("utf-8", "replace")
        elif message.get("text") is not None:
            try:
                payload = json.loads(message["text"])
                if payload.get("type") == "exit":
                    raise AssertionError(f"Session terminée prématurément ; reçu={collected!r}")
            except ValueError:
                collected += message["text"]
        if needle in collected:
            return collected
    raise AssertionError(f"Motif {needle!r} non reçu. Sortie : {collected!r}")


def test_terminal_session_lifecycle_and_persistence(operator):
    shells = operator.get("/api/terminal/shells")
    assert shells.status_code == 200
    shell_paths = [s["path"] for s in shells.json()["shells"]]
    assert "/bin/bash" in shell_paths
    assert shells.json()["can_use"] is True

    created = operator.post("/api/terminal/sessions", json={"shell": "/bin/bash", "cols": 100, "rows": 30})
    assert created.status_code == 201, created.text
    session = created.json()
    session_id = session["id"]
    assert session["shell"] == "/bin/bash"

    # Session réelle : commande interactive, état conservé
    with operator.websocket_connect(f"/api/ws/terminal/{session_id}") as ws:
        ws.send_text(json.dumps({"type": "resize", "cols": 120, "rows": 40}))
        ws.send_text(json.dumps({"type": "input", "data": "echo NOVA_TEST_$((6*7))\n"}))
        output = _receive_until(ws, "NOVA_TEST_42")
        assert "NOVA_TEST_42" in output
        ws.send_text(json.dumps({"type": "input", "data": "cd /tmp && export NOVA_VAR=persistant\n"}))
        ws.send_text(json.dumps({"type": "input", "data": "echo VAR=$NOVA_VAR; pwd\n"}))
        output = _receive_until(ws, "VAR=persistant")
        assert "/tmp" in output
        # Ctrl+C interrompt une commande interactive
        ws.send_text(json.dumps({"type": "input", "data": "sleep 30\n"}))
        time.sleep(0.4)
        ws.send_text(json.dumps({"type": "input", "data": "\x03"}))
        ws.send_text(json.dumps({"type": "input", "data": "echo APRES_CTRL_C\n"}))
        output = _receive_until(ws, "APRES_CTRL_C")
        assert "APRES_CTRL_C" in output

    # La session survit à la déconnexion WebSocket et garde le répertoire + variables.
    sessions = operator.get("/api/terminal/sessions").json()["sessions"]
    assert any(s["id"] == session_id and s["alive"] for s in sessions)
    with operator.websocket_connect(f"/api/ws/terminal/{session_id}") as ws:
        ws.send_text(json.dumps({"type": "input", "data": "echo REPRISE=$NOVA_VAR; pwd\n"}))
        output = _receive_until(ws, "REPRISE=persistant")
        assert "/tmp" in output
        ws.send_text(json.dumps({"type": "input", "data": "exit\n"}))
        exit_msg = None
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            message = ws.receive()
            if message.get("text"):
                try:
                    payload = json.loads(message["text"])
                    if payload.get("type") == "exit":
                        exit_msg = payload
                        break
                except ValueError:
                    pass
            if message.get("type") == "websocket.close":
                break
        assert exit_msg is not None

    # La session terminée n'est plus listée
    sessions = operator.get("/api/terminal/sessions").json()["sessions"]
    assert not any(s["id"] == session_id for s in sessions)


def test_terminal_history_and_shell_env_are_clean(operator, settings):
    created = operator.post("/api/terminal/sessions", json={})
    session_id = created.json()["id"]
    # Les secrets NOVA ne doivent pas fuiter dans l'environnement du shell.
    with operator.websocket_connect(f"/api/ws/terminal/{session_id}") as ws:
        # Marqueur sur la même ligne que le compteur : l'invite du shell de connexion
        # peut émettre des séquences d'échappement avant la sortie des commandes.
        command = "printf 'CLEAN_%s_END\\n' \"$(env | grep -c '^NOVA_' || true)\"\n"
        ws.send_text(json.dumps({"type": "input", "data": command}))
        output = _receive_until(ws, "CLEAN_0_END")
        # Le compteur vaut 0 : aucune variable NOVA_ dans l'environnement du shell.
        assert "CLEAN_0_END" in output
    assert operator.delete(f"/api/terminal/sessions/{session_id}").status_code == 200


def test_terminal_invalid_shell_and_permissions(operator):
    assert operator.post("/api/terminal/sessions", json={"shell": "/bin/evil"}).status_code == 400
    assert operator.post("/api/terminal/sessions", json={"shell": "/usr/bin/python3"}).status_code == 400


def test_terminal_session_isolation_between_users(operator):
    from fastapi.testclient import TestClient
    from starlette.websockets import WebSocketDisconnect

    from app.main import app
    from conftest import ADMIN_PASSWORD, do_login

    created = operator.post("/api/terminal/sessions", json={})
    session_id = created.json()["id"]
    # Un autre utilisateur (même administrateur) ne peut pas s'attacher à la session WebSocket.
    other = TestClient(app)
    try:
        do_login(other, "admin", ADMIN_PASSWORD)
        with pytest.raises(WebSocketDisconnect):
            with other.websocket_connect(f"/api/ws/terminal/{session_id}") as ws:
                ws.receive()
        assert other.delete(f"/api/terminal/sessions/{session_id}").status_code == 200
    finally:
        other.close()
