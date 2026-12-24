"""Entraînement des modèles en arrière-plan : pause, reprise, arrêt, persistance, diffusion."""
from __future__ import annotations

import asyncio
import os
import threading
import time
import uuid
from pathlib import Path
from typing import Any

import numpy as np

from app.ai import nn
from app.ai.datasets import compute_split_indices, load_dataset
from app.ai.errors import AIError
from app.ai.paths import compact_ts, project_dir, read_json, utcnow_iso, write_json
from app.ai.projects import append_event, list_projects
from app.core.config import get_settings

ACTIVE_STATUSES = {"pending", "running", "paused", "stopping"}


def _runs_dir(project_id: str) -> Path:
    directory = project_dir(project_id) / "results" / "runs"
    directory.mkdir(parents=True, exist_ok=True)
    return directory


def _label_str(value: Any) -> str:
    if isinstance(value, float) and value.is_integer():
        return str(int(value))
    return str(value)


def _to_float_safe(value: Any) -> float | None:
    if value is None or isinstance(value, bool):
        return None
    try:
        number = float(value)
    except (TypeError, ValueError):
        return None
    if not np.isfinite(number):
        return None
    return number


def validate_training_config(project_id: str, raw: Any) -> tuple[dict[str, Any], dict[str, Any]]:
    """Valide la configuration et charge le dataset. Retourne (config_normalisée, dataset)."""
    settings = get_settings()
    if not isinstance(raw, dict):
        raise AIError("Configuration d'entraînement invalide.", 400)

    def _number(name: str, default: float, low: float, high: float) -> float:
        value = raw.get(name, default)
        if isinstance(value, bool) or not isinstance(value, (int, float)):
            raise AIError(f"Paramètre « {name} » invalide.", 400)
        number = float(value)
        if not np.isfinite(number) or number < low or number > high:
            raise AIError(f"Paramètre « {name} » hors limites ({low} à {high}).", 400)
        return number

    def _integer(name: str, default: int, low: int, high: int) -> int:
        value = raw.get(name, default)
        if isinstance(value, bool) or not isinstance(value, int):
            raise AIError(f"Paramètre « {name} » invalide (entier attendu).", 400)
        if value < low or value > high:
            raise AIError(f"Paramètre « {name} » hors limites ({low} à {high}).", 400)
        return value

    dataset_id = str(raw.get("dataset") or "").strip()
    if not dataset_id:
        raise AIError("Sélectionnez un dataset.", 400)
    dataset = load_dataset(project_id, dataset_id)
    columns = dataset["columns"]
    col_names = [c["name"] for c in columns]
    col_types = {c["name"]: c["type"] for c in columns}
    target = str(raw.get("target") or "").strip()
    if not target:
        raise AIError("Sélectionnez la colonne cible (ce que le modèle doit apprendre à prédire).", 400)
    if target not in col_names:
        raise AIError("La colonne cible n'existe pas dans ce dataset.", 400)
    task = str(raw.get("task") or "classification")
    if task not in nn.TASKS:
        raise AIError("Tâche invalide : classification ou regression.", 400)
    if task == "regression" and col_types[target] != "number":
        raise AIError("La régression exige une colonne cible numérique.", 400)
    features_raw = raw.get("features")
    if features_raw is None or features_raw == []:
        features = [name for name in col_names if name != target and col_types[name] == "number"]
    else:
        if not isinstance(features_raw, list) or not all(isinstance(f, str) for f in features_raw):
            raise AIError("Liste de variables d'entrée invalide.", 400)
        features = list(dict.fromkeys(features_raw))
        for name in features:
            if name not in col_names:
                raise AIError(f"Variable d'entrée inconnue : {name}.", 400)
            if name == target:
                raise AIError("La colonne cible ne peut pas être une variable d'entrée.", 400)
            if col_types[name] != "number":
                raise AIError(f"La variable d'entrée « {name} » doit être numérique (colonne texte : encodez-la d'abord).", 400)
    if not features:
        raise AIError("Aucune variable d'entrée numérique. Le dataset doit contenir au moins une colonne numérique.", 400)
    if len(features) > 100:
        raise AIError("Trop de variables d'entrée (100 maximum).", 400)

    hidden_raw = raw.get("hidden_layers", [8])
    if not isinstance(hidden_raw, list) or len(hidden_raw) > 4:
        raise AIError("Couches cachées invalides (0 à 4 couches, ex. [8] ou [16, 8]).", 400)
    hidden_layers: list[int] = []
    for item in hidden_raw:
        if isinstance(item, bool) or not isinstance(item, int) or not (1 <= item <= 128):
            raise AIError("Chaque couche cachée doit contenir entre 1 et 128 neurones.", 400)
        hidden_layers.append(item)

    activation = str(raw.get("activation") or "relu")
    if activation not in nn.HIDDEN_ACTIVATIONS:
        raise AIError("Activation invalide (relu, tanh ou sigmoid).", 400)
    optimizer = str(raw.get("optimizer") or "adam")
    if optimizer not in nn.OPTIMIZERS:
        raise AIError("Optimiseur invalide (adam ou sgd).", 400)
    lr = _number("lr", 0.01, 1e-5, 1.0)
    epochs = _integer("epochs", min(200, settings.ai_max_epochs), 1, settings.ai_max_epochs)
    batch_size = _integer("batch_size", 16, 1, 4096)
    seed = _integer("seed", 42, 0, 2**31 - 1)
    normalize = bool(raw.get("normalize", True))

    config = {
        "dataset": dataset_id,
        "dataset_name": dataset.get("name", dataset_id),
        "target": target,
        "features": features,
        "task": task,
        "hidden_layers": hidden_layers,
        "activation": activation,
        "optimizer": optimizer,
        "lr": lr,
        "epochs": epochs,
        "batch_size": batch_size,
        "seed": seed,
        "normalize": normalize,
    }
    return config, dataset


