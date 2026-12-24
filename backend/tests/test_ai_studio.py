"""Tests de NOVA AI Studio : projets, fichiers, datasets, entraînement, modèles, historique, Git, assistant, ressources, permissions."""
from __future__ import annotations

import io
import time
import zipfile

import pytest

from tests.conftest import VIEWER_PASSWORD, do_login


def _wait_run(client, pid: str, run_id: str, timeout: float = 25.0) -> dict:
    deadline = time.time() + timeout
    last = {}
    while time.time() < deadline:
        response = client.get(f"/api/ai/projects/{pid}/training/{run_id}")
        assert response.status_code == 200, response.text
        last = response.json()
        if last.get("status") in ("completed", "stopped", "error", "interrupted"):
            return last
        time.sleep(0.1)
    raise AssertionError(f"Entraînement non terminé dans le délai : {last.get('status')}")


# --------------------------------------------------------------------------- présence dans NOVA / permissions
def test_ai_status_and_default_project(nova, admin):
    status = admin.get("/api/ai/status").json()
    assert status["enabled"] is True
    assert status["default_project_id"] == nova
    assert status["permissions"] == {"view": True, "use": True}
    assert status["limits"]["max_concurrent_jobs"] == 2

    listing = admin.get("/api/ai/projects").json()
    assert {t["id"] for t in listing["templates"]} == {"nova", "blank"}
    tree = admin.get(f"/api/ai/projects/{nova}/files").json()["tree"]
    names = {node["name"] for node in tree}
    assert {"main.py", "neuron.py", "network.py", "train.py", "test.py", "activations.py", "data.py", "text.py", "README.md", "docs", "data"} <= names

    events = admin.get(f"/api/ai/projects/{nova}/events").json()["events"]
    assert any(e["type"] == "project.created" for e in events)


def test_ai_existing_navigation_and_auth_still_work(admin):
    # L'authentification et les routes existantes ne changent pas.
    me = admin.get("/api/auth/me")
    assert me.status_code == 200
    assert admin.get("/api/ai/projects").status_code == 200
    # Un client non connecté est refusé.
    from fastapi.testclient import TestClient

    from app.main import app

    anonymous = TestClient(app)
    assert anonymous.get("/api/ai/projects").status_code == 401
    assert anonymous.get("/api/ai/status").status_code == 401


def test_ai_viewer_permissions(nova, viewer):
    assert viewer.get("/api/ai/status").json()["permissions"] == {"view": True, "use": False}
    assert viewer.get(f"/api/ai/projects/{nova}").status_code == 200
    assert viewer.get(f"/api/ai/projects/{nova}/files").status_code == 200
    assert viewer.get(f"/api/ai/projects/{nova}/files/content", params={"path": "main.py"}).status_code == 200
    assert viewer.get(f"/api/ai/projects/{nova}/datasets").status_code == 200
    assert viewer.get(f"/api/ai/projects/{nova}/training").status_code == 200
    assert viewer.get("/api/ai/resources").status_code == 200

    # Toute action d'écriture ou d'exécution est refusée (403).
    assert viewer.post("/api/ai/projects", json={"name": "Interdit", "template": "blank"}).status_code == 403
    assert viewer.put(f"/api/ai/projects/{nova}/files/content", json={"path": "main.py", "content": "x"}).status_code == 403
    assert viewer.post(f"/api/ai/projects/{nova}/files", json={"path": "x.py", "kind": "file"}).status_code == 403
    assert viewer.post(f"/api/ai/projects/{nova}/datasets", json={"name": "d", "columns": ["a"], "rows": [[1]]}).status_code == 403
    assert viewer.post(f"/api/ai/projects/{nova}/training", json={"dataset": "x", "target": "y"}).status_code == 403
    assert viewer.post(f"/api/ai/projects/{nova}/terminal/run", json={"command": "python main.py"}).status_code == 403
    assert viewer.post(f"/api/ai/projects/{nova}/assistant", json={"mode": "explain_formula", "question": "sigmoide"}).status_code == 200
    assert viewer.delete(f"/api/ai/projects/{nova}").status_code == 403


def test_ai_operator_cannot_delete_default_project(nova, operator):
    assert operator.delete(f"/api/ai/projects/{nova}").status_code == 400
    created = operator.post("/api/ai/projects", json={"name": "Essai Operator", "description": "test", "template": "blank"})
    assert created.status_code == 200, created.text
    pid = created.json()["id"]
    try:
        assert operator.get(f"/api/ai/projects/{pid}/files/content", params={"path": "main.py"}).json()["path"] == "main.py"
        duplicate = operator.post(f"/api/ai/projects/{pid}/duplicate")
        assert duplicate.status_code == 200, duplicate.text
        dup_id = duplicate.json()["id"]
        assert duplicate.json()["name"].startswith("Copie de")
        archived = operator.post(f"/api/ai/projects/{pid}/archive", json={"archived": True})
        assert archived.status_code == 200 and archived.json()["archived"] is True
        assert operator.delete(f"/api/ai/projects/{dup_id}").status_code == 200
        assert operator.get(f"/api/ai/projects/{dup_id}").status_code == 404
    finally:
        operator.delete(f"/api/ai/projects/{pid}")


