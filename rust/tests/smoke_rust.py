#!/usr/bin/env python3
"""Test de fumée HTTP/WebSocket du backend Rust NOVA (serveur déjà démarré).

Usage : .venv/bin/python rust/tests/smoke_rust.py http://127.0.0.1:18080
Variables : NOVA_SMOKE_ADMIN_PASSWORD (défaut Root#Nova2026!)
"""
from __future__ import annotations

import asyncio
import io
import json
import os
import sys
import time
import zipfile

import httpx

BASE = sys.argv[1] if len(sys.argv) > 1 else "http://127.0.0.1:18080"
ADMIN_PASSWORD = os.environ.get("NOVA_SMOKE_ADMIN_PASSWORD", "Root#Nova2026!")
VIEWER_PASSWORD = "View#Nova2026!"

failures: list[str] = []
checks = 0


def check(cond: bool, msg: str) -> None:
    global checks
    checks += 1
    if cond:
        print(f"  ok   {msg}")
    else:
        print(f"  FAIL {msg}")
        failures.append(msg)


def section(title: str) -> None:
    print(f"\n== {title}")


def login(username: str, password: str) -> httpx.Client:
    client = httpx.Client(base_url=BASE, timeout=30.0)
    r = client.post("/api/auth/login", json={"username": username, "password": password})
    if r.status_code != 200:
        raise SystemExit(f"login {username} failed: {r.status_code} {r.text}")
    client.headers["X-CSRF-Token"] = r.json()["csrf_token"]
    return client


def wait_run(client: httpx.Client, project_id: str, run_id: str, timeout: float = 90.0) -> dict:
    deadline = time.time() + timeout
    last: dict = {}
    while time.time() < deadline:
        r = client.get(f"/api/ai/projects/{project_id}/training/{run_id}")
        if r.status_code != 200:
            raise AssertionError(f"GET run {r.status_code} {r.text}")
        last = r.json()
        if last.get("status") in ("completed", "failed", "stopped", "error", "interrupted"):
            return last
        time.sleep(0.1)
    return last


def wait_job(client: httpx.Client, project_id: str, job_id: str, timeout: float = 30.0) -> dict:
    deadline = time.time() + timeout
    last: dict = {}
    while time.time() < deadline:
        r = client.get(f"/api/ai/projects/{project_id}/terminal/jobs/{job_id}")
        if r.status_code != 200:
            raise AssertionError(f"GET job {r.status_code} {r.text}")
        last = r.json()
        if last.get("status") in ("exited", "stopped", "error", "timeout"):
            return last
        time.sleep(0.08)
    return last


