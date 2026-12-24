"""Moteur de réseaux de neurones en NumPy pour NOVA AI Studio.

Implémente réellement : neurone (via perceptron 1 couche), perceptron multicouche,
propagation avant, rétropropagation, descente de gradient (SGD et Adam), fonctions
d'activation, pertes (MSE, entropie croisée binaire et catégorielle), exactitude,
sérialisation NPZ et instantané pour la visualisation.
"""
from __future__ import annotations

import math
import os
from pathlib import Path
from typing import Any

from app.core.config import get_settings

# Limite les threads BLAS pour ne pas affamer le serveur (Minecraft, systemd…).
_settings_for_threads = get_settings()
os.environ.setdefault("OMP_NUM_THREADS", str(max(1, _settings_for_threads.ai_max_threads)))
os.environ.setdefault("OPENBLAS_NUM_THREADS", str(max(1, _settings_for_threads.ai_max_threads)))
os.environ.setdefault("MKL_NUM_THREADS", str(max(1, _settings_for_threads.ai_max_threads)))
os.environ.setdefault("NUMEXPR_NUM_THREADS", str(max(1, _settings_for_threads.ai_max_threads)))

import numpy as np  # noqa: E402

HIDDEN_ACTIVATIONS = ("relu", "tanh", "sigmoid")
OUTPUT_ACTIVATIONS = ("linear", "sigmoid", "softmax")
OPTIMIZERS = ("adam", "sgd")
TASKS = ("classification", "regression")
MAX_PARAMS = 500_000
EPS = 1e-12


# --------------------------------------------------------------------------- activations
def sigmoid(z: np.ndarray) -> np.ndarray:
    z = np.asarray(z, dtype=np.float64)
    out = np.empty_like(z)
    positive = z >= 0
    out[positive] = 1.0 / (1.0 + np.exp(-z[positive]))
    exp_z = np.exp(z[~positive])
    out[~positive] = exp_z / (1.0 + exp_z)
    return out


def relu(z: np.ndarray) -> np.ndarray:
    return np.maximum(0.0, np.asarray(z, dtype=np.float64))


def tanh(z: np.ndarray) -> np.ndarray:
    return np.tanh(np.asarray(z, dtype=np.float64))


def linear(z: np.ndarray) -> np.ndarray:
    return np.asarray(z, dtype=np.float64)


def softmax(z: np.ndarray) -> np.ndarray:
    z = np.asarray(z, dtype=np.float64)
    shifted = z - np.max(z, axis=1, keepdims=True)
    exp_z = np.exp(shifted)
    return exp_z / np.sum(exp_z, axis=1, keepdims=True)


ACTIVATIONS = {"relu": relu, "tanh": tanh, "sigmoid": sigmoid, "linear": linear}


def activation_derivative(name: str, z: np.ndarray, a: np.ndarray) -> np.ndarray:
    """Dérivée de l'activation par rapport à z, calculée à partir de z et/ou a."""
    if name == "relu":
        return (np.asarray(z) > 0).astype(np.float64)
    if name == "sigmoid":
        return a * (1.0 - a)
    if name == "tanh":
        return 1.0 - a * a
    if name == "linear":
        return np.ones_like(a)
    raise ValueError(f"Activation inconnue : {name}")


# --------------------------------------------------------------------------- initialisation
def parameter_count(sizes: list[int]) -> int:
    return int(sum(sizes[i] * sizes[i + 1] + sizes[i + 1] for i in range(len(sizes) - 1)))


def init_mlp(sizes: list[int], activation: str = "relu", seed: int = 42) -> list[dict[str, np.ndarray]]:
    """Initialisation Glorot/He : W ~ N(0, sqrt(2/fan_in)) pour ReLU, sqrt(1/fan_in) sinon."""
    rng = np.random.default_rng(int(seed))
    params: list[dict[str, np.ndarray]] = []
    for i in range(len(sizes) - 1):
        fan_in, fan_out = sizes[i], sizes[i + 1]
        if fan_in <= 0 or fan_out <= 0:
            raise ValueError("Tailles de couches invalides.")
        scale = math.sqrt(2.0 / fan_in) if activation == "relu" else math.sqrt(1.0 / fan_in)
        weights = rng.normal(0.0, scale, size=(fan_in, fan_out)).astype(np.float64)
        bias = np.zeros(fan_out, dtype=np.float64)
        params.append({"W": weights, "b": bias})
    return params


