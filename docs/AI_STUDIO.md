# NOVA AI Studio — guide d'utilisation

NOVA AI Studio est le module d'intelligence artificielle intégré à NOVA Server Manager. Il apparaît dans le menu principal (**NOVA AI Studio**, page `/ai`) et partage tout avec le reste de NOVA : même connexion, mêmes rôles et permissions, mêmes notifications, mêmes préférences, même journal d'activité. Ce n'est ni une seconde application, ni un second système de connexion.

Tout ce qui est affiché provient de calculs et de fichiers réels : aucun bouton fictif, aucune donnée simulée.

---

## 1. Accès et permissions

| Permission | Rôles | Ce qu'elle permet |
| --- | --- | --- |
| `ai.view` | viewer, operator, admin | Consulter les projets, fichiers, datasets, entraînements, modèles, réseau, historique, assistant et ressources. |
| `ai.use` | operator, admin | Créer, modifier, importer, supprimer, exécuter des scripts Python, entraîner, enregistrer des modèles, créer des commits Git locaux. |

Un compte `viewer` voit l'interface en lecture seule : les boutons de modification et d'exécution sont désactivés et rappellent que `ai.use` est requis. Chaque route REST et chaque WebSocket vérifient la permission côté serveur.

Le module peut être désactivé par `NOVA_AI_ENABLED=false` dans `/etc/nova/nova.env` (ou `backend/.env` en développement) ; un message explicite s'affiche alors à la place de l'espace de travail.

---

## 2. Projets

Chaque projet est isolé dans `NOVA_DATA_DIR/ai/projects/<id>/` (par défaut `/var/lib/nova/ai/projects/<id>/`) :

| Élément | Rôle |
| --- | --- |
| `project.json` | Métadonnées du projet (nom, description, template, dates, état archivé). |
| `main.py`, `neuron.py`, `train.py`… | Code Python du projet (les scripts du template sont réellement exécutables). |
| `data/*.dataset.json` | Datasets (colonnes, lignes, répartition train / validation / test, graine). |
| `models/` | Modèles enregistrés (`.json` + métadonnées) et exports `.novamodel`. |
| `results/runs/` | Résultats des entraînements (configuration, métriques par époque, historique). |
| `logs/ai-events.jsonl` | Journal des événements du projet. |
| `.history/` | Révisions des fichiers (contenu complet horodaté + auteur). |
| `docs/` | Documentation libre du projet. |
| `.venv/` | Environnement virtuel isolé, créé à la demande (optionnel). |
| `.git/` | Dépôt Git local optionnel (commits locaux uniquement). |

Le bouton **Projets** ouvre la gestion des projets :

- **Nouveau projet** : template « Projet NOVA (recommandé) » (neurone artificiel, réseau multicouche, entraînement, tests, datasets XOR / régression / phrases, documentation) ou « Projet vierge ».
- **Ouvrir / Revenir au projet** : change le projet actif de l'espace de travail.
- **Dupliquer** : copie code, datasets, modèles et résultats.
- **Exporter** : archive `.novaproject.zip` réimportable sur un autre serveur NOVA (sans `.venv` ni `.git`).
- **Importer un projet** : depuis une archive `.novaproject.zip`.
- **Archiver** : le projet reste consultable mais n'est plus modifiable.
- **Supprimer** : suppression définitive avec confirmation ; le projet par défaut « NOVA » ne peut être ni archivé ni supprimé.

Au premier démarrage, si aucun projet n'existe, le projet **NOVA** est créé automatiquement. Ses fichiers `data/xor.csv`, `data/points.csv` et `data/phrases.csv` sont convertis en datasets prêts à l'emploi (XOR, Régression points, Phrases).

---

## 3. Éditeur de code

