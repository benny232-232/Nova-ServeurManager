"""Tests du terminal IA (processus Python contrôlés) et des WebSockets associés."""
from __future__ import annotations

import time

import pytest


def _wait_job(client, base: str, job_id: str, timeout: float = 30.0) -> dict:
    deadline = time.time() + timeout
    last: dict = {}
    while time.time() < deadline:
        response = client.get(f"{base}/terminal/jobs/{job_id}")
        assert response.status_code == 200, response.text
        last = response.json()
        if last.get("status") in ("exited", "stopped", "error", "timeout"):
            return last
        time.sleep(0.08)
    raise AssertionError(f"Tâche non terminée dans le délai (statut {last.get('status')})")


def _run(client, base: str, command: str) -> dict:
    response = client.post(f"{base}/terminal/run", json={"command": command})
    assert response.status_code == 200, response.text
    job = response.json()
    assert job["status"] in ("pending", "running")
    return _wait_job(client, base, job["id"])


def test_ai_terminal_python_runs_and_reports(nova, admin):
    base = f"/api/ai/projects/{nova}"
    info = admin.get(f"{base}/terminal").json()
    assert info["venv"]["exists"] is False
    assert info["default_python"]
    assert info["jobs"] == []

    main_job = _run(admin, base, "python main.py")
    assert main_job["status"] == "exited" and main_job["exit_code"] == 0, main_job
    assert "NOVA AI Studio" in main_job["output"] and "niveau 1" in main_job["output"].lower()
    assert main_job["duration_seconds"] >= 0 and main_job["finished_at"] and main_job["started_at"]
    assert main_job["venv_used"] is False

    calc = _run(admin, base, "python -c \"print(6 * 7)\"")
    assert calc["status"] == "exited" and calc["exit_code"] == 0
    assert calc["output"].strip() == "42"

    tests = _run(admin, base, "python test.py")
    assert tests["status"] == "exited" and tests["exit_code"] == 0, tests["output"][-800:]
    assert "OK — le projet NOVA fonctionne." in tests["output"]

    # Script réel en erreur : code de sortie non nul et message d'erreur affiché.
    failed = _run(admin, base, "python train.py --data data/absent.csv")
    assert failed["status"] == "error" and failed["exit_code"] == 2, failed
    assert "introuvable" in failed["output"].lower() and failed["error"]

    # Commande refusée : mauvais nom de script / chemin hors projet.
    response = admin.post(f"{base}/terminal/run", json={"command": "python ../evasion.py"})
    assert response.status_code == 400

    jobs = admin.get(f"{base}/terminal").json()["jobs"]
    assert any(job["id"] == main_job["id"] for job in jobs)


def test_ai_terminal_websocket_stream(nova, admin):
    base = f"/api/ai/projects/{nova}"
    response = admin.post(f"{base}/terminal/run", json={"command": "python -c \"import time; print('debut', flush=True); time.sleep(0.7); print('fin', flush=True)\""})
    assert response.status_code == 200, response.text
    job_id = response.json()["id"]
    events: list[dict] = []
    with admin.websocket_connect(f"/api/ws/ai/terminal/{nova}/{job_id}") as ws:
        first = ws.receive_json()
        assert first["type"] == "ai.job" and first["data"]["event"] == "snapshot"
        if first["data"]["job"]["status"] not in ("exited", "stopped", "error", "timeout"):
            for _ in range(200):
                event = ws.receive_json()
                events.append(event)
                if event.get("type") == "ai.job" and event["data"].get("event") == "finished":
                    break
    combined = first["data"].get("output", "") + "".join(e["data"].get("data", "") for e in events if e["data"].get("event") == "output")
    assert "debut" in combined and "fin" in combined
    finished = [e for e in events if e["data"].get("event") == "finished"]
    if finished:
        assert finished[-1]["data"]["job"]["exit_code"] == 0
    job = _wait_job(admin, base, job_id)
    assert job["status"] == "exited" and job["exit_code"] == 0 and "fin" in job["output"]

    # WebSocket d'un job inexistant : fermé proprement (4404).
    with pytest.raises(Exception):
        with admin.websocket_connect(f"/api/ws/ai/terminal/{nova}/job-inexistant") as ws:
            ws.receive_json()
    # Un viewer n'a pas accès au terminal IA (fermeture 4403).
    from tests.conftest import VIEWER_PASSWORD, do_login

    viewer_client = admin.__class__(admin.app)
    do_login(viewer_client, "viewer", VIEWER_PASSWORD)
    with pytest.raises(Exception):
        with viewer_client.websocket_connect(f"/api/ws/ai/terminal/{nova}/{job_id}") as ws:
            ws.receive_json()