def copy_params(params: list[dict[str, np.ndarray]]) -> list[dict[str, np.ndarray]]:
    return [{"W": layer["W"].copy(), "b": layer["b"].copy()} for layer in params]


def count_parameters(params: list[dict[str, np.ndarray]]) -> int:
    return int(sum(layer["W"].size + layer["b"].size for layer in params))


# --------------------------------------------------------------------------- propagation
def forward(
    params: list[dict[str, np.ndarray]],
    X: np.ndarray,
    hidden_activation: str = "relu",
    output_activation: str = "linear",
) -> tuple[list[np.ndarray], list[np.ndarray]]:
    """Propagation avant. Retourne (activations [X, a1, ..., sortie], pré-activations [z1, ..., zL])."""
    X = np.asarray(X, dtype=np.float64)
    activations: list[np.ndarray] = [X]
    pre_activations: list[np.ndarray] = []
    last = len(params) - 1
    for index, layer in enumerate(params):
        z = activations[-1] @ layer["W"] + layer["b"]
        pre_activations.append(z)
        if index == last:
            if output_activation == "softmax":
                a = softmax(z)
            else:
                a = ACTIVATIONS[output_activation](z)
        else:
            a = ACTIVATIONS[hidden_activation](z)
        activations.append(a)
    return activations, pre_activations


def compute_loss(output: np.ndarray, targets: np.ndarray, task: str, output_activation: str | None = None) -> float:
    """Perte moyenne (MSE en régression, BCE ou entropie croisée en classification)."""
    out = np.asarray(output, dtype=np.float64)
    y = np.asarray(targets, dtype=np.float64)
    n = max(1, out.shape[0])
    if task == "regression":
        return float(np.mean((out - y) ** 2))
    if output_activation == "softmax":
        clipped = np.clip(out, EPS, 1.0)
        return float(-np.sum(y * np.log(clipped)) / n)
    clipped = np.clip(out, EPS, 1.0 - EPS)
    return float(-np.sum(y * np.log(clipped) + (1.0 - y) * np.log(1.0 - clipped)) / n)


def backward(
    params: list[dict[str, np.ndarray]],
    activations: list[np.ndarray],
    pre_activations: list[np.ndarray],
    targets: np.ndarray,
    *,
    task: str,
    hidden_activation: str,
    output_activation: str,
) -> list[dict[str, np.ndarray]]:
    """Rétropropagation : retourne les gradients dW, db de chaque couche.

    Pour MSE+linéaire, BCE+sigmoïde et entropie croisée+softmax, dL/dZ_sortie = (sortie - cible) / n.
    """
    out = activations[-1]
    n = max(1, out.shape[0])
    delta = (out - np.asarray(targets, dtype=np.float64)) / n
    grads: list[dict[str, np.ndarray]] = [{"W": np.zeros_like(p["W"]), "b": np.zeros_like(p["b"])} for p in params]
    last = len(params) - 1
    for index in range(last, -1, -1):
        a_prev = activations[index]
        grads[index]["W"] = a_prev.T @ delta
        grads[index]["b"] = np.sum(delta, axis=0)
        if index > 0:
            delta = (delta @ params[index]["W"].T) * activation_derivative(hidden_activation, pre_activations[index - 1], activations[index])
    return grads


