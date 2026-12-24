"""Assistant de développement NOVA AI Studio.

Assistant LOCAL et déterministe (aucun service externe, aucune clé API) :
- explique les erreurs Python courantes (tracebacks) ;
- explique les formules et notions de l'apprentissage automatique ;
- analyse un script (fonctions, classes, imports, complexité, mauvaises pratiques) ;
- propose des pistes d'amélioration.

Il ne modifie JAMAIS le code : ses réponses sont des suggestions en texte.
"""
from __future__ import annotations

import ast
import re
import unicodedata
from typing import Any

DISCLAIMER = (
    "Assistant local déterministe (règles et analyse statique, pas un grand modèle de langage). "
    "Ses réponses sont des explications et des suggestions : aucun code n'est modifié ni exécuté automatiquement."
)

ERRORS: dict[str, tuple[str, str]] = {
    "SyntaxError": ("Le code Python n'est pas syntaxiquement valide.", "Vérifiez la ligne indiquée : parenthèse/accolade non fermée, deux-points manquant après if/for/def, ou indentation incohérente."),
    "IndentationError": ("L'indentation (espaces en début de ligne) n'est pas cohérente.", "Utilisez 4 espaces par niveau, jamais de tabulation mélangée aux espaces."),
    "TabError": ("Tabulations et espaces sont mélangés.", "Configurez l'éditeur sur 4 espaces et reformatez le fichier."),
    "NameError": ("Un nom (variable ou fonction) est utilisé avant d'être défini ou n'existe pas.", "Vérifiez l'orthographe, définissez la variable avant usage, ou importez le module nécessaire."),
    "UnboundLocalError": ("Une variable locale est utilisée avant de recevoir une valeur.", "Initialisez-la avant le bloc conditionnel, ou vérifiez que la branche exécutée l'assigne bien."),
    "TypeError": ("Une opération reçoit un type de donnée incompatible.", "Vérifiez les types avec print(type(x)) ou isinstance() : par exemple une chaîne '3' ne s'additionne pas à l'entier 3 (utilisez int('3') ou float('3'))."),
    "ValueError": ("La valeur reçue a le bon type mais un contenu inacceptable.", "Vérifiez la valeur : float('abc') ou int('') échouent ; contrôlez les données avec try/except et affichez la valeur fautive."),
    "ZeroDivisionError": ("Une division par zéro a eu lieu.", "Testez le dénominateur avant de diviser : if denom != 0: ..."),
    "IndexError": ("Un indice de liste ou de tableau dépasse sa taille.", "Rappel : les indices commencent à 0 et le dernier est len(liste) - 1. Vérifiez les boucles range()."),
    "KeyError": ("Une clé absente a été demandée dans un dictionnaire.", "Utilisez dict.get(cle, valeur_par_defaut) ou vérifiez 'cle in dict'."),
    "AttributeError": ("Un objet n'a pas l'attribut ou la méthode demandée.", "Vérifiez le type de l'objet (souvent None) et l'orthographe de l'attribut."),
    "ImportError": ("Un module ou un nom n'a pas pu être importé.", "Vérifiez le nom du module et son installation."),
    "ModuleNotFoundError": ("Le module demandé n'est pas installé dans l'environnement Python utilisé.", "Dans le terminal IA, créez l'environnement du projet puis exécutez : pip install <nom_du_module>."),
    "FileNotFoundError": ("Un fichier demandé est introuvable.", "Utilisez un chemin relatif au projet et vérifiez le nom : le terminal IA s'exécute à la racine du projet."),
    "PermissionError": ("L'accès à un fichier ou dossier est refusé.", "Vérifiez le chemin : les scripts ne tournent jamais en root et restent dans les limites de l'utilisateur du service."),
    "MemoryError": ("La mémoire disponible est insuffisante.", "Réduisez la taille des données, le nombre de neurones ou la taille des lots (batch)."),
    "RecursionError": ("Une fonction s'appelle elle-même trop profondément.", "Ajoutez une condition d'arrêt (cas de base) à la récursion."),
    "OverflowError": ("Un calcul dépasse les limites numériques.", "Normalisez les données ou utilisez une échelle plus adaptée."),
    "AssertionError": ("Une vérification assert a échoué.", "Lisez le message de l'assertion : une hypothèse du programme est fausse."),
    "RuntimeError": ("Erreur d'exécution générique.", "Lisez le message complet et la dernière ligne du traceback."),
    "StopIteration": ("Un itérateur est épuisé.", "Utilisez une boucle for ou next(iterateur, valeur_par_defaut)."),
    "ValueError: NaN": ("Une valeur NaN (non numérique) a été rencontrée.", "Vérifiez les divisions par zéro et les données manquantes (None, chaînes vides) avant l'entraînement."),
}

