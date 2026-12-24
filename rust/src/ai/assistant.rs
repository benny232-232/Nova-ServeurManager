//! Assistant de développement NOVA AI Studio.
//!
//! Assistant LOCAL et déterministe (aucun service externe, aucune clé API) :
//! - explique les erreurs Python courantes (tracebacks) ;
//! - explique les formules et notions de l'apprentissage automatique ;
//! - analyse un script (fonctions, classes, imports, complexité, mauvaises pratiques) ;
//! - propose des pistes d'amélioration.
//!
//! Il ne modifie JAMAIS le code : ses réponses sont des suggestions en texte.
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashSet;

pub const DISCLAIMER: &str = "Assistant local déterministe (règles et analyse statique, pas un grand modèle de langage). Ses réponses sont des explications et des suggestions : aucun code n'est modifié ni exécuté automatiquement.";

pub static ERRORS: &[(&str, &str, &str)] = &[
    ("SyntaxError", "Le code Python n'est pas syntaxiquement valide.", "Vérifiez la ligne indiquée : parenthèse/accolade non fermée, deux-points manquant après if/for/def, ou indentation incohérente."),
    ("IndentationError", "L'indentation (espaces en début de ligne) n'est pas cohérente.", "Utilisez 4 espaces par niveau, jamais de tabulation mélangée aux espaces."),
    ("TabError", "Tabulations et espaces sont mélangés.", "Configurez l'éditeur sur 4 espaces et reformatez le fichier."),
    ("NameError", "Un nom (variable ou fonction) est utilisé avant d'être défini ou n'existe pas.", "Vérifiez l'orthographe, définissez la variable avant usage, ou importez le module nécessaire."),
    ("UnboundLocalError", "Une variable locale est utilisée avant de recevoir une valeur.", "Initialisez-la avant le bloc conditionnel, ou vérifiez que la branche exécutée l'assigne bien."),
    ("TypeError", "Une opération reçoit un type de donnée incompatible.", "Vérifiez les types avec print(type(x)) ou isinstance() : par exemple une chaîne '3' ne s'additionne pas à l'entier 3 (utilisez int('3') ou float('3'))."),
    ("ValueError", "La valeur reçue a le bon type mais un contenu inacceptable.", "Vérifiez la valeur : float('abc') ou int('') échouent ; contrôlez les données avec try/except et affichez la valeur fautive."),
    ("ZeroDivisionError", "Une division par zéro a eu lieu.", "Testez le dénominateur avant de diviser : if denom != 0: ..."),
    ("IndexError", "Un indice de liste ou de tableau dépasse sa taille.", "Rappel : les indices commencent à 0 et le dernier est len(liste) - 1. Vérifiez les boucles range()."),
    ("KeyError", "Une clé absente a été demandée dans un dictionnaire.", "Utilisez dict.get(cle, valeur_par_defaut) ou vérifiez 'cle in dict'."),
    ("AttributeError", "Un objet n'a pas l'attribut ou la méthode demandée.", "Vérifiez le type de l'objet (souvent None) et l'orthographe de l'attribut."),
    ("ImportError", "Un module ou un nom n'a pas pu être importé.", "Vérifiez le nom du module et son installation."),
    ("ModuleNotFoundError", "Le module demandé n'est pas installé dans l'environnement Python utilisé.", "Dans le terminal IA, créez l'environnement du projet puis exécutez : pip install <nom_du_module>."),
    ("FileNotFoundError", "Un fichier demandé est introuvable.", "Utilisez un chemin relatif au projet et vérifiez le nom : le terminal IA s'exécute à la racine du projet."),
    ("PermissionError", "L'accès à un fichier ou dossier est refusé.", "Vérifiez le chemin : les scripts ne tournent jamais en root et restent dans les limites de l'utilisateur du service."),
    ("MemoryError", "La mémoire disponible est insuffisante.", "Réduisez la taille des données, le nombre de neurones ou la taille des lots (batch)."),
    ("RecursionError", "Une fonction s'appelle elle-même trop profondément.", "Ajoutez une condition d'arrêt (cas de base) à la récursion."),
    ("OverflowError", "Un calcul dépasse les limites numériques.", "Normalisez les données ou utilisez une échelle plus adaptée."),
    ("AssertionError", "Une vérification assert a échoué.", "Lisez le message de l'assertion : une hypothèse du programme est fausse."),
    ("RuntimeError", "Erreur d'exécution générique.", "Lisez le message complet et la dernière ligne du traceback."),
    ("StopIteration", "Un itérateur est épuisé.", "Utilisez une boucle for ou next(iterateur, valeur_par_defaut)."),
    ("ValueError: NaN", "Une valeur NaN (non numérique) a été rencontrée.", "Vérifiez les divisions par zéro et les données manquantes (None, chaînes vides) avant l'entraînement."),
];

pub struct Knowledge {
    pub keys: &'static [&'static str],
    pub title: &'static str,
    pub body: &'static str,
}

