"""NIVEAU 2 et 3 — Entraînement d'un réseau de neurones sur un dataset CSV (projet NOVA).

Ce script est autonome (NumPy uniquement) et affiche une ligne par époque :
    époque 10/300 | loss 0.1234 | train 0.75 | val 0.66

Exemples :
    python train.py
    python train.py --data data/xor.csv --target y --epochs 300 --lr 0.05 --hidden 8
    python train.py --data data/points.csv --target y --task regression --epochs 500 --lr 0.05
    python train.py --data data/xor.csv --epochs 60 --save results/xor_weights.npz

Le script peut aussi être réutilisé comme module : from train import train_network.
"""
from __future__ import annotations

import argparse
import csv
import sys
from pathlib import Path

import numpy as np

BASE_DIR = Path(__file__).resolve().parent
if str(BASE_DIR) not in sys.path:
    sys.path.insert(0, str(BASE_DIR))

from network import MLP  # noqa: E402


# --------------------------------------------------------------------------- données
def load_dataset(path: Path, target: str) -> tuple[np.ndarray, np.ndarray, list[str], list[str]]:
    """Charge un CSV numérique : X (float), y (float), noms des variables, valeurs brutes de la cible."""
    with open(path, "r", encoding="utf-8-sig", newline="") as handle:
        rows = [row for row in csv.reader(handle) if any(cell.strip() for cell in row)]
    if len(rows) < 2:
        raise ValueError(f"Dataset trop petit : {path}")
    header = [cell.strip() for cell in rows[0]]
    if target not in header:
        raise ValueError(f"Colonne cible « {target} » absente. Colonnes disponibles : {', '.join(header)}")
    target_index = header.index(target)
    feature_names = [name for i, name in enumerate(header) if i != target_index]
    features: list[list[float]] = []
    labels: list[float] = []
    raw_labels: list[str] = []
    for line_no, row in enumerate(rows[1:], start=2):
        if len(row) != len(header):
            raise ValueError(f"Ligne {line_no} : {len(row)} valeurs au lieu de {len(header)}")
        try:
            values = [float(cell) for cell in row]
        except ValueError as exc:
            raise ValueError(f"Ligne {line_no} : valeur non numérique dans {row}") from exc
        features.append([values[i] for i in range(len(header)) if i != target_index])
        labels.append(values[target_index])
        raw_labels.append(row[target_index].strip())
    return np.asarray(features, dtype=np.float64), np.asarray(labels, dtype=np.float64), feature_names, raw_labels


def normalize_features(X_train: np.ndarray, *others: np.ndarray) -> tuple[np.ndarray, list[np.ndarray], np.ndarray, np.ndarray]:
    """Standardise à partir du jeu d'entraînement uniquement (pas de fuite de données)."""
    mean = X_train.mean(axis=0, keepdims=True)
    std = X_train.std(axis=0, keepdims=True)
    std = np.where(std < 1e-8, 1.0, std)
    return (X_train - mean) / std, [(other - mean) / std for other in others], mean, std


def split_indices(n: int, ratios: tuple[float, float, float] = (0.7, 0.15, 0.15), seed: int = 42) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    rng = np.random.default_rng(seed)
    order = rng.permutation(n)
    n_train = max(1, int(round(n * ratios[0])))
    n_val = min(int(round(n * ratios[1])), max(0, n - n_train))
    return order[:n_train], order[n_train : n_train + n_val], order[n_train + n_val :]