KNOWLEDGE: list[dict[str, Any]] = [
    {
        "keys": ["neurone artificiel", "neurone", "perceptron"],
        "title": "Le neurone artificiel",
        "body": (
            "Un neurone artificiel calcule une **somme pondérée** de ses entrées puis applique une **fonction d'activation** :\n\n"
            "    z = w1*x1 + w2*x2 + ... + wn*xn + b\n"
            "    a = f(z)\n\n"
            "- **x** : les entrées (valeurs numériques).\n"
            "- **w** : les poids (ce que le neurone apprend).\n"
            "- **b** : le biais (décalage, comme un seuil réglable).\n"
            "- **f** : l'activation (sigmoïde, ReLU…) qui apporte la non-linéarité.\n\n"
            "Un neurone seul ne peut résoudre que des problèmes linéairement séparables (ET, OU). Pour XOR, il faut plusieurs neurones en couches."
        ),
    },
    {
        "keys": ["poids", "biais", "somme ponderee"],
        "title": "Poids, biais et somme pondérée",
        "body": (
            "La **somme pondérée** est z = Σ wi·xi + b. Chaque poids wi indique l'importance de l'entrée xi :\n"
            "- un poids positif active le neurone quand l'entrée est positive ;\n"
            "- un poids négatif l'inhibe ;\n"
            "- un poids proche de 0 rend l'entrée presque inutile.\n\n"
            "Le **biais** b déplace la décision : avec une sigmoïde, f(0) = 0,5 ; un biais négatif rend le neurone plus difficile à activer. "
            "Pendant l'apprentissage, poids et biais sont ajustés par la règle : paramètre ← paramètre − taux_apprentissage × gradient."
        ),
    },
    {
        "keys": ["sigmoide", "sigmoid"],
        "title": "Fonction sigmoïde",
        "body": (
            "σ(z) = 1 / (1 + e^(−z))\n\n"
            "- Sortie entre 0 et 1 : pratique pour une probabilité (classification binaire).\n"
            "- Dérivée : σ'(z) = σ(z) × (1 − σ(z)).\n"
            "- Limite : pour |z| grand, la dérivée devient proche de 0 (disparition du gradient dans les couches profondes).\n\n"
            "Dans NOVA, elle est souvent utilisée sur la couche de sortie binaire, avec l'entropie croisée binaire (BCE)."
        ),
    },
    {
        "keys": ["relu"],
        "title": "Fonction ReLU",
        "body": (
            "ReLU(z) = max(0, z)\n\n"
            "- Dérivée : 1 si z > 0, sinon 0.\n"
            "- Avantage : simple, rapide, atténue moins le gradient que la sigmoïde → c'est l'activation par défaut des couches cachées.\n"
            "- Limite : un neurone dont z reste négatif « meurt » (gradient nul). Des poids initiaux adaptés (He) limitent ce problème."
        ),
    },
    {
        "keys": ["tanh"],
        "title": "Fonction tangente hyperbolique (tanh)",
        "body": (
            "tanh(z) = (e^z − e^(−z)) / (e^z + e^(−z))\n\n"
            "- Sortie entre −1 et 1, centrée sur 0.\n"
            "- Dérivée : 1 − tanh²(z).\n"
            "- Utile pour des entrées centrées ; comme la sigmoïde, elle sature pour |z| grand."
        ),
    },
    {
        "keys": ["softmax"],
        "title": "Fonction softmax",
        "body": (
            "softmax(zi) = e^(zi) / Σj e^(zj)\n\n"
            "- Transforme un vecteur de scores en probabilités qui somment à 1.\n"
            "- Utilisée sur la couche de sortie pour une classification à plus de deux classes.\n"
            "- Associée à l'entropie croisée catégorielle, elle donne un gradient simple : sortie − cible."
        ),
    },
    {
        "keys": ["perte", "loss", "mse", "erreur quadratique", "entropie croisee", "bce"],
        "title": "Fonctions de perte",
        "body": (
            "La perte mesure l'écart entre la prédiction et la valeur attendue :\n\n"
            "- **MSE** (régression) : L = (1/n) Σ (prédiction − cible)². Dérivée par rapport à la sortie : 2(prédiction − cible)/n.\n"
            "- **Entropie croisée binaire (BCE)** : L = −(1/n) Σ [y·log(p) + (1−y)·log(1−p)], avec sigmoïde en sortie.\n"
            "- **Entropie croisée catégorielle** : L = −(1/n) Σ y·log(p), avec softmax en sortie (y est un encodage one-hot).\n\n"
            "Plus la perte est faible, meilleur est l'ajustement — jusqu'à un risque de surapprentissage."
        ),
    },
    {
        "keys": ["derivee", "derivation", "gradient"],
        "title": "Dérivée et gradient",
        "body": (
            "La **dérivée** mesure la sensibilité d'une fonction à un petit changement de son entrée.\n"
            "Pour un neurone : dL/dw = dL/dz × dz/dw = dL/dz × x, et dL/db = dL/dz.\n\n"
            "Le **gradient** regroupe toutes les dérivées partielles par rapport aux poids et biais. "
            "La descente de gradient se déplace dans la direction opposée au gradient pour réduire la perte : w ← w − lr × dL/dw."
        ),
    },
    {
        "keys": ["retropropagation", "backpropagation", "retro-propagation"],
        "title": "Rétropropagation du gradient",
        "body": (
            "La rétropropagation applique la règle de dérivation en chaîne de la sortie vers l'entrée :\n\n"
            "1. Propagation avant : calculer les activations de chaque couche.\n"
            "2. À la sortie : δL = (sortie − cible) / n (avec MSE+linéaire, BCE+sigmoïde ou entropie croisée+softmax).\n"
            "3. Pour chaque couche l de la fin vers le début : dW = a_(l−1)ᵀ × δ ; db = somme de δ sur le lot ; puis δ_(l−1) = (δ_l × W_lᵀ) ⊙ f'(z_(l−1)).\n"
            "4. Mettre à jour les poids avec l'optimiseur (SGD ou Adam).\n\n"
            "⊙ est le produit terme à terme (produit d'Hadamard)."
        ),
    },
    {
        "keys": ["descente de gradient", "sgd", "adam", "optimiseur", "taux d'apprentissage", "learning rate"],
        "title": "Descente de gradient, SGD, Adam et taux d'apprentissage",
        "body": (
            "- **Descente de gradient** : à chaque étape, on retire au paramètre une fraction du gradient.\n"
            "- **SGD par lots (mini-batch)** : le gradient est estimé sur un petit lot d'exemples (batch), ce qui va vite et ajoute un peu de bruit bénéfique.\n"
            "- **Adam** : adapte un pas par paramètre à partir de la moyenne glissante des gradients et de leurs carrés ; c'est un bon choix par défaut (lr ≈ 0,001 à 0,01).\n"
            "- **Taux d'apprentissage (lr)** : trop grand → la perte oscille ou diverge ; trop petit → l'apprentissage est très lent."
        ),
    },
    {
        "keys": ["epoch", "epoque", "batch", "lot", "accuracy", "exactitude", "validation", "test", "surapprentissage", "overfitting"],
        "title": "Époques, lots, exactitude et jeu de test",
        "body": (
            "- **Époque (epoch)** : un passage complet sur les données d'entraînement.\n"
            "- **Batch** : sous-ensemble d'exemples utilisé pour calculer un gradient avant chaque mise à jour.\n"
            "- **Exactitude (accuracy)** : proportion de prédictions correctes en classification.\n"
            "- **Jeu de validation** : exemples non utilisés pour l'apprentissage, servant à suivre la généralisation pendant l'entraînement.\n"
            "- **Jeu de test** : gardé pour la fin, il donne une estimation honnête des performances.\n"
            "- **Surapprentissage** : la perte d'entraînement baisse mais la perte de validation remonte. Remèdes : plus de données, moins de neurones, régularisation, arrêt précoce."
        ),
    },
    {
        "keys": ["normalisation", "standardisation", "one-hot", "encodage"],
        "title": "Normalisation et encodage one-hot",
        "body": (
            "- **Normalisation (standardisation)** : x' = (x − moyenne) / écart-type. Les entrées centrées et à l'échelle 1 accélèrent et stabilisent l'apprentissage.\n"
            "- **One-hot** : une étiquette parmi K classes devient un vecteur de K zéros avec un 1 à la position de la classe (ex. chat → [0, 0, 1]).\n"
            "- Pour un texte : **tokenisation** (découpage en mots), **vocabulaire**, **sac de mots** (comptage des mots) ou **n-grammes** sont les premières étapes du traitement du langage."
        ),
    },
    {
        "keys": ["perceptron multicouche", "mlp", "reseau de neurones", "couche cachee", "couches"],
        "title": "Perceptron multicouche (MLP)",
        "body": (
            "Un MLP enchaîne plusieurs couches de neurones :\n"
            "- **couche d'entrée** : une valeur par variable d'entrée ;\n"
            "- **couches cachées** : plusieurs neurones avec une activation non linéaire (ReLU, tanh…) ;\n"
            "- **couche de sortie** : sigmoïde (binaire), softmax (multi-classes) ou linéaire (régression).\n\n"
            "Le théorème d'approximation universelle dit qu'un réseau à une couche cachée suffisamment large peut approcher des fonctions continues — mais plus de profondeur aide à composer des représentations. Un MLP ne traite pas nativement la structure spatiale (images → CNN) ni séquentielle (texte → RNN/Transformers), qui sont des architectures évolutives non incluses dans NOVA."
        ),
    },
    {
        "keys": ["classification", "regression"],
        "title": "Classification et régression",
        "body": (
            "- **Classification** : prédire une catégorie (oui/non, chat/chien/oiseau). Sorties : sigmoïde (2 classes) ou softmax (> 2 classes). Métriques : exactitude, perte d'entropie croisée.\n"
            "- **Régression** : prédire un nombre continu (prix, température). Sortie linéaire. Métriques : MSE, MAE, R².\n\n"
            "L'exactitude n'a pas de sens en régression : on utilise l'erreur (MSE) et le R²."
        ),
    },
    {
        "keys": ["traitement du langage", "nlp", "texte", "tokenisation", "sac de mots", "bag of words", "tf-idf", "tfidf", "ngramme", "n-gramme"],
        "title": "Traitement du langage — briques de base",
        "body": (
            "Les fichiers texte sont importables comme datasets (colonne « text »). Pour apprendre sur du texte :\n"
            "1. **Tokeniser** : minuscules + découpage en mots (voir text.py : tokenize).\n"
            "2. **Vocabulaire** : dictionnaire mot → indice, en ignorant les mots rares.\n"
            "3. **Sac de mots (bag of words)** : vecteur de comptage par document (bag_of_words).\n"
            "4. **N-grammes** : suites de mots (bigrammes) pour capter un peu d'ordre.\n"
            "5. **TF-IDF** : pondère les mots fréquents dans un document mais rares ailleurs.\n\n"
            "Ces représentations numériques peuvent ensuite alimenter le MLP de NOVA. Un vrai modèle de langage génératif (transformeur) est un objectif avancé non implémenté."
        ),
    },
    {
        "keys": ["gpu", "cuda", "nvidia", "materiel", "ram", "cpu"],
        "title": "Matériel et limites",
        "body": (
            "Le serveur Fedora de NOVA AI Studio (Intel Core i5-6200, 16 Go de RAM, SSD 256 Go) n'est pas supposé posséder de GPU CUDA. "
            "Les calculs sont donc réalisés sur le processeur avec NumPy, en limitant les threads BLAS et la mémoire allouée. "
            "Pour de grands réseaux, un GPU serait nécessaire (PyTorch éventuellement) ; pour progresser sur NOVA, commencez petit : "
            "perceptron → MLP 2→8→1 (XOR) → jeux de données réels normalisés."
        ),
    },
]

