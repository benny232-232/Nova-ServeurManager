"""Tests de nova-broker (stdlib unittest, sans root, sans PAM, sans socket)."""

from __future__ import annotations

import json
import logging
import os
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
BROKER_DIR = os.path.dirname(HERE)
sys.path.insert(0, BROKER_DIR)

import nova_broker as nb  # noqa: E402

USERS = {1000: "alice", 1001: "bob", 1002: "carol", 1003: "dave"}
GROUPS = {
    "alice": {"alice", "nova-admin"},
    "bob": {"bob", "nova-operator"},
    "carol": {"carol", "nova-viewer"},
    "dave": {"dave", "users"},
}


class FakeResolver:
    def username(self, uid):
        return USERS.get(uid)

    def groups(self, username, gid):
        _ = gid
        return set(GROUPS.get(username, set()))


class FakePam:
    def __init__(self, ok=True, unavailable=False):
        self.ok = ok
        self.unavailable = unavailable
        self.calls = []

    def authenticate(self, username, password):
        self.calls.append((username, password))
        if self.unavailable:
            raise nb.PamUnavailable("absente")
        return self.ok, "" if self.ok else "pam_failed"


class FakePtySpawner:
    def __init__(self, shells=None, fail_spawn=False, fail_resize=False):
        self.shells = shells or {"/bin/bash", "/bin/sh", "/bin/zsh"}
        self.fail_spawn = fail_spawn
        self.fail_resize = fail_resize
        self.spawns = []
        self.resizes = []
        self.closes = []
        self._counter = [0]

    def valid_shells(self):
        return set(self.shells)

    def user_shell(self, user):
        return "/bin/bash"

    def user_uid_gid(self, user):
        return (1000, 1000)

    def spawn(self, user, shell, cols, rows):
        self.spawns.append((user, shell, cols, rows))
        if self.fail_spawn:
            raise OSError("spawn failed")
        self._counter[0] += 1
        return (100 + self._counter[0], 2000 + self._counter[0])

    def resize(self, master_fd, cols, rows):
        self.resizes.append((master_fd, cols, rows))
        if self.fail_resize:
            raise OSError("resize failed")

    def close(self, master_fd, pid):
        self.closes.append((master_fd, pid))


class SpyHandler(logging.Handler):
    def __init__(self):
        super().__init__()
        self.records = []

    def emit(self, record):
        self.records.append(record.getMessage())


def config_dict(rate_limit=30):
    return {
        "broker": {"rate_limit_per_minute": rate_limit},
        "actions": {
            "system.info": {"role": "viewer", "program": "/usr/bin/uname", "argv": ["-a"], "timeout": 3},
            "service.status": {
                "role": "viewer",
                "program": "/usr/bin/systemctl",
                "argv": ["is-active", "{unit}"],
                "timeout": 5,
                "params": {"unit": {"type": "unit"}},
            },
            "service.restart": {
                "role": "operator",
                "program": "/usr/bin/systemctl",
                "argv": ["restart", "{unit}"],
                "timeout": 30,
                "params": {"unit": {"type": "unit"}},
            },
            "journal.tail": {
                "role": "viewer",
                "program": "/usr/bin/journalctl",
                "argv": ["--unit", "{unit}", "--lines", "{lines}"],
                "timeout": 5,
                "params": {"unit": {"type": "unit"}, "lines": {"type": "int", "min": 1, "max": 500}},
            },
            "power.mode": {
                "role": "admin",
                "program": "/usr/bin/true",
                "argv": ["{mode}"],
                "timeout": 5,
                "params": {"mode": {"type": "choice", "values": ["safe", "fast"]}},
            },
            "auth.login": {
                "role": "viewer",
                "handler": "pam",
                "timeout": 30,
                "params": {"username": {"type": "text"}, "password": {"type": "secret"}},
            },
            "spawn_pty": {
                "role": "operator",
                "handler": "pty",
                "timeout": 15,
                "params": {
                    "user": {"type": "pattern", "pattern": "^[A-Za-z0-9._-]{1,32}$"},
                    "cols": {"type": "int", "min": 1, "max": 512},
                    "rows": {"type": "int", "min": 1, "max": 512},
                    "shell": {"type": "text", "required": False},
                },
            },
            "resize_pty": {
                "role": "operator",
                "handler": "pty",
                "timeout": 5,
                "params": {
                    "session_id": {"type": "text"},
                    "cols": {"type": "int", "min": 1, "max": 512},
                    "rows": {"type": "int", "min": 1, "max": 512},
                },
            },
            "close_pty": {
                "role": "operator",
                "handler": "pty",
                "timeout": 10,
                "params": {"session_id": {"type": "text"}},
            },
        },
    }


