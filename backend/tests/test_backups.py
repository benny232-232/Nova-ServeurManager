"""Tests des sauvegardes et restaurations réelles (archives tar.gz, SHA-256, RCON)."""
from __future__ import annotations

import io
import tarfile

import pytest

from app.services import backups as backups_service
from app.services import command_runner as cr
from app.services.backups import BackupError, _safe_extract
from app.services.command_runner import CommandResult


@pytest.fixture()
def backup_env(admin, settings, minecraft_dir, discord_dir, files_root):
    (minecraft_dir / "world" / "region").mkdir(parents=True, exist_ok=True)
    (minecraft_dir / "world" / "level.dat").write_text("monde-v1", encoding="utf-8")
    (minecraft_dir / "world" / "region" / "r.0.0.mca").write_bytes(b"MCA-DATA")
    (minecraft_dir / "mods").mkdir(exist_ok=True)
    (minecraft_dir / "mods" / "mod.jar").write_bytes(b"MOD")
    (minecraft_dir / "config").mkdir(exist_ok=True)
    (minecraft_dir / "config" / "app.toml").write_text("option = 1\n", encoding="utf-8")
    (minecraft_dir / "server.properties").write_text("motd=Test\nrcon.password=SecretRcon!\n", encoding="utf-8")
    (discord_dir / "index.js").write_text("console.log('bot');\n", encoding="utf-8")
    (discord_dir / "package.json").write_text('{"name":"bot"}\n', encoding="utf-8")
    (discord_dir / ".env").write_text("DISCORD_TOKEN=ne-doit-pas-etre-sauvegarde\n", encoding="utf-8")
    (discord_dir / "node_modules" / "lib").mkdir(parents=True, exist_ok=True)
    (discord_dir / "node_modules" / "lib" / "index.js").write_text("module", encoding="utf-8")
    (settings.config_dir).mkdir(parents=True, exist_ok=True)
    (settings.config_dir / "nova.env").write_text("NOVA_PORT=8443\n", encoding="utf-8")
    (files_root / "custom.txt").write_text("contenu original", encoding="utf-8")
    return {"admin": admin, "settings": settings, "minecraft": minecraft_dir, "discord": discord_dir, "files": files_root}


def archive_members(settings, record) -> dict[str, bytes]:
    path = settings.backups_dir / record["filename"]
    members: dict[str, bytes] = {}
    with tarfile.open(path, "r:gz") as tar:
        for m in tar.getmembers():
            if m.isfile():
                fh = tar.extractfile(m)
                members[m.name] = fh.read() if fh else b""
    return members


def test_backup_kinds_and_listing(backup_env):
    admin = backup_env["admin"]
    settings = backup_env["settings"]
    kinds = admin.get("/api/backups/kinds").json()["kinds"]
    assert {k["kind"] for k in kinds} == {
        "minecraft_world", "minecraft_config", "minecraft_mods", "discord_bot", "nova_config", "custom",
    }
    # Monde (service supposé arrêté → pas de RCON) + config + mods + discord + nova
    for kind in ("minecraft_world", "minecraft_config", "minecraft_mods", "discord_bot", "nova_config"):
        response = admin.post("/api/backups", json={"kind": kind, "notes": "test"})
        assert response.status_code == 201, f"{kind}: {response.text}"
    listing = admin.get("/api/backups").json()["backups"]
    assert len(listing) == 5
    by_kind = {b["kind"]: b for b in listing}
    assert all(b["size_bytes"] > 0 and len(b["sha256"]) == 64 for b in listing)
    assert all((settings.backups_dir / b["filename"]).is_file() for b in listing)
    # Contenu du monde
    world_members = archive_members(settings, by_kind["minecraft_world"])
    assert world_members["world/level.dat"] == b"monde-v1"
    assert world_members["world/region/r.0.0.mca"] == b"MCA-DATA"
    # Configuration Minecraft
    config_members = archive_members(settings, by_kind["minecraft_config"])
    assert "server.properties" in config_members and "config/app.toml" in config_members
    # Mods
    assert archive_members(settings, by_kind["minecraft_mods"]) == {"mods/mod.jar": b"MOD"}
    # Bot Discord : .env et node_modules exclus
    discord_members = archive_members(settings, by_kind["discord_bot"])
    assert "index.js" in discord_members and "package.json" in discord_members
    assert not any(".env" in name for name in discord_members)
    assert not any("node_modules" in name for name in discord_members)
    # Configuration NOVA : config + base SQLite
    nova_members = archive_members(settings, by_kind["nova_config"])
    assert "config/nova.env" in nova_members
    assert "nova.db" in nova_members
    # Notification de fin de sauvegarde
    notifs = admin.get("/api/notifications").json()["notifications"]
    assert any(n["kind"] == "backup.completed" for n in notifs)
    # Type inconnu
    assert admin.post("/api/backups", json={"kind": "inconnu"}).status_code == 400


