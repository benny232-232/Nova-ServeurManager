"""Fonctions d'activation et leurs dérivées (NOVA AI Studio — projet NOVA).

Une fonction d'activation transforme la somme pondérée z d'un neurone en sortie a.
La dérivée indique comment la sortie change quand z varie : elle sert à la rétropropagation.
"""
from __future__ import annotations

import numpy as np


def sigmoid(z: np.ndarray) -> np.ndarray:
    """σ(z) = 1 / (1 + e^(-z)) : sortie entre 0 et 1 (probabilité)."""
    z = np.clip(np.asarray(z, dtype=np.float64), -60.0, 60.0)
    return 1.0 / (1.0 + np.exp(-z))


def sigmoid_derivative(z: np.ndarray) -> np.ndarray:
    """σ'(z) = σ(z) × (1 − σ(z))."""
    a = sigmoid(z)
    return a * (1.0 - a)


def relu(z: np.ndarray) -> np.ndarray:
    """ReLU(z) = max(0, z)."""
    return np.maximum(0.0, np.asarray(z, dtype=np.float64))


def relu_derivative(z: np.ndarray) -> np.ndarray:
    """ReLU'(z) = 1 si z > 0, sinon 0."""
    return (np.asarray(z, dtype=np.float64) > 0.0).astype(np.float64)


def tanh(z: np.ndarray) -> np.ndarray:
    """tanh(z) : sortie entre −1 et 1."""
    return np.tanh(np.asarray(z, dtype=np.float64))


def tanh_derivative(z: np.ndarray) -> np.ndarray:
    """tanh'(z) = 1 − tanh²(z)."""
    return 1.0 - np.tanh(np.asarray(z, dtype=np.float64)) ** 2


def linear(z: np.ndarray) -> np.ndarray:
    """Identité : sortie = z (couche de sortie en régression)."""
    return np.asarray(z, dtype=np.float64)


def linear_derivative(z: np.ndarray) -> np.ndarray:
    return np.ones_like(np.asarray(z, dtype=np.float64))


def softmax(z: np.ndarray) -> np.ndarray:
    """softmax(z) : transforme des scores en probabilités qui somment à 1."""
    z = np.asarray(z, dtype=np.float64)
    if z.ndim == 1:
        z = z.reshape(1, -1)
    stable = z - np.max(z, axis=1, keepdims=True)
    exp = np.exp(stable)
    return exp / np.sum(exp, axis=1, keepdims=True)


ACTIVATIONS = {"sigmoid": sigmoid, "relu": relu, "tanh": tanh, "linear": linear}
DERIVATIVES = {
    "sigmoid": sigmoid_derivative,
    "relu": relu_derivative,
    "tanh": tanh_derivative,
    "linear": linear_derivative,
}


def get_activation(name: str):
    if name not in ACTIVATIONS:
        raise ValueError(f"Activation inconnue : {name} (choix : {', '.join(ACTIVATIONS)})")
    return ACTIVATIONS[name], DERIVATIVES[name]


if __name__ == "__main__":
    z = np.array([-2.0, -0.5, 0.0, 0.5, 2.0])
    print("z        :", z)
    print("sigmoid  :", np.round(sigmoid(z), 4))
    print("relu     :", relu(z))
    print("tanh     :", np.round(tanh(z), 4))
    print("softmax([2, 1, 0]) :", np.round(softmax(np.array([2.0, 1.0, 0.0])), 4))
