"""Tests du client Ollama local (stdlib seule, faux serveur HTTP local)."""
from __future__ import annotations

import json
import threading
import time
import unittest
from http.server import BaseHTTPRequestHandler, HTTPServer
from io import BytesIO

from app.ai.ollama_client import (
    ChatMessage,
    ChatOptions,
    ModelMissingError,
    OllamaClient,
    OllamaError,
    _require_model,
    iter_ndjson,
    validate_local_base_url,
)


class UrlValidationTests(unittest.TestCase):
    def test_local_urls_accepted(self) -> None:
        self.assertEqual(validate_local_base_url("http://127.0.0.1:11434"), "http://127.0.0.1:11434")
        self.assertEqual(validate_local_base_url("http://[::1]:11434/"), "http://[::1]:11434")

    def test_remote_hosts_refused(self) -> None:
        for url in ("http://192.168.1.52:11434", "http://ollama.local:11434", "http://example.com", "http://0.0.0.0:11434"):
            with self.subTest(url=url):
                with self.assertRaises(OllamaError) as ctx:
                    validate_local_base_url(url)
                self.assertEqual(ctx.exception.code, "remote_engine_forbidden")

    def test_credentials_and_path_refused(self) -> None:
        for url in ("http://user:pass@127.0.0.1:11434", "http://127.0.0.1:11434/api/tags", "http://127.0.0.1:11434?x=1", "ftp://127.0.0.1"):
            with self.subTest(url=url):
                with self.assertRaises(OllamaError):
                    validate_local_base_url(url)

    def test_empty_url_refused(self) -> None:
        with self.assertRaises(OllamaError):
            validate_local_base_url("")

    def test_model_name_validation(self) -> None:
        self.assertEqual(_require_model(" llama3.2:1b "), "llama3.2:1b")
        for bad in ("", "a b", "../x", "x\ny", "a/b"):
            with self.subTest(bad=bad):
                with self.assertRaises(OllamaError):
                    _require_model(bad)

    def test_options_bounds(self) -> None:
        with self.assertRaises(OllamaError):
            ChatOptions(temperature=5.0).as_payload()
        with self.assertRaises(OllamaError):
            ChatOptions(num_ctx=10).as_payload()
        self.assertEqual(ChatOptions(temperature=0.2, num_ctx=2048).as_payload(), {"temperature": 0.2, "num_ctx": 2048})

    def test_bad_role_refused(self) -> None:
        with self.assertRaises(OllamaError):
            ChatMessage(role="tool", content="x").as_dict()


class NdjsonTests(unittest.TestCase):
    def test_parses_stream_and_skips_empty_lines(self) -> None:
        stream = BytesIO(b'{"a":1}\n\n{"b":2}\n')
        self.assertEqual(list(iter_ndjson(stream)), [{"a": 1}, {"b": 2}])

    def test_invalid_line_raises(self) -> None:
        with self.assertRaises(OllamaError) as ctx:
            list(iter_ndjson(BytesIO(b"{pas du json}\n")))
        self.assertEqual(ctx.exception.code, "bad_stream")


class _FakeHandler(BaseHTTPRequestHandler):
    routes = {}
    calls = []

    def log_message(self, format, *args):  # noqa: A002 - signature http.server
        return

    def _handle(self) -> None:
        length = int(self.headers.get("Content-Length") or 0)
        body = self.rfile.read(length) if length else b""
        type(self).calls.append((self.command, self.path, body.decode("utf-8") if body else ""))
        route = type(self).routes.get((self.command, self.path))
        if route is None:
            self.send_response(404)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(b'{"error":"not found"}')
            return
        status, content_type, chunks, delay = route
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(b"".join(chunks))))
        self.end_headers()
        for chunk in chunks:
            if delay:
                time.sleep(delay)
            self.wfile.write(chunk)

    def do_GET(self) -> None:  # noqa: N802
        self._handle()

    def do_POST(self) -> None:  # noqa: N802
        self._handle()

    def do_DELETE(self) -> None:  # noqa: N802
        self._handle()


class FakeServerTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        _FakeHandler.routes = {
            ("GET", "/api/version"): (200, "application/json", [b'{"version":"0.5.1"}'], 0),
            ("GET", "/api/tags"): (
                200,
                "application/json",
                [json.dumps({"models": [{"name": "llama3.2:1b", "size": 1_300_000_000}, {"name": "qwen2.5:3b", "size": 2_000_000_000}]}).encode()],
                0,
            ),
            ("POST", "/api/chat"): (
                200,
                "application/x-ndjson",
                [
                    b'{"message":{"role":"assistant","content":"Bon"},"done":false}\n',
                    b'{"message":{"role":"assistant","content":"jour"},"done":false}\n',
                    b'{"message":{"role":"assistant","content":""},"done":true,"eval_count":2}\n',
                ],
                0,
            ),
            ("POST", "/api/embed"): (200, "application/json", [b'{"embeddings":[[1.0,0.0],[0.0,1.0]]}'], 0),
            ("POST", "/api/pull"): (200, "application/x-ndjson", [b'{"status":"pulling"}\n', b'{"status":"success"}\n'], 0),
            ("DELETE", "/api/delete"): (200, "application/json", [b"{}"], 0),
            ("POST", "/api/show"): (200, "application/json", [b'{"modelfile":"FROM llama3.2"}'], 0),
        }
        _FakeHandler.calls = []
        cls.server = HTTPServer(("127.0.0.1", 0), _FakeHandler)
        cls.thread = threading.Thread(target=cls.server.serve_forever, daemon=True)
        cls.thread.start()
        cls.base = f"http://127.0.0.1:{cls.server.server_port}"

    @classmethod
    def tearDownClass(cls) -> None:
        cls.server.shutdown()
        cls.server.server_close()

    def setUp(self) -> None:
        _FakeHandler.calls = []

    def test_version(self) -> None:
        self.assertEqual(OllamaClient(self.base).version(), "0.5.1")

    def test_list_models(self) -> None:
        models = OllamaClient(self.base).list_models()
        self.assertEqual([m["name"] for m in models], ["llama3.2:1b", "qwen2.5:3b"])
        self.assertEqual(models[0]["size_bytes"], 1_300_000_000)

    def test_chat_stream(self) -> None:
        client = OllamaClient(self.base)
        events = list(client.chat("llama3.2:1b", [ChatMessage("user", "Bonjour")], ChatOptions(temperature=0.1)))
        self.assertEqual([e["token"] for e in events if "token" in e], ["Bon", "jour"])
        self.assertTrue(events[-1]["done"])
        sent = json.loads(next(body for method, path, body in _FakeHandler.calls if path == "/api/chat"))
        self.assertEqual(sent["model"], "llama3.2:1b")
        self.assertTrue(sent["stream"])

    def test_chat_missing_model(self) -> None:
        handler = _FakeHandler.routes.pop(("POST", "/api/show"))
        try:
            with self.assertRaises(ModelMissingError) as ctx:
                OllamaClient(self.base).show("absent:latest")
            self.assertEqual(ctx.exception.code, "model_missing")
            self.assertEqual(ctx.exception.status, 404)
            self.assertIn("absent:latest", str(ctx.exception))
        finally:
            _FakeHandler.routes[("POST", "/api/show")] = handler

    def test_embeddings(self) -> None:
        vectors = OllamaClient(self.base).embeddings("nomic-embed-text", ["a", "b"])
        self.assertEqual(vectors, [[1.0, 0.0], [0.0, 1.0]])

    def test_pull_stream(self) -> None:
        statuses = [item.get("status") for item in OllamaClient(self.base).pull("llama3.2:1b")]
        self.assertEqual(statuses, ["pulling", "success"])

    def test_delete_sends_delete(self) -> None:
        OllamaClient(self.base).delete("llama3.2:1b")
        self.assertIn(("DELETE", "/api/delete"), [(m, p) for m, p, _ in _FakeHandler.calls])

    def test_timeout_raises_unreachable(self) -> None:
        _FakeHandler.routes[("POST", "/api/show")] = (200, "application/json", [b"{}"], 0.6)
        try:
            with self.assertRaises(OllamaError) as ctx:
                OllamaClient(self.base, timeout=0.1).show("llama3.2:1b")
            self.assertEqual(ctx.exception.code, "unreachable")
        finally:
            _FakeHandler.routes[("POST", "/api/show")] = (200, "application/json", [b'{"modelfile":"FROM llama3.2"}'], 0)

    def test_no_retry_on_pull_error(self) -> None:
        _FakeHandler.routes[("POST", "/api/pull")] = (200, "application/x-ndjson", [b'{"error":"pull model manifest: file does not exist"}\n'], 0)
        try:
            with self.assertRaises(OllamaError) as ctx:
                list(OllamaClient(self.base).pull("absent:latest"))
            self.assertEqual(ctx.exception.code, "pull_failed")
            pull_calls = [c for c in _FakeHandler.calls if c[1] == "/api/pull"]
            self.assertEqual(len(pull_calls), 1)
        finally:
            _FakeHandler.routes[("POST", "/api/pull")] = (200, "application/x-ndjson", [b'{"status":"pulling"}\n', b'{"status":"success"}\n'], 0)

    def test_unreachable_port(self) -> None:
        client = OllamaClient("http://127.0.0.1:1", timeout=0.5)
        with self.assertRaises(OllamaError) as ctx:
            client.version()
        self.assertEqual(ctx.exception.code, "unreachable")

    def test_too_long_prompt_refused_before_send(self) -> None:
        client = OllamaClient(self.base)
        with self.assertRaises(OllamaError) as ctx:
            list(client.chat("llama3.2:1b", [ChatMessage("user", "x" * 40_000)]))
        self.assertEqual(ctx.exception.code, "too_long")
        self.assertEqual([c for c in _FakeHandler.calls if c[1] == "/api/chat"], [])


if __name__ == "__main__":
    unittest.main()
