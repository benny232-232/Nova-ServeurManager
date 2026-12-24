"""Tests Minecraft : client RCON réel (serveur factice TCP), console, fichiers, masquage."""
from __future__ import annotations

import socket
import struct
import threading

import pytest

from app.minecraft.manager import PASSWORD_MASK
from app.minecraft.rcon import RconClient, RconError
from app.services import command_runner as cr
from app.services.command_runner import CommandResult


class FakeRconServer(threading.Thread):
    """Serveur RCON minimal conforme au protocole Source, pour tester le client réel."""

    def __init__(self, password: str, responses: dict[str, str] | None = None):
        super().__init__(daemon=True)
        self.password = password
        self.responses = responses or {}
        self.commands: list[str] = []
        self._stop_event = threading.Event()
        self._sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        self._sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self._sock.bind(("127.0.0.1", 0))
        self._sock.listen(5)
        self._sock.settimeout(0.2)
        self.port = self._sock.getsockname()[1]

    @staticmethod
    def _packet(req_id: int, ptype: int, body: str) -> bytes:
        payload = struct.pack("<ii", req_id, ptype) + body.encode() + b"\x00\x00"
        return struct.pack("<i", len(payload)) + payload

    @staticmethod
    def _recv_exact(conn: socket.socket, n: int) -> bytes | None:
        data = b""
        while len(data) < n:
            chunk = conn.recv(n - len(data))
            if not chunk:
                return None
            data += chunk
        return data

    def run(self) -> None:
        while not self._stop_event.is_set():
            try:
                conn, _ = self._sock.accept()
            except (socket.timeout, TimeoutError):
                continue
            except OSError:
                break
            conn.settimeout(0.5)
            try:
                while True:
                    try:
                        raw_len = self._recv_exact(conn, 4)
                    except (socket.timeout, TimeoutError):
                        continue
                    except OSError:
                        break
                    if raw_len is None:
                        break
                    (length,) = struct.unpack("<i", raw_len)
                    payload = self._recv_exact(conn, length)
                    if payload is None:
                        break
                    req_id, ptype = struct.unpack("<ii", payload[:8])
                    body = payload[8:-2].decode("utf-8", "replace")
                    if ptype == 3:  # authentification
                        if body == self.password:
                            conn.sendall(self._packet(req_id, 2, ""))
                        else:
                            conn.sendall(self._packet(-1, 2, ""))
                    elif ptype == 2:  # commande
                        self.commands.append(body)
                        conn.sendall(self._packet(req_id, 0, self.responses.get(body, "Commande exécutée")))
            finally:
                conn.close()

    def stop(self) -> None:
        self._stop_event.set()
        try:
            self._sock.close()
        except OSError:
            pass
        self.join(timeout=2)


@pytest.fixture()
def rcon_server():
    server = FakeRconServer(
        "SuperSecretRcon!",
        {
            "list": "There are 2 of a max of 20 players online: Steve, Alex",
            "say hello": "Server: hello",
        },
    )
    server.start()
    yield server
    server.stop()


def write_server_properties(minecraft_dir, port: int, password: str = "SuperSecretRcon!", enabled: bool = True):
    (minecraft_dir / "server.properties").write_text(
        "#Minecraft server properties\n"
        "motd=A Minecraft server\n"
        f"enable-rcon={'true' if enabled else 'false'}\n"
        f"rcon.password={password}\n"
        f"rcon.port={port}\n"
        "max-players=20\n",
        encoding="utf-8",
    )


def fake_systemd_get_many(active: bool = True, pid: int | None = None):
    async def fake(units):
        result = {}
        for unit in units:
            result[unit] = {
                "name": unit, "unit": unit, "description": "Minecraft NeoForge Celestech",
                "load_state": "loaded", "active_state": "active" if active else "inactive",
                "sub_state": "running" if active else "dead", "unit_file_state": "enabled",
                "active": active, "failed": False, "main_pid": pid,
                "uptime_seconds": 5400.0 if active else None, "active_since": "2026-12-20T08:00:00+00:00",
                "last_change": "2026-12-20T08:00:00+00:00", "fragment_path": None,
                "working_directory": None, "memory_current": None, "tasks_current": None, "managed": True,
            }
        return result

    return fake


