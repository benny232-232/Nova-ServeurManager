# IA locale — NOVA Server Manager

## Principe

« Créer mon IA » signifie choisir un modèle open source, le personnaliser
(instructions, paramètres, base de connaissances) et l'utiliser en local. On
n'entraîne pas un grand modèle de langage de zéro. Le laboratoire NumPy existant
reste le module d'entraînement réel.

## Installation

Installation optionnelle :

```
sudo bash scripts/install.sh --with-ai
```

Le script télécharge le script officiel Ollama, affiche son empreinte SHA-256 et
demande une confirmation explicite. Sans l'option, rien ne change.

Source officielle : https://ollama.com/install.sh (documentation :
https://docs.ollama.com/linux). Date de référence : 22 décembre 2026.

Ollama écoute uniquement sur `127.0.0.1:11434`. Il n'est jamais exposé au réseau.

## Garde-fou ressources

Avant de charger un modèle, la taille estimée est comparée à la RAM libre, en
tenant compte de Minecraft (réserve par défaut 2 Gio). Si la RAM libre est basse,
un avertissement jaune est affiché.

Le drop-in systemd fixe `MemoryMax` à 55 % de la RAM réelle, `CPUWeight=50`,
`Nice=10`, `OLLAMA_KEEP_ALIVE=5m`, `OLLAMA_MAX_LOADED_MODELS=1`,
`OLLAMA_NUM_PARALLEL=1`.

## Fonctions

- Modèles : liste, téléchargement avec progression, détails, suppression.
- Chat : réponse en flux, Stop, Markdown, historique par utilisateur.
- Mes IA : assistant personnalisé = modèle + instructions + paramètres + base de
  connaissances, matérialisé par un Modelfile Ollama.
- Base de connaissances (RAG) : import de texte et Markdown, découpage, embeddings
  locaux, stockage SQLite, réponses avec sources citées.

## Exclusion des secrets

Les fichiers suivants ne sont jamais indexés : `.env`, `.env.*`, `*.pem`,
`*.key`, `*.p12`, `*.pfx`, `*.sqlite`, `*.db`, `tokens.json`, `token.json`,
`auth.json`, `credentials.json`, `secrets.json`, dossiers `.git` et `node_modules`,
et tout fichier dont le nom contient `secret`, `credential`, `token` ou `password`.
Un fichier texte contenant une clé privée est aussi refusé.

## Permissions

- `ai.chat` : viewer et plus.
- `ai.build` : operator et plus.
- `ai.manage` : admin (installer, télécharger, supprimer, vider l'index).

## Confidentialité

Tout reste sur le serveur. Aucune donnée n'est envoyée à un service externe.
Bouton « Tout effacer » dans les réglages.

## Vérification

```
bash scripts/verify-fedora.sh
```

Les contrôles Ollama sont ignorés proprement si Ollama n'est pas installé.