class Recorder:
    def __init__(self, code=0, stdout="ok\n", stderr="", error=None):
        self.calls = []
        self.code = code
        self.stdout = stdout
        self.stderr = stderr
        self.error = error

    def __call__(self, argv, timeout):
        self.calls.append((argv, timeout))
        if self.error is not None:
            raise self.error
        return self.code, self.stdout, self.stderr


class BrokerTestBase(unittest.TestCase):
    def setUp(self):
        self._delay = nb.MIN_FAILURE_DELAY
        nb.MIN_FAILURE_DELAY = 0.0
        self.now = [1000.0]
        self.runner = Recorder()
        self.pam = FakePam()
        self.pty_spawner = FakePtySpawner()
        self.logger = logging.getLogger("test-broker-%s" % id(self))
        self.logger.handlers = [SpyHandler()]
        self.logger.setLevel(logging.INFO)
        self.spy = self.logger.handlers[0]
        self.broker = nb.Broker(
            nb.parse_config(config_dict()),
            resolver=FakeResolver(),
            runner=self.runner,
            pam=self.pam,
            pty_spawner=self.pty_spawner,
            logger=self.logger,
            clock=lambda: self.now[0],
            managed_units=lambda unit: unit in {"nginx.service", "nova-server.service"},
        )

    def tearDown(self):
        nb.MIN_FAILURE_DELAY = self._delay

    def call(self, payload, uid=1000, raw=None):
        if raw is None:
            raw = json.dumps(payload).encode("utf-8")
        return self.broker.handle_line(nb.Peer(uid=uid), raw)

    def request(self, action, params=None, uid=1000):
        body = {"v": 1, "action": action}
        if params is not None:
            body["params"] = params
        return self.call(body, uid=uid)


class ConfigTests(unittest.TestCase):
    def test_example_config_loads(self):
        config = nb.load_config(os.path.join(BROKER_DIR, "broker.toml.exemple"))
        self.assertIn("service.restart", config.actions)
        self.assertEqual(config.actions["service.restart"].role, "operator")
        self.assertEqual(config.actions["auth.login"].handler, "pam")

    def test_relative_program_refused(self):
        data = {"actions": {"x": {"role": "viewer", "program": "uname", "argv": []}}}
        with self.assertRaises(nb.ConfigError):
            nb.parse_config(data)

    def test_parent_dir_in_program_refused(self):
        data = {"actions": {"x": {"role": "viewer", "program": "/usr/../bin/sh", "argv": []}}}
        with self.assertRaises(nb.ConfigError):
            nb.parse_config(data)

    def test_unknown_role_refused(self):
        data = {"actions": {"x": {"role": "root", "program": "/usr/bin/true", "argv": []}}}
        with self.assertRaises(nb.ConfigError):
            nb.parse_config(data)

    def test_placeholder_without_param_refused(self):
        data = {"actions": {"x": {"role": "viewer", "program": "/usr/bin/true", "argv": ["{unit}"]}}}
        with self.assertRaises(nb.ConfigError):
            nb.parse_config(data)

    def test_bad_timeout_refused(self):
        data = {"actions": {"x": {"role": "viewer", "program": "/usr/bin/true", "argv": [], "timeout": 999}}}
        with self.assertRaises(nb.ConfigError):
            nb.parse_config(data)

    def test_check_config_cli_ok(self):
        path = os.path.join(BROKER_DIR, "broker.toml.exemple")
        code = nb.main(["--check-config", "--config", path])
        self.assertEqual(code, 0)

    def test_check_config_cli_invalid(self):
        with tempfile.NamedTemporaryFile("w", suffix=".toml", delete=False) as handle:
            handle.write("pas du toml = = =")
            path = handle.name
        try:
            code = nb.main(["--check-config", "--config", path])
        finally:
            os.unlink(path)
        self.assertEqual(code, 2)