# --------------------------------------------------------------------------- projets : export / import / sécurité
def test_ai_project_export_import_and_zip_safety(nova, admin):
    exported = admin.get(f"/api/ai/projects/{nova}/export")
    assert exported.status_code == 200
    assert "novaproject.zip" in exported.headers.get("content-disposition", "")
    archive = exported.content
    with zipfile.ZipFile(io.BytesIO(archive)) as zf:
        names = set(zf.namelist())
        assert {"project.json", "main.py", "neuron.py", "data/xor.csv"} <= names
        assert not any(n.startswith((".venv/", ".git/", ".history/")) for n in names)

    imported = admin.post("/api/ai/projects/import", files={"file": ("nova-export.novaproject.zip", archive, "application/zip")})
    assert imported.status_code == 200, imported.text
    new_id = imported.json()["id"]
    try:
        assert new_id != nova
        assert imported.json()["default"] is False
        tree = admin.get(f"/api/ai/projects/{new_id}/files").json()["tree"]
        assert any(n["name"] == "neuron.py" for n in tree)
    finally:
        admin.delete(f"/api/ai/projects/{new_id}")

    # Zip-slip : refusé.
    bad = io.BytesIO()
    with zipfile.ZipFile(bad, "w") as zf:
        zf.writestr("project.json", '{"name": "Evil"}')
        zf.writestr("../evil.txt", "x")
    response = admin.post("/api/ai/projects/import", files={"file": ("evil.zip", bad.getvalue(), "application/zip")})
    assert response.status_code == 400
    # Fichier non ZIP : refusé proprement.
    response = admin.post("/api/ai/projects/import", files={"file": ("note.txt", b"bonjour", "text/plain")})
    assert response.status_code == 400
    # Sans project.json : refusé.
    nometa = io.BytesIO()
    with zipfile.ZipFile(nometa, "w") as zf:
        zf.writestr("main.py", "print('x')")
    assert admin.post("/api/ai/projects/import", files={"file": ("x.zip", nometa.getvalue(), "application/zip")}).status_code == 400


# --------------------------------------------------------------------------- fichiers / éditeur
def test_ai_files_crud_history_diff_restore(nova, admin):
    base = f"/api/ai/projects/{nova}"
    created = admin.post(f"{base}/files", json={"path": "src/essai.py", "kind": "file", "content": "x=1\nprint( x )\n"})
    assert created.status_code == 200, created.text
    assert created.json()["type"] == "file"

    read = admin.get(f"{base}/files/content", params={"path": "src/essai.py"}).json()
    assert read["content"] == "x=1\nprint( x )\n"
    rev1 = read["sha1"]

    # Formatage (Ruff) : le code non formaté devient formaté.
    formatted = admin.post(f"{base}/files/format", json={"path": "src/essai.py", "code": read["content"]})
    assert formatted.status_code == 200, formatted.text
    assert formatted.json()["changed"] is True
    assert "x = 1" in formatted.json()["content"]

    # Diagnostics : code correct puis code avec erreur de syntaxe.
    ok_diag = admin.post(f"{base}/files/diagnostics", json={"path": "src/essai.py", "code": "x = 1\nprint(x)\n"}).json()
    assert ok_diag["ok"] is True
    bad_diag = admin.post(f"{base}/files/diagnostics", json={"path": "src/essai.py", "code": "def broken(:\n  pass\n"}).json()
    assert bad_diag["ok"] is False
    assert any(d["severity"] == "error" for d in bad_diag["diagnostics"])

    # Enregistrement → nouvelle révision.
    saved = admin.put(f"{base}/files/content", json={"path": "src/essai.py", "content": "x = 1\nprint(x)\n", "message": "Essai formaté"})
    assert saved.status_code == 200, saved.text
    rev2 = saved.json()["revision"]
    history = admin.get(f"{base}/files/history", params={"path": "src/essai.py"}).json()["revisions"]
    assert len(history) == 2 and history[0]["id"] == rev2

    # Diff entre la révision 1 (création) et la révision 2.
    first_rev = history[-1]["id"]
    diff = admin.get(f"{base}/files/diff", params={"from": first_rev, "to": rev2}).json()
    assert diff["path"] == "src/essai.py"
    assert "print( x )" in diff["diff"] and "print(x)" in diff["diff"]

    # Restauration de la révision 1.
    restored = admin.post(f"{base}/files/revision/{first_rev}/restore")
    assert restored.status_code == 200, restored.text
    assert admin.get(f"{base}/files/content", params={"path": "src/essai.py"}).json()["content"] == "x=1\nprint( x )\n"
    assert admin.get(f"{base}/files/revision/{first_rev}").json()["content"] == "x=1\nprint( x )\n"

    # Renommer, dupliquer, créer un dossier, supprimer.
    renamed = admin.post(f"{base}/files/rename", json={"path": "src/essai.py", "new_name": "essai2.py"})
    assert renamed.status_code == 200 and renamed.json()["to"] == "src/essai2.py"
    duplicated = admin.post(f"{base}/files/duplicate", json={"path": "src/essai2.py"})
    assert duplicated.status_code == 200 and duplicated.json()["to"] != "src/essai2.py"
    folder = admin.post(f"{base}/files", json={"path": "src/sous-dossier", "kind": "dir"})
    assert folder.status_code == 200
    assert admin.delete(f"{base}/files", params={"path": "src/sous-dossier"}).status_code == 200
    assert admin.delete(f"{base}/files", params={"path": "src/essai2.py"}).status_code == 200
    assert admin.get(f"{base}/files/content", params={"path": "src/essai2.py"}).status_code == 404
    # Nettoyage du dossier src (créé pour le test) : on supprime son contenu restant.
    for node in admin.get(f"{base}/files").json()["tree"]:
        if node["name"] == "src":
            for child in node["children"]:
                admin.delete(f"{base}/files", params={"path": child["path"]})
    admin.delete(f"{base}/files", params={"path": "src"})


