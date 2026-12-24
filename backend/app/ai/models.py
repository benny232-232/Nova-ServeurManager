"""Bibliothèque de modèles NOVA AI Studio : enregistrement, import/export, comparaison, évaluation."""
from __future__ import annotations

import io
import json
import re
import shutil
import stat
import zipfile
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

import numpy as np

from app.ai import nn
from app.ai.datasets import compute_split_indices, load_dataset
from app.ai.errors import AIError
from app.ai.paths import atomic_write_bytes, compact_ts, project_dir, read_json, slugify, utcnow_iso, write_json
from app.ai.projects import append_event
from app.ai.training import training_manager
from app.core.config import get_settings

MODEL_FORMAT = "nova-ai-model"
MODEL_ID_RE = re.compile(r"^[a-z0-9][a-z0-9._-]{1,96}$")
MAX_IMPORT_BYTES = 60 * 1024 * 1024


def _models_dir(project_id: str) -> Path:
    directory = project_dir(project_id) / "models"
    directory.mkdir(exist_ok=True)
    return directory


def _model_paths(project_id: str, model_id: str) -> tuple[Path, Path]:
    if not MODEL_ID_RE.match(model_id or ""):
        raise AIError("Identifiant de modèle invalide.", 400)
    base = _models_dir(project_id)
    return base / f"{model_id}.json", base / f"{model_id}.npz"


def _architecture_label(record: dict[str, Any]) -> str:
    arch = record.get("architecture", {})
    sizes = arch.get("sizes") or []
    chain = " → ".join(str(s) for s in sizes)
    return f"MLP {chain} ({arch.get('activation', 'relu')} → {arch.get('output_activation', 'linear')})"


def _summarize(record: dict[str, Any], weights_path: Path) -> dict[str, Any]:
    metrics = record.get("metrics", {})
    summary_metrics = {
        key: metrics.get(key)
        for key in ("test_loss", "test_accuracy", "val_loss", "val_accuracy", "test_mse", "test_mae", "test_r2", "epochs_completed", "duration_seconds")
        if key in metrics
    }
    return {
        "id": record.get("id"),
        "name": record.get("name"),
        "version_number": record.get("version_number", 1),
        "version": f"v{record.get('version_number', 1)}",
        "created_at": record.get("created_at"),
        "created_by": record.get("created_by"),
        "task": record.get("task"),
        "target": record.get("target"),
        "architecture": record.get("architecture", {}),
        "architecture_label": _architecture_label(record),
        "params_count": record.get("params_count", 0),
        "size_bytes": weights_path.stat().st_size if weights_path.is_file() else 0,
        "metrics": summary_metrics,
        "notes": record.get("notes", ""),
        "source_run_id": record.get("source_run_id"),
        "features": record.get("features", []),
    }


def list_models(project_id: str) -> list[dict[str, Any]]:
    base = _models_dir(project_id)
    items: list[dict[str, Any]] = []
    for path in base.glob("*.json"):
        record = read_json(path)
        if not isinstance(record, dict) or record.get("format") != MODEL_FORMAT:
            continue
        _, weights_path = _model_paths(project_id, str(record.get("id") or path.stem))
        items.append(_summarize(record, weights_path))
    items.sort(key=lambda m: str(m.get("created_at") or ""), reverse=True)
    return items


def load_model_record(project_id: str, model_id: str) -> dict[str, Any]:
    json_path, _ = _model_paths(project_id, model_id)
    if not json_path.is_file():
        raise AIError("Modèle introuvable.", 404)
    record = read_json(json_path)
    if not isinstance(record, dict) or record.get("format") != MODEL_FORMAT:
        raise AIError("Modèle illisible ou corrompu.", 500)
    return record


