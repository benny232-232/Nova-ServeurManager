"""Tests d'authentification, CSRF, permissions et gestion des comptes."""
from __future__ import annotations

from conftest import ADMIN_PASSWORD, OPERATOR_PASSWORD, do_login


def test_unauthenticated_access_is_rejected(client):
    for path in ("/api/system/overview", "/api/services", "/api/files", "/api/minecraft/status", "/api/backups"):
        response = client.get(path)
        assert response.status_code == 401, path
    assert client.post("/api/notifications/read-all").status_code == 401


def test_health_is_public(client):
    response = client.get("/api/health")
    assert response.status_code == 200
    body = response.json()
    assert body["status"] == "ok"
    assert body["app"] == "NOVA Server Manager"


def test_login_success_me_and_cookies(client):
    response = client.post("/api/auth/login", json={"username": "admin", "password": ADMIN_PASSWORD})
    assert response.status_code == 200
    data = response.json()
    assert data["user"]["username"] == "admin"
    assert data["user"]["role"] == "admin"
    assert "terminal.use" in data["user"]["permissions"]
    assert data["csrf_token"]
    client.headers["X-CSRF-Token"] = data["csrf_token"]
    me = client.get("/api/auth/me")
    assert me.status_code == 200
    assert me.json()["user"]["username"] == "admin"
    # Cookie de session inaccessible au JavaScript, cookie CSRF lisible par l'interface.
    raw_cookies = response.headers.get_list("set-cookie")
    session_cookie = next(c for c in raw_cookies if c.startswith("nova_session="))
    csrf_cookie = next(c for c in raw_cookies if c.startswith("nova_csrf="))
    assert "httponly" in session_cookie.lower()
    assert "httponly" not in csrf_cookie.lower()
    assert "samesite=lax" in session_cookie.lower()
    # En-têtes de sécurité présents
    assert me.headers["X-Content-Type-Options"] == "nosniff"
    assert "frame-ancestors 'none'" in me.headers["Content-Security-Policy"]
    assert me.headers["X-Frame-Options"] == "DENY"


def test_login_rate_limiting(client):
    for _ in range(3):
        response = client.post("/api/auth/login", json={"username": "admin", "password": "mauvais"})
        assert response.status_code in (401, 429)
    third = client.post("/api/auth/login", json={"username": "admin", "password": "mauvais"})
    assert third.status_code == 429
    assert "Retry-After" in third.headers
    # Même avec le bon mot de passe, le compte est temporairement bloqué.
    blocked = client.post("/api/auth/login", json={"username": "admin", "password": ADMIN_PASSWORD})
    assert blocked.status_code == 429


def test_csrf_required_for_state_changing_requests(admin):
    token = admin.headers.pop("X-CSRF-Token")
    response = admin.post("/api/auth/logout")
    assert response.status_code == 403
    assert "CSRF" in response.json()["detail"]
    admin.headers["X-CSRF-Token"] = token
    assert admin.post("/api/auth/logout").status_code == 200
    assert admin.get("/api/auth/me").status_code == 401


def test_role_permissions(client):
    do_login(client, "viewer", "View#Nova2026!")
    assert client.get("/api/system/overview").status_code == 200
    shells = client.get("/api/terminal/shells")
    assert shells.status_code == 200
    assert shells.json()["can_use"] is False
    assert client.post("/api/terminal/sessions", json={}).status_code == 403
    assert client.post("/api/backups", json={"kind": "minecraft_config"}).status_code == 403
    assert client.post("/api/power/action", json={"action": "reboot", "confirm_text": "REDEMARRER", "password": "x"}).status_code == 403
    assert client.get("/api/users").status_code == 403
    assert client.get("/api/audit").status_code == 403


def test_operator_cannot_manage_users(operator):
    assert operator.get("/api/users").status_code == 403
    assert operator.get("/api/audit").status_code == 403


def test_password_change_revokes_other_sessions(operator):
    first_csrf = operator.headers["X-CSRF-Token"]
    # Deuxième session pour le même compte
    second = do_login(operator, "operator", OPERATOR_PASSWORD)
    assert second["csrf_token"] != first_csrf
    bad = operator.post(
        "/api/auth/password",
        json={"current_password": "incorrect", "new_password": "Nouveau#Oper2026!"},
    )
    assert bad.status_code == 400
    weak = operator.post(
        "/api/auth/password",
        json={"current_password": OPERATOR_PASSWORD, "new_password": "faible"},
    )
    assert weak.status_code == 400
    ok = operator.post(
        "/api/auth/password",
        json={"current_password": OPERATOR_PASSWORD, "new_password": "Nouveau#Oper2026!"},
    )
    assert ok.status_code == 200
    assert ok.json()["revoked_sessions"] >= 1
    assert operator.get("/api/auth/me").status_code == 200
    fresh = TestClient_current(operator)
    assert fresh.post("/api/auth/login", json={"username": "operator", "password": OPERATOR_PASSWORD}).status_code == 401
    assert fresh.post("/api/auth/login", json={"username": "operator", "password": "Nouveau#Oper2026!"}).status_code == 200


def TestClient_current(client):
    from fastapi.testclient import TestClient

    from app.main import app

    return TestClient(app)


def test_sessions_listing_and_revocation(admin):
    sessions = admin.get("/api/auth/sessions")
    assert sessions.status_code == 200
    items = sessions.json()["sessions"]
    assert len(items) >= 1 and any(s["current"] for s in items)
    current = next(s for s in items if s["current"])
    response = admin.delete(f"/api/auth/sessions/{current['id']}")
    assert response.status_code == 200
    assert admin.get("/api/auth/me").status_code == 401


def test_admin_user_management(admin):
    created = admin.post("/api/users", json={"username": "technicien", "password": "Techno#Nova2026!", "role": "operator"})
    assert created.status_code == 201, created.text
    user_id = created.json()["user"]["id"]
    assert admin.post("/api/users", json={"username": "technicien", "password": "Techno#Nova2026!", "role": "operator"}).status_code == 409
    assert admin.post("/api/users", json={"username": "faible", "password": "123", "role": "viewer"}).status_code == 400
    assert admin.post("/api/users", json={"username": "roleinconnu", "password": "Techno#Nova2026!", "role": "superadmin"}).status_code == 400
    # Auto-protection de l'administrateur
    me = admin.get("/api/auth/me").json()["user"]
    assert admin.delete(f"/api/users/{me['id']}").status_code == 400
    assert admin.patch(f"/api/users/{me['id']}", json={"is_active": False}).status_code == 400
    assert admin.patch(f"/api/users/{me['id']}", json={"role": "viewer"}).status_code == 400
    updated = admin.patch(f"/api/users/{user_id}", json={"role": "viewer", "is_active": False})
    assert updated.status_code == 200
    assert updated.json()["user"]["role"] == "viewer"
    assert updated.json()["user"]["is_active"] is False
    assert admin.delete(f"/api/users/{user_id}").status_code == 200
    audit = admin.get("/api/audit")
    assert audit.status_code == 200
    actions = [e["action"] for e in audit.json()["entries"]]
    assert "users.create" in actions and "users.delete" in actions
    # Aucun mot de passe n'apparaît dans l'audit
    assert "Techno#Nova2026!" not in audit.text


def test_login_is_audited(client):
    client.post("/api/auth/login", json={"username": "admin", "password": "incorrect"})
    do_login(client, "admin", ADMIN_PASSWORD)
    entries = client.get("/api/audit?action=auth.login").json()["entries"]
    assert any(e["success"] is False for e in entries)
    assert any(e["success"] is True and e["username"] == "admin" for e in entries)