def test_ai_files_security(nova, admin):
    base = f"/api/ai/projects/{nova}"
    # Traversée de chemin.
    assert admin.get(f"{base}/files/content", params={"path": "../../nova.db"}).status_code == 400
    # Un chemin absolu est ramené à l'intérieur du projet (jamais /etc/passwd) : fichier introuvable ou chemin refusé.
    assert admin.get(f"{base}/files/content", params={"path": "/etc/passwd"}).status_code in (400, 404)
    assert admin.put(f"{base}/files/content", json={"path": "../evasion.py", "content": "x"}).status_code == 400
    # Fichiers internes protégés.
    assert admin.put(f"{base}/files/content", json={"path": ".git/config", "content": "x"}).status_code == 403
    assert admin.put(f"{base}/files/content", json={"path": ".venv/pwn.py", "content": "x"}).status_code == 403
    assert admin.put(f"{base}/files/content", json={"path": "project.json", "content": "{}"}).status_code == 403
    assert admin.put(f"{base}/files/content", json={"path": ".history/x.py", "content": "x"}).status_code == 403
    # Secrets refusés.
    assert admin.put(f"{base}/files/content", json={"path": ".env", "content": "X=1"}).status_code == 400
    assert admin.post(f"{base}/files", json={"path": "credentials.json", "kind": "file"}).status_code == 400
    assert admin.post(f"{base}/files", json={"path": "serveur.key", "kind": "file"}).status_code == 400
    # Extensions non autorisées (binaire/exécutable).
    assert admin.post(f"{base}/files", json={"path": "script.sh", "kind": "file"}).status_code == 200
    admin.delete(f"{base}/files", params={"path": "script.sh"})
    assert admin.post(f"{base}/files", json={"path": "evasion.exe", "kind": "file"}).status_code == 415
    assert admin.put(f"{base}/files/content", json={"path": "payload.exe", "content": "MZ"}).status_code == 415
    # Taille maximale (512 Kio en test).
    too_big = "a" * (512 * 1024 + 10)
    assert admin.put(f"{base}/files/content", json={"path": "gros.py", "content": too_big}).status_code == 413
    # Le dossier docs n'est jamais modifiable via un nom caché.
    assert admin.post(f"{base}/files", json={"path": "docs/.cache/x.py", "kind": "file"}).status_code == 400


