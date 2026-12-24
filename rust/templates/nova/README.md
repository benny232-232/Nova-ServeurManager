# Projet NOVA — mon intelligence artificielle

Ce projet est fourni par NOVA AI Studio pour apprendre et construire NOVA progressivement.

## Contenu

| Fichier | Rôle |
| --- | --- |
| `main.py` | Point d'entrée : premier neurone (fonction ET) et parcours conseillé |
| `neuron.py` | **Niveau 1** : neurone artificiel (entrées, poids, biais, somme pondérée, activation, perte, dérivée, ajustement) |
| `activations.py` | Sigmoïde, ReLU, tanh, linéaire, softmax et leurs dérivées |
| `network.py` | **Niveau 3** : perceptron multicouche (propagation avant, rétropropagation, descente de gradient) |
| `train.py` | **Niveau 2** : entraînement sur un dataset CSV (époques, lots, loss, accuracy, validation, test, Adam/SGD) |
| `data.py` | Chargement CSV, normalisation, séparation entraînement/validation/test, one-hot |
| `text.py` | **Niveau 4 (base)** : tokenisation, vocabulaire, sac de mots, n-grammes, TF-IDF |
| `test.py` | Vérifications automatiques de toutes les briques (`python test.py`) |
| `data/xor.csv` | Dataset jouet : XOR (classification binaire non linéaire) |
| `data/points.csv` | Dataset jouet : régression y ≈ 2x + 1 |
| `data/phrases.csv` | Phrases courtes en français avec intention (base pour le traitement du langage) |
| `docs/guide.md` | Guide pédagogique et formules |

## Commandes utiles (terminal IA)

```bash
python main.py
python neuron.py
python network.py
python data.py
python text.py
python test.py
python train.py
python train.py --data data/points.csv --target y --task regression --epochs 500 --lr 0.05
python train.py --data data/xor.csv --epochs 300 --save results/xor_weights.npz
pip install matplotlib
```

## Environnement Python du projet

Le terminal IA utilise l'environnement de l'hôte par défaut. Créez un environnement isolé du projet
(bouton « Créer l'environnement Python » dans le terminal) pour installer des paquets avec `pip`
sans toucher au système. Les scripts ne tournent jamais en root.

## Étapes suivantes pour faire évoluer NOVA

1. Comprendre et modifier les exemples du neurone (niveau 1).
2. Importer vos propres datasets (onglet Données) et entraîner un MLP (onglet Entraînement).
3. Visualiser les poids et activations (onglet Réseau) puis enregistrer le modèle (onglet Modèles).
4. Utiliser `text.py` pour transformer du texte en nombres avant de l'envoyer au MLP.
5. Comparer les versions de modèles et suivre les expériences dans l'Historique.

> Le traitement du langage avancé (modèles génératifs de type transformeur) et les réseaux convolutifs
> ne sont pas inclus : ils demandent des architectures et des moyens de calcul (GPU) qui dépassent
> le cadre NumPy/CPU de NOVA AI Studio.