def prepare_training_data(project_id: str, config: dict[str, Any], dataset: dict[str, Any]) -> dict[str, Any]:
    """Encode les données (numériques, normalisation, étiquettes) et calcule les splits."""
    columns = dataset["columns"]
    col_index = {c["name"]: i for i, c in enumerate(columns)}
    features: list[str] = config["features"]
    target = config["target"]
    task = config["task"]
    rows = dataset["rows"]
    warnings: list[str] = []
    skipped = 0

    raw_x: list[list[float]] = []
    raw_labels: list[str] = []
    raw_y: list[float] = []
    f_idx = [col_index[name] for name in features]
    t_idx = col_index[target]
    for row in rows:
        xv: list[float] = []
        valid = True
        for idx in f_idx:
            val = _to_float_safe(row[idx] if idx < len(row) else None)
            if val is None:
                valid = False
                break
            xv.append(val)
        target_val = row[t_idx] if t_idx < len(row) else None
        if valid:
            if task == "classification":
                if target_val is None or (isinstance(target_val, str) and target_val.strip() == ""):
                    valid = False
                else:
                    raw_labels.append(_label_str(target_val))
            else:
                yv = _to_float_safe(target_val)
                if yv is None:
                    valid = False
                else:
                    raw_y.append(yv)
        if valid:
            raw_x.append(xv)
        else:
            skipped += 1

    if len(raw_x) < 2:
        raise AIError("Pas assez de lignes exploitables (2 minimum). Vérifiez les valeurs manquantes ou non numériques.", 400)
    if skipped:
        warnings.append(f"{skipped} ligne(s) ignorée(s) : valeurs manquantes ou non numériques pour les colonnes choisies.")

    X_raw = np.asarray(raw_x, dtype=np.float64)
    classes: list[str] | None = None
    labels_for_viz: list[str] | None = None
    y_index: np.ndarray | None = None
    if task == "classification":
        assert len(raw_labels) == len(raw_x)
        classes = sorted(set(raw_labels), key=lambda s: (0, float(s), s) if _is_number_text(s) else (1, 0.0, s))
        if len(classes) < 2:
            raise AIError("La classification exige au moins deux classes dans la colonne cible.", 400)
        class_map = {label: i for i, label in enumerate(classes)}
        y_index = np.asarray([class_map[label] for label in raw_labels], dtype=np.int64)
        if len(classes) == 2:
            Y = y_index.astype(np.float64).reshape(-1, 1)
            output_activation = "sigmoid"
            output_size = 1
            labels_for_viz = classes
        else:
            Y = np.zeros((len(raw_x), len(classes)), dtype=np.float64)
            Y[np.arange(len(raw_x)), y_index] = 1.0
            output_activation = "softmax"
            output_size = len(classes)
            labels_for_viz = classes
    else:
        Y = np.asarray(raw_y, dtype=np.float64).reshape(-1, 1)
        output_activation = "linear"
        output_size = 1

    split_cfg = dataset.get("split") or {"train": 0.7, "val": 0.15, "test": 0.15, "seed": 42}
    split = compute_split_indices(len(X_raw), split_cfg)
    train_idx = np.asarray(split["train"], dtype=np.int64)
    val_idx = np.asarray(split["val"], dtype=np.int64)
    test_idx = np.asarray(split["test"], dtype=np.int64)
    if len(train_idx) == 0:
        raise AIError("Le jeu d'entraînement est vide. Ajustez les ratios du dataset.", 400)
    if len(val_idx) == 0:
        warnings.append("Jeu de validation vide : la validation utilise les données d'entraînement.")
    if len(test_idx) == 0:
        warnings.append("Jeu de test vide : le test final utilise les données d'entraînement.")

    feature_names = features
    if config.get("normalize", True):
        mean = X_raw[train_idx].mean(axis=0)
        std = X_raw[train_idx].std(axis=0)
        std = np.where(std < 1e-8, 1.0, std)
    else:
        mean = np.zeros(X_raw.shape[1], dtype=np.float64)
        std = np.ones(X_raw.shape[1], dtype=np.float64)
    X = (X_raw - mean) / std

    def _subset(indices: np.ndarray) -> tuple[np.ndarray, np.ndarray, np.ndarray | None]:
        if len(indices) == 0:
            return np.zeros((0, X.shape[1])), np.zeros((0, Y.shape[1])), (np.zeros((0,), dtype=np.int64) if y_index is not None else None)
        return X[indices], Y[indices], (y_index[indices] if y_index is not None else None)

    X_train, Y_train, y_train = _subset(train_idx)
    X_val, Y_val, y_val = _subset(val_idx)
    X_test, Y_test, y_test = _subset(test_idx)
    # Repli si validation/test vides : on évalue sur l'entraînement (signalé en avertissement).
    eval_val = (X_val, Y_val, y_val, "val") if len(X_val) else (X_train, Y_train, y_train, "train(fallback)")
    eval_test = (X_test, Y_test, y_test, "test") if len(X_test) else (X_train, Y_train, y_train, "train(fallback)")
    sample_source = X_test[0] if len(X_test) else (X_val[0] if len(X_val) else X_train[0])
    sample_target = None
    if len(X_test):
        sample_target = classes[int(y_test[0])] if classes is not None and y_test is not None else round(float(Y_test[0, 0]), 6)
    elif len(X_val):
        sample_target = classes[int(y_val[0])] if classes is not None and y_val is not None else round(float(Y_val[0, 0]), 6)
    else:
        sample_target = classes[int(y_train[0])] if classes is not None and y_train is not None else round(float(Y_train[0, 0]), 6)

    sizes = [len(features)] + list(config["hidden_layers"]) + [output_size]
    params_count = nn.parameter_count(sizes)
    if params_count > nn.MAX_PARAMS:
        raise AIError(f"Modèle trop grand ({params_count} paramètres ; limite {nn.MAX_PARAMS}). Réduisez les couches cachées.", 400)

    return {
        "X_train": X_train,
        "Y_train": Y_train,
        "y_train": y_train,
        "X_val": X_val,
        "Y_val": Y_val,
        "y_val": y_val,
        "X_test": X_test,
        "Y_test": Y_test,
        "y_test": y_test,
        "eval_val": eval_val,
        "eval_test": eval_test,
        "mean": mean,
        "std": std,
        "classes": classes,
        "labels_for_viz": labels_for_viz,
        "output_activation": output_activation,
        "output_size": output_size,
        "sizes": sizes,
        "params_count": params_count,
        "sample_input": sample_source,
        "sample_target": sample_target,
        "skipped_rows": skipped,
        "warnings": warnings,
        "split_counts": {"train": int(len(train_idx)), "val": int(len(val_idx)), "test": int(len(test_idx))},
    }