def get_model(project_id: str, model_id: str) -> dict[str, Any]:
    record = load_model_record(project_id, model_id)
    json_path, weights_path = _model_paths(project_id, model_id)
    data = dict(record)
    data.update(_summarize(record, weights_path))
    data["files"] = {"config": json_path.name, "weights": weights_path.name, "weights_present": weights_path.is_file()}
    data["layer_stats"] = _weights_stats(weights_path) if weights_path.is_file() else []
    return data


def _clean_model_name(name: str) -> str:
    clean = (name or "").strip()
    if not clean:
        raise AIError("Le nom du modèle est requis.", 400)
    if len(clean) > 60:
        raise AIError("Le nom du modèle ne doit pas dépasser 60 caractères.", 400)
    if any(ch in clean for ch in "/\\\x00<>"):
        raise AIError("Le nom du modèle contient des caractères interdits.", 400)
    return clean


def _next_identity(project_id: str, name: str, *, version: int | None = None) -> tuple[str, int, str]:
    """Retourne (id, version_number, slug) sans collision de fichiers."""
    slug = slugify(name, fallback="modele", max_len=32)
    base = _models_dir(project_id)
    existing_versions: list[int] = []
    for path in base.glob(f"{slug}.v*.json"):
        match = re.match(rf"^{re.escape(slug)}\.v(\d+)\.json$", path.name)
        if match:
            existing_versions.append(int(match.group(1)))
    next_version = (max(existing_versions) + 1) if existing_versions else 1
    if version is not None and version > next_version:
        # Une importation garde son numéro de version si la place est libre.
        candidate = f"{slug}.v{version}"
        if not (base / f"{candidate}.json").exists():
            next_version = version
    model_id = f"{slug}.v{next_version}"
    suffix = 2
    while (base / f"{model_id}.json").exists():
        model_id = f"{slug}-{suffix}.v{next_version}"
        suffix += 1
    return model_id, next_version, slug


def _record_from_run(project_id: str, run: dict[str, Any], name: str, notes: str, created_by: str | None) -> dict[str, Any]:
    config = run.get("config", {})
    sizes = run.get("sizes") or []
    if not sizes or len(sizes) < 2:
        raise AIError("L'entraînement ne contient pas d'architecture exploitable.", 400)
    norm = run.get("normalization") or {}
    now = utcnow_iso()
    return {
        "format": MODEL_FORMAT,
        "format_version": 1,
        "id": "",
        "name": name,
        "version_number": 1,
        "slug": "",
        "project_id": project_id,
        "created_at": now,
        "created_by": created_by,
        "notes": (notes or "").strip()[:500],
        "task": run.get("task", config.get("task", "classification")),
        "target": config.get("target"),
        "features": run.get("features", config.get("features", [])),
        "classes": run.get("classes"),
        "architecture": {
            "type": "mlp",
            "sizes": sizes,
            "input_size": sizes[0],
            "hidden_layers": sizes[1:-1],
            "output_size": sizes[-1],
            "activation": run.get("hidden_activation", config.get("activation", "relu")),
            "output_activation": run.get("output_activation", "linear"),
        },
        "normalization": {
            "enabled": bool(config.get("normalize", True)),
            "mean": norm.get("mean", []),
            "std": norm.get("std", []),
        },
        "training": {
            "lr": config.get("lr"),
            "epochs": config.get("epochs"),
            "batch_size": config.get("batch_size"),
            "optimizer": config.get("optimizer"),
            "seed": config.get("seed"),
            "hidden_layers": config.get("hidden_layers"),
        },
        "metrics": run.get("metrics", {}),
        "params_count": nn.parameter_count(sizes),
        "sample_input": run.get("sample_input"),
        "sample_target": run.get("sample_target"),
        "source_run_id": run.get("id"),
        "weights_file": "",
    }