pub static KNOWLEDGE: &[Knowledge] = &[
    Knowledge {
        keys: &["neurone artificiel", "neurone", "perceptron"],
        title: "Le neurone artificiel",
        body: r#"Un neurone artificiel calcule une **somme pondérée** de ses entrées puis applique une **fonction d'activation** :

    z = w1*x1 + w2*x2 + ... + wn*xn + b
    a = f(z)

- **x** : les entrées (valeurs numériques).
- **w** : les poids (ce que le neurone apprend).
- **b** : le biais (décalage, comme un seuil réglable).
- **f** : l'activation (sigmoïde, ReLU…) qui apporte la non-linéarité.

Un neurone seul ne peut résoudre que des problèmes linéairement séparables (ET, OU). Pour XOR, il faut plusieurs neurones en couches."#,
    },
    Knowledge {
        keys: &["poids", "biais", "somme ponderee"],
        title: "Poids, biais et somme pondérée",
        body: r#"La **somme pondérée** est z = Σ wi·xi + b. Chaque poids wi indique l'importance de l'entrée xi :
- un poids positif active le neurone quand l'entrée est positive ;
- un poids négatif l'inhibe ;
- un poids proche de 0 rend l'entrée presque inutile.

Le **biais** b déplace la décision : avec une sigmoïde, f(0) = 0,5 ; un biais négatif rend le neurone plus difficile à activer. Pendant l'apprentissage, poids et biais sont ajustés par la règle : paramètre ← paramètre − taux_apprentissage × gradient."#,
    },
    Knowledge {
        keys: &["sigmoide", "sigmoid"],
        title: "Fonction sigmoïde",
        body: r#"σ(z) = 1 / (1 + e^(−z))

- Sortie entre 0 et 1 : pratique pour une probabilité (classification binaire).
- Dérivée : σ'(z) = σ(z) × (1 − σ(z)).
- Limite : pour |z| grand, la dérivée devient proche de 0 (disparition du gradient dans les couches profondes).

Dans NOVA, elle est souvent utilisée sur la couche de sortie binaire, avec l'entropie croisée binaire (BCE)."#,
    },
    Knowledge {
        keys: &["relu"],
        title: "Fonction ReLU",
        body: r#"ReLU(z) = max(0, z)

- Dérivée : 1 si z > 0, sinon 0.
- Avantage : simple, rapide, atténue moins le gradient que la sigmoïde → c'est l'activation par défaut des couches cachées.
- Limite : un neurone dont z reste négatif « meurt » (gradient nul). Des poids initiaux adaptés (He) limitent ce problème."#,
    },
    Knowledge {
        keys: &["tanh"],
        title: "Fonction tangente hyperbolique (tanh)",
        body: r#"tanh(z) = (e^z − e^(−z)) / (e^z + e^(−z))

- Sortie entre −1 et 1, centrée sur 0.
- Dérivée : 1 − tanh²(z).
- Utile pour des entrées centrées ; comme la sigmoïde, elle sature pour |z| grand."#,
    },
    Knowledge {
        keys: &["softmax"],
        title: "Fonction softmax",
        body: r#"softmax(zi) = e^(zi) / Σj e^(zj)

- Transforme un vecteur de scores en probabilités qui somment à 1.
- Utilisée sur la couche de sortie pour une classification à plus de deux classes.
- Associée à l'entropie croisée catégorielle, elle donne un gradient simple : sortie − cible."#,
    },
    Knowledge {
        keys: &["perte", "loss", "mse", "erreur quadratique", "entropie croisee", "bce"],
        title: "Fonctions de perte",
        body: r#"La perte mesure l'écart entre la prédiction et la valeur attendue :

- **MSE** (régression) : L = (1/n) Σ (prédiction − cible)². Dérivée par rapport à la sortie : 2(prédiction − cible)/n.
- **Entropie croisée binaire (BCE)** : L = −(1/n) Σ [y·log(p) + (1−y)·log(1−p)], avec sigmoïde en sortie.
- **Entropie croisée catégorielle** : L = −(1/n) Σ y·log(p), avec softmax en sortie (y est un encodage one-hot).

Plus la perte est faible, meilleur est l'ajustement — jusqu'à un risque de surapprentissage."#,
    },
    Knowledge {
        keys: &["derivee", "derivation", "gradient"],
        title: "Dérivée et gradient",
        body: r#"La **dérivée** mesure la sensibilité d'une fonction à un petit changement de son entrée.
Pour un neurone : dL/dw = dL/dz × dz/dw = dL/dz × x, et dL/db = dL/dz.

Le **gradient** regroupe toutes les dérivées partielles par rapport aux poids et biais. La descente de gradient se déplace dans la direction opposée au gradient pour réduire la perte : w ← w − lr × dL/dw."#,
    },
    Knowledge {
        keys: &["retropropagation", "backpropagation", "retro-propagation"],
        title: "Rétropropagation du gradient",
        body: r#"La rétropropagation applique la règle de dérivation en chaîne de la sortie vers l'entrée :

1. Propagation avant : calculer les activations de chaque couche.
2. À la sortie : δL = (sortie − cible) / n (avec MSE+linéaire, BCE+sigmoïde ou entropie croisée+softmax).
3. Pour chaque couche l de la fin vers le début : dW = a_(l−1)ᵀ × δ ; db = somme de δ sur le lot ; puis δ_(l−1) = (δ_l × W_lᵀ) ⊙ f'(z_(l−1)).
4. Mettre à jour les poids avec l'optimiseur (SGD ou Adam).

⊙ est le produit terme à terme (produit d'Hadamard)."#,
    },
    Knowledge {
        keys: &["descente de gradient", "sgd", "adam", "optimiseur", "taux d'apprentissage", "learning rate"],
        title: "Descente de gradient, SGD, Adam et taux d'apprentissage",
        body: r#"- **Descente de gradient** : à chaque étape, on retire au paramètre une fraction du gradient.
- **SGD par lots (mini-batch)** : le gradient est estimé sur un petit lot d'exemples (batch), ce qui va vite et ajoute un peu de bruit bénéfique.
- **Adam** : adapte un pas par paramètre à partir de la moyenne glissante des gradients et de leurs carrés ; c'est un bon choix par défaut (lr ≈ 0,001 à 0,01).
- **Taux d'apprentissage (lr)** : trop grand → la perte oscille ou diverge ; trop petit → l'apprentissage est très lent."#,
    },
    Knowledge {
        keys: &["epoch", "epoque", "batch", "lot", "accuracy", "exactitude", "validation", "test", "surapprentissage", "overfitting"],
        title: "Époques, lots, exactitude et jeu de test",
        body: r#"- **Époque (epoch)** : un passage complet sur les données d'entraînement.
- **Batch** : sous-ensemble d'exemples utilisé pour calculer un gradient avant chaque mise à jour.
- **Exactitude (accuracy)** : proportion de prédictions correctes en classification.
- **Jeu de validation** : exemples non utilisés pour l'apprentissage, servant à suivre la généralisation pendant l'entraînement.
- **Jeu de test** : gardé pour la fin, il donne une estimation honnête des performances.
- **Surapprentissage** : la perte d'entraînement baisse mais la perte de validation remonte. Remèdes : plus de données, moins de neurones, régularisation, arrêt précoce."#,
    },
    Knowledge {
        keys: &["normalisation", "standardisation", "one-hot", "encodage"],
        title: "Normalisation et encodage one-hot",
        body: r#"- **Normalisation (standardisation)** : x' = (x − moyenne) / écart-type. Les entrées centrées et à l'échelle 1 accélèrent et stabilisent l'apprentissage.
- **One-hot** : une étiquette parmi K classes devient un vecteur de K zéros avec un 1 à la position de la classe (ex. chat → [0, 0, 1]).
- Pour un texte : **tokenisation** (découpage en mots), **vocabulaire**, **sac de mots** (comptage des mots) ou **n-grammes** sont les premières étapes du traitement du langage."#,
    },
    Knowledge {
        keys: &["perceptron multicouche", "mlp", "reseau de neurones", "couche cachee", "couches"],
        title: "Perceptron multicouche (MLP)",
        body: r#"Un MLP enchaîne plusieurs couches de neurones :
- **couche d'entrée** : une valeur par variable d'entrée ;
- **couches cachées** : plusieurs neurones avec une activation non linéaire (ReLU, tanh…) ;
- **couche de sortie** : sigmoïde (binaire), softmax (multi-classes) ou linéaire (régression).

Le théorème d'approximation universelle dit qu'un réseau à une couche cachée suffisamment large peut approcher des fonctions continues — mais plus de profondeur aide à composer des représentations. Un MLP ne traite pas nativement la structure spatiale (images → CNN) ni séquentielle (texte → RNN/Transformers), qui sont des architectures évolutives non incluses dans NOVA."#,
    },
    Knowledge {
        keys: &["classification", "regression"],
        title: "Classification et régression",
        body: r#"- **Classification** : prédire une catégorie (oui/non, chat/chien/oiseau). Sorties : sigmoïde (2 classes) ou softmax (> 2 classes). Métriques : exactitude, perte d'entropie croisée.
- **Régression** : prédire un nombre continu (prix, température). Sortie linéaire. Métriques : MSE, MAE, R².

L'exactitude n'a pas de sens en régression : on utilise l'erreur (MSE) et le R²."#,
    },
    Knowledge {
        keys: &["traitement du langage", "nlp", "texte", "tokenisation", "sac de mots", "bag of words", "tf-idf", "tfidf", "ngramme", "n-gramme"],
        title: "Traitement du langage — briques de base",
        body: r#"Les fichiers texte sont importables comme datasets (colonne « text »). Pour apprendre sur du texte :
1. **Tokeniser** : minuscules + découpage en mots (voir text.py : tokenize).
2. **Vocabulaire** : dictionnaire mot → indice, en ignorant les mots rares.
3. **Sac de mots (bag of words)** : vecteur de comptage par document (bag_of_words).
4. **N-grammes** : suites de mots (bigrammes) pour capter un peu d'ordre.
5. **TF-IDF** : pondère les mots fréquents dans un document mais rares ailleurs.

Ces représentations numériques peuvent ensuite alimenter le MLP de NOVA. Un vrai modèle de langage génératif (transformeur) est un objectif avancé non implémenté."#,
    },
    Knowledge {
        keys: &["gpu", "cuda", "nvidia", "materiel", "ram", "cpu"],
        title: "Matériel et limites",
        body: r#"Le serveur Fedora de NOVA AI Studio (Intel Core i5-6200, 16 Go de RAM, SSD 256 Go) n'est pas supposé posséder de GPU CUDA. Les calculs sont donc réalisés sur le processeur avec NumPy, en limitant les threads BLAS et la mémoire allouée. Pour de grands réseaux, un GPU serait nécessaire (PyTorch éventuellement) ; pour progresser sur NOVA, commencez petit : perceptron → MLP 2→8→1 (XOR) → jeux de données réels normalisés."#,
    },
    // __KNOWLEDGE_DONE__
];

/* ------------------------------------------------------------------ helpers */

/// Minuscules + suppression des accents (équivalent approché de NFKD + ASCII ignore).
fn fold_ascii(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for original in text.chars() {
        let lower = original.to_lowercase().next().unwrap_or(original);
        let mapped = match lower {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'ç' => 'c',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ñ' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ý' | 'ÿ' => 'y',
            c if c.is_ascii() => c,
            _ => continue,
        };
        out.push(mapped);
    }
    let mut collapsed = String::with_capacity(out.len());
    let mut in_ws = false;
    for c in out.chars() {
        if c.is_whitespace() {
            in_ws = true;
        } else {
            if in_ws {
                collapsed.push(' ');
                in_ws = false;
            }
            collapsed.push(c);
        }
    }
    collapsed
}

fn normalize(text: &str) -> String {
    fold_ascii(text)
}

fn clean_question(question: &str) -> String {
    question.trim().chars().take(4000).collect()
}

/// Extrait les `n` premiers caractères d'une chaîne (équivalent de `[:n]`).
fn slice_chars(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/* ------------------------------------------------------------------ erreurs */

#[derive(Debug, Clone)]
struct TraceInfo {
    exc_type: String,
    message: String,
    line: Option<usize>,
    file: Option<String>,
    code_line: Option<String>,
}

fn parse_traceback(error_text: &str) -> TraceInfo {
    let lines: Vec<String> = error_text
        .split('\n')
        .map(|l| l.trim_end().to_string())
        .filter(|l| !l.trim().is_empty())
        .collect();
    let last = lines.last().cloned().unwrap_or_default();
    let mut exc_type = "UnknownError".to_string();
    let mut exc_msg = last.clone();
    let exc_re = Regex::new(r"^([A-Za-z_][A-Za-z0-9_.]*(?:Error|Exception|Warning|Exit|Iteration|Interrupt))(?::\s*(.*))?$").unwrap();
    if let Some(caps) = exc_re.captures(&last) {
        let full_name = caps.get(1).map(|m| m.as_str().to_string()).unwrap_or_default();
        exc_msg = caps.get(2).map(|m| m.as_str().trim().to_string()).unwrap_or_default();
        exc_type = full_name.split('.').last().unwrap_or("UnknownError").to_string();
    }
    let frame_re = Regex::new(r#"File "([^"]+)", line (\d+)"#).unwrap();
    let mut location: Option<(String, usize)> = None;
    for line in lines.iter().rev() {
        if let Some(caps) = frame_re.captures(line) {
            let file = caps.get(1).map(|m| m.as_str().to_string()).unwrap_or_default();
            let ln = caps.get(2).and_then(|m| m.as_str().parse::<usize>().ok()).unwrap_or(0);
            location = Some((file, ln));
            break;
        }
    }
    let mut code_line: Option<String> = None;
    if lines.len() >= 2 && location.is_some() {
        let candidate = lines[lines.len() - 2].trim().to_string();
        if !candidate.is_empty()
            && !candidate.starts_with("File ")
            && !candidate.starts_with("Traceback")
            && !candidate.starts_with("During handling")
            && !candidate.starts_with("The above")
        {
            code_line = Some(slice_chars(&candidate, 200));
        }
    }
    TraceInfo {
        exc_type,
        message: slice_chars(&exc_msg, 500),
        line: location.as_ref().map(|(_, ln)| *ln),
        file: location.as_ref().map(|(f, _)| f.clone()),
        code_line,
    }
}

pub fn explain_error(error_text: &str, code: Option<&str>) -> Value {
    let info = parse_traceback(error_text);
    let mut known: Option<(&str, &str)> = None;
    for &(key, meaning, advice) in ERRORS.iter() {
        if key == info.exc_type.as_str() {
            known = Some((meaning, advice));
            break;
        }
    }
    if known.is_none() {
        for &(key, meaning, advice) in ERRORS.iter() {
            if info.exc_type.ends_with(key) {
                known = Some((meaning, advice));
                break;
            }
        }
    }
    let (meaning, advice): (String, &str) = match known {
        Some((m, a)) => (m.to_string(), a),
        None => {
            if info.exc_type == "UnknownError" {
                (
                    "Aucune exception Python reconnaissable n'a été trouvée dans le texte fourni.".to_string(),
                    "Collez le message d'erreur complet (traceback) ou vérifiez qu'un script a bien été exécuté.",
                )
            } else {
                (
                    format!("Exception Python de type {}.", info.exc_type),
                    "Lisez le message, repérez la dernière ligne du traceback (fichier et numéro de ligne) et vérifiez les valeurs juste avant cette ligne.",
                )
            }
        }
    };
    let mut parts: Vec<String> = Vec::new();
    parts.push(format!("**{}** — {}", info.exc_type, meaning));
    if !info.message.is_empty() {
        parts.push(format!("Message : `{}`", info.message));
    }
    if info.file.is_some() || info.line.is_some() {
        let line_txt = match info.line {
            Some(ln) => ln.to_string(),
            None => "?".to_string(),
        };
        let file_part = match &info.file {
            Some(f) => format!(" de `{f}`"),
            None => String::new(),
        };
        parts.push(format!("Emplacement : ligne {line_txt}{file_part}"));
    }
    if let Some(cl) = &info.code_line {
        parts.push(format!("Code concerné :\n\n    {cl}"));
    }
    parts.push(format!("**Piste de correction :** {advice}"));
    let mut suggestions: Vec<String> = vec![advice.to_string()];
    if let Some(code) = code {
        if let Some(line_no) = info.line {
            let code_lines: Vec<&str> = code.lines().collect();
            if line_no >= 1 && line_no <= code_lines.len() {
                let line_text = code_lines[line_no - 1].trim();
                if !line_text.is_empty() {
                    suggestions.push(format!("Relisez la ligne {line_no} : {}", slice_chars(line_text, 160)));
                }
            }
        }
    }
    json!({
        "mode": "explain_error",
        "answer": parts.join("\n\n"),
        "suggestions": suggestions,
        "error": {
            "type": info.exc_type,
            "message": info.message,
            "line": info.line,
            "file": info.file,
            "code_line": info.code_line,
        },
        "applied": false,
        "disclaimer": DISCLAIMER,
    })
}

pub fn explain_formula(question: &str) -> Value {
    let norm = normalize(question);
    let mut scored: Vec<(usize, &Knowledge)> = Vec::new();
    for entry in KNOWLEDGE.iter() {
        let score = entry.keys.iter().filter(|key| norm.contains(**key)).count();
        if score > 0 {
            scored.push((score, entry));
        }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0));
    let selected: Vec<&Knowledge> = scored.iter().take(3).map(|(_, entry)| *entry).collect();
    let (answer, suggestions): (String, Vec<String>) = if !selected.is_empty() {
        let answer = selected
            .iter()
            .map(|entry| format!("### {}\n\n{}", entry.title, entry.body))
            .collect::<Vec<_>>()
            .join("\n\n---\n\n");
        let suggestions = selected.iter().map(|entry| format!("Étudier : {}", entry.title)).collect();
        (answer, suggestions)
    } else {
        let answer = "Je n'ai pas reconnu de notion précise dans votre question. Je peux expliquer : le neurone artificiel, les poids et le biais, les activations (sigmoïde, ReLU, tanh, softmax), les pertes (MSE, entropie croisée), la dérivée, la rétropropagation, la descente de gradient, le taux d'apprentissage, les époques et lots, la normalisation, le perceptron multicouche, la classification/régression et les bases du traitement du langage.\n\nReformulez avec l'un de ces termes.".to_string();
        let suggestions = vec![
            "Que fait la fonction sigmoïde ?".to_string(),
            "Explique la rétropropagation".to_string(),
            "Qu'est-ce que l'entropie croisée ?".to_string(),
            "Comment éviter le surapprentissage ?".to_string(),
        ];
        (answer, suggestions)
    };
    json!({
        "mode": "explain_formula",
        "answer": answer,
        "suggestions": suggestions,
        "applied": false,
        "disclaimer": DISCLAIMER,
    })
}

/* ------------------------------------------------------------------ analyse statique */

#[derive(Debug, Clone)]
struct SyntaxIssue {
    line: usize,
    column: usize,
    message: String,
}

fn is_identifier_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn is_identifier_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn leading_identifier(s: &str) -> Option<(String, usize)> {
    let first = s.chars().next()?;
    if !is_identifier_start(first) {
        return None;
    }
    let mut end = 0usize;
    for (idx, c) in s.char_indices() {
        if is_identifier_char(c) {
            end = idx + c.len_utf8();
        } else {
            break;
        }
    }
    Some((s[..end].to_string(), end))
}

fn leading_indent(line: &str) -> usize {
    let mut n = 0usize;
    for c in line.chars() {
        match c {
            ' ' => n += 1,
            '\t' => n = (n / 8 + 1) * 8,
            _ => break,
        }
    }
    n
}

struct LogicalInfo {
    start_line: usize,
    code: String,
    top_colon: bool,
    colon_line: usize,
    colon_col: usize,
    inline_after_colon: bool,
    prev_nonspace: char,
}

const COMPOUND_KEYWORDS: &[&str] = &["def", "class", "if", "elif", "else", "for", "while", "try", "except", "finally", "with", "match", "case"];

/// Retourne le mot-clé d'en-tête de bloc (def, class, if, …) si la ligne logique en est un.
fn header_keyword(code: &str) -> Option<String> {
    let trimmed = code.trim_start();
    let (first, first_end) = leading_identifier(trimmed)?;
    if first == "async" {
        let rest = trimmed[first_end..].trim_start();
        if let Some((second, _)) = leading_identifier(rest) {
            if matches!(second.as_str(), "def" | "for" | "with") {
                return Some(second);
            }
        }
        return None;
    }
    if COMPOUND_KEYWORDS.contains(&first.as_str()) {
        return Some(first);
    }
    None
}

fn finalize_logical(lg: &LogicalInfo, end_line: usize) -> Option<SyntaxIssue> {
    let code = lg.code.trim();
    if code.is_empty() {
        return None;
    }
    let header = header_keyword(code)?;
    let trimmed = code.trim_start();
    let Some((first, first_end)) = leading_identifier(trimmed) else {
        return None;
    };
    let mut rest = &trimmed[first_end..];
    if first == "async" {
        let rest_trim = rest.trim_start();
        if let Some((_, second_end)) = leading_identifier(rest_trim) {
            let offset = rest.len() - rest_trim.len();
            rest = &rest[offset + second_end..];
        }
    }
    if header == "def" || header == "class" {
        let t = rest.trim_start();
        let ok = t.chars().next().map(is_identifier_start).unwrap_or(false);
        if !ok {
            let col = if lg.colon_line == lg.start_line && lg.colon_col > 0 { lg.colon_col } else { 1 };
            return Some(SyntaxIssue { line: lg.start_line, column: col, message: "invalid syntax".into() });
        }
    }
    if !lg.top_colon {
        let line_len = lg.code.trim_end().chars().count();
        return Some(SyntaxIssue { line: end_line, column: line_len.max(1), message: "expected ':'".into() });
    }
    None
}

/// Vérification syntaxique par ligne (chaînes, parenthèses, en-têtes de bloc, indentation).
fn validate_syntax(lines: &[String]) -> Option<SyntaxIssue> {
    let mut brackets: Vec<(char, usize, usize)> = Vec::new();
    let mut in_triple: Option<(char, usize)> = None;
    let mut indents: Vec<usize> = vec![0];
    let mut expect_indent = false;
    let mut opener_line = 0usize;
    let mut logical: Option<LogicalInfo> = None;

    for (idx, raw) in lines.iter().enumerate() {
        let line_no = idx + 1;
        let chars: Vec<char> = raw.chars().collect();

        if logical.is_none() && in_triple.is_none() {
            let mut k = 0usize;
            let mut indent_value = 0usize;
            let mut has_tab = false;
            let mut has_space = false;
            while k < chars.len() {
                match chars[k] {
                    ' ' => { has_space = true; indent_value += 1; k += 1; }
                    '\t' => { has_tab = true; indent_value = (indent_value / 8 + 1) * 8; k += 1; }
                    '\u{0c}' => { k += 1; }
                    _ => break,
                }
            }
            let rest: String = chars[k..].iter().copied().collect();
            let trimmed = rest.trim_start();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if has_tab && has_space {
                return Some(SyntaxIssue { line: line_no, column: 1, message: "inconsistent use of tabs and spaces in indentation".into() });
            }
            let top = *indents.last().unwrap_or(&0);
            if expect_indent {
                if indent_value > top {
                    indents.push(indent_value);
                } else {
                    return Some(SyntaxIssue {
                        line: line_no,
                        column: 1,
                        message: format!("expected an indented block after statement on line {opener_line}"),
                    });
                }
                expect_indent = false;
            } else if indent_value > top {
                return Some(SyntaxIssue { line: line_no, column: 1, message: "unexpected indent".into() });
            } else if indent_value < top {
                while indents.len() > 1 && *indents.last().unwrap() > indent_value {
                    indents.pop();
                }
                if *indents.last().unwrap() != indent_value {
                    return Some(SyntaxIssue { line: line_no, column: 1, message: "unindent does not match any outer indentation level".into() });
                }
            }
            logical = Some(LogicalInfo {
                start_line: line_no,
                code: String::new(),
                top_colon: false,
                colon_line: 0,
                colon_col: 0,
                inline_after_colon: false,
                prev_nonspace: '\0',
            });
        }

        let mut i = 0usize;
        while i < chars.len() {
            let c = chars[i];
            let col = i + 1;
            if let Some((q, _start)) = in_triple {
                if c == '\\' { i += 2; continue; }
                if c == q && i + 2 < chars.len() && chars[i + 1] == q && chars[i + 2] == q {
                    in_triple = None;
                    i += 3;
                    continue;
                }
                i += 1;
                continue;
            }
            if c == '#' { break; }
            if c == '\'' || c == '"' {
                let q = c;
                let triple = i + 2 < chars.len() && chars[i + 1] == q && chars[i + 2] == q;
                if triple {
                    let mut j = i + 3;
                    let mut closed = false;
                    while j < chars.len() {
                        if chars[j] == '\\' { j += 2; continue; }
                        if chars[j] == q && j + 2 < chars.len() && chars[j + 1] == q && chars[j + 2] == q {
                            j += 3;
                            closed = true;
                            break;
                        }
                        j += 1;
                    }
                    if let Some(lg) = logical.as_mut() {
                        lg.code.push_str("\"\"");
                        if lg.top_colon { lg.inline_after_colon = true; }
                        lg.prev_nonspace = '"';
                    }
                    if closed { i = j; } else { in_triple = Some((q, line_no)); i = chars.len(); }
                    continue;
                }
                let mut j = i + 1;
                let mut closed = false;
                while j < chars.len() {
                    if chars[j] == '\\' { j += 2; continue; }
                    if chars[j] == q { j += 1; closed = true; break; }
                    j += 1;
                }
                if !closed && !raw.trim_end().ends_with('\\') {
                    return Some(SyntaxIssue { line: line_no, column: col, message: "unterminated string literal".into() });
                }
                if let Some(lg) = logical.as_mut() {
                    lg.code.push_str("\"\"");
                    if lg.top_colon { lg.inline_after_colon = true; }
                    lg.prev_nonspace = '"';
                }
                i = if closed { j } else { chars.len() };
                continue;
            }
            match c {
                '(' | '[' | '{' => {
                    brackets.push((c, line_no, col));
                    if let Some(lg) = logical.as_mut() {
                        if lg.top_colon { lg.inline_after_colon = true; }
                        lg.code.push(c);
                        lg.prev_nonspace = c;
                    }
                }
                ')' | ']' | '}' => {
                    let expected = match c { ')' => '(', ']' => '[', _ => '{' };
                    match brackets.pop() {
                        None => return Some(SyntaxIssue { line: line_no, column: col, message: format!("unmatched '{c}'") }),
                        Some((open, _, _)) => {
                            if open != expected {
                                return Some(SyntaxIssue { line: line_no, column: col, message: format!("closing parenthesis '{c}' does not match opening parenthesis '{open}'") });
                            }
                        }
                    }
                    if let Some(lg) = logical.as_mut() {
                        if lg.top_colon { lg.inline_after_colon = true; }
                        lg.code.push(c);
                        lg.prev_nonspace = c;
                    }
                }
                ':' => {
                    let top_level = brackets.is_empty();
                    let bad_def_colon = if !top_level {
                        let is_def = logical.as_ref().map(|lg| {
                            let t = lg.code.trim_start();
                            let t = match t.strip_prefix("async") {
                                Some(rest) if rest.starts_with(' ') || rest.starts_with('\t') => rest.trim_start(),
                                _ => t,
                            };
                            t.starts_with("def ") || t.starts_with("def(") || t.starts_with("class ") || t.starts_with("class(")
                        }).unwrap_or(false);
                        let prev = logical.as_ref().map(|lg| lg.prev_nonspace).unwrap_or('\0');
                        is_def && brackets.len() == 1 && (prev == '(' || prev == ',')
                    } else {
                        false
                    };
                    if bad_def_colon {
                        return Some(SyntaxIssue { line: line_no, column: col, message: "invalid syntax".into() });
                    }
                    if let Some(lg) = logical.as_mut() {
                        if top_level {
                            lg.top_colon = true;
                            lg.colon_line = line_no;
                            lg.colon_col = col;
                        } else if lg.top_colon {
                            lg.inline_after_colon = true;
                        }
                        lg.code.push(':');
                        lg.prev_nonspace = ':';
                    }
                }
                _ => {
                    if let Some(lg) = logical.as_mut() {
                        if !c.is_whitespace() {
                            if lg.top_colon { lg.inline_after_colon = true; }
                            lg.prev_nonspace = c;
                        }
                        if c != '\r' {
                            lg.code.push(c);
                        }
                    }
                }
            }
            i += 1;
        }

        if let Some(lg) = logical.as_mut() {
            lg.code.push(' ');
        }

        if in_triple.is_none() && brackets.is_empty() {
            let trimmed_end = raw.trim_end();
            let continued = trimmed_end.ends_with('\\') && !trimmed_end.ends_with("\\\\");
            if continued { continue; }
            if let Some(lg) = logical.take() {
                if let Some(issue) = finalize_logical(&lg, line_no) {
                    return Some(issue);
                }
                let is_header = header_keyword(&lg.code).is_some();
                if is_header && lg.top_colon && !lg.inline_after_colon {
                    expect_indent = true;
                    opener_line = lg.start_line;
                } else {
                    expect_indent = false;
                }
            }
        }
    }

    if let Some((_q, start)) = in_triple {
        return Some(SyntaxIssue { line: start, column: 1, message: format!("unterminated triple-quoted string literal (detected at line {})", lines.len()) });
    }
    if let Some((ch, l, c)) = brackets.last() {
        return Some(SyntaxIssue { line: *l, column: *c, message: format!("'{ch}' was never closed") });
    }
    if logical.is_some() {
        return Some(SyntaxIssue { line: lines.len().max(1), column: 1, message: "unexpected EOF while parsing".into() });
    }
    if expect_indent {
        return Some(SyntaxIssue {
            line: lines.len().max(1),
            column: 1,
            message: format!("expected an indented block after statement on line {opener_line}"),
        });
    }
    None
}

/// Retire commentaires et chaînes (remplacées par "") pour l'analyse structurelle.
fn clean_lines(lines: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut in_triple: Option<char> = None;
    for line in lines {
        let chars: Vec<char> = line.chars().collect();
        let mut result = String::new();
        let mut i = 0usize;
        while i < chars.len() {
            if let Some(q) = in_triple {
                if chars[i] == '\\' { i += 2; continue; }
                if chars[i] == q && i + 2 < chars.len() && chars[i + 1] == q && chars[i + 2] == q {
                    in_triple = None;
                    i += 3;
                    continue;
                }
                i += 1;
                continue;
            }
            let c = chars[i];
            if c == '#' { break; }
            if c == '\'' || c == '"' {
                let q = c;
                let triple = i + 2 < chars.len() && chars[i + 1] == q && chars[i + 2] == q;
                if triple {
                    let mut j = i + 3;
                    let mut closed = false;
                    while j < chars.len() {
                        if chars[j] == '\\' { j += 2; continue; }
                        if chars[j] == q && j + 2 < chars.len() && chars[j + 1] == q && chars[j + 2] == q {
                            j += 3;
                            closed = true;
                            break;
                        }
                        j += 1;
                    }
                    result.push_str("\"\"");
                    if closed { i = j; } else { in_triple = Some(q); i = chars.len(); }
                    continue;
                }
                let mut j = i + 1;
                let mut closed = false;
                while j < chars.len() {
                    if chars[j] == '\\' { j += 2; continue; }
                    if chars[j] == q { j += 1; closed = true; break; }
                    j += 1;
                }
                result.push_str("\"\"");
                i = if closed { j } else { chars.len() };
                continue;
            }
            result.push(c);
            i += 1;
        }
        out.push(result);
    }
    out
}

fn identifiers(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut current = String::new();
    for c in text.chars() {
        if is_identifier_char(c) {
            current.push(c);
        } else if !current.is_empty() {
            if current.chars().next().map(is_identifier_start).unwrap_or(false) {
                out.push(std::mem::take(&mut current));
            } else {
                current.clear();
            }
        }
    }
    if !current.is_empty() && current.chars().next().map(is_identifier_start).unwrap_or(false) {
        out.push(current);
    }
    out
}

fn split_top_level(text: &str, sep: char) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    let mut depth = 0i32;
    let mut current = String::new();
    for c in text.chars() {
        match c {
            '(' | '[' | '{' => {
                depth += 1;
                current.push(c);
            }
            ')' | ']' | '}' => {
                if depth > 0 {
                    depth -= 1;
                }
                current.push(c);
            }
            _ if c == sep && depth <= 0 => {
                parts.push(std::mem::take(&mut current));
            }
            _ => current.push(c),
        }
    }
    parts.push(current);
    parts
}

fn parse_signature_args(args_text: &str) -> (Vec<String>, usize) {
    let mut args: Vec<String> = Vec::new();
    let mut defaults = 0usize;
    let mut stop = false;
    for raw_part in split_top_level(args_text, ',') {
        let part = raw_part.trim();
        if part.is_empty() {
            continue;
        }
        if part == "/" {
            args.clear();
            continue;
        }
        if part.starts_with('*') {
            stop = true;
            continue;
        }
        if stop {
            continue;
        }
        let mut name = String::new();
        for c in part.chars() {
            if is_identifier_char(c) {
                name.push(c);
            } else {
                break;
            }
        }
        if name.is_empty() {
            continue;
        }
        let mut depth = 0i32;
        let mut has_default = false;
        for c in part.chars() {
            match c {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                '=' if depth == 0 => has_default = true,
                _ => {}
            }
        }
        if has_default {
            defaults += 1;
        }
        args.push(name);
    }
    (args, defaults)
}

fn match_def_header(trimmed: &str) -> Option<(String, bool)> {
    let (is_async, t) = match trimmed.strip_prefix("async") {
        Some(rest) if rest.starts_with(' ') || rest.starts_with('\t') => (true, rest.trim_start()),
        Some(_) => return None,
        None => (false, trimmed),
    };
    let rest = t.strip_prefix("def")?;
    if !(rest.is_empty() || rest.starts_with(' ') || rest.starts_with('\t') || rest.starts_with('(')) {
        return None;
    }
    let rest_trim = rest.trim_start();
    let (name, _end) = leading_identifier(rest_trim)?;
    if rest_trim.contains('(') {
        Some((name, is_async))
    } else {
        None
    }
}

fn match_class_header(trimmed: &str) -> Option<String> {
    let rest = trimmed.strip_prefix("class")?;
    if !(rest.is_empty() || rest.starts_with(' ') || rest.starts_with('\t') || rest.starts_with('(')) {
        return None;
    }
    let (name, _) = leading_identifier(rest.trim_start())?;
    Some(name)
}

/// Retourne (ligne de fin de l'en-tête, texte entre parenthèses) pour une def ou une classe.
fn find_header_end(clean: &[String], start: usize) -> (usize, String) {
    let mut depth = 0i32;
    let mut started = false;
    let mut args_text = String::new();
    for k in start..clean.len() {
        for c in clean[k].chars() {
            if c == '(' {
                depth += 1;
                if depth == 1 && !started {
                    started = true;
                    continue;
                }
            } else if c == ')' {
                if depth > 0 {
                    depth -= 1;
                }
                if depth == 0 && started {
                    return (k, args_text);
                }
            } else if c == ':' && depth == 0 && !started {
                return (k, String::new());
            }
            if started && depth > 0 {
                args_text.push(c);
            }
        }
        if started && depth > 0 {
            args_text.push(' ');
        }
    }
    (start, String::new())
}

fn block_end(raw: &[String], clean: &[String], start: usize, base_indent: usize) -> usize {
    let mut end = start;
    for j in (start + 1)..raw.len() {
        if clean[j].trim().is_empty() {
            continue;
        }
        let ind = leading_indent(&raw[j]);
        if ind > base_indent {
            end = j;
        } else {
            break;
        }
    }
    end
}

fn strip_string_prefix(t: &str) -> &str {
    let bytes = t.as_bytes();
    let mut i = 0usize;
    while i < 2 && i < bytes.len() && matches!(bytes[i], b'r' | b'R' | b'u' | b'U' | b'b' | b'B' | b'f' | b'F') {
        i += 1;
    }
    if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
        &t[i..]
    } else {
        t
    }
}