def _is_number_text(text: str) -> bool:
    try:
        float(text)
        return True
    except (TypeError, ValueError):
        return False


class TrainRun:
    def __init__(self, run_id: str, project_id: str, config: dict[str, Any], *, created_by: str | None, user_id: int | None) -> None:
        self.id = run_id
        self.project_id = project_id
        self.config = config
        self.created_by = created_by
        self.user_id = user_id
        self.created_at = utcnow_iso()
        self.status = "pending"
        self.epoch = 0
        self.total_epochs = int(config.get("epochs", 1))
        self.history: list[dict[str, Any]] = []
        self.metrics: dict[str, Any] = {}
        self.error: str | None = None
        self.started_at: str | None = None
        self.finished_at: str | None = None
        self.duration_seconds: float = 0.0
        self.dataset_name: str = config.get("dataset_name", config.get("dataset", ""))
        self.classes: list[str] | None = None
        self.sizes: list[int] = []
        self.output_activation: str = "linear"
        self.hidden_activation: str = config.get("activation", "relu")
        self.task: str = config.get("task", "classification")
        self.features: list[str] = list(config.get("features", []))
        self.skipped_rows = 0
        self.warnings: list[str] = []
        self.split_counts: dict[str, int] = {}
        self.sample_input: list[float] | None = None
        self.sample_target: Any = None
        self.normalization: dict[str, Any] = {"enabled": True, "mean": [], "std": []}
        self.best_val_loss: float | None = None
        self.best_epoch: int | None = None
        self.has_weights = False
        self.pause_event = threading.Event()
        self.pause_event.set()
        self.stop_event = threading.Event()
        self.thread: threading.Thread | None = None
        self.runtime: dict[str, Any] = {}

    def meta(self, include_history: bool = True) -> dict[str, Any]:
        data: dict[str, Any] = {
            "id": self.id,
            "project_id": self.project_id,
            "created_by": self.created_by,
            "created_at": self.created_at,
            "status": self.status,
            "epoch": self.epoch,
            "total_epochs": self.total_epochs,
            "config": self.config,
            "task": self.task,
            "dataset_name": self.dataset_name,
            "sizes": self.sizes,
            "classes": self.classes,
            "hidden_activation": self.hidden_activation,
            "output_activation": self.output_activation,
            "features": self.features,
            "skipped_rows": self.skipped_rows,
            "warnings": self.warnings,
            "split_counts": self.split_counts,
            "metrics": self.metrics,
            "error": self.error,
            "started_at": self.started_at,
            "finished_at": self.finished_at,
            "duration_seconds": round(self.duration_seconds, 3),
            "best_val_loss": self.best_val_loss,
            "best_epoch": self.best_epoch,
            "sample_input": self.sample_input,
            "sample_target": self.sample_target,
            "normalization": self.normalization,
            "has_weights": self.has_weights,
            "latest": self.history[-1] if self.history else None,
        }
        if include_history:
            data["history"] = self.history
        return data


