"""Configuration pytest : environnement isolé et fixtures partagées."""
from __future__ import annotations

import os
import shutil
import sys
import tempfile
from pathlib import Path

import pytest

BACKEND_DIR = Path(__file__).resolve().parents[1]
if str(BACKEND_DIR) not in sys.path:
    sys.path.insert(0, str(BACKEND_DIR))

TEST_ROOT = Path(tempfile.mkdtemp(prefix="nova-tests-"))

os.environ.update(
    {
        "NOVA_DATA_DIR": str(TEST_ROOT / "data"),
        "NOVA_CONFIG_DIR": str(TEST_ROOT / "etc"),
        "NOVA_COOKIE_SECURE": "false",
        "NOVA_USE_SUDO": "false",
        "NOVA_METRICS_ENABLED": "false",
        "NOVA_NOTIFICATIONS_ENABLED": "false",
        "NOVA_FILE_ROOTS_RAW": str(TEST_ROOT / "files"),
        "NOVA_FILE_UPLOAD_MAX_MB": "5",
        "NOVA_FILE_TEXT_MAX_MB": "1",
        "NOVA_MINECRAFT_DIR": str(TEST_ROOT / "minecraft"),
        "NOVA_DISCORD_DIR": str(TEST_ROOT / "discord"),
        "NOVA_TERMINAL_CWD": str(TEST_ROOT),
        "NOVA_TERMINAL_SHELLS_RAW": "/bin/bash,/bin/sh",
        "NOVA_TERMINAL_SCROLLBACK_KB": "64",
        "NOVA_HELPER_DIR": str(TEST_ROOT / "helpers"),
        "NOVA_LOGIN_MAX_ATTEMPTS": "3",
        "NOVA_LOGIN_WINDOW_SECONDS": "300",
        "NOVA_LOGIN_LOCKOUT_SECONDS": "60",
        "NOVA_THRESHOLD_RAM_PERCENT": "90",
        "NOVA_THRESHOLD_DISK_PERCENT": "90",
        "NOVA_ALERT_COOLDOWN_SECONDS": "1800",
        "NOVA_ENVIRONMENT": "test",
        "NOVA_AI_SEED_DEFAULT_PROJECT": "true",
        "NOVA_AI_MAX_CONCURRENT_JOBS": "2",
        "NOVA_AI_MAX_MEMORY_MB": "1024",
        "NOVA_AI_MAX_FILE_KB": "512",
        "NOVA_AI_MAX_UPLOAD_MB": "5",
        "NOVA_AI_JOB_TIMEOUT_SECONDS": "120",
    }
)

from fastapi.testclient import TestClient  # noqa: E402

from app.core.config import get_settings  # noqa: E402
from app.core.rate_limit import login_limiter  # noqa: E402
from app.database.base import get_session_factory, init_db, reset_database  # noqa: E402
from app.database.models import User  # noqa: E402
from app.main import app  # noqa: E402
from app.security.passwords import hash_password  # noqa: E402

ADMIN_PASSWORD = "Admin#Nova2026!"
OPERATOR_PASSWORD = "Oper#Nova2026!"
VIEWER_PASSWORD = "View#Nova2026!"


@pytest.fixture()
def settings():
    return get_settings()


@pytest.fixture()
def files_root():
    return TEST_ROOT / "files"


@pytest.fixture()
def minecraft_dir():
    return TEST_ROOT / "minecraft"


@pytest.fixture()
def discord_dir():
    return TEST_ROOT / "discord"


@pytest.fixture()
def client():
    settings = get_settings()
    reset_database()
    for directory in (
        settings.data_dir,
        TEST_ROOT / "files",
        TEST_ROOT / "minecraft",
        TEST_ROOT / "discord",
        TEST_ROOT / "helpers",
        TEST_ROOT / "etc",
    ):
        shutil.rmtree(directory, ignore_errors=True)
        directory.mkdir(parents=True, exist_ok=True)
    login_limiter.clear()
    init_db()
    factory = get_session_factory()
    with factory() as db:
        db.add_all(
            [
                User(username="admin", password_hash=hash_password(ADMIN_PASSWORD), role="admin", is_active=True),
                User(username="operator", password_hash=hash_password(OPERATOR_PASSWORD), role="operator", is_active=True),
                User(username="viewer", password_hash=hash_password(VIEWER_PASSWORD), role="viewer", is_active=True),
            ]
        )
        db.commit()
    with TestClient(app) as test_client:
        yield test_client


def do_login(test_client: TestClient, username: str, password: str) -> dict:
    response = test_client.post("/api/auth/login", json={"username": username, "password": password})
    assert response.status_code == 200, response.text
    data = response.json()
    test_client.headers["X-CSRF-Token"] = data["csrf_token"]
    return data


@pytest.fixture()
def admin(client):
    do_login(client, "admin", ADMIN_PASSWORD)
    return client


@pytest.fixture()
def operator(client):
    do_login(client, "operator", OPERATOR_PASSWORD)
    return client


@pytest.fixture()
def viewer(client):
    do_login(client, "viewer", VIEWER_PASSWORD)
    return client


@pytest.fixture()
def nova(admin):
    """Identifiant du projet NOVA créé automatiquement au démarrage (client admin connecté)."""
    response = admin.get("/api/ai/projects")
    assert response.status_code == 200, response.text
    projects = response.json()["projects"]
    default = next(p for p in projects if p["default"])
    assert default["name"] == "NOVA"
    return default["id"]