# --------------------------------------------------------------------------- datasets
def test_ai_datasets_import_manual_edit_split(nova, admin):
    base = f"/api/ai/projects/{nova}"
    csv_data = "x1,x2,y\n0,0,0\n0,1,1\n1,0,1\n1,1,0\n0,1,1\n1,0,1\n0,0,0\n1,1,0\n"
    imported = admin.post(f"{base}/datasets/import", files={"file": ("xor8.csv", csv_data.encode(), "text/csv")}, data={"name": "XOR 8", "description": "test"})
    assert imported.status_code == 200, imported.text
    ds = imported.json()
    did = ds["id"]
    assert ds["name"].startswith("XOR 8")
    assert ds["row_count"] == 8 and ds["column_count"] == 3
    assert [c["name"] for c in ds["columns"]] == ["x1", "x2", "y"]
    assert all(c["type"] == "number" for c in ds["columns"])

    # Aperçu paginé.
    page = admin.get(f"{base}/datasets/{did}/rows", params={"limit": 3, "offset": 1}).json()
    assert page["total"] == 8 and len(page["rows"]) == 3 and page["rows"][0]["index"] == 1

    # Séparation entraînement / validation / test.
    patched = admin.patch(f"{base}/datasets/{did}", json={"split": {"train": 0.5, "val": 0.25, "test": 0.25, "seed": 7}})
    assert patched.status_code == 200, patched.text
    split = patched.json()["split"]
    assert split["train"] == 0.5 and split["val"] == 0.25 and split["test"] == 0.25
    renormalized = admin.patch(f"{base}/datasets/{did}", json={"split": {"train": 0.9, "val": 0.5, "test": 0.5, "seed": 7}}).json()["split"]
    assert abs(renormalized["train"] + renormalized["val"] + renormalized["test"] - 1.0) <= 0.011
    assert admin.patch(f"{base}/datasets/{did}", json={"split": {"train": 1.5, "val": 0.2, "test": 0.2}}).status_code == 400
    assert admin.patch(f"{base}/datasets/{did}", json={"split": {"train": 0.05, "val": 0.5, "test": 0.45}}).status_code == 400
    admin.patch(f"{base}/datasets/{did}", json={"split": {"train": 0.5, "val": 0.25, "test": 0.25, "seed": 7}})

    # Ajout, modification, suppression de ligne.
    added = admin.post(f"{base}/datasets/{did}/rows", json={"values": [1, 1, 0]}).json()
    assert added["row_count"] == 9
    updated = admin.patch(f"{base}/datasets/{did}/rows/8", json={"values": [0, 1, 1]}).json()
    assert updated["row_count"] == 9
    assert admin.get(f"{base}/datasets/{did}/rows", params={"offset": 8, "limit": 1}).json()["rows"][0]["values"] == [0, 1, 1]
    removed = admin.delete(f"{base}/datasets/{did}/rows/8").json()
    assert removed["row_count"] == 8
    assert admin.patch(f"{base}/datasets/{did}/rows/99", json={"values": [0, 0, 0]}).status_code == 404
    assert admin.post(f"{base}/datasets/{did}/rows", json={"values": [1, 2]}).status_code == 400

    # Import JSON (liste d'objets) et TXT.
    json_rows = [{"a": i, "b": i * 2, "label": "pair" if i % 2 == 0 else "impair"} for i in range(6)]
    imported_json = admin.post(f"{base}/datasets/import", files={"file": ("data.json", __import__("json").dumps(json_rows).encode(), "application/json")})
    assert imported_json.status_code == 200, imported_json.text
    assert imported_json.json()["row_count"] == 6
    jd = imported_json.json()["id"]
    txt = "Bonjour NOVA\nComment vas-tu ?\nAu revoir\n"
    imported_txt = admin.post(f"{base}/datasets/import", files={"file": ("phrases.txt", txt.encode(), "text/plain")})
    assert imported_txt.status_code == 200, imported_txt.text
    td = imported_txt.json()["id"]
    assert imported_txt.json()["columns"][0]["name"] == "text" and imported_txt.json()["row_count"] == 3
    assert admin.post(f"{base}/datasets/import", files={"file": ("bad.pdf", b"%PDF", "application/pdf")}).status_code == 415
    assert admin.post(f"{base}/datasets/import", files={"file": ("vide.csv", b"", "text/csv")}).status_code == 400

    # Création manuelle.
    manual = admin.post(
        f"{base}/datasets",
        json={"name": "Manuel", "description": "saisie", "columns": ["x", "y"], "rows": [[0, 0], [1, 1], [2, 4], [3, 9]]},
    )
    assert manual.status_code == 200, manual.text
    md = manual.json()["id"]
    assert manual.json()["source"] == "manual" and manual.json()["row_count"] == 4
    summary = admin.get(f"{base}/datasets/{md}").json()
    assert "valid" in summary and "issues" in summary and "columns" in summary
    assert summary["columns"][0]["name"] == "x"

    listing = admin.get(f"{base}/datasets").json()["datasets"]
    assert {did, jd, td, md} <= {d["id"] for d in listing}

    for target in (did, jd, td, md):
        assert admin.delete(f"{base}/datasets/{target}").status_code == 200
    assert admin.get(f"{base}/datasets/{did}").status_code == 404


# --------------------------------------------------------------------------- entraînement / modèles / réseau
def _import_csv(admin, base: str, name: str, content: str) -> str:
    response = admin.post(f"{base}/datasets/import", files={"file": (name, content.encode(), "text/csv")})
    assert response.status_code == 200, response.text
    return response.json()["id"]