class TrainingManager:
    """Gère les entraînements en threads (hors boucle ASGI) avec contrôle complet."""

    def __init__(self) -> None:
        self._lock = threading.RLock()
        self._runs: dict[str, TrainRun] = {}
        self._subscribers: dict[str, set[asyncio.Queue]] = {}
        self.loop: asyncio.AbstractEventLoop | None = None

    # ------------------------------------------------------------------ événements
    def set_loop(self, loop: asyncio.AbstractEventLoop) -> None:
        self.loop = loop

    def subscribe(self, project_id: str) -> asyncio.Queue:
        queue: asyncio.Queue = asyncio.Queue(maxsize=200)
        self._subscribers.setdefault(project_id, set()).add(queue)
        return queue

    def unsubscribe(self, project_id: str, queue: asyncio.Queue) -> None:
        subscribers = self._subscribers.get(project_id)
        if subscribers:
            subscribers.discard(queue)
            if not subscribers:
                self._subscribers.pop(project_id, None)

    def _dispatch(self, project_id: str, payload: dict[str, Any]) -> None:
        for queue in list(self._subscribers.get(project_id, ())):
            try:
                queue.put_nowait(payload)
            except asyncio.QueueFull:
                pass
        if self.loop is not None and self.loop.is_running():
            try:
                asyncio.run_coroutine_threadsafe(self._broadcast(payload), self.loop)
            except RuntimeError:
                pass

    @staticmethod
    async def _broadcast(payload: dict[str, Any]) -> None:
        try:
            from app.services.hub import hub

            await hub.broadcast(payload)
        except Exception:
            pass

    def _publish(self, run: TrainRun, event: str, **extra: Any) -> None:
        payload = {"type": "ai.training", "data": {"project_id": run.project_id, "run_id": run.id, "event": event, **extra}}
        self._dispatch(run.project_id, payload)

    def _notify(self, severity: str, title: str, message: str, data: dict[str, Any]) -> None:
        loop = self.loop
        if loop is None or not loop.is_running():
            return

        async def _coro() -> None:
            try:
                from app.database.base import get_session_factory
                from app.services.notifications import create_notification

                factory = get_session_factory()
                db = factory()
                try:
                    await create_notification(db, kind="ai.training", severity=severity, title=title, message=message, data=data)
                finally:
                    db.close()
            except Exception:
                pass

        try:
            asyncio.run_coroutine_threadsafe(_coro(), loop)
        except RuntimeError:
            pass

    # ------------------------------------------------------------------ persistance
    def _meta_path(self, project_id: str, run_id: str) -> Path:
        return _runs_dir(project_id) / f"{run_id}.json"

    def _weights_path(self, project_id: str, run_id: str) -> Path:
        return _runs_dir(project_id) / f"{run_id}.npz"

    def _persist(self, run: TrainRun) -> None:
        try:
            write_json(self._meta_path(run.project_id, run.id), run.meta(include_history=True))
        except Exception:
            pass

    # ------------------------------------------------------------------ consultation
    def list_runs(self, project_id: str, limit: int = 30) -> list[dict[str, Any]]:
        project_dir(project_id)  # vérifie l'existence du projet
        runs: dict[str, dict[str, Any]] = {}
        for path in sorted(_runs_dir(project_id).glob("*.json")):
            data = read_json(path)
            if isinstance(data, dict) and data.get("id"):
                runs[data["id"]] = data
        with self._lock:
            for run in self._runs.values():
                if run.project_id == project_id:
                    runs[run.id] = run.meta(include_history=True)
        items = sorted(runs.values(), key=lambda r: str(r.get("created_at") or ""), reverse=True)
        limit = max(1, min(int(limit), 100))
        return items[:limit]

    def get_run(self, project_id: str, run_id: str) -> TrainRun | dict[str, Any]:
        if not run_id or "/" in run_id or "\\" in run_id or ".." in run_id:
            raise AIError("Identifiant d'entraînement invalide.", 400)
        with self._lock:
            run = self._runs.get(run_id)
            if run is not None and run.project_id == project_id:
                return run
        data = read_json(self._meta_path(project_id, run_id))
        if not isinstance(data, dict) or data.get("project_id") != project_id:
            raise AIError("Entraînement introuvable.", 404)
        return data

    def get_run_meta(self, project_id: str, run_id: str) -> dict[str, Any]:
        run = self.get_run(project_id, run_id)
        if isinstance(run, TrainRun):
            with self._lock:
                return run.meta(include_history=True)
        return run

    def active_count(self) -> int:
        with self._lock:
            return sum(1 for run in self._runs.values() if run.status in ACTIVE_STATUSES or (run.thread is not None and run.thread.is_alive() and run.status in ("pending", "running", "paused", "stopping")))

    def has_running(self, project_id: str) -> bool:
        with self._lock:
            return any(run.project_id == project_id and (run.status in ACTIVE_STATUSES or (run.thread is not None and run.thread.is_alive())) for run in self._runs.values())

    # ------------------------------------------------------------------ démarrage
    def _capacity_check(self, ignore: set[str] | None = None) -> None:
        from app.ai.runner import runner

        settings = get_settings()
        with self._lock:
            own = sum(1 for run in self._runs.values() if (ignore is None or run.id not in ignore) and (run.status in ACTIVE_STATUSES or (run.thread is not None and run.thread.is_alive())))
        total = own + runner.active_count()
        if total >= settings.ai_max_concurrent_jobs:
            raise AIError(
                f"Limite de tâches simultanées atteinte ({settings.ai_max_concurrent_jobs}). "
                "Attendez la fin d'un entraînement ou d'un script, ou arrêtez-le.",
                429,
            )

    async def start_training(self, project_id: str, raw_config: dict[str, Any], *, created_by: str | None, user_id: int | None) -> dict[str, Any]:
        self.loop = asyncio.get_running_loop()
        config, dataset = validate_training_config(project_id, raw_config)
        prepared = prepare_training_data(project_id, config, dataset)
        self._capacity_check()
        run_id = f"train-{compact_ts()}-{uuid.uuid4().hex[:6]}"
        run = TrainRun(run_id, project_id, config, created_by=created_by, user_id=user_id)
        run.classes = prepared["classes"]
        run.sizes = prepared["sizes"]
        run.output_activation = prepared["output_activation"]
        run.skipped_rows = prepared["skipped_rows"]
        run.warnings = prepared["warnings"]
        run.split_counts = prepared["split_counts"]
        run.sample_input = [round(float(v), 6) for v in prepared["sample_input"][:128]]
        run.sample_target = prepared["sample_target"]
        run.normalization = {
            "enabled": bool(config.get("normalize", True)),
            "mean": [round(float(v), 8) for v in prepared["mean"]],
            "std": [round(float(v), 8) for v in prepared["std"]],
        }
        run.runtime = {**prepared, "params": None}
        with self._lock:
            self._runs[run.id] = run
        self._persist(run)
        append_event(project_id, "training.started", f"Entraînement démarré ({config['task']} · cible « {config['target']} »)", username=created_by, data={"run_id": run.id, "config": config})
        thread = threading.Thread(target=self._execute, args=(run,), name=f"nova-train-{run_id}", daemon=True)
        run.thread = thread
        thread.start()
        self._publish(run, "status", status="pending")
        with self._lock:
            return run.meta(include_history=True)

    # ------------------------------------------------------------------ boucle d'entraînement
    def _execute(self, run: TrainRun) -> None:
        settings = get_settings()
        try:
            try:
                os.nice(max(0, settings.ai_nice))
            except OSError:
                pass
            prepared = run.runtime
            params = nn.init_mlp(prepared["sizes"], run.hidden_activation, seed=int(run.config.get("seed", 42)))
            prepared["params"] = params
            optimizer = nn.Optimizer(params, name=run.config.get("optimizer", "adam"), lr=float(run.config.get("lr", 0.01)))
            X_train, Y_train = prepared["X_train"], prepared["Y_train"]
            X_val, Y_val, y_val = prepared["eval_val"][0], prepared["eval_val"][1], prepared["eval_val"][2]
            n = len(X_train)
            batch_size = max(1, int(run.config.get("batch_size", 16)))
            epochs = int(run.config.get("epochs", 1))
            hidden_activation = run.hidden_activation
            output_activation = run.output_activation
            task = run.task
            rng = np.random.default_rng(int(run.config.get("seed", 42)) + 1)
            with self._lock:
                run.started_at = utcnow_iso()
                run.status = "running"
            self._persist(run)
            self._publish(run, "status", status="running")
            started = time.monotonic()
            persist_every = max(1, epochs // 150)
            stopped = False
            for epoch in range(1, epochs + 1):
                if run.stop_event.is_set():
                    stopped = True
                    break
                while not run.pause_event.is_set():
                    if run.stop_event.is_set():
                        stopped = True
                        break
                    run.stop_event.wait(0.1)
                if stopped or run.stop_event.is_set():
                    stopped = True
                    break
                permutation = rng.permutation(n)
                for start in range(0, n, batch_size):
                    if run.stop_event.is_set():
                        stopped = True
                        break
                    batch_idx = permutation[start : start + batch_size]
                    activations, pre = nn.forward(params, X_train[batch_idx], hidden_activation, output_activation)
                    grads = nn.backward(
                        params, activations, pre, Y_train[batch_idx],
                        task=task, hidden_activation=hidden_activation, output_activation=output_activation,
                    )
                    optimizer.step(params, grads)
                if stopped:
                    break
                train_metrics = nn.evaluate(params, X_train, Y_train, task=task, hidden_activation=hidden_activation, output_activation=output_activation, y_index=prepared["y_train"])
                val_metrics = nn.evaluate(params, X_val, Y_val, task=task, hidden_activation=hidden_activation, output_activation=output_activation, y_index=y_val)
                elapsed = round(time.monotonic() - started, 3)
                entry = {
                    "epoch": epoch,
                    "loss": train_metrics.get("loss"),
                    "accuracy": train_metrics.get("accuracy"),
                    "val_loss": val_metrics.get("loss"),
                    "val_accuracy": val_metrics.get("accuracy"),
                    "lr": round(optimizer.lr, 8),
                    "elapsed": elapsed,
                }
                with self._lock:
                    run.history.append(entry)
                    run.epoch = epoch
                    run.duration_seconds = elapsed
                    if val_metrics.get("loss") is not None and (run.best_val_loss is None or val_metrics["loss"] < run.best_val_loss):
                        run.best_val_loss = val_metrics["loss"]
                        run.best_epoch = epoch
                if epoch == 1 or epoch % persist_every == 0 or epoch == epochs:
                    self._persist(run)
                self._publish(run, "epoch", epoch=epoch, total_epochs=epochs, metrics=entry, status="running")

            duration = round(time.monotonic() - started, 3)
            eval_test_X, eval_test_Y, eval_test_y, _eval_test_split = prepared["eval_test"]
            final_metrics = nn.evaluate(params, eval_test_X, eval_test_Y, task=task, hidden_activation=hidden_activation, output_activation=output_activation, y_index=eval_test_y)
            train_final = nn.evaluate(params, X_train, Y_train, task=task, hidden_activation=hidden_activation, output_activation=output_activation, y_index=prepared["y_train"])
            val_final = nn.evaluate(params, X_val, Y_val, task=task, hidden_activation=hidden_activation, output_activation=output_activation, y_index=y_val)
            metrics: dict[str, Any] = {
                "params_count": prepared["params_count"],
                "epochs_completed": run.epoch,
                "duration_seconds": duration,
                "train_loss": train_final.get("loss"),
                "train_accuracy": train_final.get("accuracy"),
                "val_loss": val_final.get("loss"),
                "val_accuracy": val_final.get("accuracy"),
                "test_loss": final_metrics.get("loss"),
                "test_accuracy": final_metrics.get("accuracy"),
                "test_mse": final_metrics.get("mse"),
                "test_mae": final_metrics.get("mae"),
                "test_r2": final_metrics.get("r2"),
                "eval_test_split": prepared["eval_test"][3],
                "best_val_loss": run.best_val_loss,
                "best_epoch": run.best_epoch,
                "skipped_rows": prepared["skipped_rows"],
                "split_counts": prepared["split_counts"],
            }
            try:
                nn.save_npz(self._weights_path(run.project_id, run.id), params)
                run.has_weights = True
            except OSError as exc:
                run.warnings.append(f"Poids non enregistrés : {exc}")
            with self._lock:
                run.metrics = metrics
                run.duration_seconds = duration
                run.finished_at = utcnow_iso()
                run.status = "stopped" if stopped else "completed"
            self._persist(run)
            title_action = "arrêté" if stopped else "terminé"
            append_event(
                run.project_id, "training.stopped" if stopped else "training.completed",
                f"Entraînement {title_action} après {run.epoch} époque(s)",
                detail=_metrics_sentence(metrics, run.task, stopped),
                username=run.created_by,
                data={"run_id": run.id, "status": run.status, "metrics": metrics},
            )
            self._publish(run, "done", status=run.status, epoch=run.epoch, total_epochs=run.total_epochs, metrics=metrics, duration_seconds=duration)
            if stopped:
                self._notify("warning", "Entraînement arrêté", f"L'entraînement a été arrêté à l'époque {run.epoch}/{run.total_epochs}.", {"project_id": run.project_id, "run_id": run.id})
            else:
                self._notify("success", "Entraînement terminé", _metrics_sentence(metrics, run.task, False), {"project_id": run.project_id, "run_id": run.id})
        except Exception as exc:  # noqa: BLE001
            with self._lock:
                run.status = "error"
                run.error = str(exc)[:500]
                run.finished_at = utcnow_iso()
            self._persist(run)
            append_event(run.project_id, "training.error", "Échec de l'entraînement", detail=run.error, username=run.created_by, data={"run_id": run.id})
            self._publish(run, "done", status="error", epoch=run.epoch, total_epochs=run.total_epochs, error=run.error, metrics=run.metrics)
            self._notify("critical", "Échec de l'entraînement", run.error, {"project_id": run.project_id, "run_id": run.id})

    # ------------------------------------------------------------------ contrôle
    def pause(self, project_id: str, run_id: str) -> dict[str, Any]:
        run = self.get_run(project_id, run_id)
        if not isinstance(run, TrainRun):
            raise AIError("Cet entraînement n'est plus actif.", 409)
        with self._lock:
            if run.status != "running":
                raise AIError("Seul un entraînement en cours peut être mis en pause.", 409)
            run.pause_event.clear()
            run.status = "paused"
        self._persist(run)
        self._publish(run, "status", status="paused")
        append_event(project_id, "training.paused", f"Entraînement mis en pause à l'époque {run.epoch}", username=None, data={"run_id": run.id})
        return run.meta(include_history=True)

    def resume(self, project_id: str, run_id: str) -> dict[str, Any]:
        run = self.get_run(project_id, run_id)
        if not isinstance(run, TrainRun):
            raise AIError("Cet entraînement n'est plus actif.", 409)
        with self._lock:
            if run.status != "paused":
                raise AIError("Cet entraînement n'est pas en pause.", 409)
            run.pause_event.set()
            run.status = "running"
        self._persist(run)
        self._publish(run, "status", status="running")
        append_event(project_id, "training.resumed", f"Entraînement repris à l'époque {run.epoch}", username=None, data={"run_id": run.id})
        return run.meta(include_history=True)

    def stop(self, project_id: str, run_id: str) -> dict[str, Any]:
        run = self.get_run(project_id, run_id)
        if not isinstance(run, TrainRun):
            raise AIError("Cet entraînement n'est plus actif.", 409)
        with self._lock:
            if run.status not in ACTIVE_STATUSES:
                raise AIError("Cet entraînement est déjà terminé.", 409)
            run.stop_event.set()
            run.pause_event.set()
            if run.status != "stopping":
                run.status = "stopping"
        self._publish(run, "status", status="stopping")
        return run.meta(include_history=True)

    def stop_all(self, project_id: str, wait: float = 5.0) -> None:
        threads: list[threading.Thread] = []
        with self._lock:
            for run in self._runs.values():
                if run.project_id == project_id and (run.status in ACTIVE_STATUSES or (run.thread is not None and run.thread.is_alive())):
                    run.stop_event.set()
                    run.pause_event.set()
                    if run.thread is not None:
                        threads.append(run.thread)
        for thread in threads:
            thread.join(timeout=wait)

    def shutdown(self) -> None:
        threads: list[threading.Thread] = []
        with self._lock:
            for run in self._runs.values():
                run.stop_event.set()
                run.pause_event.set()
                if run.thread is not None and run.thread.is_alive():
                    threads.append(run.thread)
        for thread in threads:
            thread.join(timeout=4.0)

    async def reset_training(self, project_id: str, raw_config: dict[str, Any] | None, *, created_by: str | None, user_id: int | None) -> dict[str, Any]:
        # Config par défaut : celle du dernier entraînement du projet.
        config = raw_config
        if not config:
            runs = self.list_runs(project_id, limit=1)
            if not runs:
                raise AIError("Aucun entraînement à réinitialiser.", 404)
            config = runs[0].get("config", {})
        stopped_ids: set[str] = set()
        with self._lock:
            for run in self._runs.values():
                if run.project_id == project_id and (run.status in ACTIVE_STATUSES or (run.thread is not None and run.thread.is_alive())):
                    run.stop_event.set()
                    run.pause_event.set()
                    stopped_ids.add(run.id)
        self.stop_all(project_id, wait=5.0)
        # Attendre que le compteur de capacité se libère.
        for _ in range(30):
            _ = stopped_ids
            if not self.has_running(project_id):
                break
            await asyncio.sleep(0.1)
        return await self.start_training(project_id, config, created_by=created_by, user_id=user_id)

    async def delete_run(self, project_id: str, run_id: str, username: str | None = None) -> None:
        run = self.get_run(project_id, run_id)
        if isinstance(run, TrainRun) and (run.status in ACTIVE_STATUSES or (run.thread is not None and run.thread.is_alive())):
            raise AIError("Impossible de supprimer un entraînement en cours. Arrêtez-le d'abord.", 409)
        for suffix in (".json", ".npz"):
            path = _runs_dir(project_id) / f"{run_id}{suffix}"
            if path.is_file():
                path.unlink()
        with self._lock:
            self._runs.pop(run_id, None)
        append_event(project_id, "training.deleted", f"Entraînement supprimé : {run_id}", username=username)

    def mark_interrupted(self) -> None:
        """Au démarrage : marque les entraînements restés actifs comme interrompus."""
        try:
            projects = list_projects(include_archived=True)
        except Exception:
            return
        for summary in projects:
            try:
                directory = _runs_dir(summary["id"])
            except Exception:
                continue
            for path in directory.glob("*.json"):
                data = read_json(path)
                if isinstance(data, dict) and data.get("status") in ACTIVE_STATUSES:
                    data["status"] = "interrupted"
                    data["error"] = "Entraînement interrompu par le redémarrage du service NOVA."
                    data["finished_at"] = utcnow_iso()
                    try:
                        write_json(path, data)
                    except OSError:
                        pass

    # ------------------------------------------------------------------ visualisation
    def network(self, project_id: str, run_id: str) -> dict[str, Any]:
        run = self.get_run(project_id, run_id)
        if isinstance(run, TrainRun):
            with self._lock:
                meta = run.meta(include_history=False)
                runtime = run.runtime
                params_runtime = runtime.get("params")
                params = nn.copy_params(params_runtime) if params_runtime is not None else None
                sample = runtime.get("sample_input")
                epoch = run.epoch
                status = run.status
                best = run.best_val_loss
        else:
            meta = run
            params = None
            sample = None
            epoch = int(meta.get("epoch") or 0)
            status = str(meta.get("status") or "")
            best = meta.get("best_val_loss")
        if params is None:
            try:
                params = nn.load_npz(self._weights_path(project_id, run_id))
            except (FileNotFoundError, ValueError) as exc:
                raise AIError("Aucun poids disponible pour cet entraînement (lancez-le ou terminez-le d'abord).", 404) from exc
        if sample is None:
            raw_sample = meta.get("sample_input")
            if not isinstance(raw_sample, list) or not raw_sample:
                raise AIError("Échantillon indisponible pour la visualisation.", 404)
            sample = np.asarray(raw_sample, dtype=np.float64)
        snapshot = nn.network_snapshot(
            params,
            np.asarray(sample, dtype=np.float64),
            hidden_activation=meta.get("hidden_activation", "relu"),
            output_activation=meta.get("output_activation", "linear"),
            feature_names=meta.get("features", []),
            labels=meta.get("classes"),
        )
        return {
            "run_id": run_id,
            "epoch": epoch,
            "total_epochs": meta.get("total_epochs"),
            "status": status,
            "task": meta.get("task"),
            "sizes": meta.get("sizes", []),
            "target": meta.get("sample_target"),
            "best_val_loss": best,
            "sample_is_normalized": True,
            **snapshot,
        }


def _metrics_sentence(metrics: dict[str, Any], task: str, stopped: bool) -> str:
    parts: list[str] = []
    if metrics.get("epochs_completed") is not None:
        parts.append(f"{metrics['epochs_completed']} époque(s)")
    if task == "classification":
        if metrics.get("test_accuracy") is not None:
            parts.append(f"exactitude test {float(metrics['test_accuracy']) * 100:.1f} %")
        if metrics.get("val_loss") is not None:
            parts.append(f"perte validation {float(metrics['val_loss']):.4f}")
    else:
        if metrics.get("test_mse") is not None:
            parts.append(f"MSE test {float(metrics['test_mse']):.4f}")
        if metrics.get("test_r2") is not None:
            parts.append(f"R² test {float(metrics['test_r2']):.3f}")
    suffix = " (arrêté avant la fin)" if stopped else ""
    return "Résultat : " + ", ".join(parts) + suffix if parts else "Entraînement terminé" + suffix


training_manager = TrainingManager()

__all__ = ["TrainRun", "TrainingManager", "prepare_training_data", "training_manager", "validate_training_config"]
