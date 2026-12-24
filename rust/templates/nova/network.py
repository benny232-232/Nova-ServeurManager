"""NIVEAU 3 — Perceptron multicouche en NumPy (projet NOVA).

- Propagation avant : z = a_prev @ W + b, puis a = activation(z).
- Perte : MSE (régression), BCE (classification binaire, sigmoïde), entropie croisée (softmax).
- Rétropropagation : gradient par règle de dérivation en chaîne.
- Descente de gradient : SGD simple (ou Adam dans train.py).

Lancement : python network.py
"""
from __future__ import annotations

from pathlib import Path

import numpy as np

from activations import get_activation


class MLP:
    """Réseau de neurones entièrement connecté (perceptron multicouche)."""

    def __init__(
        self,
        sizes: list[int],
        hidden_activation: str = "relu",
        output_activation: str = "sigmoid",
        seed: int = 42,
    ) -> None:
        if len(sizes) < 2:
            raise ValueError("Le réseau doit avoir au moins une entrée et une sortie.")
        self.sizes = list(sizes)
        self.hidden_activation_name = hidden_activation
        self.output_activation_name = output_activation
        self.hidden_activation, self.hidden_derivative = get_activation(hidden_activation)
        self.output_activation, _ = get_activation(output_activation)
        rng = np.random.default_rng(seed)
        self.weights: list[np.ndarray] = []
        self.biases: list[np.ndarray] = []
        for fan_in, fan_out in zip(sizes[:-1], sizes[1:]):
            # Initialisation de He pour ReLU, de Xavier sinon.
            scale = np.sqrt(2.0 / fan_in) if hidden_activation == "relu" else np.sqrt(1.0 / fan_in)
            self.weights.append(rng.normal(0.0, scale, size=(fan_in, fan_out)))
            self.biases.append(np.zeros(fan_out, dtype=np.float64))

    # ---------------------------------------------------------------- propagation avant
    def forward(self, X: np.ndarray, cache: bool = False):
        """Calcule les activations de toutes les couches."""
        if X.ndim == 1:
            X = X.reshape(1, -1)
        activations = [np.asarray(X, dtype=np.float64)]
        pre_activations: list[np.ndarray] = []
        last = len(self.weights) - 1
        for index, (W, b) in enumerate(zip(self.weights, self.biases)):
            z = activations[-1] @ W + b
            pre_activations.append(z)
            if index == last:
                a = self.output_activation(z)
            else:
                a = self.hidden_activation(z)
            activations.append(a)
        if cache:
            return activations[-1], {"activations": activations, "pre_activations": pre_activations}
        return activations[-1]

    def predict(self, X: np.ndarray) -> np.ndarray:
        """Prédictions : probabilités (classification) ou valeurs (régression)."""
        return self.forward(X)

    def predict_classes(self, X: np.ndarray) -> np.ndarray:
        out = self.forward(X)
        if self.output_activation_name == "softmax":
            return np.argmax(out, axis=1)
        return (out.reshape(-1) >= 0.5).astype(int)

    # ---------------------------------------------------------------- perte
    def compute_loss(self, output: np.ndarray, targets: np.ndarray, task: str = "classification") -> float:
        output = np.asarray(output, dtype=np.float64)
        targets = np.asarray(targets, dtype=np.float64)
        n = max(1, output.shape[0])
        if task == "regression":
            return float(np.mean((output - targets) ** 2))
        eps = 1e-12
        if self.output_activation_name == "sigmoid":
            p = np.clip(output.reshape(-1), eps, 1.0 - eps)
            y = targets.reshape(-1)
            return float(-np.mean(y * np.log(p) + (1.0 - y) * np.log(1.0 - p)))
        p = np.clip(output, eps, 1.0)
        return float(-np.sum(targets * np.log(p)) / n)

    # ---------------------------------------------------------------- rétropropagation
    def backward(self, cache: dict, targets: np.ndarray, task: str = "classification") -> tuple[list[np.ndarray], list[np.ndarray]]:
        """Retourne (grad_W, grad_b) pour chaque couche par rétropropagation du gradient."""
        activations = cache["activations"]
        pre_activations = cache["pre_activations"]
        output = activations[-1]
        targets = np.asarray(targets, dtype=np.float64)
        n = max(1, output.shape[0])
        last = len(self.weights) - 1

        # Gradient de la perte par rapport à la sortie (avant activation).
        if task == "regression":
            delta = 2.0 * (output - targets) / n
        elif self.output_activation_name == "sigmoid":
            delta = (output - targets.reshape(output.shape)) / n
        else:  # softmax + entropie croisée
            delta = (output - targets) / n

        grad_W: list[np.ndarray] = [np.zeros_like(W) for W in self.weights]
        grad_b: list[np.ndarray] = [np.zeros_like(b) for b in self.biases]
        for index in range(last, -1, -1):
            grad_W[index] = activations[index].T @ delta
            grad_b[index] = np.sum(delta, axis=0)
            if index > 0:
                delta_prev = delta @ self.weights[index].T
                derivative = self.hidden_derivative(pre_activations[index - 1])
                delta = delta_prev * derivative
        return grad_W, grad_b

    def sgd_step(self, X: np.ndarray, y: np.ndarray, learning_rate: float, task: str = "classification") -> float:
        output, cache = self.forward(X, cache=True)
        loss = self.compute_loss(output, y, task)
        grad_W, grad_b = self.backward(cache, y, task)
        for index in range(len(self.weights)):
            self.weights[index] -= learning_rate * grad_W[index]
            self.biases[index] -= learning_rate * grad_b[index]
        return loss

    def fit(
        self,
        X: np.ndarray,
        y: np.ndarray,
        epochs: int = 200,
        learning_rate: float = 0.1,
        batch_size: int = 16,
        task: str = "classification",
        seed: int = 42,
        verbose: bool = False,
    ) -> list[float]:
        """Entraînement par mini-lots (SGD). Retourne l'historique de la perte."""
        rng = np.random.default_rng(seed)
        X = np.asarray(X, dtype=np.float64)
        y = np.asarray(y, dtype=np.float64)
        history: list[float] = []
        for epoch in range(1, epochs + 1):
            order = rng.permutation(len(X))
            epoch_loss = 0.0
            batches = 0
            for start in range(0, len(X), max(1, batch_size)):
                idx = order[start : start + max(1, batch_size)]
                epoch_loss += self.sgd_step(X[idx], y[idx], learning_rate, task)
                batches += 1
            mean_loss = epoch_loss / max(1, batches)
            history.append(mean_loss)
            if verbose and (epoch == 1 or epoch % 50 == 0 or epoch == epochs):
                print(f"époque {epoch:3d}/{epochs} | loss {mean_loss:.4f}")
        return history

    # ---------------------------------------------------------------- sauvegarde
    def save(self, path: str | Path) -> None:
        """Sauvegarde les poids au format NPZ (tableaux NumPy compressés)."""
        path = Path(path)
        path.parent.mkdir(parents=True, exist_ok=True)
        arrays = {}
        for index, (W, b) in enumerate(zip(self.weights, self.biases)):
            arrays[f"W{index}"] = W
            arrays[f"b{index}"] = b
        np.savez_compressed(path, **arrays)

    def load(self, path: str | Path) -> None:
        with np.load(path) as data:
            for index in range(len(self.weights)):
                self.weights[index] = np.asarray(data[f"W{index}"], dtype=np.float64)
                self.biases[index] = np.asarray(data[f"b{index}"], dtype=np.float64)