- Éditeur **Monaco** (coloration Python, autocomplétion, extraits `def`, `class`, `import numpy`, `sigmoid`…, raccourcis de commentaire).
- Explorateur de fichiers : arborescence, recherche, création de fichier / dossier, renommage, suppression, actualisation. Les dossiers internes (`.venv`, `.git`, `.history`, caches) sont masqués et protégés.
- **Enregistrer** : bouton ou `Ctrl+S`. Chaque sauvegarde crée une **révision** complète dans `.history/` (badge « Enregistré » + notice avec l'identifiant de révision).
- **Enregistrer sous** : `Ctrl+Maj+S` (ou bouton dédié) pour créer une copie.
- Contenu non enregistré : un indicateur signale les modifications en attente ; changer de fichier ou de projet les conserve dans l'éditeur tant que l'onglet reste ouvert.
- **Diagnostics** : analyse Python (erreurs de syntaxe) et **Ruff** si disponible, affichés dans le panneau de problèmes de l'éditeur.
- Raccourci `Ctrl+`` ` pour ouvrir / fermer le terminal.

---

## 4. Terminal IA

Le terminal IA exécute uniquement des scripts Python dans le cadre contrôlé du projet :

- **Aucun shell** : la commande est découpée strictement ; seuls `python`, `python3`, `pip`, `pip3` sont acceptés ; les opérateurs shell (`;`, `&&`, `|`, `>`, `&`…) sont refusés.
- **Environnement isolé** : bouton **Créer l'environnement Python** pour générer le `.venv` du projet (Python + `numpy`). Sans venv, le terminal utilise le Python hôte (celui du service NOVA) et l'indique clairement.
- **Jamais root** : les processus tournent sous l'utilisateur du service (`nova`) ; les variables `NOVA_*` (secrets, clés) sont retirées de l'environnement.
- **Limites** : mémoire, temps CPU, délai global, priorité réduite (`nice`), threads BLAS limités, sortie plafonnée. Voir section 10.
- **Sortie en direct** (WebSocket) : stdout/stderr, code de sortie, durée ; historique des commandes du projet avec réouverture (« Voir »).
- **Arrêt** : bouton **Arrêter** à tout moment (SIGTERM puis SIGKILL sur le groupe de processus). L'état affiche « Arrêté », le code de sortie et la durée réelle.
- Commandes rapides : `python main.py`, `python test.py`, `python neuron.py`, `python train.py`, régression sur `points.csv`.
- `pip` : sous-commandes limitées (`install`, `uninstall`, `list`, `show`, `freeze`, `check`), noms de paquets validés. Exemple : `pip install pandas` (après création du venv).

---

## 5. Datasets

- **Import** : CSV (virgules, points-virgules ou tabulations), JSON (liste d'objets ou `{ "columns", "rows" }`), TXT (une valeur par colonne). Le séparateur et l'entête sont détectés, les types inférés.
- **Création manuelle** : nom, colonnes, lignes (`x1, x2, y`), répartition train / validation / test, graine.
- **Validation réelle** : types de colonnes, valeurs manquantes, doublons, colonnes numériques utilisables, problèmes bloquants ou remarques.
- **Splits** : ratios configurables (entraînement / validation / test) + graine ; pour les petits datasets (≥ 3 lignes), au moins 1 exemple est garanti en validation et en test si leur ratio est non nul (ex. XOR à 4 lignes → 2 / 1 / 1).
- **Édition** : ajout, modification et suppression de lignes, renommage / description, suppression du dataset.
- **Pagination** et filtres par split (Toutes, Entraînement, Validation, Test).
- Stockage : `data/<id>.dataset.json` dans le projet.

---

## 6. Entraînement

Le panneau **Entraînement** construit un réseau multicouche (MLP) réel avec NumPy :

- **Tâches** : classification (cible catégorielle, sortie sigmoïde / softmax) et régression (cible numérique, sortie linéaire).
- **Réglages** : dataset, cible, features numériques, neurones cachés (1 à 3 couches), activation (`relu`, `tanh`, `sigmoid`, `linear`), optimiseur (`adam`, `sgd`, `rmsprop`, `momentum`), taux d'apprentissage, époques, taille de lot, graine.
- **Suivi en direct** : progression par époque, perte (entraînement / validation), exactitude ou MSE / MAE / R², graphiques Recharts.
- **Contrôles** : pause, reprise, arrêt, réinitialisation. L'entraînement s'exécute dans un thread daemon avec limites de threads BLAS et priorité réduite ; l'interface reste réactive et Minecraft n'est pas perturbé.
- **Fin** : notification NOVA, résumé (métriques, durée), run conservé dans `results/runs/` et visible dans l'historique.
- **Enregistrer le modèle** : donne un nom au run terminé et l'ajoute à la bibliothèque de modèles.
- Si le serveur redémarre pendant un entraînement, la tâche en mémoire est interrompue : relancez-la depuis l'interface.

---

## 7. Modèles et visualisation du réseau

- **Bibliothèque** : liste des modèles enregistrés (architecture, paramètres, métriques, taille, date), détail avec statistiques des poids par couche, réseau intégré, notes.
- **Évaluer** : sur un dataset et un split (`all`, `train`, `val`, `test`) — exactitude ou MSE / MAE / R², aperçu des prédictions vs valeurs attendues.
- **Comparer** : 2 à 4 modèles côte à côte.
- **Exporter / Importer** : fichier `.novamodel` (JSON) ; **Dupliquer**, **Supprimer**.
- **Réseau** (panneau de droite ou onglet Réseau) : graphe SVG maison (aucune dépendance de graphe) — neurones d'entrée, couches cachées, sortie, biais et connexions pondérées ; sélection d'un neurone pour voir sa valeur, son biais, son activation et ses connexions entrantes / sortantes ; choix de l'entraînement ou du modèle affiché.
- Les poids et valeurs affichés proviennent du dernier passage réel (entraînement ou évaluation), pas d'une illustration.

---

## 8. Historique, révisions et Git

- **Révisions & versions** : chaque sauvegarde de fichier crée une révision (date, fichier, auteur, message, taille). Actions : **Voir**, **Diff vs actuel**, **Restaurer** (la restauration crée une nouvelle révision : rien n'est perdu).
- **Activité du projet** : événements réels (créations, sauvegardes, entraînements, modèles, Git…).
- **Git** (si `git` est installé) : état du dépôt local (branche, modifications, dernier commit), `git diff`, **créer un commit local** avec message, journal des commits. Les commits ne sont jamais envoyés vers un serveur distant ; `.venv`, `.history`, `logs` et caches sont exclus.

---

## 9. Assistant local

L'assistant est **local et déterministe** (règles + analyse statique Python, pas un grand modèle de langage, aucun service externe, aucune clé, aucun envoi de données). Six modes :

1. **Expliquer une erreur Python** : traceback, exception, message du terminal (cause probable, piste, exemple).
2. **Expliquer une formule** : sigmoïde, ReLU, gradient, rétropropagation, perte, taux d'apprentissage, normalisation…
3. **Analyser le script courant** : lignes, fonctions, classes, imports, erreurs de syntaxe, mauvaises pratiques (docstring manquante, `eval`/`exec`, `except:` nu, import inutilisé, aléatoire sans graine…).
4. **Proposer des améliorations** : axes concrets pour le script ouvert (docstrings, bloc `if __name__ == "__main__":`, graine aléatoire, `eval`, tests, logging…) et points signalés par l'analyse statique.
5. **Expliquer une fonction** : rôle, paramètres, variables, appels, structure, points d'attention.
6. **Question sur les réseaux de neurones** : réponses issues d'une base de connaissances locale.

Garanties :

- L'assistant **ne modifie jamais le code** : aucune écriture automatique, aucune exécution.
- Chaque réponse porte la mention « Aucune modification appliquée » et `applied: false`.
- Les suggestions peuvent être **copiées** ou **insérées** (bouton « Insérer dans l'éditeur ») à la fin du fichier ouvert : l'insertion reste non enregistrée jusqu'à votre `Ctrl+S`.
- La sortie du terminal IA est la seule preuve de ce que Python a réellement exécuté.

---

## 10. Ressources, limites et configuration

L'onglet **Ressources** affiche en temps réel (interrogation toutes les 2,5 s) : CPU et charge par cœur, RAM et swap, stockage du dossier IA et du disque, GPU détectés (information), processus NOVA (PID, RSS, CPU, threads, nice), tâches IA actives, limites appliquées et recommandations.

| Variable (`/etc/nova/nova.env`) | Défaut | Effet |
| --- | --- | --- |
| `NOVA_AI_ENABLED` | `true` | Active / désactive le module. |
| `NOVA_AI_DIR` | `$NOVA_DATA_DIR/ai` | Dossier de stockage des projets IA. |
| `NOVA_AI_SEED_DEFAULT_PROJECT` | `false` | Désactivé : aucun projet n'est créé automatiquement. Mettre `true` pour créer le projet « NOVA » au premier démarrage. |
| `NOVA_AI_MAX_CONCURRENT_JOBS` | `2` | Scripts + entraînements simultanés (au-delà, lancements refusés). |
| `NOVA_AI_MAX_MEMORY_MB` | `3072` | Mémoire maximale par processus IA (`RLIMIT_AS`). |
| `NOVA_AI_JOB_CPU_SECONDS` | `1800` | Temps CPU maximal par script (`RLIMIT_CPU`). |
| `NOVA_AI_JOB_TIMEOUT_SECONDS` | `3600` | Durée murale maximale par script. |
| `NOVA_AI_MAX_THREADS` | `2` | Threads BLAS / OpenMP (NumPy) pour préserver les cœurs de Minecraft. |
| `NOVA_AI_NICE` | `10` | Priorité réduite des processus IA. |
| `NOVA_AI_MAX_FILE_KB` | `512` | Taille maximale d'un fichier éditable (Ko). |
| `NOVA_AI_MAX_UPLOAD_MB` | `20` | Taille maximale d'un fichier importé (Mo). |
| `NOVA_AI_MAX_DATASET_ROWS` | `50000` | Lignes maximales par dataset. |
| `NOVA_AI_MAX_EPOCHS` | `5000` | Époques maximales par entraînement. |
| `NOVA_AI_PROJECT_IMPORT_MAX_MB` | `200` | Taille maximale d'une archive de projet. |
| `NOVA_AI_TRAINING_HISTORY_LIMIT` | `30` | Nombre de runs conservés par projet. |

Matériel cible : Intel Core i5-6200, 16 Go de RAM, SSD 256 Go, sans GPU CUDA supposé. Le moteur intégré (neurones, MLP, entraînement, évaluation) fonctionne sur CPU avec NumPy ; aucun CUDA n'est requis. Un GPU éventuel est signalé dans l'onglet Ressources mais n'est pas exploité par le moteur intégré.

---

## 11. Dépannage

| Symptôme | Cause | Solution |
| --- | --- | --- |
| « NOVA AI Studio est désactivé » | `NOVA_AI_ENABLED=false` | Passer à `true` dans `/etc/nova/nova.env` puis redémarrer `nova.service`. |
| NumPy ou Ruff indiqué « absent » | Dépendances du backend manquantes | `sudo ./scripts/update.sh` (installe `backend/requirements.txt`) puis redémarrer le service. |
| Boutons d'édition / d'exécution grisés | Permission `ai.use` absente (compte `viewer`) | Utiliser un compte `operator` ou `admin`. |
| « environnement du projet requis » | Le `.venv` du projet n'existe pas | Onglet Terminal IA → **Créer l'environnement Python**. |
| Commande refusée | Exécutable hors allowlist ou opérateur shell | Utiliser uniquement `python …` ou `pip …`, sans `;`, `&&`, `|`, `>`. |
| Mémoire insuffisante pendant un entraînement | Réseau ou lot trop grands, ou limite atteinte | Réduire neurones / lot / époques, ou augmenter `NOVA_AI_MAX_MEMORY_MB` avec prudence. |
| Entraînement ou script interrompu après redémarrage | Tâches en mémoire non persistantes | Relancer l'opération : datasets, révisions, modèles et runs enregistrés sont conservés. |
| Onglet Git indisponible | `git` n'est pas installé | Installer `git` (`sudo dnf install -y git`) ; l'historique interne des révisions reste utilisable sans Git. |
| Sauvegarde des projets IA | — | Exporter le projet (`.novaproject.zip`) ou sauvegarder `/var/lib/nova/ai/` par un moyen externe. |

---

## 12. Limites connues

- L'assistant est déterministe : il ne génère pas de code libre comme un grand modèle de langage ; il explique, analyse et propose des pistes à partir de règles locales.
- Le moteur d'entraînement intégré (NumPy) cible les petits et moyens réseaux denses (MLP) sur CPU : pas de convolution, pas d'entraînement GPU intégré, pas de traitement NLP avancé (les questions/réponses de l'assistant sont des règles locales).
- Les entraînements et scripts s'exécutent en mémoire du service : un redémarrage les interrompt.
- Git est strictement local : aucun push, pull ou dépôt distant n'est géré.
- Aucun service externe, aucune télémétrie et aucune clé API ne sont utilisés par AI Studio.
