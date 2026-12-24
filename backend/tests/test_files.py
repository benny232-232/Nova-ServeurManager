"""Tests du gestionnaire de fichiers : opérations réelles et sécurité des chemins."""
from __future__ import annotations

import os
import time
from pathlib import Path

import pytest


@pytest.fixture()
def populated(files_root, admin):
    (files_root / "docs").mkdir(parents=True, exist_ok=True)
    (files_root / "hello.txt").write_text("Bonjour NOVA\n", encoding="utf-8")
    (files_root / "docs" / "note.txt").write_text("note interne", encoding="utf-8")
    (files_root / ".hidden").write_text("fichier caché", encoding="utf-8")
    (files_root / ".env").write_text("DISCORD_TOKEN=super-secret-token-value\n", encoding="utf-8")
    (files_root / "private.key").write_text("-----BEGIN PRIVATE KEY-----\n", encoding="utf-8")
    outside = files_root.parent / "outside.txt"
    outside.write_text("hors racine", encoding="utf-8")
    try:
        os.symlink(outside, files_root / "escape_link")
    except OSError:
        pass
    return admin


def test_virtual_root_lists_allowed_roots(populated, files_root):
    response = populated.get("/api/files")
    assert response.status_code == 200
    data = response.json()
    assert data["virtual"] is True
    assert str(files_root.resolve()) in data["roots"]
    assert [e["name"] for e in data["entries"]] == [str(files_root.resolve())]


def test_listing_hides_hidden_and_secrets(populated, files_root):
    visible = populated.get("/api/files", params={"path": str(files_root)}).json()
    names = {e["name"] for e in visible["entries"]}
    assert "hello.txt" in names and "docs" in names
    assert ".hidden" not in names
    assert ".env" not in names and "private.key" not in names
    all_names = {e["name"] for e in populated.get("/api/files", params={"path": str(files_root), "show_hidden": True}).json()["entries"]}
    assert ".hidden" in all_names
    assert ".env" not in all_names and "private.key" not in all_names
    assert visible["entries"][0]["is_dir"] is True  # dossiers en premier


def test_sorting_and_search(populated, files_root):
    desc = populated.get("/api/files", params={"path": str(files_root), "sort": "name", "order": "desc"}).json()
    file_names = [e["name"] for e in desc["entries"] if not e["is_dir"]]
    assert file_names == sorted(file_names, reverse=True)
    found = populated.get("/api/files", params={"path": str(files_root), "q": "note"}).json()
    assert [e["name"] for e in found["entries"]] == ["note.txt"]


def test_path_traversal_and_outside_access_are_blocked(populated, files_root):
    outside = files_root.parent / "outside.txt"
    for path in (
        str(outside),
        str(files_root / ".." / "outside.txt"),
        "/etc/passwd",
        str(files_root / ".." / ".." / ".." / "etc" / "passwd"),
        f"{files_root}/docs/../../outside.txt",
    ):
        assert populated.get("/api/files/read", params={"path": path}).status_code in (403, 404), path
    # Lien symbolique sortant : refusé
    assert populated.get("/api/files/read", params={"path": str(files_root / "escape_link")}).status_code == 403
    # Écriture hors racine
    response = populated.put("/api/files/write", json={"path": str(files_root / ".." / "evil.txt"), "content": "x"})
    assert response.status_code == 403
    assert not (files_root.parent / "evil.txt").exists()
    # Création de dossier hors racine
    assert populated.post("/api/files/mkdir", json={"path": "/tmp/nova-evil-dir-test"}).status_code == 403
    # Nom de traverse dans mkdir
    assert populated.post("/api/files/mkdir", json={"path": str(files_root / ".." / "evil-dir")}).status_code == 403


def test_sensitive_files_are_never_readable(populated, files_root):
    assert populated.get("/api/files/read", params={"path": str(files_root / ".env")}).status_code == 403
    assert populated.get("/api/files/read", params={"path": str(files_root / "private.key")}).status_code == 403
    assert populated.get("/api/files/download", params={"path": str(files_root / ".env")}).status_code == 403
    assert populated.post("/api/files/rename", json={"path": str(files_root / "hello.txt"), "new_name": ".env"}).status_code == 403
    assert populated.post("/api/files/mkdir", json={"path": str(files_root / ".ssh")}).status_code == 403