def test_ai_training_xor_models_evaluation_compare(nova, admin):
    base = f"/api/ai/projects/{nova}"
    # 20 exemples XOR (bruités par répétition) pour avoir entraînement / validation / test.
    rows = ["x1,x2,y"] + ["0,0,0", "0,1,1", "1,0,1", "1,1,0"] * 5
    did = _import_csv(admin, base, "xor20.csv", "\n".join(rows) + "\n")

    config = {
        "dataset": did,
        "target": "y",
        "features": ["x1", "x2"],
        "task": "classification",
        "hidden_layers": [8],
        "activation": "relu",
        "optimizer": "adam",
        "lr": 0.05,
        "epochs": 250,
        "batch_size": 8,
        "seed": 42,
        "normalize": True,
    }
    started = admin.post(f"{base}/training", json=config)
    assert started.status_code == 200, started.text
    run_id = started.json()["id"]
    assert started.json()["status"] in ("pending", "running")
    run = _wait_run(admin, nova, run_id)
    assert run["status"] == "completed", run
    metrics = run["metrics"]
    assert metrics["test_accuracy"] >= 0.99, metrics
    assert metrics["test_loss"] < 0.15, metrics
    assert metrics["epochs_completed"] == 250
    assert run["sizes"] == [2, 8, 1]
    assert len(run["history"]) == 250
    first, last = run["history"][0], run["history"][-1]
    assert {"epoch", "loss", "accuracy", "val_loss", "val_accuracy", "elapsed"} <= set(first)
    assert last["loss"] < first["loss"]
    assert run["has_weights"] is True

    # Validation de configuration.
    assert admin.post(f"{base}/training", json={**config, "lr": 50}).status_code == 400
    assert admin.post(f"{base}/training", json={**config, "hidden_layers": [999]}).status_code == 400
    assert admin.post(f"{base}/training", json={**config, "target": "inconnue"}).status_code == 400
    assert admin.post(f"{base}/training", json={**config, "dataset": "absent"}).status_code == 404

    # Visualisation du réseau.
    network = admin.get(f"{base}/training/{run_id}/network")
    assert network.status_code == 200, network.text
    snap = network.json()
    assert [layer["kind"] for layer in snap["layers"]] == ["input", "hidden", "output"]
    assert snap["layers"][0]["neurons"][0]["label"] == "x1"
    assert len(snap["connections"]) == 2 * 8 + 8 * 1
    assert all("weight" in c and "contribution" in c for c in snap["connections"])
    assert len(snap["outputs"]) == 1

    # Enregistrer le modèle depuis l'entraînement.
    saved = admin.post(f"{base}/models/from-run", json={"run_id": run_id, "name": "XOR Maison", "notes": "premier modèle"})
    assert saved.status_code == 200, saved.text
    model = saved.json()
    mid = model["id"]
    assert mid == "xor-maison.v1" and model["version_number"] == 1
    assert model["architecture"]["sizes"] == [2, 8, 1]
    assert model["params_count"] == 2 * 8 + 8 + 8 * 1 + 1
    assert model["size_bytes"] > 0 and model["metrics"]["test_accuracy"] >= 0.99
    assert model["notes"] == "premier modèle"

    # Deuxième entraînement puis deuxième version du même nom.
    started2 = admin.post(f"{base}/training", json={**config, "hidden_layers": [4], "epochs": 120})
    assert started2.status_code == 200, started2.text
    run2_id = started2.json()["id"]
    run2 = _wait_run(admin, nova, run2_id)
    assert run2["status"] == "completed"
    saved2 = admin.post(f"{base}/models/from-run", json={"run_id": run2_id, "name": "XOR Maison"})
    assert saved2.status_code == 200, saved2.text
    mid2 = saved2.json()["id"]
    assert mid2 == "xor-maison.v2"

    listing = admin.get(f"{base}/models").json()["models"]
    assert {mid, mid2} <= {m["id"] for m in listing}
    detail = admin.get(f"{base}/models/{mid}").json()
    assert detail["files"]["weights_present"] is True

    # Dupliquer, exporter, importer.
    dup = admin.post(f"{base}/models/{mid}/duplicate", json={"name": "XOR Copie"})
    assert dup.status_code == 200, dup.text
    dup_id = dup.json()["id"]
    exported = admin.get(f"{base}/models/{mid}/export")
    assert exported.status_code == 200
    with zipfile.ZipFile(io.BytesIO(exported.content)) as zf:
        assert {"model.json", "weights.npz"} <= set(zf.namelist())
    imported = admin.post(f"{base}/models/import", files={"file": ("xor-maison.novamodel", exported.content, "application/octet-stream")})
    assert imported.status_code == 200, imported.text
    imp_id = imported.json()["id"]
    assert imp_id.startswith("xor-maison.v") and imp_id not in (mid, mid2, dup_id)
    # Poids corrompus / mauvaise archive refusés.
    bad = io.BytesIO()
    with zipfile.ZipFile(bad, "w") as zf:
        zf.writestr("model.json", '{"format": "nova-ai-model"}')
        zf.writestr("weights.npz", b"pas un npz")
    assert admin.post(f"{base}/models/import", files={"file": ("bad.novamodel", bad.getvalue(), "application/octet-stream")}).status_code == 400
    assert admin.post(f"{base}/models/import", files={"file": ("bad.zip", b"texte", "application/octet-stream")}).status_code == 400

    # Comparer 2 modèles (et refus si un seul).
    compared = admin.post(f"{base}/models/compare", json={"ids": [mid, mid2]})
    assert compared.status_code == 200, compared.text
    comp = compared.json()
    assert len(comp["models"]) == 2 and comp["best_id"] in (mid, mid2)
    assert all(m["layer_stats"] for m in comp["models"])
    assert admin.post(f"{base}/models/compare", json={"ids": [mid]}).status_code == 422
    assert admin.post(f"{base}/models/compare", json={"ids": [mid, "absent.v1"]}).status_code == 404

    # Évaluer le modèle sur le dataset (toutes les lignes).
    evaluation = admin.post(f"{base}/models/{mid}/evaluate", json={"dataset_id": did, "split": "all"})
    assert evaluation.status_code == 200, evaluation.text
    ev = evaluation.json()
    assert ev["can_score"] is True and ev["metrics"]["accuracy"] >= 0.99, ev
    assert len(ev["preview"]) >= 4 and ev["preview"][0]["prediction"] in ("0", "1")
    assert admin.post(f"{base}/models/{mid}/evaluate", json={"dataset_id": "absent"}).status_code == 404

    # Réseau du modèle.
    model_network = admin.get(f"{base}/models/{mid}/network")
    assert model_network.status_code == 200
    assert len(model_network.json()["layers"]) == 3

    # Suppressions.
    for target in (mid, mid2, dup_id, imp_id):
        assert admin.delete(f"{base}/models/{target}").status_code == 200
    assert admin.get(f"{base}/models/{mid}").status_code == 404
    assert admin.delete(f"{base}/training/{run_id}").status_code == 200
    assert admin.delete(f"{base}/training/{run2_id}").status_code == 200
    admin.delete(f"{base}/datasets/{did}")


