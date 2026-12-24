"""Tests monitoring/processus, réseau et mises à jour Fedora (avec helper DNF simulé)."""
from __future__ import annotations

import os
import stat
import subprocess
import threading
import time
from http.server import BaseHTTPRequestHandler, HTTPServer

import pytest

from app.services.updates import parse_check_update


def test_monitoring_latest_history_and_processes(admin):
    latest = admin.get("/api/monitoring/latest")
    assert latest.status_code == 200
    data = latest.json()
    assert 0 <= data["cpu"]["percent"] <= 100
    assert data["ram"]["total"] > 0
    assert data["disk"]["total"] > 0
    assert "in_bps" in data["network"] and "out_bps" in data["network"]
    assert len(data["cpu"]["per_core"]) >= 1
    history = admin.get("/api/monitoring/history", params={"hours": 1})
    assert history.status_code == 200 and isinstance(history.json()["points"], list)
    processes = admin.get("/api/monitoring/processes", params={"limit": 50})
    assert processes.status_code == 200
    body = processes.json()
    assert body["total"] >= 1 and len(body["processes"]) <= 50
    proc = body["processes"][0]
    for key in ("pid", "name", "username", "cpu", "memory", "status", "can_signal"):
        assert key in proc
    searched = admin.get("/api/monitoring/processes", params={"search": "python"}).json()
    assert all("python" in (p["name"] + p["cmdline"] + p["username"]).lower() for p in searched["processes"])


def test_process_signal_protections_and_real_termination(admin, monkeypatch):
    # Confirmation obligatoire
    assert admin.post("/api/monitoring/processes/1/signal", json={"signal": "TERM", "confirm": False}).status_code == 400
    # PID 1 protégé
    assert admin.post("/api/monitoring/processes/1/signal", json={"signal": "KILL", "confirm": True}).status_code == 403
    # Processus inexistant
    assert admin.post("/api/monitoring/processes/999999/signal", json={"signal": "TERM", "confirm": True}).status_code == 404
    # Signal inconnu
    assert admin.post("/api/monitoring/processes/2/signal", json={"signal": "SEGV", "confirm": True}).status_code == 400
    # Arrêt réel d'un processus enfant du même utilisateur
    proc = subprocess.Popen(["sleep", "30"])
    try:
        response = admin.post(f"/api/monitoring/processes/{proc.pid}/signal", json={"signal": "TERM", "confirm": True})
        assert response.status_code == 200, response.text
        assert response.json()["ok"] is True
        assert proc.wait(timeout=5) == -15
    finally:
        if proc.poll() is None:
            proc.kill()
    # Le processus NOVA lui-même est protégé
    info = admin.get("/api/monitoring/processes").json()
    assert admin.post(f"/api/monitoring/processes/{info['current_pid']}/signal", json={"signal": "TERM", "confirm": True}).status_code == 403


def test_network_overview_and_diagnostics(admin, settings):
    response = admin.get("/api/network/overview")
    assert response.status_code == 200, response.text
    data = response.json()
    for key in ("ipv4", "ipv6", "gateway", "dns", "interfaces", "ethernet", "firewall", "tailscale", "active_connections_count"):
        assert key in data
    assert isinstance(data["interfaces"], list)
    assert "installed" in data["tailscale"]
    assert "available" in data["firewall"]
    connections = admin.get("/api/network/connections")
    assert connections.status_code == 200 and "connections" in connections.json()
    assert admin.get("/api/network/diagnostics/inconnu").status_code == 400
    diag = admin.get("/api/network/diagnostics/ip_route")
    assert diag.status_code == 200
    assert "command" in diag.json()


def test_network_tools_validation_and_real_tests(admin):
    # Injections d'arguments refusées
    for target in ("-c 100 evil.com", "host; rm -rf /", "", "a b"):
        if target == "":
            continue
        r = admin.post("/api/network/tools", json={"tool": "ping", "target": target})
        assert r.status_code == 400, target
    assert admin.post("/api/network/tools", json={"tool": "tcp", "target": "127.0.0.1", "port": 70000}).status_code == 422
    assert admin.post("/api/network/tools", json={"tool": "http", "target": "file:///etc/passwd"}).status_code == 400
    assert admin.post("/api/network/tools", json={"tool": "http", "target": "http://user:pass@example.com"}).status_code == 400
    assert admin.post("/api/network/tools", json={"tool": "inconnu", "target": "x"}).status_code == 422

    # DNS réel
    dns = admin.post("/api/network/tools", json={"tool": "dns", "target": "localhost"})
    assert dns.status_code == 200 and dns.json()["ok"] is True
    assert "127.0.0.1" in dns.json()["output"]

    # TCP réel vers un serveur local
    import socket

    srv = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    srv.bind(("127.0.0.1", 0))
    srv.listen(1)
    port = srv.getsockname()[1]
    try:
        tcp = admin.post("/api/network/tools", json={"tool": "tcp", "target": "127.0.0.1", "port": port})
        assert tcp.status_code == 200 and tcp.json()["ok"] is True
        closed = admin.post("/api/network/tools", json={"tool": "tcp", "target": "127.0.0.1", "port": 1})
        assert closed.status_code == 200 and closed.json()["ok"] is False
    finally:
        srv.close()

    # HTTP réel vers un petit serveur local
    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            body = b"<html><body>NOVA OK</body></html>"
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *args):
            pass

    httpd = HTTPServer(("127.0.0.1", 0), Handler)
    thread = threading.Thread(target=httpd.serve_forever, daemon=True)
    thread.start()
    try:
        url = f"http://127.0.0.1:{httpd.server_address[1]}/"
        http = admin.post("/api/network/tools", json={"tool": "http", "target": url})
        assert http.status_code == 200, http.text
        result = http.json()
        assert result["ok"] is True and result["status_code"] == 200
        assert "NOVA OK" in result["output"]
    finally:
        httpd.shutdown()
        httpd.server_close()