SHELL_HINTS = [
    (r"\bpython\b|\bpython3\b", "python train.py — lance un script du projet (l'environnement du projet est utilisé s'il existe)."),
    (r"\bpip\b", "pip install numpy — installe un paquet dans l'environnement isolé du projet (nécessite le venv du projet)."),
]


def _normalize(text: str) -> str:
    raw = unicodedata.normalize("NFKD", text.lower()).encode("ascii", "ignore").decode("ascii")
    return re.sub(r"\s+", " ", raw)


def _clean_question(question: str) -> str:
    return (question or "").strip()[:4000]


def _parse_traceback(error_text: str) -> dict[str, Any]:
    text = (error_text or "").strip()
    lines = [line.rstrip() for line in text.splitlines() if line.strip()]
    last = lines[-1] if lines else ""
    match = re.match(r"^([A-Za-z_][A-Za-z0-9_.]*(?:Error|Exception|Warning|Exit|Iteration|Interrupt))(?::\s*(.*))?$", last)
    exc_type, exc_msg = ("UnknownError", last)
    if match:
        full_name = match.group(1)
        exc_msg = (match.group(2) or "").strip()
        exc_type = full_name.split(".")[-1]
    if exc_type not in ERRORS and exc_type.endswith("Error"):
        base = exc_type
        if base not in ERRORS:
            exc_type = base
    location = None
    for line in reversed(lines):
        frame = re.search(r'File "([^"]+)", line (\d+)', line)
        if frame:
            location = {"file": frame.group(1), "line": int(frame.group(2))}
            break
    code_line = None
    if len(lines) >= 2 and location:
        candidate = lines[-2].strip()
        if candidate and not candidate.startswith(("File ", "Traceback", "During handling", "The above")):
            code_line = candidate[:200]
    return {"type": exc_type, "message": exc_msg[:500], "line": location["line"] if location else None, "file": location["file"] if location else None, "code_line": code_line}


