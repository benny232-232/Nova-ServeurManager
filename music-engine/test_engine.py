#!/usr/bin/env python3
"""Tests de fumée du moteur musical NOVA (bibliothèque standard uniquement).

Lancement : python3 music-engine/test_engine.py
Les tests utilisent de faux fichiers audio et des binaires ffmpeg/ffprobe absents :
la bibliothèque, la file d'attente, la persistance, les erreurs et la sécurité des
chemins sont vérifiées. La lecture audio réelle nécessite ffmpeg sur Fedora.
"""
from __future__ import annotations

import json
import os
import tempfile
import threading
import unittest
import urllib.error
import urllib.request
from pathlib import Path

from nova_music_engine import Config, Library, MusicEngine, create_server

TOKEN = "jeton-test-moteur"


def http(port: int, method: str, path: str, body: dict | None = None, token: str | None = TOKEN):
    data = None
    headers = {}
    if token is not None:
        headers["X-Music-Token"] = token
    if body is not None:
        data = json.dumps(body).encode("utf-8")
        headers["Content-Type"] = "application/json"
    request = urllib.request.Request(
        f"http://127.0.0.1:{port}{path}", data=data, headers=headers, method=method
    )
    try:
        with urllib.request.urlopen(request, timeout=10) as response:
            raw = response.read()
            ctype = response.headers.get("Content-Type", "")
            if "application/json" in ctype:
                return response.status, json.loads(raw.decode("utf-8"))
            return response.status, raw
    except urllib.error.HTTPError as exc:
        raw = exc.read()
        try:
            payload = json.loads(raw.decode("utf-8"))
        except ValueError:
            payload = raw
        return exc.code, payload


class EngineTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        base = Path(self.tmp.name)
        self.root = base / "Musique"
        (self.root / "Album A").mkdir(parents=True)
        (self.root / "01 - Song One.mp3").write_bytes(b"fake-audio-one")
        (self.root / "Album A" / "02 - Song Two.flac").write_bytes(b"fake-audio-two")
        (self.root / "notes.txt").write_text("pas de l'audio", encoding="utf-8")
        (base / "escape.mp3").write_bytes(b"hors racine")
        self.config = Config(
            root=self.root,
            data_dir=base / "data",
            host="127.0.0.1",
            port=0,
            token=TOKEN,
            ffmpeg="ffmpeg-introuvable-nova-test",
            ffprobe="ffprobe-introuvable-nova-test",
            output="null",
        )
        self.engine = MusicEngine(self.config)
        self.engine.start()
        self.server = create_server(self.engine, host="127.0.0.1", port=0)
        self.port = self.server.server_address[1]
        self.thread = threading.Thread(target=self.server.serve_forever, kwargs={"poll_interval": 0.05}, daemon=True)
        self.thread.start()

    def tearDown(self) -> None:
        self.server.shutdown()
        self.server.server_close()
        self.thread.join(timeout=3)
        self.engine.shutdown()
        self.tmp.cleanup()

    # --- Santé et authentification
    def test_health_and_auth(self) -> None:
        status, data = http(self.port, "GET", "/health")
        self.assertEqual(status, 200)
        self.assertEqual(data["engine"], "nova-music")
        self.assertFalse(data["ffmpeg"])
        self.assertTrue(data["root_exists"])
        status, data = http(self.port, "GET", "/status", token=None)
        self.assertEqual(status, 401)
        status, data = http(self.port, "GET", "/status", token="mauvais")
        self.assertEqual(status, 401)

    # --- Bibliothèque
    def test_library_scan_search_sort(self) -> None:
        status, data = http(self.port, "GET", "/library")
        self.assertEqual(status, 200)
        self.assertEqual(data["total"], 2)
        paths = sorted(e["path"] for e in data["entries"])
        self.assertEqual(paths, ["01 - Song One.mp3", "Album A/02 - Song Two.flac"])
        self.assertTrue(all(e["format"] in ("mp3", "flac") for e in data["entries"]))

        status, data = http(self.port, "GET", "/library?q=two")
        self.assertEqual(data["total"], 1)
        self.assertEqual(data["entries"][0]["path"], "Album A/02 - Song Two.flac")

        status, data = http(self.port, "GET", "/library?sort=path&order=desc")
        self.assertEqual(data["entries"][0]["path"], "Album A/02 - Song Two.flac")

        status, data = http(self.port, "GET", "/library?path=Album%20A")
        self.assertEqual(status, 200)
        self.assertEqual(len(data["entries"]), 1)
        self.assertEqual(data["parent"], "")

        status, data = http(self.port, "GET", "/library?sort=invalide")
        self.assertEqual(status, 400)

        status, data = http(self.port, "GET", "/library?path=..")
        self.assertEqual(status, 400)

    def test_cover_missing(self) -> None:
        status, data = http(self.port, "GET", "/library")
        tid = data["entries"][0]["id"]
        status, _ = http(self.port, "GET", f"/cover?id={tid}")
        self.assertEqual(status, 404)
        status, _ = http(self.port, "GET", "/cover?id=inconnu")
        self.assertEqual(status, 404)

    # --- Sécurité des chemins
    def test_rejects_unsafe_paths(self) -> None:
        bad_paths = ["../escape.mp3", "/etc/passwd", "Album A\\..\\..\\escape.mp3", "notes.txt", ""]
        for bad in bad_paths:
            status, _ = http(self.port, "POST", "/queue/add", {"path": bad})
            self.assertEqual(status, 400, f"chemin accepté à tort : {bad!r}")
        status, _ = http(self.port, "POST", "/queue/add", {"path": "absent.mp3"})
        self.assertEqual(status, 404)
        status, _ = http(self.port, "POST", "/play", {"path": "../escape.mp3"})
        self.assertEqual(status, 400)

    def test_symlink_escape_rejected(self) -> None:
        if os.name != "posix":
            self.skipTest("liens symboliques testés sur Linux")
        link = self.root / "lien.mp3"
        target = Path(self.tmp.name) / "escape.mp3"
        try:
            link.symlink_to(target)
        except OSError:
            self.skipTest("création de lien symbolique impossible")
        status, _ = http(self.port, "POST", "/queue/add", {"path": "lien.mp3"})
        self.assertEqual(status, 400)

    # --- File d'attente
    def test_queue_operations(self) -> None:
        status, data = http(self.port, "POST", "/queue/add", {"paths": ["01 - Song One.mp3", "Album A/02 - Song Two.flac"]})
        self.assertEqual(status, 200)
        self.assertEqual(data["queue_length"], 2)
        self.assertEqual(data["next"]["path"], "01 - Song One.mp3")

        status, data = http(self.port, "POST", "/queue/reorder", {"from": 0, "to": 1})
        self.assertEqual(status, 200)
        self.assertEqual(data["queue"][0]["path"], "Album A/02 - Song Two.flac")

        status, _ = http(self.port, "POST", "/queue/reorder", {"from": 0, "to": 9})
        self.assertEqual(status, 404)

        status, data = http(self.port, "POST", "/queue/remove", {"index": 0})
        self.assertEqual(status, 200)
        self.assertEqual(data["queue_length"], 1)

        status, data = http(self.port, "DELETE", "/queue")
        self.assertEqual(status, 200)
        self.assertEqual(data["queue_length"], 0)

    # --- Lecture sans ffmpeg : état honnête, aucune fausse lecture
    def test_play_without_ffmpeg_reports_error(self) -> None:
        status, data = http(self.port, "POST", "/play", {"path": "01 - Song One.mp3"})
        self.assertEqual(status, 200)
        self.assertEqual(data["state"], "stopped")
        self.assertEqual(data["position"], 0.0)
        self.assertIsNotNone(data["engine"]["error"])
        self.assertEqual(data["current"]["path"], "01 - Song One.mp3")

    def test_controls_and_validation(self) -> None:
        status, data = http(self.port, "POST", "/pause")
        self.assertEqual(status, 200)
        self.assertEqual(data["state"], "stopped")
        status, data = http(self.port, "POST", "/stop")
        self.assertEqual(status, 200)

        status, data = http(self.port, "POST", "/volume", {"volume": 250})
        self.assertEqual(data["volume"], 100)
        status, data = http(self.port, "POST", "/volume", {"volume": -10})
        self.assertEqual(data["volume"], 0)
        status, data = http(self.port, "POST", "/volume", {"volume": "fort"})
        self.assertEqual(status, 400)

        status, data = http(self.port, "POST", "/repeat", {"mode": "all"})
        self.assertEqual(data["repeat"], "all")
        status, _ = http(self.port, "POST", "/repeat", {"mode": "parfois"})
        self.assertEqual(status, 400)

        status, data = http(self.port, "POST", "/shuffle", {"enabled": True})
        self.assertTrue(data["shuffle"])

        status, _ = http(self.port, "POST", "/play", {})
        self.assertEqual(status, 409)

    def test_next_previous_and_history(self) -> None:
        http(self.port, "POST", "/queue/add", {"paths": ["01 - Song One.mp3", "Album A/02 - Song Two.flac"]})
        status, data = http(self.port, "POST", "/play", {})
        self.assertEqual(status, 200)
        self.assertEqual(data["current"]["path"], "01 - Song One.mp3")
        self.assertEqual(data["queue_length"], 1)

        status, data = http(self.port, "POST", "/next")
        self.assertEqual(data["current"]["path"], "Album A/02 - Song Two.flac")
        self.assertEqual(data["queue_length"], 0)

        status, data = http(self.port, "POST", "/previous")
        self.assertEqual(data["current"]["path"], "01 - Song One.mp3")

    def test_rescan_and_persistence(self) -> None:
        http(self.port, "POST", "/queue/add", {"paths": ["01 - Song One.mp3"]})
        http(self.port, "POST", "/volume", {"volume": 42})
        http(self.port, "POST", "/repeat", {"mode": "one"})
        http(self.port, "POST", "/shuffle", {"enabled": True})
        http(self.port, "POST", "/play", {"path": "Album A/02 - Song Two.flac"})
        (self.root / "03 - Song Three.ogg").write_bytes(b"fake-audio-three")
        status, data = http(self.port, "POST", "/rescan")
        self.assertEqual(status, 200)
        self.assertEqual(data["count"], 3)

        # Arrêt puis redémarrage du moteur avec les mêmes dossiers.
        self.server.shutdown()
        self.server.server_close()
        self.thread.join(timeout=3)
        self.engine.shutdown()

        config2 = Config(
            root=self.root,
            data_dir=self.config.data_dir,
            host="127.0.0.1",
            port=0,
            token=TOKEN,
            ffmpeg="ffmpeg-introuvable-nova-test",
            ffprobe="ffprobe-introuvable-nova-test",
            output="null",
        )
        engine2 = MusicEngine(config2)
        self.assertEqual(engine2.player.state, "stopped")
        self.assertEqual(engine2.player.volume, 42)
        self.assertEqual(engine2.player.repeat, "one")
        self.assertTrue(engine2.player.shuffle)
        self.assertIsNotNone(engine2.player.current)
        self.assertEqual(engine2.player.current["path"], "Album A/02 - Song Two.flac")
        self.assertEqual([t["path"] for t in engine2.player.queue], ["01 - Song One.mp3"])
        engine2.shutdown()

        # Redémarre le serveur de test pour un tearDown propre.
        self.engine = engine2
        self.engine.start()
        self.server = create_server(self.engine, host="127.0.0.1", port=0)
        self.port = self.server.server_address[1]
        self.thread = threading.Thread(target=self.server.serve_forever, kwargs={"poll_interval": 0.05}, daemon=True)
        self.thread.start()

    # --- Sources en ligne
    def test_online_without_ytdlp(self) -> None:
        status, data = http(self.port, "GET", "/online")
        self.assertEqual(status, 200)
        self.assertEqual(data["tracks"], [])
        status, data = http(self.port, "POST", "/online/resolve", {"input": "rick astley"})
        self.assertEqual(status, 503)
        self.assertIn("yt-dlp", data["detail"])
        for payload in (
            {"input": ""},
            {"input": "   "},
            {"input": "x" * 301},
            {"input": "a\x00b"},
            {"input": "-foo"},
            {},
        ):
            status, _ = http(self.port, "POST", "/online/resolve", payload)
            self.assertEqual(status, 400, payload)
        # Un schéma non http(s) n'est jamais transmis comme URL : traité comme recherche.
        status, _ = http(self.port, "POST", "/online/resolve", {"input": "file:///etc/passwd"})
        self.assertEqual(status, 503)

    def test_online_store_queue_and_cover_security(self) -> None:
        url = "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
        with self.engine.library.lock:
            track = self.engine.library._register_online_locked(
                url,
                {
                    "title": "Never Gonna Give You Up",
                    "artist": "Rick Astley",
                    "duration": 213.0,
                    "thumbnail": "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg",
                    "origin": "YouTube",
                },
            )
        self.assertEqual(track["source"], "online")
        self.assertTrue(track["path"].startswith("web:"))
        self.assertEqual(self.engine.library.get_track(track["path"])["path"], track["path"])

        status, data = http(self.port, "GET", "/online")
        self.assertEqual(status, 200)
        self.assertEqual(data["tracks"][0]["title"], "Never Gonna Give You Up")
        self.assertEqual(data["tracks"][0]["origin"], "YouTube")

        status, data = http(self.port, "POST", "/queue/add", {"paths": [track["path"]]})
        self.assertEqual(status, 200)
        self.assertEqual(data["queue"][0]["path"], track["path"])

        status, data = http(self.port, "POST", "/play", {"path": track["path"]})
        self.assertEqual(status, 200)
        self.assertEqual(data["current"]["path"], track["path"])
        # yt-dlp et ffmpeg sont absents dans ce test : l'état ne doit pas être « playing ».
        self.assertNotEqual(data["state"], "playing")

        # Pochette distante : hôte hors liste blanche refusé, aucun accès réseau local.
        with self.engine.library.lock:
            evil = self.engine.library._register_online_locked(
                "https://example.invalid/video",
                {"title": "Piège", "thumbnail": "https://127.0.0.1/secret.png"},
            )
        status, data = http(self.port, "GET", f"/cover?id={evil['id']}")
        self.assertEqual(status, 404)
        self.assertIn("pochette", data["detail"].lower())

        # Persistance de la piste en ligne après rechargement du stockage.
        lib2 = Library(self.config)
        self.assertEqual(lib2.get_track(track["path"])["title"], "Never Gonna Give You Up")

    @unittest.skipIf(os.name != "posix", "script factice exécutable : POSIX uniquement")
    def test_online_resolve_with_fake_ytdlp(self) -> None:
        payload = json.dumps(
            {
                "entries": [
                    {
                        "id": "abc123",
                        "title": "Rick Astley - Never Gonna Give You Up",
                        "uploader": "Rick Astley",
                        "duration": 213,
                        "url": "https://www.youtube.com/watch?v=abc123",
                        "extractor_key": "Youtube",
                        "thumbnails": [{"url": "https://i.ytimg.com/vi/abc123/hq.jpg"}],
                    }
                ]
            }
        )
        fake = Path(self.tmp.name) / "yt-dlp"
        fake.write_text(
            "#!/bin/sh\n"
            "for arg in \"$@\"; do\n"
            "  if [ \"$arg\" = \"-g\" ]; then echo 'https://example.invalid/audio.webm'; exit 0; fi\n"
            "done\n"
            f"cat <<'JSON'\n{payload}\nJSON\n",
            encoding="utf-8",
        )
        fake.chmod(0o755)
        self.engine.library.ytdlp = str(fake)
        self.engine.library.has_ytdlp = True
        self.config.ytdlp = str(fake)

        status, data = http(self.port, "POST", "/online/resolve", {"input": "rick astley"})
        self.assertEqual(status, 200, data)
        self.assertEqual(len(data["tracks"]), 1)
        track = data["tracks"][0]
        self.assertEqual(track["source"], "online")
        self.assertEqual(track["artist"], "Rick Astley")
        self.assertEqual(track["duration"], 213.0)
        self.assertTrue(track["cover"])
        self.assertEqual(track["path"], "web:" + track["path"].split(":", 1)[1])
        self.assertEqual(self.engine.library.resolve_stream(track["path"]), "https://example.invalid/audio.webm")

        status, data = http(self.port, "GET", "/online")
        self.assertEqual(status, 200)
        self.assertEqual(data["tracks"][0]["path"], track["path"])


if __name__ == "__main__":
    unittest.main(verbosity=2)
