"""Tests de l'exclusion des secrets (bibliothèque standard seule, sans pytest)."""
from __future__ import annotations

import tempfile
import unittest
from pathlib import Path

from app.ai.secrets_exclusion import (
    SecretRefused,
    content_exclusion_reason,
    ensure_importable,
    is_importable,
    name_exclusion_reason,
)


class NameExclusionTests(unittest.TestCase):
    def test_env_files_refused(self) -> None:
        for name in (".env", ".env.local", "prod.env", "config/.env"):
            with self.subTest(name=name):
                self.assertIsNotNone(name_exclusion_reason(name))

    def test_key_material_refused(self) -> None:
        for name in ("server.pem", "id_rsa.key", "cert.p12", "bundle.pfx", "db.sqlite", "nova.db"):
            with self.subTest(name=name):
                self.assertIsNotNone(name_exclusion_reason(name))

    def test_token_files_refused(self) -> None:
        for name in ("tokens.json", "token.json", "auth.json", "credentials.json", "secrets.json"):
            with self.subTest(name=name):
                self.assertIsNotNone(name_exclusion_reason(name))

    def test_denied_directories_refused(self) -> None:
        for path in (".git/config", "node_modules/pkg/index.js", "__pycache__/x.pyc"):
            with self.subTest(path=path):
                self.assertIsNotNone(name_exclusion_reason(path))

    def test_name_tokens_refused(self) -> None:
        for name in ("my_secret_notes.md", "credentials.txt", "bot_token.txt", "password-list.txt"):
            with self.subTest(name=name):
                self.assertIsNotNone(name_exclusion_reason(name))

    def test_normal_files_accepted(self) -> None:
        for name in ("README.md", "notes.txt", "main.py", "docs/install.md"):
            with self.subTest(name=name):
                self.assertIsNone(name_exclusion_reason(name))


class ContentExclusionTests(unittest.TestCase):
    def test_private_key_refused(self) -> None:
        text = "clé\n-----BEGIN RSA PRIVATE KEY-----\nAAAA\n-----END RSA PRIVATE KEY-----\n"
        self.assertIsNotNone(content_exclusion_reason(text))

    def test_openssh_key_refused(self) -> None:
        self.assertIsNotNone(content_exclusion_reason("-----BEGIN OPENSSH PRIVATE KEY-----\nabc"))

    def test_token_pattern_refused(self) -> None:
        self.assertIsNotNone(content_exclusion_reason('api_key = "abcdef0123456789abcdef"'))
        self.assertIsNotNone(content_exclusion_reason("ghp_" + "a" * 30))

    def test_plain_documentation_accepted(self) -> None:
        text = "# Installation\n\nLancez `bash scripts/install.sh`. Le mot de passe est demandé.\n"
        self.assertIsNone(content_exclusion_reason(text))


class RootValidationTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = Path(tempfile.mkdtemp(prefix="nova-secrets-"))
        self.root = self.tmp / "root"
        self.root.mkdir()
        self.outside = self.tmp / "outside"
        self.outside.mkdir()
        (self.root / "ok.md").write_text("# ok\n", encoding="utf-8")
        (self.root / ".env").write_text("TOKEN=1\n", encoding="utf-8")
        (self.outside / "ok.md").write_text("# ok\n", encoding="utf-8")

    def test_path_outside_root_refused(self) -> None:
        with self.assertRaises(SecretRefused) as ctx:
            ensure_importable(self.outside / "ok.md", [self.root])
        self.assertIn("racines autorisées", str(ctx.exception))

    def test_parent_escape_refused(self) -> None:
        with self.assertRaises(SecretRefused):
            ensure_importable(self.root / ".." / "outside" / "ok.md", [self.root])

    def test_inside_root_accepted(self) -> None:
        resolved = ensure_importable(self.root / "ok.md", [self.root])
        self.assertEqual(resolved.name, "ok.md")
        self.assertTrue(is_importable(self.root / "ok.md", [self.root]))

    def test_secret_inside_root_refused(self) -> None:
        with self.assertRaises(SecretRefused):
            ensure_importable(self.root / ".env", [self.root])
        self.assertFalse(is_importable(self.root / ".env", [self.root]))


if __name__ == "__main__":
    unittest.main()