def evaluate(
    params: list[dict[str, np.ndarray]],
    X: np.ndarray,
    targets: np.ndarray,
    *,
    task: str,
    hidden_activation: str,
    output_activation: str,
    y_index: np.ndarray | None = None,
) -> dict[str, float | None]:
    """Évalue un jeu de données : perte et métriques adaptées à la tâche."""
    if len(X) == 0:
        return {"loss": None, "accuracy": None, "mse": None, "mae": None, "r2": None}
    activations, _ = forward(params, X, hidden_activation, output_activation)
    out = activations[-1]
    loss = compute_loss(out, targets, task, output_activation)
    metrics: dict[str, float | None] = {"loss": round(loss, 6), "accuracy": None, "mse": None, "mae": None, "r2": None}
    if task == "classification":
        if output_activation == "softmax":
            pred = np.argmax(out, axis=1)
            truth = np.argmax(targets, axis=1) if y_index is None else y_index
        else:
            pred = (out.reshape(-1) >= 0.5).astype(np.float64)
            truth = targets.reshape(-1)
        metrics["accuracy"] = round(float(np.mean(pred == truth)), 6)
    else:
        diff = out - targets
        metrics["mse"] = round(float(np.mean(diff**2)), 6)
        metrics["mae"] = round(float(np.mean(np.abs(diff))), 6)
        denom = float(np.sum((targets - np.mean(targets)) ** 2))
        metrics["r2"] = round(float(1.0 - np.sum(diff**2) / denom), 6) if denom > EPS else None
    return metrics


# --------------------------------------------------------------------------- optimiseurs
class Optimizer:
    """Descente de gradient stochastique ou Adam, avec taux d'apprentissage modifiable."""

    def __init__(self, params: list[dict[str, np.ndarray]], name: str = "adam", lr: float = 0.01, beta1: float = 0.9, beta2: float = 0.999) -> None:
        if name not in OPTIMIZERS:
            raise ValueError("Optimiseur inconnu.")
        self.name = name
        self.lr = float(lr)
        self.beta1 = beta1
        self.beta2 = beta2
        self.epsilon = 1e-8
        self.t = 0
        self.m = [{"W": np.zeros_like(p["W"]), "b": np.zeros_like(p["b"])} for p in params]
        self.v = [{"W": np.zeros_like(p["W"]), "b": np.zeros_like(p["b"])} for p in params]

    def step(self, params: list[dict[str, np.ndarray]], grads: list[dict[str, np.ndarray]]) -> None:
        self.t += 1
        if self.name == "sgd":
            for layer, grad in zip(params, grads):
                layer["W"] -= self.lr * grad["W"]
                layer["b"] -= self.lr * grad["b"]
            return
        correction1 = 1.0 - self.beta1**self.t
        correction2 = 1.0 - self.beta2**self.t
        for index, (layer, grad) in enumerate(zip(params, grads)):
            for key in ("W", "b"):
                self.m[index][key] = self.beta1 * self.m[index][key] + (1.0 - self.beta1) * grad[key]
                self.v[index][key] = self.beta2 * self.v[index][key] + (1.0 - self.beta2) * (grad[key] ** 2)
                m_hat = self.m[index][key] / correction1
                v_hat = self.v[index][key] / correction2
                layer[key] -= self.lr * m_hat / (np.sqrt(v_hat) + self.epsilon)