def save_model_from_run(project_id: str, run_id: str, *, name: str | None = None, notes: str = "", created_by: str | None = None) -> dict[str, Any]:
    run = training_manager.get_run_meta(project_id, run_id)
    weights_src = project_dir(project_id) / "results" / "runs" / f"{run_id}.npz"
    if not weights_src.is_file():
        raise AIError("Les poids de cet entraînement ne sont pas encore disponibles (entraînement en cours ou échoué).", 409)
    clean_name = _clean_model_name(name or f"{run.get('dataset_name') or 'modele'}-{run.get('task', 'mlp')}")
    record = _record_from_run(project_id, run, clean_name, notes, created_by)
    model_id, version_number, slug = _next_identity(project_id, clean_name)
    record["id"] = model_id
    record["version_number"] = version_number
    record["slug"] = slug
    record["weights_file"] = f"{model_id}.npz"
    json_path, weights_path = _model_paths(project_id, model_id)
    shutil.copyfile(weights_src, weights_path)
    write_json(json_path, record)
    record["size_bytes"] = weights_path.stat().st_size
    append_event(project_id, "model.saved", f"Modèle enregistré : {clean_name} v{version_number}", detail=f"{nn.parameter_count(record['architecture']['sizes'])} paramètres", username=created_by, data={"model_id": model_id, "run_id": run_id})
    return get_model(project_id, model_id)


def duplicate_model(project_id: str, model_id: str, *, name: str | None = None, created_by: str | None = None) -> dict[str, Any]:
    record = load_model_record(project_id, model_id)
    _, weights_src = _model_paths(project_id, model_id)
    if not weights_src.is_file():
        raise AIError("Les poids de ce modèle sont introuvables.", 404)
    clean_name = _clean_model_name(name or f"Copie de {record.get('name', model_id)}"[:60])
    new_record = dict(record)
    new_id, version_number, slug = _next_identity(project_id, clean_name)
    new_record.update(
        {
            "id": new_id,
            "name": clean_name,
            "version_number": version_number,
            "slug": slug,
            "created_at": utcnow_iso(),
            "created_by": created_by,
            "weights_file": f"{new_id}.npz",
            "duplicated_from": model_id,
        }
    )
    json_path, weights_path = _model_paths(project_id, new_id)
    shutil.copyfile(weights_src, weights_path)
    write_json(json_path, new_record)
    append_event(project_id, "model.duplicated", f"Modèle dupliqué : {clean_name} v{version_number}", detail=f"depuis {record.get('name')} v{record.get('version_number')}", username=created_by, data={"model_id": new_id})
    return get_model(project_id, new_id)


def delete_model(project_id: str, model_id: str, *, created_by: str | None = None) -> None:
    json_path, weights_path = _model_paths(project_id, model_id)
    if not json_path.is_file():
        raise AIError("Modèle introuvable.", 404)
    json_path.unlink()
    if weights_path.is_file():
        weights_path.unlink()
    append_event(project_id, "model.deleted", f"Modèle supprimé : {model_id}", username=created_by)


# --------------------------------------------------------------------------- export / import
def export_model(project_id: str, model_id: str) -> tuple[bytes, str]:
    record = load_model_record(project_id, model_id)
    _, weights_path = _model_paths(project_id, model_id)
    if not weights_path.is_file():
        raise AIError("Poids du modèle introuvables.", 404)
    exported = dict(record)
    exported["weights_file"] = "weights.npz"
    exported["exported_at"] = utcnow_iso()
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as zf:
        zf.writestr("model.json", json.dumps(exported, ensure_ascii=False, indent=2, default=str))
        zf.write(weights_path, "weights.npz")
    filename = f"{record.get('slug', 'modele')}-v{record.get('version_number', 1)}.novamodel"
    return buffer.getvalue(), filename