def test_world_backup_quiesces_server_via_rcon(backup_env, monkeypatch):
    admin = backup_env["admin"]
    settings = backup_env["settings"]
    commands: list[str] = []

    async def fake_console(command: str) -> str:
        commands.append(command)
        return "Saved the game"

    state = {"active": True, "tasks": []}

    async def fake_get_many(units):
        return {
            u: {
                "name": u, "unit": u, "active": state["active"], "active_state": "active" if state["active"] else "inactive",
                "failed": False, "main_pid": None, "uptime_seconds": None, "active_since": None, "last_change": None,
                "sub_state": "running" if state["active"] else "dead", "load_state": "loaded",
                "unit_file_state": "enabled", "description": "", "managed": True,
            }
            for u in units
        }

    async def fake_run(args, **kwargs):
        if "nova-ctl" in args[0]:
            action = args[1]
            state["tasks"].append((action, args[2]))
            state["active"] = action in ("start", "restart")
        return CommandResult(args, 0, "", "", 0.01)

    monkeypatch.setattr(backups_service, "execute_console", fake_console)
    monkeypatch.setattr("app.services.systemd.get_many", fake_get_many)
    monkeypatch.setattr(cr, "run_command", fake_run)

    created = admin.post("/api/backups", json={"kind": "minecraft_world", "name": "Monde cohérent"})
    assert created.status_code == 201, created.text
    record = created.json()
    assert record["meta"]["quiesced"] is True
    assert record["meta"]["consistent"] is True
    assert commands == ["save-off", "save-all flush", "save-on"]

    # Restauration : sauvegarde de sécurité, arrêt, remplacement, redémarrage
    (backup_env["minecraft"] / "world" / "level.dat").write_text("monde-v2", encoding="utf-8")
    commands.clear()
    assert admin.post(f"/api/backups/{record['id']}/restore", json={"confirm": False}).status_code == 400
    restored = admin.post(f"/api/backups/{record['id']}/restore", json={"confirm": True})
    assert restored.status_code == 200, restored.text
    result = restored.json()
    assert result["restored"] is True
    assert result["safety_backup_id"]
    assert result["service_restarted"] is True
    assert (backup_env["minecraft"] / "world" / "level.dat").read_text() == "monde-v1"
    assert ("stop", "celestech.service") in state["tasks"]
    assert ("start", "celestech.service") in state["tasks"]
    assert state["active"] is True
    # La sauvegarde de sécurité contient bien la version v2
    safety = next(b for b in admin.get("/api/backups").json()["backups"] if b["id"] == result["safety_backup_id"])
    assert archive_members(settings, safety)["world/level.dat"] == b"monde-v2"


def test_restore_config_mods_and_nova_config(backup_env):
    admin = backup_env["admin"]
    settings = backup_env["settings"]
    minecraft = backup_env["minecraft"]

    config_backup = admin.post("/api/backups", json={"kind": "minecraft_config"}).json()
    (minecraft / "config" / "app.toml").write_text("option = 2\n", encoding="utf-8")
    (minecraft / "server.properties").write_text("motd=Modifié\n", encoding="utf-8")
    restored = admin.post(f"/api/backups/{config_backup['id']}/restore", json={"confirm": True})
    assert restored.status_code == 200, restored.text
    assert (minecraft / "config" / "app.toml").read_text() == "option = 1\n"
    assert "motd=Test" in (minecraft / "server.properties").read_text()

    mods_backup = admin.post("/api/backups", json={"kind": "minecraft_mods"}).json()
    (minecraft / "mods" / "mod.jar").unlink()
    (minecraft / "mods" / "intrus.jar").write_bytes(b"XX")
    restored = admin.post(f"/api/backups/{mods_backup['id']}/restore", json={"confirm": True})
    assert restored.status_code == 200
    assert (minecraft / "mods" / "mod.jar").read_bytes() == b"MOD"
    assert not (minecraft / "mods" / "intrus.jar").exists()

    nova_backup = admin.post("/api/backups", json={"kind": "nova_config"}).json()
    (settings.config_dir / "nova.env").write_text("NOVA_PORT=9999\n", encoding="utf-8")
    restored = admin.post(f"/api/backups/{nova_backup['id']}/restore", json={"confirm": True})
    assert restored.status_code == 200, restored.text
    assert (settings.config_dir / "nova.env").read_text() == "NOVA_PORT=8443\n"
    assert "base de données" in restored.json()["message"]
    # La session admin reste valide (la base en ligne n'est pas écrasée)
    assert admin.get("/api/auth/me").status_code == 200