/// Si la première instruction du bloc est une chaîne littérale, retourne sa première ligne.
fn docstring_from(raw: &[String], header_end: usize, base_indent: usize) -> Option<String> {
    let mut j = header_end + 1;
    while j < raw.len() {
        let t = raw[j].trim();
        if t.is_empty() || t.starts_with('#') {
            j += 1;
            continue;
        }
        if leading_indent(&raw[j]) <= base_indent {
            return None;
        }
        let s = strip_string_prefix(raw[j].trim_start());
        let q = s.chars().next()?;
        if q != '"' && q != '\'' {
            return None;
        }
        let triple: String = std::iter::repeat(q).take(3).collect();
        if s.starts_with(triple.as_str()) {
            let body = &s[3..];
            if let Some(pos) = body.find(triple.as_str()) {
                return Some(body[..pos].trim().to_string());
            }
            let first_part = body.trim();
            if !first_part.is_empty() {
                return Some(first_part.lines().next().unwrap_or("").trim().to_string());
            }
            for line in raw.iter().skip(j + 1) {
                let lt = line.trim();
                if lt.is_empty() {
                    continue;
                }
                if let Some(pos) = lt.find(triple.as_str()) {
                    return Some(lt[..pos].trim().to_string());
                }
                return Some(lt.to_string());
            }
            return Some(String::new());
        }
        let body = &s[q.len_utf8()..];
        let inside = match body.find(q) {
            Some(pos) => &body[..pos],
            None => body,
        };
        return Some(inside.to_string());
    }
    None
}