# --------------------------------------------------------------------------- modèle
class Adam:
    """Optimiseur Adam : pas adaptatif par paramètre (m et v = moyennes glissantes)."""

    def __init__(self, params: list[np.ndarray], lr: float = 0.01, beta1: float = 0.9, beta2: float = 0.999, eps: float = 1e-8) -> None:
        self.lr, self.beta1, self.beta2, self.eps = lr, beta1, beta2, eps
        self.t = 0
        self.m = [np.zeros_like(p) for p in params]
        self.v = [np.zeros_like(p) for p in params]

    def step(self, params: list[np.ndarray], grads: list[np.ndarray]) -> None:
        self.t += 1
        for i, (param, grad) in enumerate(zip(params, grads)):
            self.m[i] = self.beta1 * self.m[i] + (1 - self.beta1) * grad
            self.v[i] = self.beta2 * self.v[i] + (1 - self.beta2) * (grad**2)
            m_hat = self.m[i] / (1 - self.beta1**self.t)
            v_hat = self.v[i] / (1 - self.beta2**self.t)
            param -= self.lr * m_hat / (np.sqrt(v_hat) + self.eps)


def _prepare_classification(y: np.ndarray) -> tuple[np.ndarray, list[str]]:
    unique = sorted(set(float(v) for v in y))
    mapping = {value: index for index, value in enumerate(unique)}
    indices = np.array([mapping[float(v)] for v in y], dtype=int)
    names = [f"{v:g}" for v in unique]
    if len(unique) == 2:
        return indices.reshape(-1, 1).astype(np.float64), names
    one_hot = np.zeros((len(y), len(unique)), dtype=np.float64)
    one_hot[np.arange(len(y)), indices] = 1.0
    return one_hot, names


def _accuracy(outputs: np.ndarray, y_encoded: np.ndarray, n_classes: int) -> float:
    if n_classes == 2:
        predicted = (outputs.reshape(-1) >= 0.5).astype(int)
        expected = y_encoded.reshape(-1).astype(int)
    else:
        predicted = np.argmax(outputs, axis=1)
        expected = np.argmax(y_encoded, axis=1)
    return float(np.mean(predicted == expected)) if len(expected) else 0.0


def _epoch_loss(network: MLP, X: np.ndarray, y: np.ndarray, task: str) -> float:
    if len(X) == 0:
        return 0.0
    return network.compute_loss(network.predict(X), y, task)