def test_ai_terminal_security_refusals(nova, admin):
    base = f"/api/ai/projects/{nova}"
    forbidden = [
        "bash -lc 'id'",
        "ls -la",
        "rm -rf /",
        "python main.py; rm -rf /",
        "python main.py && echo ok",
        "python main.py | cat",
        "python main.py > out.txt",
        "echo $(whoami)",
        "python -c \"print(1)\" `id`",
        "python /etc/passwd",
        "python ../../etc/passwd.py",
        "cat /etc/shadow",
    ]
    for command in forbidden:
        response = admin.post(f"{base}/terminal/run", json={"command": command})
        assert response.status_code in (400, 422), f"{command!r} aurait dû être refusé : {response.status_code} {response.text}"
    # Requête vide refusée par le schéma.
    assert admin.post(f"{base}/terminal/run", json={"command": ""}).status_code == 422
    # pip sans environnement de projet : refusé avec un message clair.
    response = admin.post(f"{base}/terminal/run", json={"command": "pip install numpy"})
    assert response.status_code == 409 and "environnement" in response.json()["detail"].lower()
    assert admin.post(f"{base}/terminal/run", json={"command": "pip freeze"}).status_code == 409
    # Job inconnu.
    assert admin.get(f"{base}/terminal/jobs/job-inconnu").status_code == 404
    assert admin.post(f"{base}/terminal/jobs/job-inconnu/stop").status_code == 404


def test_ai_terminal_limits_and_stop(nova, admin):
    base = f"/api/ai/projects/{nova}"
    # Le script tourne dans le dossier du projet, avec les limites de threads et sans être root.
    probe = _run(
        admin,
        base,
        "python -c \"import os, sys; print('cwd', os.getcwd()); print('uid_root', os.getuid() == 0); print('threads', os.environ.get('OMP_NUM_THREADS')); print('cpus', len(os.sched_getaffinity(0)))\"",
    )
    assert probe["status"] == "exited" and probe["exit_code"] == 0, probe
    output = probe["output"]
    assert "threads 2" in output
    assert "uid_root False" in output
    # Le processus enfant a une priorité réduite (nice) sauf si interdit par le système.
    nice_probe = _run(admin, base, "python -c \"import os; print('nice', os.nice(0))\"")
    assert nice_probe["status"] == "exited"
    try:
        nice_value = int(nice_probe["output"].strip().split()[-1])
        assert nice_value >= 0
    except ValueError:
        pass

    # Arrêt d'un script bloqué : le processus et son groupe sont tués rapidement.
    started = admin.post(f"{base}/terminal/run", json={"command": "python -c \"import time; print('en cours', flush=True); time.sleep(60); print('jamais')\""})
    assert started.status_code == 200, started.text
    job_id = started.json()["id"]
    deadline = time.time() + 10
    running = None
    while time.time() < deadline:
        running = admin.get(f"{base}/terminal/jobs/{job_id}").json()
        if running["status"] == "running" and "en cours" in running["output"]:
            break
        time.sleep(0.05)
    assert running is not None and running["status"] == "running", running
    t0 = time.time()
    stopped = admin.post(f"{base}/terminal/jobs/{job_id}/stop")
    assert stopped.status_code == 200
    final = _wait_job(admin, base, job_id, timeout=10)
    assert final["status"] == "stopped" and "arrêtée" in (final["error"] or "").lower()
    assert time.time() - t0 < 8
    assert "jamais" not in final["output"]
    assert final["duration_seconds"] < 10

    # L'environnement est utilisable : un job terminé peut être relancé et la place est libérée.
    after = _run(admin, base, "python -c \"print('ok apres arret')\"")
    assert after["status"] == "exited" and "ok apres arret" in after["output"]

    # Limite de 2 tâches simultanées : la 3e est refusée.
    first = admin.post(f"{base}/terminal/run", json={"command": "python -c \"import time; time.sleep(30)\""})
    second = admin.post(f"{base}/terminal/run", json={"command": "python -c \"import time; time.sleep(30)\""})
    assert first.status_code == 200 and second.status_code == 200
    third = admin.post(f"{base}/terminal/run", json={"command": "python -c \"print('refuse')\""})
    assert third.status_code == 429, third.text
    for job in (first.json(), second.json()):
        admin.post(f"{base}/terminal/jobs/{job['id']}/stop")
        _wait_job(admin, base, job["id"], timeout=10)