def _validate_weights(record: dict[str, Any], weights_bytes: bytes) -> None:
    sizes = record.get("architecture", {}).get("sizes")
    if not isinstance(sizes, list) or len(sizes) < 2 or not all(isinstance(s, int) and 0 < s <= 100_000 for s in sizes):
        raise AIError("Architecture du modèle invalide.", 400)
    try:
        with np.load(io.BytesIO(weights_bytes), allow_pickle=False) as data:
            for index in range(len(sizes) - 1):
                w_key, b_key = f"W{index}", f"b{index}"
                if w_key not in data or b_key not in data:
                    raise AIError("Poids du modèle incomplets.", 400)
                w = data[w_key]
                b = data[b_key]
                if w.shape != (sizes[index], sizes[index + 1]) or b.shape != (sizes[index + 1],):
                    raise AIError("Dimensions des poids incompatibles avec l'architecture.", 400)
            if f"W{len(sizes) - 1}" in data:
                raise AIError("Le fichier de poids contient des couches en trop.", 400)
    except AIError:
        raise
    except Exception as exc:  # noqa: BLE001
        raise AIError(f"Fichier de poids invalide : {exc}", 400) from exc


def import_model(project_id: str, data: bytes, filename: str, *, created_by: str | None = None) -> dict[str, Any]:
    if not data:
        raise AIError("Fichier vide.", 400)
    if len(data) > MAX_IMPORT_BYTES:
        raise AIError("Fichier trop volumineux (60 Mio maximum).", 413)
    try:
        zf = zipfile.ZipFile(io.BytesIO(data))
    except zipfile.BadZipFile as exc:
        raise AIError("Format invalide : fichier .novamodel (archive ZIP contenant model.json et weights.npz) attendu.", 400) from exc
    with zf:
        names = zf.namelist()
        if len(names) > 20:
            raise AIError("Archive de modèle invalide.", 400)
        total = 0
        for info in zf.infolist():
            if info.filename.startswith("/") or ".." in info.filename.split("/") or "\\" in info.filename:
                raise AIError("Archive de modèle invalide : chemin interdit.", 400)
            mode = (info.external_attr >> 16) & 0xFFFF
            if stat.S_ISLNK(mode):
                raise AIError("Archive de modèle invalide : lien symbolique.", 400)
            total += info.file_size
            if total > MAX_IMPORT_BYTES:
                raise AIError("Archive de modèle trop volumineuse.", 413)
        try:
            record = json.loads(zf.read("model.json").decode("utf-8"))
            weights_bytes = zf.read("weights.npz")
        except (KeyError, ValueError, UnicodeDecodeError) as exc:
            raise AIError("Archive de modèle invalide : model.json et weights.npz sont requis.", 400) from exc
    if not isinstance(record, dict) or record.get("format") != MODEL_FORMAT:
        raise AIError("Ce fichier n'est pas un modèle NOVA AI Studio.", 400)
    arch = record.get("architecture") or {}
    if arch.get("type") != "mlp" or arch.get("activation") not in nn.HIDDEN_ACTIVATIONS or arch.get("output_activation") not in nn.OUTPUT_ACTIVATIONS:
        raise AIError("Architecture du modèle non prise en charge.", 400)
    if record.get("task") not in nn.TASKS:
        raise AIError("Tâche du modèle invalide.", 400)
    _validate_weights(record, weights_bytes)
    raw_name = str(record.get("name") or Path(filename).stem or "Modèle importé")
    clean_name = _clean_model_name(raw_name[:60])
    try:
        imported_version = int(record.get("version_number") or 1)
    except (TypeError, ValueError):
        imported_version = 1
    model_id, version_number, slug = _next_identity(project_id, clean_name, version=imported_version if imported_version > 0 else None)
    sizes = arch["sizes"]
    new_record = dict(record)
    new_record.update(
        {
            "id": model_id,
            "name": clean_name,
            "version_number": version_number,
            "slug": slug,
            "project_id": project_id,
            "created_at": utcnow_iso(),
            "created_by": created_by,
            "weights_file": f"{model_id}.npz",
            "params_count": nn.parameter_count(sizes),
            "imported_from": Path(filename).name[:120],
        }
    )
    new_record.pop("exported_at", None)
    json_path, weights_path = _model_paths(project_id, model_id)
    atomic_write_bytes(weights_path, weights_bytes)
    write_json(json_path, new_record)
    append_event(project_id, "model.imported", f"Modèle importé : {clean_name} v{version_number}", detail=Path(filename).name[:120], username=created_by, data={"model_id": model_id})
    return get_model(project_id, model_id)


