"""NIVEAU 2 — Chargement, séparation et normalisation des données (projet NOVA).

Lancement : python data.py
"""
from __future__ import annotations

import csv
from pathlib import Path

import numpy as np


def load_csv(path: str | Path) -> tuple[list[str], list[list[float]]]:
    """Lit un CSV avec en-tête ; convertit les colonnes numériques en float."""
    with open(path, "r", encoding="utf-8-sig", newline="") as handle:
        reader = csv.reader(handle)
        rows = [row for row in reader if any(cell.strip() for cell in row)]
    if not rows:
        raise ValueError(f"Fichier vide : {path}")
    header = [cell.strip() for cell in rows[0]]
    data: list[list[float]] = []
    for line_no, row in enumerate(rows[1:], start=2):
        try:
            values = [float(cell) for cell in row]
        except ValueError as exc:
            raise ValueError(f"Ligne {line_no} non numérique dans {path} : {row}") from exc
        data.append(values)
    return header, data


def to_arrays(path: str | Path, target: str = "y") -> tuple[np.ndarray, np.ndarray, list[str]]:
    """Retourne (X, y, noms_des_variables) pour un CSV numérique."""
    header, rows = load_csv(path)
    if target not in header:
        raise ValueError(f"Colonne cible « {target} » absente de {header}")
    target_index = header.index(target)
    feature_names = [name for i, name in enumerate(header) if i != target_index]
    X = np.array([[row[i] for i in range(len(header)) if i != target_index] for row in rows], dtype=np.float64)
    y = np.array([row[target_index] for row in rows], dtype=np.float64).reshape(-1, 1)
    return X, y, feature_names


def normalize(X: np.ndarray) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Standardisation : x' = (x − moyenne) / écart-type. Retourne (X_normalisé, moyenne, écart-type)."""
    X = np.asarray(X, dtype=np.float64)
    mean = X.mean(axis=0, keepdims=True)
    std = X.std(axis=0, keepdims=True)
    std = np.where(std < 1e-8, 1.0, std)
    return (X - mean) / std, mean, std


def train_val_test_split(n_samples: int, ratios: tuple[float, float, float] = (0.7, 0.15, 0.15), seed: int = 42) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Mélange les indices puis les sépare en entraînement / validation / test."""
    if abs(sum(ratios) - 1.0) > 0.01:
        raise ValueError("La somme des proportions doit valoir 1.0")
    rng = np.random.default_rng(seed)
    indices = rng.permutation(n_samples)
    n_train = max(1, int(round(n_samples * ratios[0])))
    n_val = int(round(n_samples * ratios[1]))
    n_val = min(n_val, max(0, n_samples - n_train))
    return indices[:n_train], indices[n_train : n_train + n_val], indices[n_train + n_val :]


def to_one_hot(labels: np.ndarray, n_classes: int) -> np.ndarray:
    """Encodage one-hot : une classe entière devient un vecteur de 0 avec un 1."""
    labels = np.asarray(labels, dtype=int).reshape(-1)
    encoded = np.zeros((len(labels), n_classes), dtype=np.float64)
    encoded[np.arange(len(labels)), labels] = 1.0
    return encoded


if __name__ == "__main__":
    base = Path(__file__).resolve().parent
    X, y, features = to_arrays(base / "data" / "xor.csv", target="y")
    X_norm, mean, std = normalize(X)
    train_idx, val_idx, test_idx = train_val_test_split(len(X))
    print("Dataset XOR :", X.shape[0], "lignes,", X.shape[1], "variables", features)
    print("Moyenne :", mean.reshape(-1), "Écart-type :", std.reshape(-1))
    print("Séparation :", len(train_idx), "entraînement,", len(val_idx), "validation,", len(test_idx), "test")
    print("One-hot de [0, 1, 1, 0] :\n", to_one_hot(np.array([0, 1, 1, 0]), 2))

    Xp, yp, features_p = to_arrays(base / "data" / "points.csv", target="y")
    print("\nDataset points :", Xp.shape[0], "lignes,", Xp.shape[1], "variable", features_p, "| y de", float(yp.min()), "à", float(yp.max()))
