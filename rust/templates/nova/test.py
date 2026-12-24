"""Tests simples du projet NOVA (python test.py).

Vérifie les briques réelles : neurone, réseau, données, texte, entraînement.
Le script renvoie le code de sortie 0 si tout passe, 1 en cas d'échec.
"""
from __future__ import annotations

import sys
import traceback
from pathlib import Path

import numpy as np

BASE_DIR = Path(__file__).resolve().parent
if str(BASE_DIR) not in sys.path:
    sys.path.insert(0, str(BASE_DIR))

from activations import relu, sigmoid, sigmoid_derivative, softmax  # noqa: E402
from data import normalize, to_one_hot, train_val_test_split  # noqa: E402
from network import MLP  # noqa: E402
from neuron import Neuron  # noqa: E402
from text import bag_of_words, build_vocab, load_phrases, tokenize  # noqa: E402
from train import train_network  # noqa: E402

CHECKS = 0


def check(condition: bool, label: str) -> None:
    global CHECKS
    CHECKS += 1
    if not condition:
        raise AssertionError(label)
    print(f"  OK  {label}")


def test_activations() -> None:
    z = np.array([0.0, 1.0, -1.0])
    check(np.allclose(sigmoid(z), [0.5, 0.73105858, 0.26894142]), "sigmoide : valeurs connues")
    check(np.allclose(sigmoid_derivative(z), sigmoid(z) * (1 - sigmoid(z))), "sigmoide : dérivée = σ(z)(1−σ(z))")
    check(np.allclose(relu(np.array([-2.0, 0.0, 3.0])), [0.0, 0.0, 3.0]), "ReLU : max(0, z)")
    probabilities = softmax(np.array([[2.0, 1.0, 0.0]]))
    check(np.isclose(probabilities.sum(), 1.0) and probabilities[0, 0] > probabilities[0, 1] > probabilities[0, 2], "softmax : somme à 1 et ordre conservé")


def test_neuron() -> None:
    neuron = Neuron(n_inputs=2, activation="sigmoid", seed=1)
    neuron.weights = np.array([1.0, -1.0])
    neuron.bias = 0.0
    check(abs(neuron.forward(np.array([2.0, 0.0])) - float(sigmoid(np.array(2.0)))) < 1e-9, "neurone : somme pondérée + biais + activation")
    before = neuron.loss(np.array([1.0, 0.0]), 1.0)
    neuron.train_step(np.array([1.0, 0.0]), 1.0, learning_rate=0.5)
    after = neuron.loss(np.array([1.0, 0.0]), 1.0)
    check(after < before, "neurone : un pas de gradient réduit la perte")
    or_examples = [([0, 0], 0), ([0, 1], 1), ([1, 0], 1), ([1, 1], 1)]
    learner = Neuron(n_inputs=2, activation="sigmoid", seed=7)
    learner.fit(or_examples, epochs=400, learning_rate=0.5)
    correct = sum(1 for x, y in or_examples if (learner.forward(np.array(x, dtype=float)) >= 0.5) == bool(y))
    check(correct == 4, "neurone : apprend la fonction OU (4/4)")


def test_network() -> None:
    X = np.array([[0, 0], [0, 1], [1, 0], [1, 1]], dtype=np.float64)
    y = np.array([[0], [1], [1], [0]], dtype=np.float64)
    network = MLP([2, 8, 1], hidden_activation="relu", output_activation="sigmoid", seed=3)
    check(sum(w.size + b.size for w, b in zip(network.weights, network.biases)) == 2 * 8 + 8 + 8 * 1 + 1, "réseau : nombre de paramètres 2→8→1 = 33")
    # Vérification numérique du gradient (dérivées finies) sur une petite entrée.
    output, cache = network.forward(X, cache=True)
    grad_W, _grad_b = network.backward(cache, y, "classification")
    eps = 1e-6
    original = network.weights[0][0, 0]
    network.weights[0][0, 0] = original + eps
    loss_plus = network.compute_loss(network.forward(X), y, "classification")
    network.weights[0][0, 0] = original - eps
    loss_minus = network.compute_loss(network.forward(X), y, "classification")
    network.weights[0][0, 0] = original
    numeric = (loss_plus - loss_minus) / (2 * eps)
    check(abs(numeric - grad_W[0][0, 0]) < 1e-4, "réseau : rétropropagation vérifiée par différence finie")
    history = network.fit(X, y, epochs=600, learning_rate=0.1, batch_size=4)
    predictions = network.predict_classes(X).reshape(-1)
    check(bool((predictions == y.reshape(-1)).all()) and history[-1] < 0.1, "réseau : XOR appris (4/4, loss < 0.1)")


def test_data() -> None:
    X = np.array([[1.0, 10.0], [2.0, 20.0], [3.0, 30.0]])
    X_norm, mean, std = normalize(X)
    check(np.allclose(X_norm.mean(axis=0), 0.0, atol=1e-9) and np.allclose(std.reshape(-1), [np.std(X[:, 0]), np.std(X[:, 1])]), "données : normalisation (moyenne 0, écart-type 1)")
    train_idx, val_idx, test_idx = train_val_test_split(20, seed=1)
    merged = np.concatenate([train_idx, val_idx, test_idx])
    check(len(train_idx) == 14 and len(val_idx) == 3 and len(test_idx) == 3 and sorted(merged.tolist()) == list(range(20)), "données : séparation 70/15/15 sans doublon")
    one_hot = to_one_hot(np.array([0, 2, 1]), 3)
    check(np.allclose(one_hot.sum(axis=1), 1.0) and one_hot[1, 2] == 1.0, "données : encodage one-hot")


def test_text() -> None:
    items = load_phrases(BASE_DIR / "data" / "phrases.csv")
    check(len(items) >= 20 and len({label for _, label in items}) >= 3, "texte : phrases.csv chargé (≥ 20 phrases, ≥ 3 intentions)")
    texts = [text for text, _ in items]
    vocab = build_vocab(texts)
    bow = bag_of_words(texts, vocab)
    check(bow.shape == (len(texts), len(vocab)) and bow.sum() > 0, "texte : sac de mots de bonne dimension")
    check(tokenize("Bonjour NOVA !") == ["bonjour", "nova"], "texte : tokenisation minuscule")


def test_training_script() -> None:
    result = train_network(BASE_DIR / "data" / "xor.csv", "y", epochs=200, learning_rate=0.05, hidden=[8], verbose=False)
    check(result["test_accuracy"] >= 0.99 and result["test_loss"] < 0.1, "entraînement : XOR réussi via train.py (accuracy ≥ 99%, loss < 0.1)")
    regression = train_network(BASE_DIR / "data" / "points.csv", "y", task="regression", epochs=300, learning_rate=0.05, hidden=[8, 4], verbose=False)
    check(regression["test_r2"] > 0.6 and np.isfinite(regression["test_mse"]), "entraînement : régression sur points.csv (R² > 0.6)")


def main() -> int:
    tests = [test_activations, test_neuron, test_network, test_data, test_text, test_training_script]
    failed = 0
    for test in tests:
        print(f"[{test.__name__}]")
        try:
            test()
        except Exception as exc:  # noqa: BLE001
            failed += 1
            print(f"  ECHEC  {exc}")
            traceback.print_exc()
    print(f"\n{CHECKS} vérifications exécutées, {failed} test(s) en échec.")
    if failed == 0:
        print("OK — le projet NOVA fonctionne.")
    return 0 if failed == 0 else 1


if __name__ == "__main__":
    raise SystemExit(main())