# --------------------------------------------------------------------------- comparaison / évaluation / réseau
def _weights_stats(weights_path: Path) -> list[dict[str, Any]]:
    stats: list[dict[str, Any]] = []
    try:
        with np.load(weights_path, allow_pickle=False) as data:
            index = 0
            while f"W{index}" in data:
                W = np.asarray(data[f"W{index}"], dtype=np.float64)
                b = np.asarray(data[f"b{index}"], dtype=np.float64)
                stats.append(
                    {
                        "layer": index + 1,
                        "shape": list(W.shape),
                        "weight_min": round(float(W.min()), 5),
                        "weight_max": round(float(W.max()), 5),
                        "weight_mean": round(float(W.mean()), 5),
                        "weight_std": round(float(W.std()), 5),
                        "weight_l2": round(float(np.sqrt(np.sum(W**2))), 5),
                        "bias_mean": round(float(b.mean()), 5),
                        "bias_max_abs": round(float(np.max(np.abs(b))), 5),
                    }
                )
                index += 1
    except (OSError, ValueError):
        pass
    return stats


def compare_models(project_id: str, model_ids: list[str]) -> dict[str, Any]:
    if not isinstance(model_ids, list) or len(model_ids) < 2 or len(model_ids) > 4:
        raise AIError("Sélectionnez 2 à 4 modèles à comparer.", 400)
    unique_ids = list(dict.fromkeys(model_ids))
    if len(unique_ids) < 2:
        raise AIError("Sélectionnez au moins deux modèles différents.", 400)
    models: list[dict[str, Any]] = []
    for model_id in unique_ids:
        detail = get_model(project_id, model_id)
        _, weights_path = _model_paths(project_id, model_id)
        detail["layer_stats"] = _weights_stats(weights_path)
        models.append(detail)
    # Classement : par exactitude (classification) ou R² (régression), valeurs manquantes en dernier.
    def rank(model: dict[str, Any]) -> tuple[int, float]:
        metrics = model.get("metrics", {})
        if model.get("task") == "classification":
            value = metrics.get("test_accuracy")
        else:
            value = metrics.get("test_r2")
            if value is None and metrics.get("test_mse") is not None:
                value = -float(metrics["test_mse"])
        if value is None:
            return (1, 0.0)
        return (0, -float(value))

    ranked = sorted(models, key=rank)
    return {"models": models, "best_id": ranked[0]["id"] if ranked else None}


def _confidence_from_output(output: np.ndarray, task: str, output_activation: str) -> float | None:
    if task != "classification":
        return None
    if output_activation == "softmax":
        return float(np.max(output))
    prob = float(output.reshape(-1)[0])
    return max(prob, 1.0 - prob)


def _prediction_label(output: np.ndarray, task: str, output_activation: str, classes: list[str] | None) -> str:
    if task == "regression":
        return f"{float(output.reshape(-1)[0]):.6g}"
    if output_activation == "softmax" and classes:
        return classes[int(np.argmax(output))]
    prob = float(output.reshape(-1)[0])
    if classes and len(classes) >= 2:
        return classes[1] if prob >= 0.5 else classes[0]
    return "1" if prob >= 0.5 else "0"