#[derive(Clone)]
struct FnInfo {
    name: String,
    line: usize,
    end_line: usize,
    length: usize,
    args: Vec<String>,
    defaults: usize,
    has_docstring: bool,
    is_async: bool,
    doc_first_line: Option<String>,
}

#[derive(Clone)]
struct ClassInfo {
    name: String,
    line: usize,
    length: usize,
    has_docstring: bool,
}

#[derive(Clone)]
struct ImportInfo {
    module: String,
    alias: Option<String>,
    line: usize,
}

#[derive(Clone)]
struct Issue {
    severity: &'static str,
    line: usize,
    message: String,
    suggestion: String,
}

fn parse_defs(raw: &[String], clean: &[String]) -> (Vec<FnInfo>, Vec<ClassInfo>) {
    let mut functions: Vec<FnInfo> = Vec::new();
    let mut classes: Vec<ClassInfo> = Vec::new();
    for i in 0..clean.len() {
        let trimmed = clean[i].trim_start();
        if trimmed.is_empty() {
            continue;
        }
        if let Some((name, is_async)) = match_def_header(trimmed) {
            let base_indent = leading_indent(&raw[i]);
            let (header_end, args_text) = find_header_end(clean, i);
            let (args, defaults) = parse_signature_args(&args_text);
            let end_line = block_end(raw, clean, i, base_indent);
            let doc = docstring_from(raw, header_end, base_indent);
            functions.push(FnInfo {
                name,
                line: i + 1,
                end_line: end_line + 1,
                length: end_line - i + 1,
                args,
                defaults,
                has_docstring: doc.is_some(),
                is_async,
                doc_first_line: doc,
            });
            continue;
        }
        if let Some(name) = match_class_header(trimmed) {
            let base_indent = leading_indent(&raw[i]);
            let (header_end, _) = find_header_end(clean, i);
            let end_line = block_end(raw, clean, i, base_indent);
            let doc = docstring_from(raw, header_end, base_indent);
            classes.push(ClassInfo {
                name,
                line: i + 1,
                length: end_line - i + 1,
                has_docstring: doc.is_some(),
            });
        }
    }
    (functions, classes)
}