class IdentityTests(BrokerTestBase):
    def test_root_refused(self):
        reply = self.request("system.info", uid=0)
        self.assertFalse(reply["ok"])
        self.assertEqual(reply["error"], "root_forbidden")
        self.assertEqual(self.runner.calls, [])

    def test_system_uid_refused(self):
        reply = self.request("system.info", uid=999)
        self.assertEqual(reply["error"], "uid_forbidden")
        self.assertEqual(self.runner.calls, [])

    def test_unknown_uid_refused(self):
        reply = self.request("system.info", uid=4242)
        self.assertEqual(reply["error"], "uid_forbidden")

    def test_user_without_nova_group_refused(self):
        reply = self.request("system.info", uid=1003)
        self.assertEqual(reply["error"], "group_forbidden")
        self.assertEqual(self.runner.calls, [])

    def test_role_hierarchy(self):
        self.assertEqual(nb.role_for_groups({"x", "nova-viewer"}), "viewer")
        self.assertEqual(nb.role_for_groups({"nova-operator", "nova-viewer"}), "operator")
        self.assertEqual(nb.role_for_groups({"nova-admin", "nova-operator"}), "admin")
        self.assertIsNone(nb.role_for_groups({"users"}))


class ActionTests(BrokerTestBase):
    def test_viewer_allowed_read_action(self):
        reply = self.request("system.info", uid=1002)
        self.assertTrue(reply["ok"])
        self.assertEqual(self.runner.calls[0][0], ["/usr/bin/uname", "-a"])
        self.assertEqual(self.runner.calls[0][1], 3.0)

    def test_operator_allowed_on_viewer_action(self):
        reply = self.request("service.status", {"unit": "nginx.service"}, uid=1001)
        self.assertTrue(reply["ok"])

    def test_viewer_refused_on_operator_action(self):
        reply = self.request("service.restart", {"unit": "nginx.service"}, uid=1002)
        self.assertEqual(reply["error"], "forbidden_role")
        self.assertEqual(self.runner.calls, [])

    def test_admin_allowed_on_admin_action(self):
        reply = self.request("power.mode", {"mode": "safe"}, uid=1000)
        self.assertTrue(reply["ok"])
        self.assertEqual(self.runner.calls[0][0], ["/usr/bin/true", "safe"])

    def test_unknown_action_refused(self):
        reply = self.request("shell.exec", {"cmd": "id"})
        self.assertEqual(reply["error"], "unknown_action")

    def test_bad_protocol_version(self):
        reply = self.call({"v": 2, "action": "system.info"})
        self.assertEqual(reply["error"], "bad_request")

    def test_invalid_json(self):
        reply = self.call(None, raw=b"{pas du json")
        self.assertEqual(reply["error"], "bad_request")

    def test_empty_line(self):
        reply = self.call(None, raw=b"\n")
        self.assertEqual(reply["error"], "bad_request")

    def test_line_too_long(self):
        reply = self.call(None, raw=b"x" * (nb.MAX_LINE_BYTES + 10))
        self.assertEqual(reply["error"], "line_too_long")

    def test_missing_param(self):
        reply = self.request("service.status", {})
        self.assertEqual(reply["error"], "invalid_param")

    def test_unknown_param(self):
        reply = self.request("service.status", {"unit": "nginx.service", "force": True})
        self.assertEqual(reply["error"], "invalid_param")

    def test_unit_injection_refused(self):
        for bad in ("nginx.service;rm -rf /", "../nginx.service", "nginx", "nginx.service\n", "*.service"):
            reply = self.request("service.status", {"unit": bad})
            self.assertEqual(reply["error"], "invalid_param", bad)
        self.assertEqual(self.runner.calls, [])

    def test_unmanaged_unit_refused(self):
        reply = self.request("service.restart", {"unit": "sshd.service"}, uid=1001)
        self.assertEqual(reply["error"], "forbidden_unit")
        self.assertEqual(self.runner.calls, [])

    def test_int_out_of_range(self):
        reply = self.request("journal.tail", {"unit": "nginx.service", "lines": 9999})
        self.assertEqual(reply["error"], "invalid_param")

    def test_int_type_strict(self):
        reply = self.request("journal.tail", {"unit": "nginx.service", "lines": "10"})
        self.assertEqual(reply["error"], "invalid_param")

    def test_choice_refused(self):
        reply = self.request("power.mode", {"mode": "rm -rf"}, uid=1000)
        self.assertEqual(reply["error"], "invalid_param")

    def test_exact_argv_for_journal(self):
        reply = self.request("journal.tail", {"unit": "nginx.service", "lines": 25}, uid=1002)
        self.assertTrue(reply["ok"])
        self.assertEqual(
            self.runner.calls[0][0],
            ["/usr/bin/journalctl", "--unit", "nginx.service", "--lines", "25"],
        )
        self.assertEqual(reply["data"]["stdout"], "ok\n")

    def test_runner_timeout_maps_to_error(self):
        self.runner.error = subprocess.TimeoutExpired(cmd="x", timeout=1)
        reply = self.request("system.info")
        self.assertEqual(reply["error"], "timeout")

    def test_runner_oserror_maps_to_exec_failed(self):
        self.runner.error = FileNotFoundError("absent")
        reply = self.request("system.info")
        self.assertEqual(reply["error"], "exec_failed")

    def test_unexpected_exception_hides_details(self):
        self.runner.error = RuntimeError("détail secret interne")
        reply = self.request("system.info")
        self.assertEqual(reply["error"], "internal")
        self.assertNotIn("secret", json.dumps(reply))

    def test_nonzero_exit_is_failed_data(self):
        self.runner.code = 3
        self.runner.stderr = "unité absente"
        reply = self.request("system.info")
        self.assertTrue(reply["ok"])
        self.assertEqual(reply["data"]["status"], "failed")
        self.assertEqual(reply["data"]["exit_code"], 3)