def explain_error(error_text: str, code: str | None = None) -> dict[str, Any]:
    info = _parse_traceback(error_text)
    known = ERRORS.get(info["type"])
    if known is None:
        for key, value in ERRORS.items():
            if info["type"].endswith(key):
                known = value
                break
    if known is not None:
        meaning, advice = known
    elif info["type"] == "UnknownError":
        meaning, advice = ("Aucune exception Python reconnaissable n'a été trouvée dans le texte fourni.", "Collez le message d'erreur complet (traceback) ou vérifiez qu'un script a bien été exécuté.")
    else:
        meaning = f"Exception Python de type {info['type']}."
        advice = "Lisez le message, repérez la dernière ligne du traceback (fichier et numéro de ligne) et vérifiez les valeurs juste avant cette ligne."
    parts = [f"**{info['type']}** — {meaning}"]
    if info["message"]:
        parts.append(f"Message : `{info['message']}`")
    if info["file"] or info["line"]:
        parts.append(f"Emplacement : ligne {info['line'] or '?'}" + (f" de `{info['file']}`" if info["file"] else ""))
    if info["code_line"]:
        parts.append(f"Code concerné :\n\n    {info['code_line']}")
    parts.append(f"**Piste de correction :** {advice}")
    suggestions = [advice]
    if code and info["line"] and info["line"] <= len(code.splitlines()):
        line_text = code.splitlines()[info["line"] - 1].strip()
        if line_text:
            suggestions.append(f"Relisez la ligne {info['line']} : {line_text[:160]}")
    return {
        "mode": "explain_error",
        "answer": "\n\n".join(parts),
        "suggestions": suggestions,
        "error": info,
        "applied": False,
        "disclaimer": DISCLAIMER,
    }