def evaluate_model(project_id: str, model_id: str, dataset_id: str, *, split: str = "test") -> dict[str, Any]:
    record = load_model_record(project_id, model_id)
    _, weights_path = _model_paths(project_id, model_id)
    if not weights_path.is_file():
        raise AIError("Poids du modèle introuvables.", 404)
    try:
        params = nn.load_npz(weights_path)
    except ValueError as exc:
        raise AIError("Poids du modèle illisibles.", 500) from exc
    dataset = load_dataset(project_id, dataset_id)
    arch = record["architecture"]
    features: list[str] = record.get("features", [])
    target = record.get("target")
    normalized_cols = {c["name"]: i for i, c in enumerate(dataset["columns"])}
    missing = [f for f in features if f not in normalized_cols]
    if missing:
        raise AIError(f"Le dataset ne contient pas les variables d'entrée du modèle : {', '.join(missing)}.", 400)
    task = record.get("task", "classification")
    classes = record.get("classes")
    norm = record.get("normalization") or {}
    mean = np.asarray(norm.get("mean") or [0.0] * len(features), dtype=np.float64).reshape(1, -1)
    std = np.asarray(norm.get("std") or [1.0] * len(features), dtype=np.float64).reshape(1, -1)
    mean = mean[:, : len(features)]
    std = std[:, : len(features)]
    if mean.shape[1] != len(features) or std.shape[1] != len(features):
        raise AIError("Statistiques de normalisation du modèle incomplètes.", 400)
    std = np.where(std < 1e-8, 1.0, std)
    target_idx = normalized_cols.get(target) if target else None
    rows = dataset["rows"]
    if split in ("train", "val", "test"):
        indices = compute_split_indices(len(rows), dataset.get("split") or {"train": 0.7, "val": 0.15, "test": 0.15, "seed": 42})[split]
    else:
        indices = list(range(len(rows)))
    if not indices:
        raise AIError("Aucune ligne dans la partie sélectionnée du dataset.", 400)
    f_idx = [normalized_cols[name] for name in features]
    usable_indices: list[int] = []
    x_rows: list[list[float]] = []
    expected_raw: list[Any] = []
    for idx in indices:
        row = rows[idx]
        values: list[float] = []
        ok = True
        for ci in f_idx:
            val = row[ci] if ci < len(row) else None
            if val is None or isinstance(val, bool):
                ok = False
                break
            try:
                num = float(val)
            except (TypeError, ValueError):
                ok = False
                break
            if not np.isfinite(num):
                ok = False
                break
            values.append(num)
        if not ok:
            continue
        usable_indices.append(idx)
        x_rows.append(values)
        expected_raw.append(row[target_idx] if target_idx is not None and target_idx < len(row) else None)
    if not x_rows:
        raise AIError("Aucune ligne exploitable dans ce dataset pour les variables d'entrée du modèle.", 400)
    X = (np.asarray(x_rows, dtype=np.float64) - mean) / std
    activations, _ = nn.forward(params, X, arch["activation"], arch["output_activation"])
    outputs = activations[-1]
    predictions: list[str] = []
    confidences: list[float | None] = []
    expected_labels: list[str | None] = []
    for i in range(len(x_rows)):
        predictions.append(_prediction_label(outputs[i], task, arch["output_activation"], classes))
        confidences.append(_confidence_from_output(outputs[i].reshape(1, -1), task, arch["output_activation"]))
        exp = expected_raw[i]
        if exp is None or (isinstance(exp, str) and exp.strip() == ""):
            expected_labels.append(None)
        elif task == "classification":
            if isinstance(exp, float) and exp.is_integer():
                expected_labels.append(str(int(exp)))
            else:
                expected_labels.append(str(exp))
        else:
            try:
                expected_labels.append(f"{float(exp):.6g}")
            except (TypeError, ValueError):
                expected_labels.append(None)

    metrics: dict[str, Any] = {"rows_evaluated": len(x_rows), "split": split}
    can_score = all(e is not None for e in expected_labels) and target_idx is not None
    if can_score and task == "classification":
        correct = sum(1 for p, e in zip(predictions, expected_labels) if p == e)
        metrics["accuracy"] = round(correct / len(predictions), 6)
        if output_activation_supported := arch["output_activation"] in ("sigmoid", "softmax"):
            _ = output_activation_supported
            if arch["output_activation"] == "softmax" and classes and len(classes) == arch["output_size"]:
                label_to_index = {label: i for i, label in enumerate(classes)}
                valid = [(i, label_to_index[e]) for i, e in enumerate(expected_labels) if e in label_to_index]
                if valid:
                    Y = np.zeros((len(x_rows), len(classes)), dtype=np.float64)
                    for i, ci in valid:
                        Y[i, ci] = 1.0
                    metrics["loss"] = round(nn.compute_loss(outputs, Y, "classification", arch["output_activation"]), 6)
            elif arch["output_activation"] == "sigmoid" and classes and len(classes) == 2:
                label_to_bin = {classes[0]: 0.0, classes[1]: 1.0}
                valid = [label_to_bin[e] for e in expected_labels if e in label_to_bin]
                if len(valid) == len(predictions):
                    Y = np.asarray(valid, dtype=np.float64).reshape(-1, 1)
                    metrics["loss"] = round(nn.compute_loss(outputs, Y, "classification", arch["output_activation"]), 6)
    elif can_score and task == "regression":
        try:
            expected_values = np.asarray([float(e) for e in expected_labels], dtype=np.float64).reshape(-1, 1)
            diff = outputs - expected_values
            metrics["mse"] = round(float(np.mean(diff**2)), 6)
            metrics["mae"] = round(float(np.mean(np.abs(diff))), 6)
            denom = float(np.sum((expected_values - np.mean(expected_values)) ** 2))
            metrics["r2"] = round(float(1.0 - np.sum(diff**2) / denom), 6) if denom > 1e-12 else None
        except (TypeError, ValueError):
            can_score = False
    preview = []
    for i in range(min(25, len(x_rows))):
        preview.append(
            {
                "index": usable_indices[i],
                "inputs": {features[j]: x_rows[i][j] for j in range(len(features))},
                "prediction": predictions[i],
                "confidence": round(confidences[i], 6) if confidences[i] is not None else None,
                "expected": expected_labels[i],
                "correct": (predictions[i] == expected_labels[i]) if (task == "classification" and expected_labels[i] is not None) else None,
            }
        )
    return {
        "model_id": model_id,
        "model_name": record.get("name"),
        "dataset_id": dataset_id,
        "dataset_name": dataset.get("name"),
        "task": task,
        "split": split,
        "rows_total": len(indices),
        "rows_skipped": len(indices) - len(x_rows),
        "can_score": bool(can_score),
        "metrics": metrics,
        "preview": preview,
        "note": None if can_score else "La colonne cible du dataset est absente ou ne correspond pas aux classes du modèle : seules les prédictions sont affichées.",
    }