fn bracket_balance(text: &str) -> i32 {
    let mut depth = 0i32;
    for c in text.chars() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
    }
    depth
}

fn parse_import_statement(stmt: &str, line: usize, imports: &mut Vec<ImportInfo>) {
    let t = stmt.trim();
    if let Some(rest) = t.strip_prefix("import ") {
        for part in split_top_level(rest, ',') {
            let p = part.trim();
            if p.is_empty() {
                continue;
            }
            let tokens: Vec<&str> = p.split_whitespace().collect();
            let module = tokens.first().copied().unwrap_or("").trim_end_matches(',').to_string();
            if module.is_empty() {
                continue;
            }
            let alias = if tokens.len() >= 3 && tokens[1] == "as" {
                Some(tokens[2].trim_end_matches(',').to_string())
            } else {
                None
            };
            imports.push(ImportInfo { module, alias, line });
        }
        return;
    }
    if let Some(rest) = t.strip_prefix("from ") {
        let Some(pos) = rest.find(" import ") else {
            return;
        };
        let module_raw = rest[..pos].trim();
        let module = module_raw.trim_start_matches('.').to_string();
        let mut names_part = rest[pos + " import ".len()..].trim();
        if names_part.starts_with('(') {
            names_part = &names_part[1..];
        }
        if names_part.ends_with(')') {
            names_part = &names_part[..names_part.len() - 1];
        }
        for part in split_top_level(names_part, ',') {
            let p = part.trim().trim_matches(|c| c == '(' || c == ')' || c == '\\');
            if p.is_empty() {
                continue;
            }
            let tokens: Vec<&str> = p.split_whitespace().collect();
            let name = tokens.first().copied().unwrap_or("").trim_matches(|c| c == '(' || c == ')');
            if name.is_empty() {
                continue;
            }
            let asname = if tokens.len() >= 3 && tokens[1] == "as" {
                Some(tokens[2].trim_matches(|c| c == '(' || c == ')').to_string())
            } else {
                None
            };
            let alias = Some(asname.unwrap_or_else(|| name.to_string()));
            imports.push(ImportInfo { module: module.clone(), alias, line });
        }
    }
}