# --------------------------------------------------------------------------- sérialisation NPZ
def save_npz(path: Path, params: list[dict[str, np.ndarray]]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    arrays: dict[str, np.ndarray] = {}
    for index, layer in enumerate(params):
        arrays[f"W{index}"] = np.asarray(layer["W"], dtype=np.float64)
        arrays[f"b{index}"] = np.asarray(layer["b"], dtype=np.float64)
    tmp = path.with_suffix(path.suffix + ".tmp.npz")
    np.savez_compressed(tmp, **arrays)
    os.replace(tmp, path)


def load_npz(path: Path) -> list[dict[str, np.ndarray]]:
    if not path.is_file():
        raise FileNotFoundError(f"Poids introuvables : {path.name}")
    with np.load(path, allow_pickle=False) as data:
        index = 0
        params: list[dict[str, np.ndarray]] = []
        while f"W{index}" in data:
            params.append({"W": np.asarray(data[f"W{index}"], dtype=np.float64), "b": np.asarray(data[f"b{index}"], dtype=np.float64)})
            index += 1
    if not params:
        raise ValueError("Fichier de poids vide ou invalide.")
    return params


# --------------------------------------------------------------------------- visualisation
def _pick_indices(count: int, limit: int) -> list[int]:
    if count <= limit:
        return list(range(count))
    if limit <= 1:
        return [0]
    return sorted({int(round(i * (count - 1) / (limit - 1))) for i in range(limit)})


def network_snapshot(
    params: list[dict[str, np.ndarray]],
    sample_input: np.ndarray,
    *,
    hidden_activation: str,
    output_activation: str,
    feature_names: list[str] | None = None,
    labels: list[str] | None = None,
    max_neurons: int = 20,
    max_connections: int = 2400,
) -> dict[str, Any]:
    """Construit un instantané JSON du réseau (neurones, biais, activations, poids)."""
    x = np.asarray(sample_input, dtype=np.float64).reshape(1, -1)
    activations, _ = forward(params, x, hidden_activation, output_activation)
    layer_count = len(params) + 1
    selected: list[list[int]] = []
    for layer_index in range(layer_count):
        size = activations[layer_index].shape[1]
        selected.append(_pick_indices(size, max_neurons))
    truncated_layers = any(activations[i].shape[1] > max_neurons for i in range(layer_count))

    layers: list[dict[str, Any]] = []
    for layer_index in range(layer_count):
        is_input = layer_index == 0
        is_output = layer_index == layer_count - 1
        kind = "input" if is_input else ("output" if is_output else "hidden")
        neurons: list[dict[str, Any]] = []
        for neuron_index in selected[layer_index]:
            value = float(activations[layer_index][0, neuron_index])
            bias = 0.0 if is_input else float(params[layer_index - 1]["b"][neuron_index])
            label: str | None = None
            if is_input and feature_names and neuron_index < len(feature_names):
                label = feature_names[neuron_index]
            elif is_output and labels and neuron_index < len(labels):
                label = labels[neuron_index]
            neurons.append(
                {
                    "index": neuron_index,
                    "label": label or (f"x{neuron_index + 1}" if is_input else f"{'s' if is_output else 'h'}{neuron_index + 1}"),
                    "value": round(value, 6),
                    "bias": round(bias, 6),
                    "activation": "entrée" if is_input else ("sortie" if is_output else hidden_activation),
                }
            )
        layers.append({"index": layer_index, "kind": kind, "size": int(activations[layer_index].shape[1]), "neurons": neurons})

    connections: list[dict[str, Any]] = []
    weights_truncated = False
    for layer_index, layer in enumerate(params):
        src_selected = selected[layer_index]
        dst_selected = selected[layer_index + 1]
        W = layer["W"]
        for i_pos, src in enumerate(src_selected):
            for j_pos, dst in enumerate(dst_selected):
                if len(connections) >= max_connections:
                    weights_truncated = True
                    break
                weight = float(W[src, dst])
                connections.append(
                    {
                        "layer": layer_index,
                        "from": i_pos,
                        "to": j_pos,
                        "from_index": src,
                        "to_index": dst,
                        "weight": round(weight, 6),
                        "contribution": round(weight * float(activations[layer_index][0, src]), 6),
                    }
                )
            if weights_truncated:
                break
        if weights_truncated:
            break

    output_values = [round(float(v), 6) for v in activations[-1][0]]
    result: dict[str, Any] = {
        "layers": layers,
        "connections": connections,
        "outputs": output_values,
        "input_values": [round(float(v), 6) for v in activations[0][0]],
        "truncated": truncated_layers or weights_truncated,
        "max_neurons": max_neurons,
        "max_connections": max_connections,
    }
    if labels and len(output_values) == len(labels):
        best = int(np.argmax(output_values))
        result["prediction"] = {"label": labels[best], "confidence": output_values[best]}
    elif labels and len(labels) == 2 and len(output_values) == 1:
        prob = output_values[0]
        result["prediction"] = {"label": labels[1] if prob >= 0.5 else labels[0], "confidence": max(prob, 1.0 - prob)}
    elif len(output_values) == 1:
        result["prediction"] = {"label": f"{output_values[0]:.4f}", "confidence": None}
    return result