def setup_minecraft_tree(minecraft_dir):
    (minecraft_dir / "world" / "region").mkdir(parents=True, exist_ok=True)
    (minecraft_dir / "mods").mkdir(exist_ok=True)
    (minecraft_dir / "config").mkdir(exist_ok=True)
    (minecraft_dir / "logs").mkdir(exist_ok=True)
    (minecraft_dir / "defaultconfigs").mkdir(exist_ok=True)
    (minecraft_dir / "mods" / "example.jar").write_bytes(b"PK\x03\x04fakejar")
    (minecraft_dir / "eula.txt").write_text("eula=true\n", encoding="utf-8")
    (minecraft_dir / "user_jvm_args.txt").write_text("-Xmx8G\n", encoding="utf-8")


def test_rcon_client_real_protocol(rcon_server):
    client = RconClient("127.0.0.1", rcon_server.port, "SuperSecretRcon!", timeout=3)
    assert client.execute("list") == "There are 2 of a max of 20 players online: Steve, Alex"
    assert client.execute("say hello") == "Server: hello"
    assert rcon_server.commands == ["list", "say hello"]
    with pytest.raises(RconError, match="Authentification RCON refusée"):
        RconClient("127.0.0.1", rcon_server.port, "mauvais", timeout=3).execute("list")
    with pytest.raises(RconError):
        RconClient("127.0.0.1", 1, "x", timeout=0.5).execute("list")
    with pytest.raises(RconError, match="invalide"):
        client.execute("")


def test_minecraft_status_and_players(admin, minecraft_dir, rcon_server, monkeypatch):
    setup_minecraft_tree(minecraft_dir)
    write_server_properties(minecraft_dir, rcon_server.port)
    monkeypatch.setattr("app.minecraft.manager.systemd.get_many", fake_systemd_get_many(True))
    response = admin.get("/api/minecraft/status")
    assert response.status_code == 200, response.text
    data = response.json()
    assert data["name"] == "Celestech"
    assert data["service"] == "celestech.service"
    assert data["version"] == {"minecraft": "1.21.1", "neoforge": "21.1.267", "java": "Temurin 21"}
    assert data["active"] is True
    assert data["uptime_seconds"] == 5400.0
    assert data["max_memory_mb"] == 8192
    assert data["players"] == {"available": True, "online": 2, "max": 20, "names": ["Steve", "Alex"], "error": None}
    assert data["rcon"]["configured"] is True
    assert "password" not in data["rcon"] or "SuperSecretRcon!" not in response.text
    assert "SuperSecretRcon!" not in response.text
    files = {f["name"]: f["exists"] for f in data["files"]}
    assert files["world"] is True and files["mods"] is True and files["server.properties"] is True
    assert files["logs"] is True and files["defaultconfigs"] is True and files["eula.txt"] is True


def test_minecraft_console_uses_rcon_never_shell(admin, minecraft_dir, rcon_server, monkeypatch):
    setup_minecraft_tree(minecraft_dir)
    write_server_properties(minecraft_dir, rcon_server.port)
    shell_calls: list = []

    async def forbidden_shell(args, **kwargs):  # pragma: no cover
        shell_calls.append(args)
        return CommandResult(args, 0, "", "", 0.0)

    monkeypatch.setattr(cr, "run_command", forbidden_shell)
    response = admin.post("/api/minecraft/console", json={"command": "say hello"})
    assert response.status_code == 200, response.text
    assert response.json()["output"] == "Server: hello"
    assert "say hello" in rcon_server.commands
    assert shell_calls == []
    # Injection de saut de ligne / commande vide refusée
    assert admin.post("/api/minecraft/console", json={"command": "say hi\nstop"}).status_code == 400
    assert admin.post("/api/minecraft/console", json={"command": "   "}).status_code == 400
    # Audit sans fuite de secret
    audit = admin.get("/api/audit?action=minecraft.console")
    assert audit.status_code == 200
    assert any(e["target"] == "celestech.service" for e in audit.json()["entries"])


def test_minecraft_console_requires_rcon(admin, minecraft_dir, monkeypatch):
    setup_minecraft_tree(minecraft_dir)
    write_server_properties(minecraft_dir, 25575, enabled=False)
    response = admin.post("/api/minecraft/console", json={"command": "list"})
    assert response.status_code == 400
    assert "RCON" in response.json()["detail"]
    monkeypatch.setattr("app.minecraft.manager.systemd.get_many", fake_systemd_get_many(False))
    status = admin.get("/api/minecraft/status").json()
    assert status["players"]["online"] is None
    assert "RCON" in status["players"]["error"]