fn collect_imports(clean: &[String]) -> (Vec<ImportInfo>, HashSet<usize>) {
    let mut imports: Vec<ImportInfo> = Vec::new();
    let mut import_lines: HashSet<usize> = HashSet::new();
    let mut i = 0usize;
    while i < clean.len() {
        let trimmed = clean[i].trim_start();
        if trimmed.starts_with("import ") || trimmed.starts_with("from ") {
            let mut stmt = String::new();
            let mut j = i;
            loop {
                stmt.push_str(clean[j].trim());
                stmt.push(' ');
                if bracket_balance(&stmt) <= 0 || j + 1 >= clean.len() {
                    break;
                }
                j += 1;
            }
            parse_import_statement(&stmt, i + 1, &mut imports);
            for k in i..=j {
                import_lines.insert(k);
            }
            i = j + 1;
            continue;
        }
        i += 1;
    }
    (imports, import_lines)
}

fn severity_rank(severity: &str) -> u8 {
    match severity {
        "error" => 0,
        "warning" => 1,
        "info" => 2,
        _ => 3,
    }
}

struct AnalysisParts {
    functions: Vec<FnInfo>,
    classes: Vec<ClassInfo>,
    syntax_ok: bool,
    syntax_error: Option<SyntaxIssue>,
    issues: Vec<Issue>,
}

fn analyze_code_parts(code: &str, filename: &str) -> (Value, AnalysisParts) {
    let lines: Vec<String> = code.lines().map(|l| l.to_string()).collect();
    let mut issues: Vec<Issue> = Vec::new();
    let mut functions: Vec<FnInfo> = Vec::new();
    let mut classes: Vec<ClassInfo> = Vec::new();
    let mut imports: Vec<ImportInfo> = Vec::new();
    let syntax = validate_syntax(&lines);
    let syntax_ok = syntax.is_none();
    if let Some(err) = &syntax {
        issues.push(Issue {
            severity: "error",
            line: err.line,
            message: format!("Erreur de syntaxe : {}", err.message),
            suggestion: "Corrigez la syntaxe avant toute analyse plus poussée (parenthèses, deux-points, indentation).".to_string(),
        });
    }
    if syntax.is_none() {
        let raw = lines.clone();
        let clean = clean_lines(&raw);
        let (parsed_functions, parsed_classes) = parse_defs(&raw, &clean);
        functions = parsed_functions;
        classes = parsed_classes;
        let (parsed_imports, import_lines) = collect_imports(&clean);
        imports = parsed_imports;

        // Appels à eval()/exec()
        let eval_re = Regex::new(r"\b(eval|exec)\s*\(").unwrap();
        for (idx, line) in clean.iter().enumerate() {
            for caps in eval_re.captures_iter(line) {
                let m = caps.get(0).unwrap();
                let before = line[..m.start()].trim_end();
                if before.ends_with("def") || before.ends_with("class") || before.ends_with("import") {
                    continue;
                }
                let name = caps.get(1).map(|c| c.as_str()).unwrap_or("");
                issues.push(Issue {
                    severity: "warning",
                    line: idx + 1,
                    message: format!("Appel à {name}() : exécution de code arbitraire, risqué et difficile à déboguer."),
                    suggestion: "Remplacez eval/exec par une logique explicite ou ast.literal_eval pour lire une valeur.".to_string(),
                });
            }
        }

        // except: sans type d'exception
        let except_re = Regex::new(r"^except\s*:").unwrap();
        for (idx, line) in clean.iter().enumerate() {
            let t = line.trim_start();
            if except_re.is_match(t) {
                issues.push(Issue {
                    severity: "warning",
                    line: idx + 1,
                    message: "except: sans type d'exception (attrape tout, y compris les erreurs de programmation).".to_string(),
                    suggestion: "Précisez l'exception attendue : except ValueError as exc: ...".to_string(),
                });
            }
        }

        // Comparaison à None avec == ou !=
        let none_cmp_re = Regex::new(r"(==|!=)\s*None\b|\bNone\s*(==|!=)").unwrap();
        for (idx, line) in clean.iter().enumerate() {
            if none_cmp_re.is_match(line) {
                issues.push(Issue {
                    severity: "info",
                    line: idx + 1,
                    message: "Comparaison à None avec == ou !=.".to_string(),
                    suggestion: "Utilisez « is None » / « is not None ».".to_string(),
                });
            }
        }

        // Docstrings et longueur des fonctions
        for f in &functions {
            if !f.has_docstring {
                issues.push(Issue {
                    severity: "info",
                    line: f.line,
                    message: format!("La fonction {} n'a pas de docstring.", f.name),
                    suggestion: format!("Ajoutez une courte description : \"\"\"Rôle de {}.\"\"\".", f.name),
                });
            }
            if f.length > 40 {
                issues.push(Issue {
                    severity: "warning",
                    line: f.line,
                    message: format!("Fonction {} longue ({} lignes).", f.name, f.length),
                    suggestion: "Découpez-la en petites fonctions d'une seule responsabilité.".to_string(),
                });
            }
        }

        // Imports peut-être inutilisés
        let mut body_names: HashSet<String> = HashSet::new();
        for (idx, line) in clean.iter().enumerate() {
            if import_lines.contains(&idx) {
                continue;
            }
            for ident in identifiers(line) {
                body_names.insert(ident);
            }
        }
        for imp in &imports {
            let local_name = match &imp.alias {
                Some(a) => a.clone(),
                None => imp.module.split('.').next().unwrap_or("").to_string(),
            };
            if !local_name.is_empty() && local_name != "*" && !body_names.contains(&local_name) {
                issues.push(Issue {
                    severity: "warning",
                    line: imp.line,
                    message: format!("Import peut-être inutilisé : {}.", imp.module),
                    suggestion: format!("Supprimez l'import « {} » s'il ne sert pas.", imp.module),
                });
            }
        }

        // TODO/FIXME et tirage aléatoire sans graine
        let random_re = Regex::new(r"random\.random\(\)|np\.random\.rand\(|numpy\.random\.rand\(").unwrap();
        let text_lower = code.to_lowercase();
        let has_seed = text_lower.contains("seed");
        for (idx, line) in lines.iter().enumerate() {
            let stripped = line.trim();
            if stripped.contains("TODO") || stripped.contains("FIXME") {
                issues.push(Issue {
                    severity: "info",
                    line: idx + 1,
                    message: "Marqueur TODO/FIXME présent.".to_string(),
                    suggestion: "Transformez-le en tâche précise ou supprimez-le.".to_string(),
                });
            }
            if random_re.is_match(stripped) && !has_seed {
                issues.push(Issue {
                    severity: "info",
                    line: idx + 1,
                    message: "Nombre aléatoire sans graine fixée : les résultats ne seront pas reproductibles.".to_string(),
                    suggestion: "Fixez la graine : np.random.default_rng(42) ou random.seed(42).".to_string(),
                });
                break;
            }
        }
    }
    if !functions.is_empty() && functions.iter().all(|f| f.name != "main") {
        issues.push(Issue {
            severity: "info",
            line: 1,
            message: "Aucune fonction main() détectée.".to_string(),
            suggestion: "Structurez le script avec main() et if __name__ == \"__main__\": main().".to_string(),
        });
    }
    if code.trim().is_empty() {
        issues.push(Issue {
            severity: "info",
            line: 1,
            message: "Fichier vide.".to_string(),
            suggestion: "Commencez par un petit exemple : un neurone, une fonction d'activation et quelques données.".to_string(),
        });
    }
    issues.sort_by_key(|i| (severity_rank(i.severity), i.line));
    let errors_count = issues.iter().filter(|i| i.severity == "error").count();
    let warnings_count = issues.iter().filter(|i| i.severity == "warning").count();
    let infos_count = issues.iter().filter(|i| i.severity == "info").count();

    let functions_json: Vec<Value> = functions.iter().map(|f| json!({
        "name": &f.name,
        "line": f.line,
        "length": f.length,
        "args": &f.args,
        "has_docstring": f.has_docstring,
        "is_async": f.is_async,
    })).collect();
    let classes_json: Vec<Value> = classes.iter().map(|c| json!({
        "name": &c.name,
        "line": c.line,
        "length": c.length,
        "has_docstring": c.has_docstring,
    })).collect();
    let imports_json: Vec<Value> = imports.iter().map(|imp| json!({
        "module": &imp.module,
        "alias": &imp.alias,
        "line": imp.line,
    })).collect();
    let issues_json: Vec<Value> = issues.iter().take(80).map(|i| json!({
        "severity": i.severity,
        "line": i.line,
        "message": &i.message,
        "suggestion": &i.suggestion,
    })).collect();
    let syntax_error_json = match &syntax {
        Some(err) => json!({ "line": err.line, "column": err.column, "message": &err.message }),
        None => Value::Null,
    };
    let analysis = json!({
        "filename": filename,
        "lines": lines.len(),
        "non_empty_lines": lines.iter().filter(|l| !l.trim().is_empty()).count(),
        "syntax_ok": syntax_ok,
        "syntax_error": syntax_error_json,
        "functions": functions_json,
        "classes": classes_json,
        "imports": imports_json,
        "issues": issues_json,
        "counts": { "error": errors_count, "warning": warnings_count, "info": infos_count },
    });

    let mut out: Vec<String> = Vec::new();
    out.push(format!("### Analyse de `{filename}`"));
    out.push(String::new());
    if let Some(err) = &syntax {
        out.push(format!("**Erreur de syntaxe** ligne {} : {}.", err.line, err.message));
    } else {
        out.push(format!(
            "Le script est syntaxiquement valide : {} lignes, {} fonction(s), {} classe(s), {} import(s).",
            lines.len(),
            functions.len(),
            classes.len(),
            imports.len()
        ));
    }
    if !functions.is_empty() {
        let items: Vec<String> = functions.iter().take(20).map(|f| {
            format!("- `{}({})` — ligne {}, {} ligne(s)", f.name, f.args.join(", "), f.line, f.length)
        }).collect();
        out.push(format!("\n**Fonctions :**\n{}", items.join("\n")));
    }
    if !classes.is_empty() {
        let items: Vec<String> = classes.iter().take(10).map(|c| {
            format!("- `{}` — ligne {}, {} ligne(s)", c.name, c.line, c.length)
        }).collect();
        out.push(format!("\n**Classes :**\n{}", items.join("\n")));
    }
    if !issues.is_empty() {
        out.push(format!(
            "\n**Remarques ({} erreur(s), {} avertissement(s), {} info(s)) :**",
            errors_count, warnings_count, infos_count
        ));
        for issue in issues.iter().take(15) {
            out.push(format!("- Ligne {} — {} *Suggestion :* {}", issue.line, issue.message, issue.suggestion));
        }
    } else {
        out.push("\nAucune mauvaise pratique courante détectée par les règles locales.".to_string());
    }
    let mut suggestions: Vec<String> = issues.iter()
        .filter(|i| i.severity == "error" || i.severity == "warning")
        .map(|i| i.suggestion.clone())
        .take(8)
        .collect();
    if suggestions.is_empty() {
        suggestions = vec![
            "Ajoutez des tests simples (assert) pour vérifier vos fonctions.".to_string(),
            "Séparez les données (data.py), le modèle (network.py) et l'entraînement (train.py).".to_string(),
        ];
    }
    let response = json!({
        "mode": "analyze",
        "answer": out.join("\n"),
        "suggestions": suggestions,
        "analysis": analysis,
        "applied": false,
        "disclaimer": DISCLAIMER,
    });
    let parts = AnalysisParts { functions, classes, syntax_ok, syntax_error: syntax, issues };
    (response, parts)
}

