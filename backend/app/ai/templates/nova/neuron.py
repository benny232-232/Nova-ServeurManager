"""NIVEAU 1 — Un neurone artificiel qui apprend (projet NOVA).

Un neurone calcule :
    z = w1*x1 + w2*x2 + ... + wn*xn + b      (somme pondérée)
    a = f(z)                                  (fonction d'activation)

Apprentissage (descente de gradient) :
    Si la sortie utilise la sigmoïde et la perte l'entropie croisée binaire (BCE) :
        dL/dz = a - y                         (gradient, très simple)
    Sinon (perte MSE) :
        dL/dz = 2 * (a - y) * f'(z) / n
    Puis :
        w <- w - lr * dL/dz * x
        b <- b - lr * dL/dz

Lancement : python neuron.py
"""
from __future__ import annotations

import numpy as np

from activations import get_activation, sigmoid

LEARNING_RATE = 0.5


class Neuron:
    """Neurone artificiel : entrées, poids, biais, somme pondérée, activation, perte, dérivée."""

    def __init__(self, n_inputs: int, activation: str = "sigmoid", seed: int = 42) -> None:
        rng = np.random.default_rng(seed)
        self.weights = rng.normal(0.0, 0.5, size=n_inputs)
        self.bias = 0.0
        self.activation_name = activation
        self.activation, self.activation_derivative = get_activation(activation)

    # ---------------------------------------------------------------- propagation avant
    def forward_detailed(self, inputs: np.ndarray) -> dict[str, np.ndarray | float]:
        x = np.asarray(inputs, dtype=np.float64)
        weighted_sum = float(np.dot(self.weights, x) + self.bias)  # z
        output = float(np.asarray(self.activation(np.array(weighted_sum))).reshape(-1)[0])  # a
        return {"inputs": x, "weighted_sum": weighted_sum, "output": output}

    def forward(self, inputs: np.ndarray) -> float:
        """Prédiction : a = f(w·x + b)."""
        return float(self.forward_detailed(inputs)["output"])

    # ---------------------------------------------------------------- perte
    def loss(self, inputs: np.ndarray, expected: float) -> float:
        """Perte quadratique moyenne (MSE) : (prédiction − attendu)²."""
        prediction = self.forward(inputs)
        return float((prediction - expected) ** 2)

    # ---------------------------------------------------------------- apprentissage
    def train_step(self, inputs: np.ndarray, expected: float, learning_rate: float = LEARNING_RATE) -> float:
        """Un pas de descente de gradient. Retourne la perte avant mise à jour."""
        detail = self.forward_detailed(inputs)
        x = detail["inputs"]
        a = float(detail["output"])
        z = float(detail["weighted_sum"])
        batch_size = 1.0
        if self.activation_name == "sigmoid":
            # BCE + sigmoïde : la dérivée de la perte par rapport à z vaut (a - y).
            delta = a - expected
            loss = float(-(expected * np.log(max(a, 1e-12)) + (1.0 - expected) * np.log(max(1.0 - a, 1e-12))))
        else:
            derivative = float(np.asarray(self.activation_derivative(np.array(z))).reshape(-1)[0])
            delta = 2.0 * (a - expected) * derivative / batch_size
            loss = (a - expected) ** 2
        self.weights -= learning_rate * delta * x
        self.bias -= learning_rate * delta
        return loss

    def fit(self, examples: list[tuple[list[float], float]], epochs: int = 200, learning_rate: float = LEARNING_RATE) -> None:
        for _ in range(epochs):
            for inputs, expected in examples:
                self.train_step(np.asarray(inputs, dtype=np.float64), float(expected), learning_rate)


def demonstrate_or() -> None:
    """Apprend la fonction OU : sortie 1 si au moins une entrée vaut 1."""
    examples = [([0, 0], 0), ([0, 1], 1), ([1, 0], 1), ([1, 1], 1)]
    neuron = Neuron(n_inputs=2, activation="sigmoid", seed=7)
    print("Avant apprentissage :")
    for inputs, expected in examples:
        print(f"  entrées={inputs} attendu={expected} prédiction={neuron.forward(np.array(inputs, dtype=float)):.3f}")
    neuron.fit(examples, epochs=400, learning_rate=0.5)
    print("\nPoids appris :", np.round(neuron.weights, 3), "biais :", round(neuron.bias, 3))
    print("Après apprentissage :")
    for inputs, expected in examples:
        prediction = neuron.forward(np.array(inputs, dtype=float))
        verdict = "OK" if (prediction >= 0.5) == bool(expected) else "ECHEC"
        print(f"  entrées={inputs} attendu={expected} prédiction={prediction:.3f} -> {verdict}")


if __name__ == "__main__":
    demonstrate_or()