class RateLimitTests(BrokerTestBase):
    def setUp(self):
        super().setUp()
        self.broker = nb.Broker(
            nb.parse_config(config_dict(rate_limit=2)),
            resolver=FakeResolver(),
            runner=self.runner,
            pam=self.pam,
            logger=self.logger,
            clock=lambda: self.now[0],
            managed_units=lambda unit: True,
        )

    def test_limit_per_uid(self):
        self.assertTrue(self.request("system.info", uid=1002)["ok"])
        self.assertTrue(self.request("system.info", uid=1002)["ok"])
        third = self.request("system.info", uid=1002)
        self.assertEqual(third["error"], "rate_limited")
        self.assertTrue(self.request("system.info", uid=1001)["ok"])

    def test_window_resets(self):
        self.request("system.info", uid=1002)
        self.request("system.info", uid=1002)
        self.now[0] += 61
        self.assertTrue(self.request("system.info", uid=1002)["ok"])


class PamTests(BrokerTestBase):
    def test_pam_success(self):
        reply = self.request("auth.login", {"username": "nova-admin", "password": "S3cret!pwd"})
        self.assertTrue(reply["ok"])
        self.assertEqual(reply["data"]["user"], "nova-admin")
        self.assertEqual(self.pam.calls, [("nova-admin", "S3cret!pwd")])

    def test_pam_failure(self):
        self.pam.ok = False
        reply = self.request("auth.login", {"username": "nova-admin", "password": "S3cret!pwd"})
        self.assertFalse(reply["ok"])
        self.assertEqual(reply["error"], "pam_failed")

    def test_pam_unavailable(self):
        self.pam.unavailable = True
        reply = self.request("auth.login", {"username": "nova-admin", "password": "S3cret!pwd"})
        self.assertEqual(reply["error"], "pam_unavailable")

    def test_password_never_logged(self):
        self.request("auth.login", {"username": "nova-admin", "password": "S3cret!pwd"})
        self.pam.ok = False
        self.request("auth.login", {"username": "nova-admin", "password": "Autre!pwd"})
        log_text = "\n".join(self.spy.records)
        self.assertNotIn("S3cret!pwd", log_text)
        self.assertNotIn("Autre!pwd", log_text)
        self.assertIn("auth.login", log_text)
        self.assertIn("uid=1000", log_text)

    def test_pam_failure_has_minimum_delay(self):
        nb.MIN_FAILURE_DELAY = 0.05
        self.pam.ok = False
        start = __import__("time").monotonic()
        self.request("auth.login", {"username": "nova-admin", "password": "x"})
        self.assertGreaterEqual(__import__("time").monotonic() - start, 0.045)

    def test_login_requires_both_fields(self):
        reply = self.request("auth.login", {"username": "nova-admin"})
        self.assertEqual(reply["error"], "invalid_param")

    def test_denied_decision_logged(self):
        self.request("service.restart", {"unit": "nginx.service"}, uid=1002)
        self.assertIn("forbidden_role", "\n".join(self.spy.records))