def test_ai_terminal_venv_isolated(nova, admin):
    base = f"/api/ai/projects/{nova}"
    created = admin.post(f"{base}/terminal/venv", json={"packages": []})
    assert created.status_code == 200, created.text
    job = _wait_job(admin, base, created.json()["id"], timeout=60)
    assert job["kind"] == "venv" and job["status"] == "exited" and job["exit_code"] == 0, job.get("output", "")[-800:]

    info = admin.get(f"{base}/terminal").json()
    assert info["venv"]["exists"] is True
    assert ".venv" in info["venv"]["python"]

    # python utilise désormais l'environnement du projet.
    probe = _run(admin, base, "python -c \"import sys; print(sys.prefix); print('venv', sys.prefix.endswith('.venv'))\"")
    assert probe["status"] == "exited" and probe["exit_code"] == 0, probe
    assert "venv True" in probe["output"] and probe["venv_used"] is True

    # pip fonctionne dans le venv (sous-commandes contrôlées uniquement).
    pip_list = _run(admin, base, "pip list")
    assert pip_list["status"] == "exited" and "pip" in pip_list["output"].lower()
    for command in ("pip install --index-url http://exemple.invalid numpy", "pip download numpy", "pip install ../../evil", "pip install -r requirements.txt"):
        refused = admin.post(f"{base}/terminal/run", json={"command": command})
        assert refused.status_code == 400, f"{command!r} : {refused.status_code} {refused.text}"

    # Second environnement : refusé (déjà existant).
    assert admin.post(f"{base}/terminal/venv", json={"packages": []}).status_code == 409
    # Le .venv n'apparaît jamais dans l'explorateur.
    tree = admin.get(f"{base}/files").json()["tree"]
    assert all(node["name"] != ".venv" for node in tree)
    # Le .venv n'est pas modifiable via l'éditeur.
    assert admin.put(f"{base}/files/content", json={"path": ".venv/pwn.py", "content": "x"}).status_code == 403

    # Nettoyage : on retire le venv pour ne pas ralentir les autres tests de ce projet.
    import shutil

    from app.ai.paths import project_dir

    shutil.rmtree(project_dir(nova) / ".venv", ignore_errors=True)


def test_ai_training_websocket_snapshot(nova, admin):
    with admin.websocket_connect(f"/api/ws/ai/training/{nova}") as ws:
        hello = ws.receive_json()
        assert hello["type"] == "hello" and hello["username"] == "admin"
        snapshot = ws.receive_json()
        assert snapshot["type"] == "ai.training.snapshot"
        assert snapshot["data"]["project_id"] == nova
        assert isinstance(snapshot["data"]["runs"], list)
    # Un visiteur non authentifié est refusé.
    from fastapi.testclient import TestClient

    from app.main import app

    anonymous = TestClient(app)
    with pytest.raises(Exception):
        with anonymous.websocket_connect(f"/api/ws/ai/training/{nova}") as ws:
            ws.receive_json()