def main() -> int:
    section("Santé, en-têtes, SPA")
    anon = httpx.Client(base_url=BASE, timeout=30.0)
    r = anon.get("/api/health")
    check(r.status_code == 200 and r.json().get("status") == "ok", "GET /api/health")
    check(r.headers.get("x-content-type-options") == "nosniff", "en-tête nosniff")
    check("frame-ancestors" in r.headers.get("content-security-policy", ""), "CSP présente")
    r = anon.get("/")
    check(r.status_code == 200 and "text/html" in r.headers.get("content-type", ""), "SPA index.html")
    r = anon.get("/api/auth/me")
    check(r.status_code == 401, "GET /api/auth/me sans session -> 401")
    r = anon.get("/api/inconnu")
    check(r.status_code == 404, "route API inconnue -> 404 JSON")

    section("Authentification")
    r = anon.post("/api/auth/login", json={"username": "admin", "password": "mauvais"})
    check(r.status_code in (401, 429), "mauvais mot de passe refusé")
    admin = login("admin", ADMIN_PASSWORD)
    me = admin.get("/api/auth/me")
    check(me.status_code == 200 and me.json()["user"]["role"] == "admin", "GET /api/auth/me admin")
    check("ai.use" in me.json()["user"]["permissions"], "permissions admin complètes")
    no_csrf = httpx.Client(base_url=BASE, timeout=30.0)
    no_csrf.cookies = admin.cookies
    r = no_csrf.post("/api/auth/logout")
    check(r.status_code == 403, "mutation sans jeton CSRF -> 403")
    r = admin.get("/api/auth/sessions")
    check(r.status_code == 200 and any(s["current"] for s in r.json()["sessions"]), "sessions listées")

    section("Réglages, utilisateurs, audit")
    r = admin.put("/api/settings/preferences", json={"preferences": {"theme": "midnight", "font_size": 14}})
    check(r.status_code == 200 and r.json()["preferences"]["theme"] == "midnight", "PUT préférences")
    r = admin.put("/api/settings/preferences", json={"preferences": {"theme": "rose"}})
    check(r.status_code == 400, "préférence invalide -> 400")
    r = admin.get("/api/settings/preferences")
    check(r.json()["preferences"].get("font_size") == 14, "GET préférences")
    r = admin.get("/api/settings/server-info")
    check(r.status_code == 200 and r.json()["version"] == "1.0.0", "GET server-info")
    r = admin.post("/api/users", json={"username": "viewer", "password": VIEWER_PASSWORD, "role": "viewer"})
    check(r.status_code == 201, "création utilisateur viewer")
    viewer_id = r.json()["user"]["id"] if r.status_code == 201 else None
    r = admin.get("/api/users")
    check(r.status_code == 200 and any(u["username"] == "viewer" for u in r.json()["users"]), "liste utilisateurs")
    r = admin.get("/api/audit")
    check(r.status_code == 200 and r.json()["total"] >= 1 and r.json()["entries"], "journal d'audit")
    viewer = login("viewer", VIEWER_PASSWORD)
    check(viewer.get("/api/users").status_code == 403, "viewer interdit sur /api/users")
    check(viewer.post("/api/ai/projects", json={"name": "Interdit"}).status_code == 403, "viewer ne peut pas créer de projet IA")
    check(viewer.get("/api/ai/projects").status_code == 200, "viewer peut lire les projets IA")

    section("Système, services, monitoring, réseau, notifications")
    r = admin.get("/api/system/info")
    check(r.status_code == 200 and "hostname" in r.json() and "os" in r.json(), "GET /api/system/info")
    r = admin.get("/api/system/overview")
    check(r.status_code == 200 and {"info", "metrics", "services"} <= set(r.json()) and isinstance(r.json()["services"], list), "GET /api/system/overview")
    r = admin.get("/api/services")
    # Hors Fedora/systemd (machine de test sans systemctl), l'API répond 503 proprement.
    check(r.status_code == 200 or (r.status_code == 503 and "systemctl" in r.text.lower() or "Commande introuvable" in r.text), f"GET /api/services ({r.status_code})")
    r = admin.get("/api/monitoring/latest")
    check(r.status_code == 200 and "cpu" in r.json() and "ram" in r.json(), "GET /api/monitoring/latest")
    r = admin.get("/api/monitoring/processes")
    check(r.status_code == 200 and isinstance(r.json().get("processes"), list), "GET /api/monitoring/processes")
    r = admin.get("/api/network/overview")
    check(r.status_code == 200 and "interfaces" in r.json(), "GET /api/network/overview")
    r = admin.get("/api/notifications")
    check(r.status_code == 200 and "notifications" in r.json(), "GET /api/notifications")
    r = admin.post("/api/notifications/read-all")
    check(r.status_code == 200, "POST /api/notifications/read-all")
    r = admin.get("/api/backups/kinds")
    check(r.status_code == 200 and "kinds" in r.json(), "GET /api/backups/kinds")
    r = admin.get("/api/updates/status")
    check(r.status_code == 200 and "updates_ok" in r.json() and "os" in r.json(), "GET /api/updates/status")

    section("Fichiers (/api/files)")
    r = admin.get("/api/files/roots")
    check(r.status_code == 200 and r.json().get("roots"), "GET /api/files/roots")
    root_path = r.json()["roots"][0]["path"]
    r = admin.post("/api/files/mkdir", json={"path": f"{root_path}/dossier_test"})
    check(r.status_code in (200, 201), "POST /api/files/mkdir")
    r = admin.put("/api/files/write", json={"path": f"{root_path}/dossier_test/hello.txt", "content": "bonjour NOVA\n"})
    check(r.status_code == 200, "PUT /api/files/write")
    r = admin.get("/api/files/read", params={"path": f"{root_path}/dossier_test/hello.txt"})
    check(r.status_code == 200 and "bonjour NOVA" in r.json().get("content", ""), "GET /api/files/read")
    r = admin.get("/api/files/download", params={"path": f"{root_path}/dossier_test/hello.txt"})
    check(r.status_code == 200 and r.content == b"bonjour NOVA\n", "GET /api/files/download")
    r = admin.post("/api/files/upload", params={"path": f"{root_path}/dossier_test"}, files={"file": ("up.txt", b"upload-ok", "text/plain")})
    check(r.status_code == 201 and r.json().get("entry", {}).get("size") == 9, "POST /api/files/upload")
    r = admin.request("DELETE", "/api/files", params={"path": f"{root_path}/dossier_test"})
    check(r.status_code == 200, "DELETE /api/files")

    section("NOVA AI Studio : état, projets, ressources")
    r = admin.get("/api/ai/status")
    check(r.status_code == 200 and r.json().get("enabled") is True, "GET /api/ai/status")
    default_pid = r.json().get("default_project_id")
    check(bool(default_pid), "projet NOVA par défaut présent")
    r = admin.get("/api/ai/projects")
    check(r.status_code == 200 and any(p["id"] == default_pid and p["default"] for p in r.json()["projects"]), "GET /api/ai/projects")
    nova = default_pid
    base = f"/api/ai/projects/{nova}"
    r = admin.get("/api/ai/resources")
    check(r.status_code == 200 and "cpu" in r.json() and "tasks" in r.json(), "GET /api/ai/resources")
    r = admin.post("/api/ai/projects", json={"name": "Projet Smoke", "description": "test", "template": "blank"})
    check(r.status_code == 200 and r.json().get("id"), "POST /api/ai/projects (blank)")
    smoke_pid = r.json()["id"]
    r = admin.get(f"/api/ai/projects/{smoke_pid}/export")
    check(r.status_code == 200 and zipfile.is_zipfile(io.BytesIO(r.content)), "export projet ZIP")
    exported_project = r.content
    r = admin.post("/api/ai/projects/import", files={"file": ("projet.novaproject.zip", exported_project, "application/zip")})
    check(r.status_code == 200, "import projet ZIP")
    imported_pid = r.json().get("id") if r.status_code == 200 else None
    for pid in (smoke_pid, imported_pid):
        if pid:
            admin.delete(f"/api/ai/projects/{pid}")
    r = admin.delete(f"{base}")
    check(r.status_code in (400, 403, 409), "projet par défaut non supprimable")

    section("NOVA AI Studio : fichiers")
    r = admin.get(f"{base}/files")
    check(r.status_code == 200 and isinstance(r.json().get("tree"), list) and r.json()["tree"], "GET files tree")
    r = admin.get(f"{base}/files/content", params={"path": "main.py"})
    check(r.status_code == 200 and "NOVA" in r.json().get("content", ""), "GET files/content main.py")
    r = admin.get(f"{base}/files/content", params={"path": "../project.json"})
    check(r.status_code == 400, "traversée ../ refusée")
    r = admin.put(f"{base}/files/content", json={"path": "smoke_note.txt", "content": "version 1\n"})
    check(r.status_code == 200, "PUT files/content création")
    r = admin.put(f"{base}/files/content", json={"path": "smoke_note.txt", "content": "version 2\n"})
    check(r.status_code == 200, "PUT files/content modification")
    r = admin.get(f"{base}/files/history", params={"path": "smoke_note.txt"})
    check(r.status_code == 200 and len(r.json().get("revisions", [])) >= 2, "historique révisions")
    revs = r.json().get("revisions", [])
    if len(revs) >= 2:
        r = admin.get(f"{base}/files/diff", params={"from": revs[-1]["id"], "to": "current"})
        check(r.status_code == 200 and "version 2" in (r.json().get("diff") or ""), "diff révisions")
    r = admin.post(f"{base}/files", json={"path": "smoke_dir", "kind": "dir"})
    check(r.status_code == 200, "POST files dossier")
    r = admin.request("DELETE", f"{base}/files", params={"path": "smoke_dir"})
    check(r.status_code == 200, "DELETE files dossier")
    r = admin.post(f"{base}/files/diagnostics", json={"path": "main.py"})
    check(r.status_code == 200, "POST files/diagnostics")
    r = admin.request("DELETE", f"{base}/files", params={"path": "smoke_note.txt"})
    check(r.status_code == 200, "DELETE files smoke_note.txt")

    section("NOVA AI Studio : datasets")
    rows = ["x1,x2,y"] + ["0,0,0", "0,1,1", "1,0,1", "1,1,0"] * 5
    csv_data = "\n".join(rows) + "\n"
    r = admin.post(f"{base}/datasets/import", files={"file": ("xor20.csv", csv_data.encode(), "text/csv")}, data={"name": "XOR Smoke"})
    check(r.status_code == 200 and r.json().get("row_count") == 20, "import CSV xor20")
    did = r.json().get("id") if r.status_code == 200 else None
    if did:
        r = admin.get(f"{base}/datasets/{did}/rows", params={"limit": 3, "offset": 1})
        check(r.status_code == 200 and r.json().get("total") == 20 and len(r.json().get("rows", [])) == 3, "aperçu paginé dataset")
        r = admin.patch(f"{base}/datasets/{did}", json={"split": {"train": 0.6, "val": 0.2, "test": 0.2, "seed": 7}})
        check(r.status_code == 200 and r.json()["split"]["train"] == 0.6, "PATCH split dataset")
        r = admin.post(f"{base}/datasets", json={"name": "Manuel", "description": "saisie", "columns": ["x", "y"], "rows": [[0, 0], [1, 1], [2, 4]]})
        check(r.status_code == 200 and r.json().get("row_count") == 3, "création dataset manuel")
        if r.status_code == 200:
            admin.delete(f"{base}/datasets/{r.json()['id']}")

    section("NOVA AI Studio : entraînement XOR, modèles, évaluation")
    if did:
        config = {
            "dataset": did, "target": "y", "features": ["x1", "x2"], "task": "classification",
            "hidden_layers": [8], "activation": "relu", "optimizer": "adam", "lr": 0.05,
            "epochs": 250, "batch_size": 8, "seed": 42, "normalize": True,
        }
        r = admin.post(f"{base}/training", json=config)
        check(r.status_code == 200 and r.json().get("status") in ("pending", "running"), "POST training XOR")
        run_id = r.json().get("id") if r.status_code == 200 else None
        if run_id:
            run = wait_run(admin, nova, run_id)
            check(run.get("status") == "completed", f"entraînement terminé (status={run.get('status')})")
            metrics = run.get("metrics") or {}
            check((metrics.get("test_accuracy") or 0) >= 0.95, f"test_accuracy >= 0.95 ({metrics.get('test_accuracy')})")
            check(metrics.get("epochs_completed") == 250, "250 époques")
            check(len(run.get("history") or []) == 250, "historique 250 entrées")
            check(run.get("sizes") == [2, 8, 1] and run.get("has_weights") is True, "tailles + poids")
            r = admin.get(f"{base}/training/{run_id}/network")
            snap = r.json() if r.status_code == 200 else {}
            check(r.status_code == 200 and [l["kind"] for l in snap.get("layers", [])] == ["input", "hidden", "output"], "GET training network")
            r = admin.post(f"{base}/models/from-run", json={"run_id": run_id, "name": "XOR Smoke", "notes": "smoke"})
            check(r.status_code == 200 and r.json().get("id") == "xor-smoke.v1", f"POST models/from-run ({r.status_code})")
            mid = r.json().get("id") if r.status_code == 200 else None
            if mid:
                r = admin.get(f"{base}/models")
                check(r.status_code == 200 and any(m["id"] == mid for m in r.json()["models"]), "GET models")
                r = admin.post(f"{base}/models/{mid}/evaluate", json={"dataset_id": did, "split": "all"})
                ev = r.json() if r.status_code == 200 else {}
                check(r.status_code == 200 and ev.get("can_score") is True and (ev.get("metrics", {}).get("accuracy") or 0) >= 0.95, f"POST evaluate ({ev.get('metrics')})")
                r = admin.get(f"{base}/models/{mid}/network")
                check(r.status_code == 200 and len(r.json().get("layers", [])) == 3, "GET models network")
                r = admin.get(f"{base}/models/{mid}/export")
                ok_zip = r.status_code == 200 and zipfile.is_zipfile(io.BytesIO(r.content))
                check(ok_zip, "export modèle .novamodel")
                if ok_zip:
                    with zipfile.ZipFile(io.BytesIO(r.content)) as zf:
                        check({"model.json", "weights.npz"} <= set(zf.namelist()), "archive export contient model.json + weights.npz")
                    r = admin.post(f"{base}/models/import", files={"file": ("xor-smoke.novamodel", r.content, "application/octet-stream")})
                    check(r.status_code == 200 and r.json().get("id", "").startswith("xor-smoke.v"), "import modèle")
                    if r.status_code == 200:
                        admin.delete(f"{base}/models/{r.json()['id']}")
                r = admin.post(f"{base}/models/{mid}/duplicate", json={"name": "XOR Smoke Copie"})
                check(r.status_code == 200, "duplication modèle")
                dup_id = r.json().get("id") if r.status_code == 200 else None
                if dup_id:
                    r = admin.post(f"{base}/models/compare", json={"ids": [mid, dup_id]})
                    check(r.status_code == 200 and len(r.json().get("models", [])) == 2, "comparaison modèles")
                    admin.delete(f"{base}/models/{dup_id}")
                r = admin.get(f"{base}/models/{mid}")
                check(r.status_code == 200 and r.json().get("files", {}).get("weights_present") is True, "détail modèle")
                admin.delete(f"{base}/models/{mid}")
            r = admin.delete(f"{base}/training/{run_id}")
            check(r.status_code == 200, "DELETE training")
        r = admin.post(f"{base}/training", json={**config, "lr": 50})
        check(r.status_code == 400, "config invalide refusée")

        rows_reg = ["x,y"] + [f"{x / 2},{x + 1 + (0.1 if x % 3 == 0 else -0.05)}" for x in range(-10, 11)]
        r = admin.post(f"{base}/datasets/import", files={"file": ("points.csv", ("\n".join(rows_reg) + "\n").encode(), "text/csv")})
        rid = r.json().get("id") if r.status_code == 200 else None
        if rid:
            rconfig = {
                "dataset": rid, "target": "y", "features": ["x"], "task": "regression",
                "hidden_layers": [8], "activation": "tanh", "optimizer": "adam", "lr": 0.05,
                "epochs": 250, "batch_size": 8, "seed": 3, "normalize": True,
            }
            r = admin.post(f"{base}/training", json=rconfig)
            run_id = r.json().get("id") if r.status_code == 200 else None
            if run_id:
                run = wait_run(admin, nova, run_id)
                m = run.get("metrics") or {}
                check(run.get("status") == "completed" and run.get("output_activation") == "linear", "entraînement régression")
                check(m.get("test_mse") is not None and m.get("test_mse") < 0.2, f"test_mse régression ({m.get('test_mse')})")
                admin.delete(f"{base}/training/{run_id}")
            admin.delete(f"{base}/datasets/{rid}")
        admin.delete(f"{base}/datasets/{did}")

    section("NOVA AI Studio : assistant et terminal")
    r = admin.post(f"{base}/assistant", json={"mode": "explain_error", "error": "Traceback (most recent call last):\n  File \"main.py\", line 3, in <module>\nZeroDivisionError: division by zero"})
    check(r.status_code == 200 and isinstance(r.json().get("suggestions"), list) and r.json().get("applied") is False, "POST assistant explain_error")
    r = admin.post(f"{base}/assistant", json={"mode": "analyze", "code": "def f(x):\n    return x + 1\n"})
    check(r.status_code == 200 and "analysis" in r.json(), "POST assistant analyze")
    r = admin.get(f"{base}/terminal")
    check(r.status_code == 200 and "jobs" in r.json() and "venv" in r.json(), "GET terminal")
    r = admin.post(f"{base}/terminal/run", json={"command": "python -c \"print(6 * 7)\""})
    check(r.status_code == 200 and r.json().get("status") in ("pending", "running"), "POST terminal/run")
    if r.status_code == 200:
        job = wait_job(admin, nova, r.json()["id"])
        check(job.get("status") == "exited" and job.get("exit_code") == 0 and job.get("output", "").strip() == "42", f"job python -> 42 (status={job.get('status')}, output={job.get('output')!r})")
    r = admin.post(f"{base}/terminal/run", json={"command": "python ../evasion.py"})
    check(r.status_code == 400, "commande hors projet refusée")

    section("Terminal système et WebSocket")
    r = admin.get("/api/terminal/shells")
    check(r.status_code == 200 and r.json().get("shells"), "GET /api/terminal/shells")
    shells = r.json().get("shells", [])
    if shells:
        r = admin.post("/api/terminal/sessions", json={"shell": shells[0]["path"] if isinstance(shells[0], dict) else shells[0], "cols": 80, "rows": 24})
        check(r.status_code == 201, f"POST /api/terminal/sessions ({r.status_code})")
        if r.status_code == 201:
            sid = r.json().get("id")
            admin.request("DELETE", f"/api/terminal/sessions/{sid}")
    ws_ok = False
    ws_detail = ""
    try:
        from websockets.sync.client import connect as ws_connect

        cookie = "; ".join(f"{c.name}={c.value}" for c in admin.cookies.jar)
        with ws_connect(f"{BASE.replace('http', 'ws')}/api/ws/events", additional_headers={"Cookie": cookie, "Origin": BASE}, open_timeout=8) as ws:
            raw = ws.recv(timeout=8)
            msg = json.loads(raw)
            ws_ok = msg.get("type") == "hello"
            ws_detail = str(msg)[:120]
    except Exception as exc:  # noqa: BLE001
        ws_detail = f"{type(exc).__name__}: {exc}"
    check(ws_ok, f"WebSocket /api/ws/events hello ({ws_detail})")

    section("Déconnexion et nettoyage")
    if viewer_id:
        r = admin.delete(f"/api/users/{viewer_id}")
        check(r.status_code == 200, "DELETE utilisateur viewer")
    viewer.close()
    r = admin.post("/api/auth/logout")
    check(r.status_code == 200, "POST /api/auth/logout")
    check(admin.get("/api/auth/me").status_code == 401, "session révoquée après logout")
    admin.close()
    anon.close()

    print(f"\n{checks} vérifications, {len(failures)} échec(s).")
    for f in failures:
        print(f"  - {f}")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