def demonstrate_xor() -> None:
    """Apprend XOR : impossible pour un neurone seul, réussi par un réseau 2 → 8 → 1."""
    X = np.array([[0, 0], [0, 1], [1, 0], [1, 1]], dtype=np.float64)
    y = np.array([[0], [1], [1], [0]], dtype=np.float64)
    network = MLP([2, 8, 1], hidden_activation="relu", output_activation="sigmoid", seed=3)
    history = network.fit(X, y, epochs=600, learning_rate=0.1, batch_size=4)
    print(f"Perte initiale : {history[0]:.4f} | perte finale : {history[-1]:.4f}")
    probabilities = network.predict(X).reshape(-1)
    for row, expected, probability in zip(X, y.reshape(-1), probabilities):
        prediction = 1 if probability >= 0.5 else 0
        print(f"  {int(row[0])} XOR {int(row[1])} = {prediction} (attendu {int(expected)}, probabilité {probability:.3f})")
    all_ok = bool((network.predict_classes(X).reshape(-1) == y.reshape(-1)).all())
    print("Réseau :", " → ".join(str(s) for s in network.sizes), "| paramètres :", sum(w.size + b.size for w, b in zip(network.weights, network.biases)))
    print("XOR appris :", "OUI" if all_ok else "NON")


if __name__ == "__main__":
    demonstrate_xor()