def test_network_tools_require_operator(client):
    from conftest import VIEWER_PASSWORD, do_login

    viewer_client = client.__class__(client.app)
    try:
        do_login(viewer_client, "viewer", VIEWER_PASSWORD)
        assert viewer_client.get("/api/network/overview").status_code == 200
        assert viewer_client.post("/api/network/tools", json={"tool": "dns", "target": "localhost"}).status_code == 403
    finally:
        viewer_client.close()


def test_parse_check_update():
    sample = (
        "Last metadata expiration check: 0:01:00 ago.\n\n"
        "bash.x86_64                     5.2.26-1.fc41      updates\n"
        "kernel.x86_64                   6.12.4-200.fc41    updates\n"
        "Security: kernel-core-6.12.4-200.fc41.x86_64 is an installed security update\n"
        "Obsoleting Packages\n"
        "some-package.x86_64             1.0-1.fc41         @System\n"
        "libfoo.x86_64                   2.0-1.fc41         updates-testing\n"
    )
    updates = parse_check_update(sample)
    assert [u["package"] for u in updates] == ["bash.x86_64", "kernel.x86_64", "libfoo.x86_64"]
    assert updates[0]["version"] == "5.2.26-1.fc41" and updates[0]["repo"] == "updates"
    assert parse_check_update("") == []


FAKE_DNF = """#!/bin/bash
case "$1" in
  check-update)
    echo "Last metadata expiration check: 0:00:01 ago."
    echo "bash.x86_64 5.2.26-1.fc41 updates"
    echo "kernel.x86_64 6.12.4-200.fc41 updates"
    exit 100
    ;;
  installed-count) echo "1234" ;;
  history) printf "ID     | Command line\\n1 | install nginx\\n" ;;
  search) echo "nginx.x86_64 : Web server" ;;
  upgrade)
    echo "Updating packages..."
    sleep 0.4
    echo "Complete!"
    exit 0
    ;;
  autoremove) echo "Removing unused packages"; exit 0 ;;
  *) echo "unknown action" >&2; exit 2 ;;
esac
"""


@pytest.fixture()
def fake_dnf(settings):
    helper = os.path.join(settings.helper_dir, "nova-dnf")
    with open(helper, "w", encoding="utf-8") as fh:
        fh.write(FAKE_DNF)
    os.chmod(helper, os.stat(helper).st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
    return helper


def test_updates_status_history_search(admin, fake_dnf, settings):
    response = admin.get("/api/updates/status", params={"refresh": True})
    assert response.status_code == 200, response.text
    data = response.json()
    assert data["updates_ok"] is True
    assert data["updates_count"] == 2
    assert {u["package"] for u in data["updates"]} == {"bash.x86_64", "kernel.x86_64"}
    assert data["installed_packages"] == 1234
    assert data["kernel"] and data["fedora_version"]
    history = admin.get("/api/updates/history", params={"refresh": True})
    assert history.status_code == 200
    assert any("install nginx" in line for line in history.json()["lines"])
    search = admin.get("/api/updates/search", params={"q": "nginx"})
    assert search.status_code == 200 and any("Web server" in line for line in search.json()["lines"])
    # Terme de recherche dangereux refusé
    assert admin.get("/api/updates/search", params={"q": "-y upgrade"}).status_code == 400
    assert admin.get("/api/updates/search", params={"q": "nginx; rm -rf /"}).status_code == 400


def test_updates_upgrade_task_and_concurrency(admin, fake_dnf, settings):
    assert admin.post("/api/updates/autoremove", json={"confirm": False}).status_code == 400
    started = admin.post("/api/updates/upgrade")
    assert started.status_code == 200, started.text
    task_id = started.json()["task"]["id"]
    assert started.json()["task"]["status"] == "running"
    # Deuxième opération DNF simultanée refusée
    conflict = admin.post("/api/updates/upgrade")
    assert conflict.status_code == 409
    # Attente de la fin de la tâche
    detail = None
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        detail = admin.get(f"/api/updates/tasks/{task_id}").json()
        if detail["status"] != "running":
            break
        time.sleep(0.05)
    assert detail and detail["status"] == "success", detail
    assert detail["returncode"] == 0
    assert any("Complete!" in line for line in detail["lines"])
    assert any("Updating packages" in line for line in detail["lines"])
    # Notification de fin de mise à jour
    notifs = admin.get("/api/notifications").json()["notifications"]
    assert any(n["kind"] == "update.completed" and n["severity"] == "success" for n in notifs)
    # Après la fin, autoremove avec confirmation fonctionne
    auto = admin.post("/api/updates/autoremove", json={"confirm": True})
    assert auto.status_code == 200
    auto_id = auto.json()["task"]["id"]
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        detail = admin.get(f"/api/updates/tasks/{auto_id}").json()
        if detail["status"] != "running":
            break
        time.sleep(0.05)
    assert detail["status"] == "success"
    assert admin.get("/api/updates/tasks/inconnu").status_code == 404
    tasks = admin.get("/api/updates/tasks").json()
    assert len(tasks["tasks"]) >= 2


def test_updates_permissions(client, operator, fake_dnf):
    from conftest import VIEWER_PASSWORD, do_login

    viewer_client = client.__class__(client.app)
    try:
        do_login(viewer_client, "viewer", VIEWER_PASSWORD)
        assert viewer_client.get("/api/updates/status").status_code == 200
        assert viewer_client.post("/api/updates/upgrade").status_code == 403
        assert viewer_client.post("/api/updates/autoremove", json={"confirm": True}).status_code == 403
    finally:
        viewer_client.close()