def explain_formula(question: str) -> dict[str, Any]:
    norm = _normalize(question)
    scored: list[tuple[int, dict[str, Any]]] = []
    for entry in KNOWLEDGE:
        score = sum(1 for key in entry["keys"] if key in norm)
        if score:
            scored.append((score, entry))
    scored.sort(key=lambda item: item[0], reverse=True)
    selected = [entry for _, entry in scored[:3]]
    if selected:
        answer = "\n\n---\n\n".join(f"### {entry['title']}\n\n{entry['body']}" for entry in selected)
        suggestions = [f"Étudier : {entry['title']}" for entry in selected]
    else:
        answer = (
            "Je n'ai pas reconnu de notion précise dans votre question. Je peux expliquer : le neurone artificiel, les poids et le biais, "
            "les activations (sigmoïde, ReLU, tanh, softmax), les pertes (MSE, entropie croisée), la dérivée, la rétropropagation, "
            "la descente de gradient, le taux d'apprentissage, les époques et lots, la normalisation, le perceptron multicouche, "
            "la classification/régression et les bases du traitement du langage.\n\nReformulez avec l'un de ces termes."
        )
        suggestions = ["Que fait la fonction sigmoïde ?", "Explique la rétropropagation", "Qu'est-ce que l'entropie croisée ?", "Comment éviter le surapprentissage ?"]
    return {"mode": "explain_formula", "answer": answer, "suggestions": suggestions, "applied": False, "disclaimer": DISCLAIMER}


def analyze_code(code: str, filename: str = "script.py") -> dict[str, Any]:
    """Analyse statique sans exécution. Retourne un rapport structuré + texte."""
    text = code or ""
    lines = text.splitlines()
    issues: list[dict[str, Any]] = []
    functions: list[dict[str, Any]] = []
    classes: list[dict[str, Any]] = []
    imports: list[dict[str, Any]] = []
    syntax_error: dict[str, Any] | None = None
    tree: ast.Module | None = None
    try:
        tree = ast.parse(text, filename=filename)
    except SyntaxError as exc:
        syntax_error = {"line": exc.lineno or 1, "column": exc.offset or 1, "message": exc.msg or "Erreur de syntaxe"}
        issues.append({"severity": "error", "line": exc.lineno or 1, "message": f"Erreur de syntaxe : {exc.msg}", "suggestion": "Corrigez la syntaxe avant toute analyse plus poussée (parenthèses, deux-points, indentation)."})

    if tree is not None:
        for node in ast.walk(tree):
            if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
                end = getattr(node, "end_lineno", node.lineno) or node.lineno
                functions.append(
                    {
                        "name": node.name,
                        "line": node.lineno,
                        "length": end - node.lineno + 1,
                        "args": [a.arg for a in node.args.args],
                        "has_docstring": ast.get_docstring(node) is not None,
                        "is_async": isinstance(node, ast.AsyncFunctionDef),
                    }
                )
            elif isinstance(node, ast.ClassDef):
                end = getattr(node, "end_lineno", node.lineno) or node.lineno
                classes.append({"name": node.name, "line": node.lineno, "length": end - node.lineno + 1, "has_docstring": ast.get_docstring(node) is not None})
            elif isinstance(node, ast.Import):
                for alias in node.names:
                    imports.append({"module": alias.name, "alias": alias.asname, "line": node.lineno})
            elif isinstance(node, ast.ImportFrom):
                for alias in node.names:
                    imports.append({"module": node.module or "", "alias": alias.asname or alias.name, "line": node.lineno})
            elif isinstance(node, ast.ExceptHandler):
                if node.type is None:
                    issues.append({"severity": "warning", "line": node.lineno, "message": "except: sans type d'exception (attrape tout, y compris les erreurs de programmation).", "suggestion": "Précisez l'exception attendue : except ValueError as exc: ..."})
            elif isinstance(node, ast.Call):
                func = node.func
                name = func.id if isinstance(func, ast.Name) else (func.attr if isinstance(func, ast.Attribute) else "")
                if name in ("eval", "exec"):
                    issues.append({"severity": "warning", "line": node.lineno, "message": f"Appel à {name}() : exécution de code arbitraire, risqué et difficile à déboguer.", "suggestion": "Remplacez eval/exec par une logique explicite ou ast.literal_eval pour lire une valeur."})
            elif isinstance(node, ast.Compare):
                for op, comparator in zip(node.ops, node.comparators):
                    if isinstance(op, (ast.Is, ast.IsNot)) and isinstance(comparator, ast.Constant) and comparator.value in (None, True, False):
                        continue
                    if isinstance(op, (ast.Eq, ast.NotEq)) and isinstance(comparator, ast.Constant) and comparator.value is None:
                        issues.append({"severity": "info", "line": node.lineno, "message": "Comparaison à None avec == ou !=.", "suggestion": "Utilisez « is None » / « is not None »."})
        for fn in functions:
            if not fn["docstring"] if "docstring" in fn else not fn["has_docstring"]:
                issues.append({"severity": "info", "line": fn["line"], "message": f"La fonction {fn['name']} n'a pas de docstring.", "suggestion": f"Ajoutez une courte description : \"\"\"Rôle de {fn['name']}.\"\"\"."})
            if fn["length"] > 40:
                issues.append({"severity": "warning", "line": fn["line"], "message": f"Fonction {fn['name']} longue ({fn['length']} lignes).", "suggestion": "Découpez-la en petites fonctions d'une seule responsabilité."})
        # Imports inutilisés (heuristique sur les noms).
        body_names: set[str] = set()
        for node in ast.walk(tree):
            if isinstance(node, ast.Name):
                body_names.add(node.id)
            elif isinstance(node, ast.Attribute):
                current: ast.AST = node
                while isinstance(current, ast.Attribute):
                    current = current.value
                if isinstance(current, ast.Name):
                    body_names.add(current.id)
        for imp in imports:
            local_name = imp["alias"] or imp["module"].split(".")[0]
            if local_name and local_name != "*" and local_name not in body_names:
                issues.append({"severity": "warning", "line": imp["line"], "message": f"Import peut-être inutilisé : {imp['module']}.", "suggestion": f"Supprimez l'import « {imp['module']} » s'il ne sert pas."})
        for idx, line in enumerate(lines, start=1):
            stripped = line.strip()
            if "TODO" in stripped or "FIXME" in stripped:
                issues.append({"severity": "info", "line": idx, "message": "Marqueur TODO/FIXME présent.", "suggestion": "Transformez-le en tâche précise ou supprimez-le."})
            if re.search(r"random\.random\(\)|np\.random\.rand\(|numpy\.random\.rand\(", stripped) and "seed" not in text.lower():
                issues.append({"severity": "info", "line": idx, "message": "Nombre aléatoire sans graine fixée : les résultats ne seront pas reproductibles.", "suggestion": "Fixez la graine : np.random.default_rng(42) ou random.seed(42)."})
                break
    if functions and all(fn["name"] != "main" for fn in functions):
        issues.append({"severity": "info", "line": 1, "message": "Aucune fonction main() détectée.", "suggestion": "Structurez le script avec main() et if __name__ == \"__main__\": main()."})
    if not text.strip():
        issues.append({"severity": "info", "line": 1, "message": "Fichier vide.", "suggestion": "Commencez par un petit exemple : un neurone, une fonction d'activation et quelques données."})
    severity_rank = {"error": 0, "warning": 1, "info": 2}
    issues.sort(key=lambda i: (severity_rank.get(i["severity"], 3), i.get("line", 0)))
    counts = {level: sum(1 for i in issues if i["severity"] == level) for level in ("error", "warning", "info")}
    analysis = {
        "filename": filename,
        "lines": len(lines),
        "non_empty_lines": sum(1 for line in lines if line.strip()),
        "syntax_ok": tree is not None,
        "syntax_error": syntax_error,
        "functions": functions,
        "classes": classes,
        "imports": imports,
        "issues": issues[:80],
        "counts": counts,
    }
    out: list[str] = [f"### Analyse de `{filename}`", ""]
    if syntax_error:
        out.append(f"**Erreur de syntaxe** ligne {syntax_error['line']} : {syntax_error['message']}.")
    else:
        out.append(f"Le script est syntaxiquement valide : {len(lines)} lignes, {len(functions)} fonction(s), {len(classes)} classe(s), {len(imports)} import(s).")
    if functions:
        out.append("\n**Fonctions :**\n" + "\n".join(f"- `{fn['name']}({', '.join(fn['args'])})` — ligne {fn['line']}, {fn['length']} ligne(s)" for fn in functions[:20]))
    if classes:
        out.append("\n**Classes :**\n" + "\n".join(f"- `{cls['name']}` — ligne {cls['line']}, {cls['length']} ligne(s)" for cls in classes[:10]))
    if issues:
        out.append(f"\n**Remarques ({counts['error']} erreur(s), {counts['warning']} avertissement(s), {counts['info']} info(s)) :**")
        for issue in issues[:15]:
            out.append(f"- Ligne {issue.get('line', '?')} — {issue['message']} *Suggestion :* {issue['suggestion']}")
    else:
        out.append("\nAucune mauvaise pratique courante détectée par les règles locales.")
    suggestions = [issue["suggestion"] for issue in issues if issue["severity"] in ("error", "warning")][:8]
    if not suggestions:
        suggestions = ["Ajoutez des tests simples (assert) pour vérifier vos fonctions.", "Séparez les données (data.py), le modèle (network.py) et l'entraînement (train.py)."]
    return {"mode": "analyze", "answer": "\n".join(out), "suggestions": suggestions, "analysis": analysis, "applied": False, "disclaimer": DISCLAIMER}


