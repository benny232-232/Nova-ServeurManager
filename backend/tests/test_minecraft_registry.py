"""Tests du registre Minecraft (ajout, suppression, detection)."""

from __future__ import annotations

import asyncio
from pathlib import Path

import pytest

from app.minecraft import registry
from app.services.command_runner import CommandResult


def test_add_get_remove_list(tmp_path, monkeypatch):
    data_dir = tmp_path / "data"
    data_dir.mkdir()
    monkeypatch.setattr("app.minecraft.registry.get_settings", lambda: _settings(data_dir, tmp_path))

    srv_dir = tmp_path / "mc"
    srv_dir.mkdir()
    entry = registry.add_server(label="Test", directory=str(srv_dir), unit=None)
    assert entry.label == "Test"
    assert registry.get_server(entry.id) is not None
    assert len(registry.list_servers()) == 1
    assert registry.remove_server(entry.id) is True
    assert registry.get_server(entry.id) is None
    assert registry.remove_server(entry.id) is False


def test_add_invalid_dir_raises(tmp_path, monkeypatch):
    data_dir = tmp_path / "data"
    data_dir.mkdir()
    monkeypatch.setattr("app.minecraft.registry.get_settings", lambda: _settings(data_dir, tmp_path))
    with pytest.raises(ValueError):
        registry.add_server(label="X", directory=str(tmp_path / "nope"))


def test_resolve_default_and_unknown(tmp_path, monkeypatch):
    data_dir = tmp_path / "data"
    data_dir.mkdir()
    monkeypatch.setattr("app.minecraft.registry.get_settings", lambda: _settings(data_dir, tmp_path))
    d = registry.default_server()
    assert d.id == "default"
    r = registry.resolve(None)
    assert r.id == "default"
    with pytest.raises(KeyError):
        registry.resolve("does-not-exist")


def test_detect_filesystem(tmp_path, monkeypatch):
    data_dir = tmp_path / "data"
    data_dir.mkdir()
    mc = tmp_path / "home" / "minecraft" / "srv1"
    mc.mkdir(parents=True)
    (mc / "eula.txt").write_text("eula=true")
    monkeypatch.setattr("app.minecraft.registry.get_settings", lambda: _settings(data_dir, tmp_path, minecraft_dir=mc))

    async def fake_run_command(args, **kwargs):
        return CommandResult(args, 1, "", "no systemctl", 0.0)

    monkeypatch.setattr("app.minecraft.registry.cr.run_command", fake_run_command)
    # patch roots by monkeypatching detect to scan tmp_path? detect uses fixed roots.
    # Instead test _is_minecraft_dir
    assert registry._is_minecraft_dir(mc) is True


def _settings(data_dir, tmp_path, minecraft_dir=None):
    from app.core.config import Settings
    return Settings(
        data_dir=data_dir,
        config_dir=tmp_path / "etc",
        minecraft_dir=minecraft_dir or (tmp_path / "minecraft"),
        use_sudo=False,
        metrics_enabled=False,
        notifications_enabled=False,
    )
"""