def test_ai_training_regression(nova, admin):
    base = f"/api/ai/projects/{nova}"
    points = "\n".join(["x,y"] + [f"{x / 2},{x + 1 + (0.1 if x % 3 == 0 else -0.05)}" for x in range(-10, 11)]) + "\n"
    did = _import_csv(admin, base, "points_test.csv", points)
    config = {
        "dataset": did,
        "target": "y",
        "features": ["x"],
        "task": "regression",
        "hidden_layers": [8],
        "activation": "tanh",
        "optimizer": "adam",
        "lr": 0.05,
        "epochs": 400,
        "batch_size": 8,
        "seed": 3,
        "normalize": True,
    }
    started = admin.post(f"{base}/training", json=config)
    assert started.status_code == 200, started.text
    run = _wait_run(admin, nova, started.json()["id"])
    assert run["status"] == "completed", run
    metrics = run["metrics"]
    assert metrics["test_mse"] is not None and metrics["test_mse"] < 0.05, metrics
    assert metrics["test_accuracy"] is None
    assert metrics["val_loss"] is not None
    assert run["output_activation"] == "linear"
    network = admin.get(f"{base}/training/{run['id']}/network").json()
    assert network["layers"][0]["neurons"][0]["label"] == "x"
    admin.post(f"{base}/training/{run['id']}/reset")
    time.sleep(0.2)
    runs = admin.get(f"{base}/training").json()["runs"]
    for item in runs:
        if item["project_id"] == nova and item["status"] in ("pending", "running", "paused"):
            admin.post(f"{base}/training/{item['id']}/stop")
    time.sleep(0.4)
    admin.delete(f"{base}/datasets/{did}")