def improve_code(code: str, filename: str = "script.py") -> dict[str, Any]:
    """Pistes d'amélioration concrètes pour un script, sans jamais le modifier ni l'exécuter."""
    text = code or ""
    base = analyze_code(text, filename=filename)
    analysis: dict[str, Any] = base.get("analysis") or {}
    sections: list[str] = [f"### Pistes d'amélioration pour `{filename}`", ""]
    if not text.strip():
        return {
            "mode": "improve",
            "answer": "Le fichier est vide : écrivez d'abord un petit script, puis relancez cette analyse pour obtenir des pistes.",
            "suggestions": ["Commencez par une fonction simple et un test assert."],
            "analysis": analysis,
            "applied": False,
            "disclaimer": DISCLAIMER,
        }
    if not analysis.get("syntax_ok", True):
        err = analysis.get("syntax_error") or {}
        sections.append(f"Le script contient une erreur de syntaxe ligne {err.get('line', '?')} : corrigez-la d'abord, puis relancez cette analyse.")
        suggestions = [issue["suggestion"] for issue in analysis.get("issues", []) if issue.get("severity") == "error"][:4]
        return {"mode": "improve", "answer": "\n".join(sections), "suggestions": suggestions, "analysis": analysis, "applied": False, "disclaimer": DISCLAIMER}

    functions = analysis.get("functions") or []
    classes = analysis.get("classes") or []
    issues = analysis.get("issues") or []
    topics: list[tuple[str, str]] = []
    suggestions: list[str] = []

    missing_doc = [fn for fn in functions if not fn.get("has_docstring")]
    if missing_doc:
        fn = missing_doc[0]
        args = ", ".join(fn.get("args") or [])
        topics.append((f"{len(missing_doc)} fonction(s) sans docstring (ex. `{fn['name']}`).", "Documentez chaque fonction publique en une phrase pour clarifier son rôle."))
        suggestions.append(f'def {fn["name"]}({args}):\n    """Rôle de {fn["name"]}."""\n    ...')

    if functions and not re.search(r'if\s+__name__\s*==\s*["\']__main__["\']\s*:', text):
        entry = "main()" if any(fn.get("name") == "main" for fn in functions) else f"{functions[-1]['name']}()"
        topics.append(("Pas de bloc `if __name__ == \"__main__\":` détecté.", "Séparez la définition des fonctions de leur exécution : le fichier devient importable sans effet de bord."))
        suggestions.append(f'if __name__ == "__main__":\n    {entry}')

    if re.search(r"random\.random\(\)|np\.random\.rand\(|numpy\.random\.rand\(", text) and "seed" not in text.lower() and "default_rng" not in text:
        topics.append(("Tirage aléatoire sans graine fixée.", "Rendez les expériences reproductibles : les mêmes données doivent donner le même résultat."))
        suggestions.append("rng = np.random.default_rng(42)")

    if re.search(r"\b(eval|exec)\s*\(", text):
        topics.append(("Appel à eval()/exec() détecté.", "Remplacez l'exécution dynamique par une logique explicite ou ast.literal_eval()."))
        suggestions.append("import ast\nvaleur = ast.literal_eval(texte)")

    if re.search(r"except\s*:", text):
        topics.append(("Clause except: sans type d'exception.", "Attrapez uniquement les exceptions attendues pour ne pas masquer les bugs."))
        suggestions.append('try:\n    resultat = calcul()\nexcept ValueError as exc:\n    print(f"Valeur invalide : {exc}")')

    if not functions:
        topics.append(("Aucune fonction définie.", "Regroupez la logique dans des fonctions courtes et testables."))
        suggestions.append('def calcul(donnees):\n    """Résume le traitement principal."""\n    return donnees')

    long_fns = [fn for fn in functions if (fn.get("length") or 0) > 40]
    if long_fns:
        fn = long_fns[0]
        topics.append((f"Fonction `{fn['name']}` longue ({fn['length']} lignes).", "Découpez-la en fonctions plus petites, chacune avec une seule responsabilité."))

    if len(re.findall(r"^\s*print\(", text, flags=re.MULTILINE)) >= 6:
        topics.append(("Nombreux print() de suivi.", "Utilisez le module logging pour doser les messages (INFO/DEBUG) au lieu de print()."))
        suggestions.append('import logging\nlogging.basicConfig(level=logging.INFO)\nlogger = logging.getLogger(__name__)')

    if not classes and len(functions) >= 5:
        topics.append(("Beaucoup de fonctions sans classe ni regroupement.", "Si un état (poids, configuration) est partagé, envisagez une petite classe ou un dictionnaire de configuration."))

    if not topics:
        sections.append("Aucune piste évidente détectée par les règles locales : le script est court et lisible.")
        suggestions = [
            "Ajoutez des tests simples (assert) pour verrouiller le comportement.",
            "Relisez les noms de variables : ils doivent décrire la donnée (ex. taux_apprentissage).",
        ]
    else:
        sections.append(f"**{len(topics)} axe(s) d'amélioration relevé(s)** — à vous de choisir, rien n'est appliqué automatiquement :")
        sections.append("")
        for idx, (constat, piste) in enumerate(topics[:8], start=1):
            sections.append(f"{idx}. {constat} *Piste :* {piste}")

    if issues:
        sections.append("")
        sections.append("**Points également signalés par l'analyse statique :**")
        for issue in issues[:6]:
            sections.append(f"- Ligne {issue.get('line', '?')} — {issue['message']}")

    sections.append("")
    sections.append("**Plan de vérification conseillé :**")
    sections.append("1. Appliquez une piste à la fois (copier ou insérer), puis relisez le code.")
    sections.append("2. Enregistrez avec Ctrl+S : chaque sauvegarde crée une révision consultable dans l'historique.")
    sections.append(f"3. Exécutez `python {filename}` dans le terminal IA pour comparer le résultat réel.")

    if not suggestions:
        suggestions = [issue["suggestion"] for issue in issues if issue.get("severity") in ("error", "warning")][:6]
    if not suggestions:
        suggestions = [f"Exécutez `python {filename}` dans le terminal IA pour vérifier le comportement actuel avant de modifier."]
    return {
        "mode": "improve",
        "answer": "\n".join(sections),
        "suggestions": suggestions[:8],
        "analysis": analysis,
        "applied": False,
        "disclaimer": DISCLAIMER,
    }


