"""NOVA AI Studio — point d'entrée du projet NOVA.

Lancement : python main.py
Parcours conseillé : neuron.py (niveau 1) → data.py (niveau 2) → network.py (niveau 3)
→ train.py / test.py → text.py (niveau 4, base du traitement du langage).
"""
from __future__ import annotations

import sys
from pathlib import Path

import numpy as np

BASE_DIR = Path(__file__).resolve().parent
if str(BASE_DIR) not in sys.path:
    sys.path.insert(0, str(BASE_DIR))

from activations import sigmoid  # noqa: E402
from neuron import Neuron  # noqa: E402


def main() -> None:
    print("=== NOVA AI Studio — projet NOVA ===")
    print("numpy", np.__version__, "| dossier :", BASE_DIR.name)
    print()

    # Niveau 1 : un neurone apprend la fonction ET avec la sigmoïde.
    examples = [([0, 0], 0), ([0, 1], 0), ([1, 0], 0), ([1, 1], 1)]
    neuron = Neuron(n_inputs=2, activation="sigmoid", seed=3)
    neuron.fit(examples, epochs=600, learning_rate=0.5)
    print("Niveau 1 — neurone (fonction ET) :")
    print(f"  poids = {np.round(neuron.weights, 3)} | biais = {neuron.bias:.3f}")
    for inputs, expected in examples:
        probability = neuron.forward(np.array(inputs, dtype=float))
        print(f"  {inputs[0]} ET {inputs[1]} → {probability:.3f} (attendu {expected})")
    print(f"  sigma(0) = {float(sigmoid(np.array(0.0))):.3f}")
    print()

    print("Suite du parcours :")
    print("  1. python test.py                    vérifie toutes les briques")
    print("  2. python train.py                   entraîne un MLP sur data/xor.csv")
    print("  3. python train.py --data data/points.csv --target y --task regression --epochs 500")
    print("  4. python text.py                    tokenisation, sac de mots, TF-IDF")
    print("  5. Onglets Données, Entraînement, Réseau et Modèles de NOVA AI Studio")


if __name__ == "__main__":
    main()