def test_ai_training_pause_resume_stop_reset_and_limits(nova, admin):
    base = f"/api/ai/projects/{nova}"
    # Dataset synthétique plus gros pour un entraînement assez long à contrôler.
    import random

    rnd = random.Random(5)
    lines = ["a,b,c,d,y"]
    for _ in range(240):
        a, b, c, d = (rnd.uniform(-1, 1) for _ in range(4))
        lines.append(f"{a:.4f},{b:.4f},{c:.4f},{d:.4f},{1 if a + b - c * d > 0 else 0}")
    did = _import_csv(admin, base, "controle.csv", "\n".join(lines) + "\n")
    config = {
        "dataset": did,
        "target": "y",
        "features": ["a", "b", "c", "d"],
        "task": "classification",
        "hidden_layers": [48, 32],
        "activation": "relu",
        "optimizer": "adam",
        "lr": 0.01,
        "epochs": 4000,
        "batch_size": 8,
        "seed": 11,
        "normalize": True,
    }
    started = admin.post(f"{base}/training", json=config)
    assert started.status_code == 200, started.text
    run_id = started.json()["id"]
    try:
        # Attendre que l'entraînement tourne réellement.
        deadline = time.time() + 10
        status = ""
        while time.time() < deadline:
            status = admin.get(f"{base}/training/{run_id}").json()["status"]
            if status == "running":
                break
            time.sleep(0.05)
        assert status == "running", status

        # Limite de tâches simultanées (2) : entraînement + script = refus du 3e.
        second = admin.post(f"{base}/training", json={**config, "epochs": 50, "hidden_layers": [4]})
        assert second.status_code == 200, second.text
        second_id = second.json()["id"]
        third = admin.post(f"{base}/terminal/run", json={"command": "python -c \"print('bonjour')\""})
        assert third.status_code == 429, third.text

        # Pause → l'époque n'avance plus.
        paused = admin.post(f"{base}/training/{run_id}/pause")
        assert paused.status_code == 200, paused.text
        assert paused.json()["status"] == "paused"
        # La boucle termine l'époque en cours puis s'arrête : on attend 0,4 s avant de figer la référence.
        time.sleep(0.4)
        reference = admin.get(f"{base}/training/{run_id}").json()
        assert reference["status"] == "paused"
        epoch_paused = reference["epoch"]
        time.sleep(0.5)
        after_pause = admin.get(f"{base}/training/{run_id}").json()
        assert after_pause["status"] == "paused" and after_pause["epoch"] == epoch_paused
        assert admin.post(f"{base}/training/{run_id}/pause").status_code == 409

        # Reprise.
        resumed = admin.post(f"{base}/training/{run_id}/resume")
        assert resumed.status_code == 200 and resumed.json()["status"] == "running"
        deadline = time.time() + 10
        while time.time() < deadline:
            if admin.get(f"{base}/training/{run_id}").json()["epoch"] > epoch_paused:
                break
            time.sleep(0.05)
        assert admin.get(f"{base}/training/{run_id}").json()["epoch"] > epoch_paused

        # Arrêt.
        stopped = admin.post(f"{base}/training/{run_id}/stop")
        assert stopped.status_code == 200
        deadline = time.time() + 15
        final = {}
        while time.time() < deadline:
            final = admin.get(f"{base}/training/{run_id}").json()
            if final["status"] in ("stopped", "completed", "error"):
                break
            time.sleep(0.1)
        assert final["status"] in ("stopped", "completed"), final.get("status")
        assert final["epoch"] < 4000 or final["status"] == "completed"
        if final["status"] == "stopped":
            assert final["has_weights"] is True
            assert admin.post(f"{base}/training/{run_id}/pause").status_code == 409

        # Attendre la fin du second entraînement puis libérer la place.
        _wait_run(admin, nova, second_id)
        # Réinitialisation = nouvel entraînement avec la même configuration.
        short = admin.post(f"{base}/training", json={**config, "epochs": 30, "hidden_layers": [4]})
        short_id = short.json()["id"]
        _wait_run(admin, nova, short_id)
        reset = admin.post(f"{base}/training/{short_id}/reset")
        assert reset.status_code == 200, reset.text
        reset_id = reset.json()["id"]
        assert reset_id != short_id
        reset_done = _wait_run(admin, nova, reset_id)
        assert reset_done["status"] == "completed" and reset_done["total_epochs"] == 30
        # Suppression d'un entraînement terminé.
        assert admin.delete(f"{base}/training/{short_id}").status_code == 200
        assert admin.delete(f"{base}/training/{reset_id}").status_code == 200
        # Suppression d'un entraînement actif refusée : relancer un long puis supprimer.
        long2 = admin.post(f"{base}/training", json={**config, "epochs": 3000, "hidden_layers": [32, 32]})
        if long2.status_code == 200:
            long2_id = long2.json()["id"]
            delete_active = admin.delete(f"{base}/training/{long2_id}")
            assert delete_active.status_code == 409, delete_active.text
            admin.post(f"{base}/training/{long2_id}/stop")
            deadline = time.time() + 15
            while time.time() < deadline:
                st = admin.get(f"{base}/training/{long2_id}").json()["status"]
                if st in ("stopped", "completed", "error"):
                    break
                time.sleep(0.1)
    finally:
        for item in admin.get(f"{base}/training").json()["runs"]:
            if item["status"] in ("pending", "running", "paused"):
                admin.post(f"{base}/training/{item['id']}/stop")
        time.sleep(0.5)
        admin.delete(f"{base}/datasets/{did}")


# --------------------------------------------------------------------------- historique / Git
def test_ai_history_and_git(nova, admin):
    base = f"/api/ai/projects/{nova}"
    # Modifier un fichier puis committer.
    admin.put(f"{base}/files/content", json={"path": "docs/notes-essai.md", "content": "# Notes\n\nPremière version.\n"})
    status = admin.get(f"{base}/git/status")
    assert status.status_code == 200
    payload = status.json()
    if not payload.get("available"):
        pytest.skip("git n'est pas installé sur ce serveur")
    assert payload["initialized"] is True
    changes = [c["path"] for c in payload["changes"]]
    assert "docs/notes-essai.md" in changes

    commit = admin.post(f"{base}/git/commit", json={"message": "Ajout des notes d'essai"})
    assert commit.status_code == 200, commit.text
    assert commit.json()["subject"] == "Ajout des notes d'essai" and commit.json()["short"]
    assert admin.post(f"{base}/git/commit", json={"message": "Rien"}).status_code == 400
    assert admin.post(f"{base}/git/commit", json={"message": ""}).status_code == 400

    log = admin.get(f"{base}/git/log").json()["commits"]
    assert log and log[0]["subject"] == "Ajout des notes d'essai"
    assert admin.get(f"{base}/git/status").json()["clean"] is True
    diff = admin.get(f"{base}/git/diff").json()
    assert diff["available"] is True

    admin.put(f"{base}/files/content", json={"path": "docs/notes-essai.md", "content": "# Notes\n\nDeuxième version.\n"})
    diff = admin.get(f"{base}/git/diff").json()
    assert "Deuxième version" in diff["patch"]
    admin.post(f"{base}/git/commit", json={"message": "Deuxième version des notes"})
    log = admin.get(f"{base}/git/log").json()["commits"]
    assert len(log) >= 2

    history = admin.get(f"{base}/history").json()
    assert {"revisions", "events", "runs", "models", "git"} <= set(history)
    assert any(e["type"] == "git.commit" for e in history["events"])
    assert any(r["path"] == "docs/notes-essai.md" for r in history["revisions"])
    # Nettoyage : supprimer le fichier de test et committer.
    admin.delete(f"{base}/files", params={"path": "docs/notes-essai.md"})
    admin.post(f"{base}/git/commit", json={"message": "Nettoyage des notes d'essai"})