def test_discord_restore_and_custom_backup(backup_env):
    admin = backup_env["admin"]
    discord = backup_env["discord"]
    files = backup_env["files"]
    discord_backup = admin.post("/api/backups", json={"kind": "discord_bot"}).json()
    (discord / "index.js").write_text("console.log('modifié');\n", encoding="utf-8")
    (discord / ".env").write_text("DISCORD_TOKEN=nouveau-secret\n", encoding="utf-8")
    restored = admin.post(f"/api/backups/{discord_backup['id']}/restore", json={"confirm": True})
    assert restored.status_code == 200, restored.text
    assert (discord / "index.js").read_text() == "console.log('bot');\n"
    assert (discord / ".env").read_text() == "DISCORD_TOKEN=nouveau-secret\n"  # jamais écrasé

    # Sélection personnalisée
    assert admin.post("/api/backups", json={"kind": "custom", "paths": []}).status_code == 400
    assert admin.post("/api/backups", json={"kind": "custom", "paths": ["/etc/passwd"]}).status_code in (400, 403)
    assert admin.post("/api/backups", json={"kind": "custom", "paths": [str(files / ".env")]}).status_code in (400, 403)
    custom = admin.post("/api/backups", json={"kind": "custom", "paths": [str(files / "custom.txt")]})
    assert custom.status_code == 201, custom.text
    custom_id = custom.json()["id"]
    (files / "custom.txt").write_text("contenu modifié", encoding="utf-8")
    restored = admin.post(f"/api/backups/{custom_id}/restore", json={"confirm": True})
    assert restored.status_code == 200, restored.text
    assert (files / "custom.txt").read_text() == "contenu original"


def test_download_delete_sha_check_and_permissions(backup_env, client):
    admin = backup_env["admin"]
    settings = backup_env["settings"]
    from conftest import VIEWER_PASSWORD, do_login

    record = admin.post("/api/backups", json={"kind": "minecraft_mods"}).json()
    path = settings.backups_dir / record["filename"]
    download = admin.get(f"/api/backups/{record['id']}/download")
    assert download.status_code == 200
    assert download.content == path.read_bytes()
    assert "attachment" in download.headers["content-disposition"]

    # Altération de l'archive → refusée par la vérification SHA-256
    original = path.read_bytes()
    path.write_bytes(original + b"corruption")
    tampered = admin.post(f"/api/backups/{record['id']}/restore", json={"confirm": True})
    assert tampered.status_code == 400
    assert "SHA-256" in tampered.json()["detail"]
    path.write_bytes(original)

    # Le viewer peut lister mais pas gérer ni télécharger
    viewer_client = client.__class__(client.app)
    try:
        do_login(viewer_client, "viewer", VIEWER_PASSWORD)
        assert viewer_client.get("/api/backups").status_code == 200
        assert viewer_client.post("/api/backups", json={"kind": "minecraft_mods"}).status_code == 403
        assert viewer_client.get(f"/api/backups/{record['id']}/download").status_code == 403
        assert viewer_client.delete(f"/api/backups/{record['id']}").status_code == 403
    finally:
        viewer_client.close()

    deleted = admin.delete(f"/api/backups/{record['id']}")
    assert deleted.status_code == 200
    assert not path.exists()
    assert admin.delete(f"/api/backups/{record['id']}").status_code == 404
    assert admin.post("/api/backups/inconnu/restore", json={"confirm": True}).status_code == 404


def _make_tar(path, members: dict[str, bytes], symlink: bool = False) -> None:
    with tarfile.open(path, "w:gz") as tar:
        for name, data in members.items():
            info = tarfile.TarInfo(name)
            if symlink:
                info.type = tarfile.SYMTYPE
                info.linkname = "/etc/passwd"
                tar.addfile(info)
            else:
                info.size = len(data)
                tar.addfile(info, io.BytesIO(data))


def test_safe_extract_rejects_traversal_symlinks_and_absolute(tmp_path):
    dest = tmp_path / "dest"
    good = tmp_path / "good.tar.gz"
    _make_tar(good, {"world/level.dat": b"ok"})
    _safe_extract(good, dest)
    assert (dest / "world" / "level.dat").read_bytes() == b"ok"

    traversal = tmp_path / "traversal.tar.gz"
    _make_tar(traversal, {"../evil.txt": b"x"})
    with pytest.raises(BackupError, match="dangereux|traversée"):
        _safe_extract(traversal, tmp_path / "dest2")

    absolute = tmp_path / "absolute.tar.gz"
    _make_tar(absolute, {"/tmp/evil.txt": b"x"})
    with pytest.raises(BackupError):
        _safe_extract(absolute, tmp_path / "dest3")

    symlink_tar = tmp_path / "symlink.tar.gz"
    _make_tar(symlink_tar, {"link": b""}, symlink=True)
    with pytest.raises(BackupError, match="liens symboliques"):
        _safe_extract(symlink_tar, tmp_path / "dest4")