def train_network(
    data_path: str | Path,
    target: str = "y",
    *,
    task: str = "classification",
    hidden: list[int] | None = None,
    activation: str = "relu",
    epochs: int = 300,
    learning_rate: float = 0.05,
    batch_size: int = 16,
    optimizer: str = "adam",
    seed: int = 42,
    log_every: int = 25,
    verbose: bool = True,
) -> dict:
    """Entraîne un MLP sur un CSV et retourne un dictionnaire de résultats."""
    hidden = hidden or [8]
    X_all, y_raw, feature_names, _raw_labels = load_dataset(Path(data_path), target)
    if np.any(~np.isfinite(X_all)):
        raise ValueError("Le dataset contient des valeurs non finies (NaN ou infinies).")
    n_samples, n_features = X_all.shape
    if n_samples < 10:
        # Dataset minuscule (ex. XOR : 4 lignes) : tout sert à l'entraînement et à l'évaluation.
        train_idx = np.arange(n_samples)
        val_idx = np.array([], dtype=int)
        test_idx = np.array([], dtype=int)
    else:
        train_idx, val_idx, test_idx = split_indices(n_samples, seed=seed)

    if task == "classification":
        y_all, class_names = _prepare_classification(y_raw)
        if not (2 <= len(class_names) <= 8):
            raise ValueError(f"La classification attend 2 à 8 classes distinctes (trouvé : {len(class_names)}). Pour une cible continue, utilisez --task regression.")
        output_activation = "sigmoid" if len(class_names) == 2 else "softmax"
        n_classes = len(class_names)
        extra = n_classes
    elif task == "regression":
        y_all = y_raw.reshape(-1, 1).astype(np.float64)
        mean_y, std_y = float(y_raw[train_idx].mean()), float(y_raw[train_idx].std())
        std_y = std_y if std_y > 1e-8 else 1.0
        y_all = (y_all - mean_y) / std_y
        class_names = ["valeur"]
        output_activation = "linear"
        n_classes = 0
        extra = 2
    else:
        raise ValueError("task doit valoir classification ou regression")

    X_train, [X_val, X_test], _mean_x, _std_x = normalize_features(X_all[train_idx], X_all[val_idx], X_all[test_idx])  # noqa: E501
    y_train, y_val, y_test = y_all[train_idx], y_all[val_idx], y_all[test_idx]

    sizes = [n_features, *hidden, y_all.shape[1]]
    network = MLP(sizes, hidden_activation=activation, output_activation=output_activation, seed=seed)
    params = [*network.weights, *network.biases]
    if optimizer == "adam":
        opt: Adam | None = Adam(params, lr=learning_rate)
    elif optimizer == "sgd":
        opt = None
    else:
        raise ValueError("optimizer doit valoir adam ou sgd")

    rng = np.random.default_rng(seed)
    history: list[dict[str, float]] = []
    train_batch = max(1, min(batch_size, len(X_train)))
    for epoch in range(1, epochs + 1):
        order = rng.permutation(len(X_train))
        for start in range(0, len(X_train), train_batch):
            batch = order[start : start + train_batch]
            output, cache = network.forward(X_train[batch], cache=True)
            grad_W, grad_b = network.backward(cache, y_train[batch], task)
            grads = [*grad_W, *grad_b]
            if opt is not None:
                opt.step(params, grads)
            else:
                for index in range(len(network.weights)):
                    network.weights[index] -= learning_rate * grad_W[index]
                    network.biases[index] -= learning_rate * grad_b[index]
        train_loss = _epoch_loss(network, X_train, y_train, task)
        val_loss = _epoch_loss(network, X_val, y_val, task) if len(X_val) else float("nan")
        row = {"epoch": float(epoch), "loss": train_loss, "val_loss": val_loss}
        if task == "classification":
            row["accuracy"] = _accuracy(network.predict(X_train), y_train, len(class_names))
            if len(X_val):
                row["val_accuracy"] = _accuracy(network.predict(X_val), y_val, len(class_names))
        history.append(row)
        if verbose and (epoch == 1 or epoch % max(1, log_every) == 0 or epoch == epochs):
            parts = [f"époque {epoch:3d}/{epochs}", f"loss {train_loss:.4f}"]
            if len(X_val):
                parts.append(f"val_loss {val_loss:.4f}")
            if task == "classification":
                parts.append(f"train {row['accuracy'] * 100:.1f}%")
                if "val_accuracy" in row:
                    parts.append(f"val {row['val_accuracy'] * 100:.1f}%")
            print(" | ".join(parts), flush=True)

    # Évaluation finale : jeu de test s'il existe, sinon données d'entraînement (dataset réduit).
    eval_is_test = len(test_idx) > 0
    eval_idx = test_idx if eval_is_test else train_idx
    eval_X = X_test if eval_is_test else X_train
    eval_y = y_test if eval_is_test else y_train
    eval_label = "Test" if eval_is_test else "Évaluation (dataset réduit : mêmes données que l'entraînement)"
    result: dict = {
        "network": network,
        "history": history,
        "sizes": sizes,
        "features": feature_names,
        "classes": class_names,
        "task": task,
        "output_activation": output_activation,
        "eval_split": "test" if eval_is_test else "train",
    }
    if task == "classification":
        result["test_loss"] = _epoch_loss(network, eval_X, eval_y, task)
        result["test_accuracy"] = _accuracy(network.predict(eval_X), eval_y, len(class_names))
        if verbose:
            print(f"{eval_label} : loss {result['test_loss']:.4f} | accuracy {result['test_accuracy'] * 100:.1f}% ({len(eval_idx)} exemple(s))")
            X_sample = X_train[: min(8, len(X_train))]
            probs = network.predict(X_sample)
            for i in range(len(X_sample)):
                if len(class_names) == 2:
                    label = class_names[1] if probs[i].reshape(-1)[0] >= 0.5 else class_names[0]
                    confidence = max(probs[i].reshape(-1)[0], 1.0 - probs[i].reshape(-1)[0])
                else:
                    label = class_names[int(np.argmax(probs[i]))]
                    confidence = float(np.max(probs[i]))
                print(f"  exemple {i + 1} : classe prédite {label} (confiance {confidence * 100:.1f}%)")
    else:
        raw_pred = network.predict(eval_X) * std_y + mean_y
        raw_true = y_raw[eval_idx].reshape(-1, 1)
        if len(eval_X):
            mse = float(np.mean((raw_pred - raw_true) ** 2))
            result["test_mse"] = mse
            result["test_mae"] = float(np.mean(np.abs(raw_pred - raw_true)))
            denom = float(np.sum((raw_true - raw_true.mean()) ** 2))
            result["test_r2"] = float(1.0 - np.sum((raw_pred - raw_true) ** 2) / denom) if denom > 1e-12 else float("nan")
            if verbose:
                print(f"{eval_label} (unités d'origine) : MSE {result['test_mse']:.4f} | MAE {result['test_mae']:.4f} | R² {result['test_r2']:.3f}")
                for i in range(min(5, len(eval_X))):
                    print(f"  exemple {i + 1} : prédit {raw_pred[i, 0]:.3f} | attendu {raw_true[i, 0]:.3f}")
    return result


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Entraînement d'un réseau de neurones NOVA (NumPy)")
    parser.add_argument("--data", default="data/xor.csv", help="Fichier CSV (en-tête + colonnes numériques)")
    parser.add_argument("--target", default="y", help="Colonne cible à apprendre")
    parser.add_argument("--task", default="classification", choices=["classification", "regression"])
    parser.add_argument("--hidden", default="8", help="Neurones des couches cachées, séparés par des virgules (ex. 16,8)")
    parser.add_argument("--activation", default="relu", choices=["relu", "tanh", "sigmoid"])
    parser.add_argument("--epochs", type=int, default=300)
    parser.add_argument("--lr", type=float, default=0.05, help="Taux d'apprentissage")
    parser.add_argument("--batch-size", type=int, default=16)
    parser.add_argument("--optimizer", default="adam", choices=["adam", "sgd"])
    parser.add_argument("--seed", type=int, default=42)
    parser.add_argument("--log-every", type=int, default=25)
    parser.add_argument("--save", default="", help="Chemin NPZ où sauvegarder les poids (ex. results/modele.npz)")
    args = parser.parse_args(argv)

    data_path = Path(args.data)
    if not data_path.is_absolute():
        data_path = BASE_DIR / data_path
    if not data_path.is_file():
        print(f"Erreur : dataset introuvable : {data_path}", file=sys.stderr)
        return 2
    try:
        hidden = [int(part) for part in args.hidden.split(",") if part.strip()]
    except ValueError:
        print("Erreur : --hidden doit être une liste d'entiers, ex. 16,8", file=sys.stderr)
        return 2
    try:
        result = train_network(
            data_path,
            args.target,
            task=args.task,
            hidden=hidden,
            activation=args.activation,
            epochs=args.epochs,
            learning_rate=args.lr,
            batch_size=args.batch_size,
            optimizer=args.optimizer,
            seed=args.seed,
            log_every=args.log_every,
        )
    except ValueError as exc:
        print(f"Erreur : {exc}", file=sys.stderr)
        return 2
    network: MLP = result["network"]
    params = sum(w.size + b.size for w, b in zip(network.weights, network.biases))
    print(f"Réseau {result['sizes']} : {params} paramètres | tâche : {result['task']}")
    if args.save:
        save_path = Path(args.save)
        if not save_path.is_absolute():
            save_path = BASE_DIR / save_path
        network.save(save_path)
        print(f"Poids sauvegardés : {save_path.relative_to(BASE_DIR) if BASE_DIR in save_path.parents else save_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