def test_minecraft_actions_use_systemd_helper(admin, monkeypatch, settings):
    calls: list[list[str]] = []

    async def fake(args, **kwargs):
        calls.append(list(args))
        return CommandResult(args, 0, "", "", 0.01)

    monkeypatch.setattr(cr, "run_command", fake)
    response = admin.post("/api/minecraft/action", json={"action": "stop"})
    assert response.status_code == 200
    assert calls == [[f"{settings.helper_dir}/nova-ctl", "stop", "celestech.service"]]
    assert admin.post("/api/minecraft/action", json={"action": "delete"}).status_code == 400


def test_minecraft_files_masking_and_isolation(admin, minecraft_dir):
    setup_minecraft_tree(minecraft_dir)
    write_server_properties(minecraft_dir, 25575)
    manager = f"app.api.minecraft"
    # Lecture masquée de server.properties
    read = admin.get("/api/minecraft/files/read", params={"path": str(minecraft_dir / "server.properties")})
    assert read.status_code == 200
    body = read.json()
    assert body["masked"] is True
    assert f"rcon.password={PASSWORD_MASK}" in body["content"]
    assert "SuperSecretRcon!" not in read.text
    # Écriture : le masque est remplacé par le vrai mot de passe
    new_content = body["content"].replace("motd=A Minecraft server", "motd=Nouveau MOTD")
    written = admin.put("/api/minecraft/files/write", json={"path": str(minecraft_dir / "server.properties"), "content": new_content})
    assert written.status_code == 200, written.text
    disk = (minecraft_dir / "server.properties").read_text()
    assert "motd=Nouveau MOTD" in disk
    assert "rcon.password=SuperSecretRcon!" in disk
    # Accès hors du dossier Minecraft refusé
    assert admin.get("/api/minecraft/files/read", params={"path": "/etc/passwd"}).status_code == 403
    assert admin.get("/api/minecraft/files/read", params={"path": str(minecraft_dir / ".." / "outside.txt")}).status_code == 403
    # Listing, création, upload, téléchargement, suppression
    listing = admin.get("/api/minecraft/files")
    assert listing.status_code == 200
    names = {e["name"] for e in listing.json()["entries"]}
    assert {"mods", "config", "world", "server.properties"} <= names
    created = admin.post("/api/minecraft/files/mkdir", json={"path": str(minecraft_dir / "plugins-test")})
    assert created.status_code == 201
    uploaded = admin.post(
        "/api/minecraft/files/upload", params={"path": str(minecraft_dir / "mods")},
        files={"file": ("nouveau.jar", b"jar-bytes", "application/java-archive")},
    )
    assert uploaded.status_code == 201
    assert (minecraft_dir / "mods" / "nouveau.jar").read_bytes() == b"jar-bytes"
    downloaded = admin.get("/api/minecraft/files/download", params={"path": str(minecraft_dir / "mods" / "nouveau.jar")})
    assert downloaded.status_code == 200 and downloaded.content == b"jar-bytes"
    deleted = admin.delete("/api/minecraft/files", params={"path": str(minecraft_dir / "mods" / "nouveau.jar")})
    assert deleted.status_code == 200 and not (minecraft_dir / "mods" / "nouveau.jar").exists()
    # Sauvegarde automatique créée avant modification/suppression
    assert list((admin.app.state.monitoring and __import__("pathlib").Path(__import__("app.core.config", fromlist=["get_settings"]).get_settings().backups_dir) / "auto").glob("*.tar.gz"))


def test_minecraft_files_permissions(client, operator, minecraft_dir):
    from conftest import VIEWER_PASSWORD, do_login

    setup_minecraft_tree(minecraft_dir)
    write_server_properties(minecraft_dir, 25575)
    viewer_client = client.__class__(client.app)
    try:
        do_login(viewer_client, "viewer", VIEWER_PASSWORD)
        assert viewer_client.get("/api/minecraft/status").status_code == 200
        assert viewer_client.get("/api/minecraft/files").status_code == 200
        assert viewer_client.get("/api/minecraft/files/read", params={"path": str(minecraft_dir / "eula.txt")}).status_code == 200
        assert viewer_client.post("/api/minecraft/console", json={"command": "list"}).status_code == 403
        assert viewer_client.post("/api/minecraft/action", json={"action": "restart"}).status_code == 403
        assert viewer_client.put(
            "/api/minecraft/files/write", json={"path": str(minecraft_dir / "eula.txt"), "content": "eula=false"}
        ).status_code == 403
    finally:
        viewer_client.close()