def test_read_write_roundtrip_and_backup_snapshot(populated, files_root, settings):
    hello = files_root / "hello.txt"
    read = populated.get("/api/files/read", params={"path": str(hello)})
    assert read.status_code == 200
    assert read.json()["content"] == "Bonjour NOVA\n"
    updated = populated.put("/api/files/write", json={"path": str(hello), "content": "Nouveau contenu\n"})
    assert updated.status_code == 200, updated.text
    assert hello.read_text(encoding="utf-8") == "Nouveau contenu\n"
    snapshots = list((settings.backups_dir / "auto").glob("*.tar.gz"))
    assert snapshots, "une copie de sécurité doit être créée avant modification"
    # Création d'un nouveau fichier
    created = populated.put("/api/files/write", json={"path": str(files_root / "new.txt"), "content": "abc"})
    assert created.status_code == 200
    assert (files_root / "new.txt").read_text() == "abc"
    # Fichier binaire refusé par l'éditeur
    (files_root / "image.bin").write_bytes(b"\x00\x01\x02\x03")
    assert populated.get("/api/files/read", params={"path": str(files_root / "image.bin")}).status_code == 415


def test_write_through_symlink_is_blocked(populated, files_root):
    outside = files_root.parent / "outside.txt"
    link = files_root / "write_link"
    os.symlink(outside, link)
    response = populated.put("/api/files/write", json={"path": str(link), "content": "piraté"})
    assert response.status_code == 403
    assert outside.read_text() == "hors racine"


def test_mkdir_rename_copy_move_delete(populated, files_root):
    folder = files_root / "nouveau"
    assert populated.post("/api/files/mkdir", json={"path": str(folder)}).status_code == 201
    assert folder.is_dir()
    assert populated.post("/api/files/mkdir", json={"path": str(folder)}).status_code == 409
    renamed = populated.post("/api/files/rename", json={"path": str(folder), "new_name": "renomme"})
    assert renamed.status_code == 200 and (files_root / "renomme").is_dir()
    copied = populated.post(
        "/api/files/copy",
        json={"source": str(files_root / "hello.txt"), "destination": str(files_root / "renomme" / "copie.txt")},
    )
    assert copied.status_code == 200
    assert (files_root / "renomme" / "copie.txt").read_text() == "Bonjour NOVA\n"
    moved = populated.post(
        "/api/files/move",
        json={"source": str(files_root / "renomme" / "copie.txt"), "destination": str(files_root / "deplace.txt")},
    )
    assert moved.status_code == 200
    assert (files_root / "deplace.txt").exists() and not (files_root / "renomme" / "copie.txt").exists()
    # Copie dans soi-même interdite
    assert populated.post(
        "/api/files/copy",
        json={"source": str(files_root / "renomme"), "destination": str(files_root / "renomme" / "sous")},
    ).status_code == 400
    # Suppression d'un dossier complet
    deleted = populated.delete("/api/files", params={"path": str(files_root / "renomme")})
    assert deleted.status_code == 200
    assert not (files_root / "renomme").exists()
    # La racine ne peut pas être supprimée
    assert populated.delete("/api/files", params={"path": str(files_root)}).status_code == 403


def test_upload_sanitizes_filename_and_download(populated, files_root):
    response = populated.post(
        "/api/files/upload",
        params={"path": str(files_root / "docs")},
        files={"file": ("../../evil.txt", b"contenu envoye", "text/plain")},
    )
    assert response.status_code == 201, response.text
    entry = response.json()["entry"]
    assert entry["path"] == str(files_root.resolve() / "docs" / "evil.txt")
    assert entry["name"] == "evil.txt"
    assert not (files_root.parent / "evil.txt").exists()
    download = populated.get("/api/files/download", params={"path": entry["path"]})
    assert download.status_code == 200
    assert download.content == b"contenu envoye"
    assert "evil.txt" in download.headers["content-disposition"]
    # Nom interdit
    assert populated.post(
        "/api/files/upload", params={"path": str(files_root)}, files={"file": (".env", b"x", "text/plain")}
    ).status_code == 403
    # Dossier comme fichier refusé au téléchargement
    assert populated.get("/api/files/download", params={"path": str(files_root / "docs")}).status_code == 400


def test_upload_size_limit(populated, files_root):
    big = b"a" * (6 * 1024 * 1024)  # limite de test : 5 Mio
    response = populated.post(
        "/api/files/upload", params={"path": str(files_root)}, files={"file": ("big.bin", big, "application/octet-stream")}
    )
    assert response.status_code == 413
    assert not (files_root / "big.bin").exists()


def test_file_stat_and_permissions(populated, files_root):
    stat = populated.get("/api/files/stat", params={"path": str(files_root / "hello.txt")})
    assert stat.status_code == 200
    data = stat.json()
    assert data["permissions"].startswith("-")
    assert data["mode"].startswith("0o")
    assert data["size"] == len("Bonjour NOVA\n".encode())
    assert data["owner"] and data["group"]


def test_viewer_can_read_but_not_write(client, files_root):
    from conftest import VIEWER_PASSWORD, do_login

    (files_root / "public.txt").write_text("ok", encoding="utf-8")
    do_login(client, "viewer", VIEWER_PASSWORD)
    assert client.get("/api/files/read", params={"path": str(files_root / "public.txt")}).status_code == 200
    assert client.put("/api/files/write", json={"path": str(files_root / "public.txt"), "content": "non"}).status_code == 403