# --------------------------------------------------------------------------- assistant
def test_ai_assistant(nova, admin):
    base = f"/api/ai/projects/{nova}"
    # Explication d'une erreur.
    error_text = 'Traceback (most recent call last):\n  File "train.py", line 12, in <module>\n    y = int("abc")\nValueError: invalid literal for int() with base 10: \'abc\''
    r = admin.post(f"{base}/assistant", json={"mode": "explain_error", "error": error_text}).json()
    assert r["mode"] == "explain_error" and r["applied"] is False
    assert r["error"]["type"] == "ValueError" and r["error"]["line"] == 12
    assert "ValueError" in r["answer"] and r["suggestions"]
    r2 = admin.post(f"{base}/assistant", json={"mode": "explain_error", "error": "ModuleNotFoundError: No module named 'matplotlib'"}).json()
    assert "pip install" in r2["answer"].lower()

    # Explication de formule.
    r = admin.post(f"{base}/assistant", json={"mode": "explain_formula", "question": "Explique la rétropropagation et le gradient"}).json()
    assert "rétropropagation" in r["answer"].lower() and r["applied"] is False
    r = admin.post(f"{base}/assistant", json={"mode": "explain_formula", "question": "sigmoide derivee"}).json()
    assert "σ" in r["answer"]
    r = admin.post(f"{base}/assistant", json={"mode": "explain_formula", "question": "blabla inconnu xyz"}).json()
    assert r["suggestions"]

    # Analyse d'un script fourni, avec un fichier réel via path.
    code = "import os\n\ndef f(x, y=[]):\n    try:\n        return eval(x)\n    except:\n        pass\n"
    r = admin.post(f"{base}/assistant", json={"mode": "analyze", "code": code}).json()
    analysis = r["analysis"]
    assert analysis["syntax_ok"] is True
    assert analysis["functions"][0]["name"] == "f" and analysis["functions"][0]["args"] == ["x", "y"]
    messages = " ".join(i["message"] for i in analysis["issues"])
    assert "except" in messages and "eval" in messages and "inutilisé" in messages
    assert r["applied"] is False and r["suggestions"]

    # Explication d'une fonction du script réel du projet (sans fournir le code).
    r = admin.post(f"{base}/assistant", json={"mode": "explain_function", "path": "neuron.py", "function_name": "train_step"}).json()
    assert "train_step" in r["answer"] and "learning_rate" in r["answer"]
    assert admin.post(f"{base}/assistant", json={"mode": "explain_function", "path": "neuron.py", "function_name": "absente"}).status_code == 200

    # L'assistant ne modifie jamais le code.
    before = admin.get(f"{base}/files/content", params={"path": "neuron.py"}).json()["content"]
    improved = admin.post(f"{base}/assistant", json={"mode": "improve", "path": "neuron.py"}).json()
    after = admin.get(f"{base}/files/content", params={"path": "neuron.py"}).json()["content"]
    assert before == after
    assert improved["mode"] == "improve" and improved["applied"] is False
    assert improved["suggestions"] and improved["analysis"]["filename"] == "neuron.py"
    assert "Pistes d'amélioration" in improved["answer"]

    # Script invalide → erreur de syntaxe signalée, pas de crash.
    r = admin.post(f"{base}/assistant", json={"mode": "analyze", "code": "def x(:\n pass"}).json()
    assert r["analysis"]["syntax_ok"] is False and r["analysis"]["syntax_error"]["line"] == 1

    # Chemin secret refusé pour l'assistant.
    assert admin.post(f"{base}/assistant", json={"mode": "analyze", "path": "../nova.db"}).status_code in (400, 404)


# --------------------------------------------------------------------------- ressources
def test_ai_resources(nova, admin):
    r = admin.get("/api/ai/resources")
    assert r.status_code == 200
    data = r.json()
    assert 0 <= data["cpu"]["percent"] <= 100
    assert data["cpu"]["cores_logical"] >= 1
    assert data["memory"]["total"] > 0 and 0 <= data["memory"]["percent"] <= 100
    assert data["gpu"]["available"] in (True, False) and isinstance(data["gpu"]["devices"], list)
    if not data["gpu"]["available"]:
        assert data["gpu"]["reason"]
    assert data["storage"]["disk"]["total"] > 0
    assert data["storage"]["ai_used_bytes"] > 0
    assert data["limits"]["max_concurrent_jobs"] == 2
    assert data["limits"]["max_memory_mb"] == 1024
    assert "active_total" in data["tasks"]
    assert data["recommendations"]