def model_network(project_id: str, model_id: str) -> dict[str, Any]:
    record = load_model_record(project_id, model_id)
    _, weights_path = _model_paths(project_id, model_id)
    try:
        params = nn.load_npz(weights_path)
    except FileNotFoundError as exc:
        raise AIError("Poids du modèle introuvables.", 404) from exc
    arch = record["architecture"]
    sample = record.get("sample_input")
    if not isinstance(sample, list) or len(sample) != arch.get("input_size"):
        sample = [0.0] * int(arch.get("input_size", 1))
    snapshot = nn.network_snapshot(
        params,
        np.asarray(sample, dtype=np.float64),
        hidden_activation=arch.get("activation", "relu"),
        output_activation=arch.get("output_activation", "linear"),
        feature_names=record.get("features", []),
        labels=record.get("classes"),
    )
    return {
        "model_id": model_id,
        "epoch": record.get("metrics", {}).get("epochs_completed"),
        "status": "model",
        "task": record.get("task"),
        "sizes": arch.get("sizes", []),
        "target": record.get("sample_target"),
        "sample_is_normalized": True,
        **snapshot,
    }


__all__ = [
    "compare_models",
    "delete_model",
    "duplicate_model",
    "evaluate_model",
    "export_model",
    "get_model",
    "import_model",
    "list_models",
    "load_model_record",
    "model_network",
    "save_model_from_run",
]
