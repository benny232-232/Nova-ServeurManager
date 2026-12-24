# Guide NOVA — des neurones à l'intelligence artificielle

Ce guide résume les mathématiques utilisées par les scripts du projet NOVA et par le panneau
Entraînement de NOVA AI Studio.

## Niveau 1 — Le neurone artificiel

Un neurone reçoit des entrées `x1…xn`, les pondère, ajoute un biais, puis applique une activation :

    z = w1·x1 + w2·x2 + ... + wn·xn + b
    a = f(z)

| Élément | Rôle | Dans le code |
| --- | --- | --- |
| Entrées `x` | valeurs numériques fournies au neurone | `inputs` |
| Poids `w` | importance de chaque entrée (appris) | `neuron.weights` |
| Biais `b` | seuil réglable (appris) | `neuron.bias` |
| Somme pondérée `z` | `w·x + b` | `weighted_sum` |
| Activation `a` | sortie du neurone `f(z)` | `neuron.forward(x)` |
| Perte `L` | écart avec la valeur attendue `y` | `neuron.loss(x, y)` |

### Fonctions d'activation

| Nom | Formule | Dérivée | Usage |
| --- | --- | --- | --- |
| Sigmoïde | `1 / (1 + e^(−z))` | `σ(z)·(1 − σ(z))` | sortie binaire (probabilité) |
| ReLU | `max(0, z)` | `1 si z > 0 sinon 0` | couches cachées |
| tanh | `(e^z − e^(−z)) / (e^z + e^(−z))` | `1 − tanh²(z)` | couches cachées, sortie centrée |
| Linéaire | `z` | `1` | sortie de régression |
| Softmax | `e^(zi) / Σj e^(zj)` | (avec entropie croisée : `a − y`) | sortie multi-classes |

### Fonctions de perte

- **MSE (régression)** : `L = (1/n) Σ (a − y)²` ; dérivée par rapport à `a` : `2(a − y)/n`.
- **BCE (classification binaire, sigmoïde)** : `L = −(1/n) Σ [y·ln(a) + (1 − y)·ln(1 − a)]` ;
  la dérivée par rapport à `z` vaut simplement `a − y`.
- **Entropie croisée catégorielle (softmax)** : `L = −(1/n) Σ y·ln(a)` (y en one-hot) ; `dL/dz = a − y`.

### Ajustement des poids (descente de gradient)

    w ← w − lr · (dL/dw)
    b ← b − lr · (dL/db)

Pour un neurone sigmoïde + BCE sur un exemple :

    dL/dz = a − y
    dL/dw = (a − y) · x
    dL/db = a − y

Le **taux d'apprentissage** `lr` contrôle la taille du pas : trop grand, l'apprentissage diverge ;
trop petit, il est très lent.

## Niveau 2 — Apprentissage

- **Époque (epoch)** : un passage complet sur les données d'entraînement.
- **Lot (batch / mini-batch)** : petit groupe d'exemples utilisé pour estimer le gradient.
- **Loss** : perte moyenne ; elle doit baisser.
- **Accuracy** : proportion de bonnes réponses (classification uniquement ; sans sens en régression).
- **Validation** : données gardées de côté pour vérifier la généralisation pendant l'entraînement.
- **Test** : données jamais vues, utilisées à la fin pour la performance finale.
- **Normalisation** : `x' = (x − moyenne) / écart-type`, calculée sur l'entraînement seulement.

## Niveau 3 — Réseau de neurones (MLP)

    a0 = x
    z1 = a0·W1 + b1 ;  a1 = f(z1)
    z2 = a1·W2 + b2 ;  a2 = f(z2)   (…)
    sortie = g(zL)

- **Propagation avant** : calculer les sorties couche par couche.
- **Rétropropagation** : propager l'erreur de la sortie vers l'entrée :
  `δL = dL/dzL` ; `dW = a_(l−1)ᵀ·δ` ; `db = Σ δ` ; `δ_(l−1) = (δ·W_lᵀ) ⊙ f'(z_(l−1))`.
- **Descente de gradient** : mettre à jour poids et biais avec SGD ou Adam.
- **Adam** : `m = 0,9·m + 0,1·g` ; `v = 0,999·v + 0,001·g²` ; `w ← w − lr·m̂/(√v̂ + ε)`.

XOR n'est pas linéairement séparable : un neurone seul échoue, un MLP 2 → 8 → 1 le réussit
(`python network.py`).

## Niveau 4 — Modèles plus avancés

Implémenté dans NOVA AI Studio (NumPy, CPU) :

- perceptron multicouche (0 à 4 couches cachées, ReLU/tanh/sigmoïde) ;
- classification binaire (sigmoïde), multi-classes (softmax), régression (sortie linéaire) ;
- traitement des données : CSV, JSON, TXT/TSV, normalisation, encodage one-hot, splits ;
- traitement du langage — briques de base : tokenisation, vocabulaire, sac de mots, n-grammes, TF-IDF (`text.py`).

Non implémenté (et non promis par l'interface) : réseaux convolutifs (images), RNN/transformeurs,
modèles génératifs de texte, entraînement GPU/CUDA, apprentissage par renforcement. Ces architectures
sont des évolutions possibles de NOVA, à ajouter plus tard (par exemple avec PyTorch sur une machine
dotée d'un GPU).

## Limites de la machine

Le serveur Fedora cible (i5-6200, 16 Go de RAM, SSD 256 Go, sans GPU CUDA supposé) exécute les calculs
sur le processeur. NOVA AI Studio limite le nombre de tâches simultanées, la mémoire, les threads de
calcul et applique une priorité réduite (`nice`) afin de ne pas perturber le serveur Minecraft.