def explain_function(code: str, name: str | None) -> dict[str, Any]:
    text = code or ""
    try:
        tree = ast.parse(text)
    except SyntaxError as exc:
        return {"mode": "explain_function", "answer": f"Impossible d'analyser le script : erreur de syntaxe ligne {exc.lineno}. Corrigez-la d'abord.", "suggestions": [], "applied": False, "disclaimer": DISCLAIMER}
    targets = [node for node in ast.walk(tree) if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef))]
    if not targets:
        return {"mode": "explain_function", "answer": "Aucune fonction n'a été trouvée dans ce script. L'assistant peut expliquer une fonction dès qu'elle est définie avec `def`.", "suggestions": ["Créez une fonction avec def ma_fonction(parametres):"], "applied": False, "disclaimer": DISCLAIMER}
    if name:
        targets = [fn for fn in targets if fn.name == name]
        if not targets:
            listing = ", ".join(fn.name for fn in ast.walk(ast.parse(text)) if isinstance(fn, (ast.FunctionDef, ast.AsyncFunctionDef)))
            return {"mode": "explain_function", "answer": f"Fonction « {name} » introuvable. Fonctions disponibles : {listing}.", "suggestions": [f"Essayez l'une de ces fonctions : {listing}"], "applied": False, "disclaimer": DISCLAIMER}
    sections: list[str] = []
    for fn in targets[:3]:
        args = [a.arg for a in fn.args.args]
        end = getattr(fn, "end_lineno", fn.lineno) or fn.lineno
        doc = ast.get_docstring(fn)
        calls: set[str] = set()
        returns = 0
        loops = 0
        conditionals = 0
        for node in ast.walk(fn):
            if isinstance(node, ast.Call):
                f = node.func
                calls.add(f.id if isinstance(f, ast.Name) else (f.attr if isinstance(f, ast.Attribute) else "?"))
            elif isinstance(node, ast.Return):
                returns += 1
            elif isinstance(node, (ast.For, ast.While)):
                loops += 1
            elif isinstance(node, ast.If):
                conditionals += 1
        local_vars: list[str] = []
        for node in ast.walk(fn):
            if isinstance(node, ast.Assign):
                for target in node.targets:
                    if isinstance(target, ast.Name) and target.id not in local_vars:
                        local_vars.append(target.id)
        stat = "asynchrone" if isinstance(fn, ast.AsyncFunctionDef) else "synchrone"
        block = [f"### Fonction `{fn.name}`", "", f"- Ligne {fn.lineno} à {end} ({end - fn.lineno + 1} lignes), fonction {stat}."]
        block.append(f"- Paramètres : {', '.join(args) if args else 'aucun'}" + (f" (valeurs par défaut : {len(fn.args.defaults)})" if fn.args.defaults else "") + ".")
        block.append(f"- Docstring : {'oui — ' + doc.splitlines()[0] if doc else 'non (ajoutez-en une pour documenter son rôle).'}")
        if local_vars:
            block.append(f"- Variables locales assignées : {', '.join(local_vars[:15])}.")
        if calls:
            block.append(f"- Fonctions/méthodes appelées : {', '.join(sorted(calls)[:15])}.")
        block.append(f"- Structure : {conditionals} condition(s), {loops} boucle(s), {returns} retour(s)." + (" **Attention : aucun return explicite (la fonction renvoie None).**" if returns == 0 else ""))
        if loops and returns == 0 and any(isinstance(n, ast.Call) and isinstance(n.func, ast.Name) and n.func.id == "print" for n in ast.walk(fn)):
            block.append("- La fonction affiche des résultats avec print() au lieu de renvoyer une valeur : pour la réutiliser dans un entraînement, préférez return.")
        sections.append("\n".join(block))
    answer = "\n\n".join(sections)
    suggestions = ["Ajoutez une docstring et des annotations de type pour clarifier les entrées/sorties.", "Écrivez un petit test (assert) avec une entrée connue pour vérifier le résultat."]
    return {"mode": "explain_function", "answer": answer, "suggestions": suggestions, "applied": False, "disclaimer": DISCLAIMER}


def run_assistant(
    *,
    mode: str,
    question: str = "",
    code: str = "",
    error: str = "",
    function_name: str | None = None,
) -> dict[str, Any]:
    mode = (mode or "general").strip().lower()
    question = _clean_question(question)
    if mode == "explain_error":
        if not error.strip() and question:
            error = question
        return explain_error(error[:12000] or question, code or None)
    if mode == "explain_formula":
        return explain_formula(question or error)
    if mode == "improve":
        return improve_code(code if code.strip() else question, filename="script.py")
    if mode in ("analyze", "analyze_code"):
        if not code.strip():
            code = question
        return analyze_code(code, filename="script.py")
    if mode == "explain_function":
        if not code.strip():
            code = question
        return explain_function(code, function_name)
    if mode in ("explain_concept", "general", "question"):
        if code.strip() and not question.strip():
            return analyze_code(code)
        result = explain_formula(question or code)
        result["mode"] = mode
        return result
    return explain_formula(question or error or code)


__all__ = ["DISCLAIMER", "analyze_code", "explain_error", "explain_formula", "explain_function", "improve_code", "run_assistant"]