pub fn analyze_code(code: &str, filename: &str) -> Value {
    analyze_code_parts(code, filename).0
}

pub fn improve_code(code: &str, filename: &str) -> Value {
    let text = code;
    let (base, parts) = analyze_code_parts(text, filename);
    let analysis = base.get("analysis").cloned().unwrap_or(Value::Null);
    let mut sections: Vec<String> = vec![format!("### Pistes d'amélioration pour `{filename}`"), String::new()];
    if text.trim().is_empty() {
        return json!({
            "mode": "improve",
            "answer": "Le fichier est vide : écrivez d'abord un petit script, puis relancez cette analyse pour obtenir des pistes.",
            "suggestions": ["Commencez par une fonction simple et un test assert."],
            "analysis": analysis,
            "applied": false,
            "disclaimer": DISCLAIMER,
        });
    }
    if !parts.syntax_ok {
        let line_txt = match &parts.syntax_error {
            Some(err) => err.line.to_string(),
            None => "?".to_string(),
        };
        sections.push(format!("Le script contient une erreur de syntaxe ligne {line_txt} : corrigez-la d'abord, puis relancez cette analyse."));
        let suggestions: Vec<String> = parts.issues.iter()
            .filter(|i| i.severity == "error")
            .map(|i| i.suggestion.clone())
            .take(4)
            .collect();
        return json!({
            "mode": "improve",
            "answer": sections.join("\n"),
            "suggestions": suggestions,
            "analysis": analysis,
            "applied": false,
            "disclaimer": DISCLAIMER,
        });
    }
    let functions = &parts.functions;
    let mut topics: Vec<(String, String)> = Vec::new();
    let mut suggestions: Vec<String> = Vec::new();

    let missing_doc: Vec<&FnInfo> = functions.iter().filter(|f| !f.has_docstring).collect();
    if let Some(f) = missing_doc.first() {
        let args = f.args.join(", ");
        topics.push((
            format!("{} fonction(s) sans docstring (ex. `{}`).", missing_doc.len(), f.name),
            "Documentez chaque fonction publique en une phrase pour clarifier son rôle.".to_string(),
        ));
        suggestions.push(format!("def {}({}):\n    \"\"\"Rôle de {}.\"\"\"\n    ...", f.name, args, f.name));
    }

    let main_re = Regex::new(r#"if\s+__name__\s*==\s*["']__main__["']\s*:"#).unwrap();
    if !functions.is_empty() && !main_re.is_match(text) {
        let entry = if functions.iter().any(|f| f.name == "main") {
            "main()".to_string()
        } else {
            match functions.last() {
                Some(f) => format!("{}()", f.name),
                None => "main()".to_string(),
            }
        };
        topics.push((
            "Pas de bloc `if __name__ == \"__main__\":` détecté.".to_string(),
            "Séparez la définition des fonctions de leur exécution : le fichier devient importable sans effet de bord.".to_string(),
        ));
        suggestions.push(format!("if __name__ == \"__main__\":\n    {entry}"));
    }

    let random_re = Regex::new(r"random\.random\(\)|np\.random\.rand\(|numpy\.random\.rand\(").unwrap();
    if random_re.is_match(text) && !text.to_lowercase().contains("seed") && !text.contains("default_rng") {
        topics.push((
            "Tirage aléatoire sans graine fixée.".to_string(),
            "Rendez les expériences reproductibles : les mêmes données doivent donner le même résultat.".to_string(),
        ));
        suggestions.push("rng = np.random.default_rng(42)".to_string());
    }

    let eval_re = Regex::new(r"\b(eval|exec)\s*\(").unwrap();
    if eval_re.is_match(text) {
        topics.push((
            "Appel à eval()/exec() détecté.".to_string(),
            "Remplacez l'exécution dynamique par une logique explicite ou ast.literal_eval().".to_string(),
        ));
        suggestions.push("import ast\nvaleur = ast.literal_eval(texte)".to_string());
    }

    let except_re = Regex::new(r"except\s*:").unwrap();
    if except_re.is_match(text) {
        topics.push((
            "Clause except: sans type d'exception.".to_string(),
            "Attrapez uniquement les exceptions attendues pour ne pas masquer les bugs.".to_string(),
        ));
        suggestions.push("try:\n    resultat = calcul()\nexcept ValueError as exc:\n    print(f\"Valeur invalide : {exc}\")".to_string());
    }

    if functions.is_empty() {
        topics.push((
            "Aucune fonction définie.".to_string(),
            "Regroupez la logique dans des fonctions courtes et testables.".to_string(),
        ));
        suggestions.push("def calcul(donnees):\n    \"\"\"Résume le traitement principal.\"\"\"\n    return donnees".to_string());
    }

    if let Some(f) = functions.iter().find(|f| f.length > 40) {
        topics.push((
            format!("Fonction `{}` longue ({} lignes).", f.name, f.length),
            "Découpez-la en fonctions plus petites, chacune avec une seule responsabilité.".to_string(),
        ));
    }

    let print_re = Regex::new(r"(?m)^\s*print\(").unwrap();
    if print_re.find_iter(text).count() >= 6 {
        topics.push((
            "Nombreux print() de suivi.".to_string(),
            "Utilisez le module logging pour doser les messages (INFO/DEBUG) au lieu de print().".to_string(),
        ));
        suggestions.push("import logging\nlogging.basicConfig(level=logging.INFO)\nlogger = logging.getLogger(__name__)".to_string());
    }

    if parts.classes.is_empty() && functions.len() >= 5 {
        topics.push((
            "Beaucoup de fonctions sans classe ni regroupement.".to_string(),
            "Si un état (poids, configuration) est partagé, envisagez une petite classe ou un dictionnaire de configuration.".to_string(),
        ));
    }

    if topics.is_empty() {
        sections.push("Aucune piste évidente détectée par les règles locales : le script est court et lisible.".to_string());
        suggestions = vec![
            "Ajoutez des tests simples (assert) pour verrouiller le comportement.".to_string(),
            "Relisez les noms de variables : ils doivent décrire la donnée (ex. taux_apprentissage).".to_string(),
        ];
    } else {
        sections.push(format!("**{} axe(s) d'amélioration relevé(s)** — à vous de choisir, rien n'est appliqué automatiquement :", topics.len()));
        sections.push(String::new());
        for (idx, (constat, piste)) in topics.iter().take(8).enumerate() {
            sections.push(format!("{}. {} *Piste :* {}", idx + 1, constat, piste));
        }
    }

    if !parts.issues.is_empty() {
        sections.push(String::new());
        sections.push("**Points également signalés par l'analyse statique :**".to_string());
        for issue in parts.issues.iter().take(6) {
            sections.push(format!("- Ligne {} — {}", issue.line, issue.message));
        }
    }

    sections.push(String::new());
    sections.push("**Plan de vérification conseillé :**".to_string());
    sections.push("1. Appliquez une piste à la fois (copier ou insérer), puis relisez le code.".to_string());
    sections.push("2. Enregistrez avec Ctrl+S : chaque sauvegarde crée une révision consultable dans l'historique.".to_string());
    sections.push(format!("3. Exécutez `python {filename}` dans le terminal IA pour comparer le résultat réel."));

    if suggestions.is_empty() {
        suggestions = parts.issues.iter()
            .filter(|i| i.severity == "error" || i.severity == "warning")
            .map(|i| i.suggestion.clone())
            .take(6)
            .collect();
    }
    if suggestions.is_empty() {
        suggestions = vec![format!("Exécutez `python {filename}` dans le terminal IA pour vérifier le comportement actuel avant de modifier.")];
    }
    let suggestions: Vec<String> = suggestions.into_iter().take(8).collect();
    json!({
        "mode": "improve",
        "answer": sections.join("\n"),
        "suggestions": suggestions,
        "analysis": analysis,
        "applied": false,
        "disclaimer": DISCLAIMER,
    })
}

fn is_python_keyword(name: &str) -> bool {
    matches!(
        name,
        "False" | "None" | "True" | "and" | "as" | "assert" | "async" | "await" | "break" | "class" | "continue"
            | "def" | "del" | "elif" | "else" | "except" | "finally" | "for" | "from" | "global" | "if" | "import"
            | "in" | "is" | "lambda" | "nonlocal" | "not" | "or" | "pass" | "raise" | "return" | "try" | "while"
            | "with" | "yield" | "match" | "case"
    )
}

struct BodyStats {
    calls: Vec<String>,
    returns: usize,
    loops: usize,
    conditionals: usize,
    local_vars: Vec<String>,
    has_print: bool,
}

fn body_stats(block_clean: &str) -> BodyStats {
    let mut calls_set: HashSet<String> = HashSet::new();
    let call_re = Regex::new(r"([A-Za-z_][A-Za-z0-9_]*)\s*\(").unwrap();
    for caps in call_re.captures_iter(block_clean) {
        let Some(m) = caps.get(0) else { continue };
        let Some(name_m) = caps.get(1) else { continue };
        let name = name_m.as_str();
        if is_python_keyword(name) {
            continue;
        }
        let before = block_clean[..m.start()].trim_end();
        if before.ends_with("def") || before.ends_with("class") || before.ends_with("import") {
            continue;
        }
        calls_set.insert(name.to_string());
    }
    let return_re = Regex::new(r"\breturn\b").unwrap();
    let returns = return_re.find_iter(block_clean).count();
    let loop_re = Regex::new(r"(?m)^\s*(?:async\s+)?(?:for|while)\b").unwrap();
    let loops = loop_re.find_iter(block_clean).count();
    let cond_re = Regex::new(r"(?m)^\s*(?:if|elif)\b").unwrap();
    let conditionals = cond_re.find_iter(block_clean).count();
    let assign_re = Regex::new(r"^\s*([A-Za-z_][A-Za-z0-9_]*)\s*(?::[^=\n]+)?=(?!=)").unwrap();
    let mut local_vars: Vec<String> = Vec::new();
    for line in block_clean.lines() {
        if let Some(caps) = assign_re.captures(line) {
            if let Some(name_m) = caps.get(1) {
                let var = name_m.as_str().to_string();
                if !is_python_keyword(&var) && !local_vars.contains(&var) {
                    local_vars.push(var);
                }
            }
        }
    }
    let print_re = Regex::new(r"(?:^|[^.\w])print\s*\(").unwrap();
    let has_print = print_re.is_match(block_clean);
    let mut calls: Vec<String> = calls_set.into_iter().collect();
    calls.sort();
    BodyStats { calls, returns, loops, conditionals, local_vars, has_print }
}

pub fn explain_function(code: &str, name: Option<&str>) -> Value {
    let text = code;
    let lines: Vec<String> = text.lines().map(|l| l.to_string()).collect();
    if let Some(issue) = validate_syntax(&lines) {
        return json!({
            "mode": "explain_function",
            "answer": format!("Impossible d'analyser le script : erreur de syntaxe ligne {}. Corrigez-la d'abord.", issue.line),
            "suggestions": [],
            "applied": false,
            "disclaimer": DISCLAIMER,
        });
    }
    let clean = clean_lines(&lines);
    let (functions, _classes) = parse_defs(&lines, &clean);
    if functions.is_empty() {
        return json!({
            "mode": "explain_function",
            "answer": "Aucune fonction n'a été trouvée dans ce script. L'assistant peut expliquer une fonction dès qu'elle est définie avec `def`.",
            "suggestions": ["Créez une fonction avec def ma_fonction(parametres):"],
            "applied": false,
            "disclaimer": DISCLAIMER,
        });
    }
    let wanted: Option<&str> = match name {
        Some(n) if !n.is_empty() => Some(n),
        _ => None,
    };
    let targets: Vec<&FnInfo> = match wanted {
        Some(n) => functions.iter().filter(|f| f.name == n).collect(),
        None => functions.iter().collect(),
    };
    if targets.is_empty() {
        let listing = functions.iter().map(|f| f.name.clone()).collect::<Vec<_>>().join(", ");
        let wanted_name = wanted.unwrap_or("");
        return json!({
            "mode": "explain_function",
            "answer": format!("Fonction « {wanted_name} » introuvable. Fonctions disponibles : {listing}."),
            "suggestions": [format!("Essayez l'une de ces fonctions : {listing}")],
            "applied": false,
            "disclaimer": DISCLAIMER,
        });
    }
    let mut sections: Vec<String> = Vec::new();
    for f in targets.iter().take(3) {
        let block_clean = clean[f.line - 1..f.end_line].join("\n");
        let stats = body_stats(&block_clean);
        let stat = if f.is_async { "asynchrone" } else { "synchrone" };
        let mut block: Vec<String> = Vec::new();
        block.push(format!("### Fonction `{}`", f.name));
        block.push(String::new());
        block.push(format!("- Ligne {} à {} ({} lignes), fonction {}.", f.line, f.end_line, f.length, stat));
        let params = if f.args.is_empty() { "aucun".to_string() } else { f.args.join(", ") };
        let defaults_part = if f.defaults > 0 { format!(" (valeurs par défaut : {})", f.defaults) } else { String::new() };
        block.push(format!("- Paramètres : {params}{defaults_part}."));
        let doc_part = match &f.doc_first_line {
            Some(first) => format!("oui — {first}"),
            None => "non (ajoutez-en une pour documenter son rôle).".to_string(),
        };
        block.push(format!("- Docstring : {doc_part}"));
        if !stats.local_vars.is_empty() {
            let vars = stats.local_vars.iter().take(15).cloned().collect::<Vec<_>>().join(", ");
            block.push(format!("- Variables locales assignées : {vars}."));
        }
        if !stats.calls.is_empty() {
            let called = stats.calls.iter().take(15).cloned().collect::<Vec<_>>().join(", ");
            block.push(format!("- Fonctions/méthodes appelées : {called}."));
        }
        let attention = if stats.returns == 0 { " **Attention : aucun return explicite (la fonction renvoie None).**" } else { "" };
        block.push(format!(
            "- Structure : {} condition(s), {} boucle(s), {} retour(s).{attention}",
            stats.conditionals, stats.loops, stats.returns
        ));
        if stats.loops > 0 && stats.returns == 0 && stats.has_print {
            block.push("- La fonction affiche des résultats avec print() au lieu de renvoyer une valeur : pour la réutiliser dans un entraînement, préférez return.".to_string());
        }
        sections.push(block.join("\n"));
    }
    let answer = sections.join("\n\n");
    let suggestions = [
        "Ajoutez une docstring et des annotations de type pour clarifier les entrées/sorties.",
        "Écrivez un petit test (assert) avec une entrée connue pour vérifier le résultat.",
    ];
    json!({
        "mode": "explain_function",
        "answer": answer,
        "suggestions": suggestions,
        "applied": false,
        "disclaimer": DISCLAIMER,
    })
}

pub fn run_assistant(
    mode: &str,
    question: &str,
    code: &str,
    error: &str,
    _filename: &str,
    function_name: Option<&str>,
) -> Value {
    let mode = mode.trim().to_lowercase();
    let question = clean_question(question);
    match mode.as_str() {
        "explain_error" => {
            let err_text = if error.trim().is_empty() && !question.is_empty() {
                question.clone()
            } else {
                error.to_string()
            };
            let truncated = slice_chars(&err_text, 12000);
            let arg = if !truncated.is_empty() { truncated } else { question.clone() };
            let code_opt = if code.is_empty() { None } else { Some(code) };
            explain_error(&arg, code_opt)
        }
        "explain_formula" => explain_formula(if !question.is_empty() { question.as_str() } else { error }),
        "improve" => {
            let text = if !code.trim().is_empty() { code } else { question.as_str() };
            improve_code(text, "script.py")
        }
        "analyze" | "analyze_code" => {
            let text = if !code.trim().is_empty() { code.to_string() } else { question.clone() };
            analyze_code(&text, "script.py")
        }
        "explain_function" => {
            let text = if !code.trim().is_empty() { code.to_string() } else { question.clone() };
            explain_function(&text, function_name)
        }
        "explain_concept" | "general" | "question" => {
            if !code.trim().is_empty() && question.trim().is_empty() {
                return analyze_code(code, "script.py");
            }
            let q = if !question.is_empty() { question.as_str() } else { code };
            let mut result = explain_formula(q);
            if let Some(obj) = result.as_object_mut() {
                obj.insert("mode".to_string(), json!(mode.clone()));
            }
            result
        }
        _ => {
            let q = if !question.is_empty() {
                question.as_str()
            } else if !error.is_empty() {
                error
            } else {
                code
            };
            explain_formula(q)
        }
    }
}