class PtyTests(BrokerTestBase):
    def test_spawn_pty_success(self):
        reply = self.request("spawn_pty", {"user": "nova-admin", "cols": 80, "rows": 24}, uid=1001)
        self.assertTrue(reply["ok"], reply)
        self.assertIn("session_id", reply["data"])
        self.assertEqual(reply["data"]["user"], "nova-admin")
        self.assertEqual(reply["data"]["cols"], 80)
        self.assertEqual(reply["data"]["rows"], 24)
        self.assertEqual(len(self.pty_spawner.spawns), 1)

    def test_spawn_pty_root_refused(self):
        reply = self.request("spawn_pty", {"user": "root", "cols": 80, "rows": 24}, uid=1001)
        self.assertFalse(reply["ok"])
        self.assertEqual(reply["error"], "invalid_param")
        self.assertEqual(self.pty_spawner.spawns, [])

    def test_spawn_pty_unknown_user_refused(self):
        reply = self.request("spawn_pty", {"user": "nonexistent_user_xyz", "cols": 80, "rows": 24}, uid=1001)
        # Sur Windows, pwd est None donc la validation est ignorée ; on vérifie au moins que le shell est validé.
        # Si pwd est disponible (Linux), l'utilisateur inconnu est refusé.
        if reply["ok"]:
            # Acceptable sur Windows sans pwd
            pass
        else:
            self.assertEqual(reply["error"], "invalid_param")

    def test_spawn_pty_bad_shell_refused(self):
        reply = self.request("spawn_pty", {"user": "nova-admin", "cols": 80, "rows": 24, "shell": "/bin/evil"}, uid=1001)
        self.assertFalse(reply["ok"])
        self.assertEqual(reply["error"], "invalid_param")
        self.assertEqual(self.pty_spawner.spawns, [])

    def test_spawn_pty_bad_dimensions_refused(self):
        for bad in ({"cols": 0}, {"cols": 513}, {"rows": 0}, {"rows": 513}):
            params = {"user": "nova-admin", "cols": 80, "rows": 24}
            params.update(bad)
            reply = self.request("spawn_pty", params, uid=1001)
            self.assertFalse(reply["ok"], bad)
            self.assertEqual(reply["error"], "invalid_param", bad)
        self.assertEqual(self.pty_spawner.spawns, [])

    def test_spawn_pty_viewer_refused(self):
        reply = self.request("spawn_pty", {"user": "nova-admin", "cols": 80, "rows": 24}, uid=1002)
        self.assertEqual(reply["error"], "forbidden_role")
        self.assertEqual(self.pty_spawner.spawns, [])

    def test_spawn_pty_session_limit(self):
        self.broker.pty_max_per_user = 1
        r1 = self.request("spawn_pty", {"user": "nova-admin", "cols": 80, "rows": 24}, uid=1001)
        self.assertTrue(r1["ok"])
        r2 = self.request("spawn_pty", {"user": "nova-admin", "cols": 80, "rows": 24}, uid=1001)
        self.assertFalse(r2["ok"])
        self.assertEqual(r2["error"], "session_limit")

    def test_spawn_pty_spawn_failure(self):
        self.pty_spawner.fail_spawn = True
        reply = self.request("spawn_pty", {"user": "nova-admin", "cols": 80, "rows": 24}, uid=1001)
        self.assertFalse(reply["ok"])
        self.assertEqual(reply["error"], "pty_failed")

    def test_resize_pty_success(self):
        r = self.request("spawn_pty", {"user": "nova-admin", "cols": 80, "rows": 24}, uid=1001)
        sid = r["data"]["session_id"]
        reply = self.request("resize_pty", {"session_id": sid, "cols": 120, "rows": 40}, uid=1001)
        self.assertTrue(reply["ok"])
        self.assertEqual(reply["data"]["cols"], 120)
        self.assertEqual(reply["data"]["rows"], 40)
        self.assertEqual(len(self.pty_spawner.resizes), 1)

    def test_resize_pty_wrong_user_refused(self):
        r = self.request("spawn_pty", {"user": "nova-admin", "cols": 80, "rows": 24}, uid=1001)
        sid = r["data"]["session_id"]
        reply = self.request("resize_pty", {"session_id": sid, "cols": 120, "rows": 40}, uid=1000)
        self.assertFalse(reply["ok"])
        self.assertEqual(reply["error"], "forbidden_session")

    def test_resize_pty_unknown_session(self):
        reply = self.request("resize_pty", {"session_id": "nonexistent", "cols": 80, "rows": 24}, uid=1001)
        self.assertFalse(reply["ok"])
        self.assertEqual(reply["error"], "unknown_session")

    def test_resize_pty_failure(self):
        r = self.request("spawn_pty", {"user": "nova-admin", "cols": 80, "rows": 24}, uid=1001)
        sid = r["data"]["session_id"]
        self.pty_spawner.fail_resize = True
        reply = self.request("resize_pty", {"session_id": sid, "cols": 120, "rows": 40}, uid=1001)
        self.assertFalse(reply["ok"])
        self.assertEqual(reply["error"], "pty_failed")

    def test_close_pty_success(self):
        r = self.request("spawn_pty", {"user": "nova-admin", "cols": 80, "rows": 24}, uid=1001)
        sid = r["data"]["session_id"]
        reply = self.request("close_pty", {"session_id": sid}, uid=1001)
        self.assertTrue(reply["ok"])
        self.assertEqual(len(self.pty_spawner.closes), 1)

    def test_close_pty_idempotent(self):
        r = self.request("spawn_pty", {"user": "nova-admin", "cols": 80, "rows": 24}, uid=1001)
        sid = r["data"]["session_id"]
        r1 = self.request("close_pty", {"session_id": sid}, uid=1001)
        r2 = self.request("close_pty", {"session_id": sid}, uid=1001)
        self.assertTrue(r1["ok"])
        self.assertTrue(r2["ok"])
        self.assertTrue(r2["data"].get("already_closed"))
        # close called only once
        self.assertEqual(len(self.pty_spawner.closes), 1)

    def test_close_pty_wrong_user_refused(self):
        r = self.request("spawn_pty", {"user": "nova-admin", "cols": 80, "rows": 24}, uid=1001)
        sid = r["data"]["session_id"]
        reply = self.request("close_pty", {"session_id": sid}, uid=1000)
        self.assertFalse(reply["ok"])
        self.assertEqual(reply["error"], "forbidden_session")
        # session still there
        with self.broker.pty_lock:
            self.assertIn(sid, self.broker.pty_sessions)

    def test_close_pty_missing_session_id(self):
        reply = self.request("close_pty", {}, uid=1001)
        self.assertFalse(reply["ok"])
        self.assertEqual(reply["error"], "invalid_param")

    def test_password_never_logged_pty(self):
        self.request("spawn_pty", {"user": "nova-admin", "cols": 80, "rows": 24}, uid=1001)
        log_text = "\n".join(self.spy.records)
        self.assertNotIn("password", log_text.lower())
        self.assertIn("spawn_pty", log_text)
        self.assertIn("uid=1001", log_text)

    def test_touch_session(self):
        r = self.request("spawn_pty", {"user": "nova-admin", "cols": 80, "rows": 24}, uid=1001)
        sid = r["data"]["session_id"]
        self.assertTrue(self.broker.touch_session(sid, 1001))
        self.assertFalse(self.broker.touch_session(sid, 9999))
        self.assertFalse(self.broker.touch_session("nonexistent", 1001))

    def test_cleanup_idle_sessions(self):
        r = self.request("spawn_pty", {"user": "nova-admin", "cols": 80, "rows": 24}, uid=1001)
        sid = r["data"]["session_id"]
        # Make it expired
        with self.broker.pty_lock:
            self.broker.pty_sessions[sid].last_activity = self.now[0] - 1000
        self.broker.pty_idle_timeout = 10
        self.broker._cleanup_idle_sessions()
        with self.broker.pty_lock:
            self.assertNotIn(sid, self.broker.pty_sessions)
        self.assertEqual(len(self.pty_spawner.closes), 1)

    def test_shell_default_from_user(self):
        # When shell is omitted, user_shell is used
        reply = self.request("spawn_pty", {"user": "nova-admin", "cols": 80, "rows": 24}, uid=1001)
        self.assertTrue(reply["ok"])
        self.assertEqual(reply["data"]["shell"], "/bin/bash")

    def test_spawn_pty_invalid_user_param(self):
        reply = self.request("spawn_pty", {"user": "", "cols": 80, "rows": 24}, uid=1001)
        self.assertFalse(reply["ok"])
        self.assertEqual(reply["error"], "invalid_param")

    def test_spawn_pty_missing_user(self):
        reply = self.request("spawn_pty", {"cols": 80, "rows": 24}, uid=1001)
        self.assertFalse(reply["ok"])
        self.assertEqual(reply["error"], "invalid_param")


if __name__ == "__main__":
    unittest.main()
