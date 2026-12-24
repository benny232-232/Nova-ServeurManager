# NOVA Server Manager

Logiciel complet de gestion pour serveur Fedora : backend **Rust (Axum)** — binaire unique `nova-server` pour HTTP(S) + WebSocket, mêmes API, même base SQLite et même interface —, interface **React / TypeScript / Tailwind** responsive, application **Windows Electron** avec installateur `.exe`, terminal PTY réel, **NOVA AI Studio** (éditeur Python, datasets, réseaux de neurones, entraînement, modèles, assistant local), console Minecraft RCON, bot Discord, Playit, monitoring, fichiers, réseau, mises à jour DNF, sauvegardes, notifications, alimentation et sécurité. Le backend Python FastAPI d'origine reste dans `backend/` comme référence et repli automatique de l'installation.

Aucune maquette, aucun bouton fictif : chaque écran appelle une API réelle du backend.

---

## Sommaire

- [Fonctionnalités](#fonctionnalités)
- [Architecture](#architecture)
- [Arborescence](#arborescence)
- [Installation rapide sur Fedora Server](#installation-rapide-sur-fedora-server)
- [Application Windows (Electron)](#application-windows-electron)
- [Développement local](#développement-local)
- [Tests](#tests)
- [Sécurité](#sécurité)
- [Documentation](#documentation)

---

## Fonctionnalités

| Domaine | Ce que fait NOVA |
| --- | --- |
| **Tableau de bord** | État des services gérés, métriques CPU / RAM / disque / réseau en temps réel, activité récente, alertes. |
| **Services systemd** | Liste, recherche, filtres, détail complet (PID, uptime, mémoire, fragment, répertoire), démarrage / arrêt / redémarrage / activation / désactivation **limités aux unités autorisées**, journaux en direct (WebSocket). |
| **Terminal** | Vrai terminal PTY (bash, sh, zsh, fish) multi-onglets, redimensionnement, reconnexion, historique local filtrable, copier/coller, plein écran. Réservé aux rôles autorisés. |
| **Minecraft** | État du serveur, console RCON réelle (protocole Source), commandes rapides (save-all, liste des joueurs, TPS…), édition de `server.properties` (mot de passe RCON masqué), fichiers du serveur, journaux, actions systemd. |
| **Discord** | État du bot, journaux, redémarrage, sauvegarde / restauration des fichiers **sans jamais lire ni copier `.env` ou les jetons** (helpers root dédiés). |
| **Playit** | État du tunnel, adresse publique, journaux, actions systemd. |
| **Monitoring** | Graphiques temps réel et historiques (Recharts), processus, températures, charge, réseau, seuils d'alerte RAM / disque. |
| **Fichiers** | Navigateur multi-racines sécurisé : lecture, édition de texte, téléchargement, upload, mkdir, renommage, copie, déplacement, suppression (copie de sécurité automatique), tri, recherche, fichiers cachés. |
| **NOVA AI Studio** | Module d'IA intégré au menu principal : éditeur Python Monaco, projets isolés, terminal Python contrôlé (sans shell, venv par projet, limites CPU/RAM), datasets (import CSV/JSON/TXT, édition, splits), neurones et réseaux multicouches NumPy (classification, régression), entraînement en arrière-plan (pause/reprise/arrêt), visualisation SVG du réseau, bibliothèque de modèles (évaluation, comparaison, export), historique des révisions et Git local, ressources, assistant local déterministe (suggestions jamais appliquées automatiquement). |
| **Réseau** | Interfaces, ports en écoute, Tailscale, firewalld, diagnostics (ip, route, DNS, ss, nmcli, tailscale). |
| **Mises à jour** | `dnf check-update`, liste des paquets disponibles, historique, recherche, lancement des mises à jour en tâche de fond avec suivi. |
| **Sauvegardes** | Monde Minecraft (cohérence RCON `save-off` / `save-all`), configuration Minecraft, mods, configuration NOVA, bot Discord (sans secrets), fichiers choisis. Restauration avec confirmation forte et sauvegarde de sécurité préalable, téléchargement, suppression. |
| **Alimentation** | Extinction / redémarrage différé ou immédiat, annulation. Confirmation forte : texte exact + mot de passe + délai. |
| **Notifications** | Centre de notifications persistant (stockage SQLite), flux temps réel, navigateur (Web Notifications) et Windows (Electron). |
| **Paramètres** | Thèmes Dark, Light, Midnight, personnalisé (11 couleurs), Inter + JetBrains Mono, langue FR/EN, préférences terminal, changement de mot de passe, sessions actives, utilisateurs, audit. |
| **Sécurité** | Argon2id, sessions SQLite (jetons hachés SHA-256), cookies HttpOnly/Secure/SameSite, CSRF double-submit, limitation des tentatives, rôles `admin` / `operator` / `viewer`, journal d'audit, en-têtes CSP/HSTS. |

---

## Architecture

```
┌─────────────────────────┐        HTTP(S) + WebSocket      ┌──────────────────────────────┐
│  Application Windows    │  ───────────────────────────▶   │  Fedora Server               │
│  Electron (interface    │                                 │  nova.service (utilisateur   │
│  Web + pont sécurisé)   │  ◀───────────────────────────   │  système "nova")             │
└─────────────────────────┘                                 │  Rust + Axum (nova-server)   │
┌─────────────────────────┐                                 │   ├─ API REST /api/*         │
│  Navigateur (Web)       │  ───────────────────────────▶   │   ├─ WebSocket /ws/*         │
└─────────────────────────┘                                 │   ├─ Frontend React compilé  │
                                                            │   └─ SQLite /var/lib/nova    │
                                                            └──────────────┬───────────────┘
                                                                           │ sudo -n limité
                                                            ┌──────────────▼───────────────┐
                                                            │ Helpers root contrôlés       │
                                                            │ /usr/local/sbin/nova-*       │
                                                            │ • nova-ctl    (systemd)      │
                                                            │ • nova-power  (extinction)   │
                                                            │ • nova-dnf    (mises à jour) │
                                                            │ • nova-backup-discord        │
                                                            │ • nova-restore-discord       │
                                                            └──────────────────────────────┘
```

- **Un seul backend** sert l'API, les WebSockets, le terminal et l'interface compilée : l'exécutable Rust `nova-server` (Axum, `rust/`). Le backend Python FastAPI (`backend/`) reste la référence de comportement et le repli si le binaire Rust ne peut pas être installé.
- Le service tourne avec l'utilisateur système **`nova`**, sans shell root, sans mot de passe.
- Les actions privilégiées passent par **5 helpers root** à arguments validés et une liste de règles `sudoers` strictement limitée (aucun `NOPASSWD: ALL`).
- Le dossier du bot Discord n'est **jamais** dans les racines du gestionnaire de fichiers ; ses sauvegardes passent par un helper root qui exclut `.env`, jetons et clés.

---

## Arborescence

```
nova/
├── rust/                    # Backend Rust (Axum) — binaire nova-server
│   ├── src/                 # main, config, db, auth, routes (18 modules), services, monitoring, ai/*, files, terminal, minecraft…
│   ├── templates/nova/      # Modèles de projets NOVA AI Studio embarqués dans le binaire
│   ├── tests/smoke_rust.py  # Test de fumée HTTP/WebSocket du backend Rust
│   ├── bin/nova-server      # Binaire Linux x86_64 précompilé (archive ; sinon compilation automatique)
│   ├── Cargo.toml / Cargo.lock
│   └── PORTING.md, PORTING-AI.md  # Contrat de portage et d'architecture
├── backend/                 # Backend Python FastAPI (référence et repli)
│   ├── app/
│   │   ├── api/             # Routeurs REST + WebSocket
│   │   ├── ai/              # NOVA AI Studio : projets, fichiers, datasets, réseaux NumPy, entraînement, modèles, assistant, ressources
│   │   ├── core/            # Configuration, sécurité, permissions
│   │   ├── database/        # Modèles SQLAlchemy 2 + SQLite
│   │   ├── files/           # Gestionnaire de fichiers sécurisé
│   │   ├── monitoring/      # Collecte de métriques psutil
│   │   ├── security/        # Argon2id, sessions, mots de passe
│   │   ├── services/        # Minecraft/RCON, Discord, Playit, backups, DNF…
│   │   ├── terminal/        # PTY réel (os.openpty)
│   │   ├── cli.py           # Gestion des comptes en ligne de commande
│   │   ├── main.py          # Application, middlewares, SPA
│   │   └── server.py        # Point d'entrée Uvicorn
│   ├── tests/               # 80 tests pytest (dont 20 pour NOVA AI Studio)
│   └── requirements.txt
├── frontend/                # React 18 + TypeScript + Tailwind + Vite
│   ├── src/
│   │   ├── ai/              # Composants NOVA AI Studio (Monaco, Recharts, graphe réseau SVG)
│   │   ├── components/      # ui.tsx, LogViewer, Logo
│   │   ├── hooks/           # Auth, préférences, événements temps réel, i18n
│   │   ├── layouts/         # AppLayout (sidebar, topbar, notifications)
│   │   ├── pages/           # 15 pages réelles (dont AiStudioPage)
│   │   ├── services/        # Client API (CSRF, erreurs, upload, download)
│   │   ├── styles/          # Thèmes et composants CSS
│   │   └── terminal/        # xterm.js (onglets, thème, historique)
│   └── dist/                # Build de production servi par le backend
├── desktop/                 # Application Windows Electron
│   ├── electron/            # main.js, preload.js, connect.html, connect.js
│   ├── assets/              # icon.ico, icon.png, generate_icon.py
│   └── package.json         # electron-builder (NSIS x64)
├── scripts/
│   ├── install.sh           # Installation Fedora complète
│   ├── update.sh            # Mise à jour sans perte de configuration
│   ├── uninstall.sh         # Désinstallation (--dry-run, --purge, --backup)
│   ├── nova.service         # Unité systemd durcie
│   └── helpers/             # Helpers root (nova-ctl, nova-power, nova-dnf…)
├── docs/                    # Installation, Windows, sécurité
├── .env.example             # Toutes les variables NOVA_*
└── README.md
```

---

## Installation rapide sur Fedora Server

> Détails complets : [docs/INSTALL_FEDORA.md](docs/INSTALL_FEDORA.md)

```bash
# 1. Extraire l'archive (par exemple dans D:\jeux\nova sur Windows, puis la copier sur le serveur)
#    ou directement sur le serveur : unzip NOVA-Server-Manager.zip && cd nova

# 2. Prérequis Fedora
sudo dnf install -y python3 python3-pip python3-virtualenv openssl sudo policycoreutils acl
#    Le binaire Rust précompilé (rust/bin/nova-server) est dans l'archive.
#    S'il est absent ou incompatible, install.sh installe cargo/rust via dnf et compile rust/.

# 3. Installation (l'interface frontend/dist est déjà compilée dans l'archive)
#    Le script ouvre aussi le port 8443/tcp dans firewalld (accès réseau local et Tailscale).
cd nova
sudo ./scripts/install.sh --admin-user admin
#   Le script demande le mot de passe administrateur (10 caractères minimum, 3 types de caractères).
#   Mode non interactif : NOVA_ADMIN_PASSWORD='...' sudo -E ./scripts/install.sh
```

À la fin, le script affiche l'adresse d'accès (par exemple `http://192.168.1.20:8443`), le compte administrateur et les étapes recommandées.

- **Aucun certificat à approuver** : par défaut le serveur écoute en **HTTPS** (`https://<ip>:8443`, ou le port choisi avec `--port` ; évitez `9090`, déjà utilisé par Cockpit sur Fedora Server) avec un certificat auto-signé généré automatiquement. L'application Windows accepte automatiquement le certificat de l'adresse configurée : rien à approuver, rien à importer. Dans un navigateur, acceptez simplement l'avertissement (ou utilisez `tailscale cert`).
- **HTTP sans certificat** (optionnel) : `sudo ./scripts/install.sh --no-tls` désactive TLS (`http://<ip>:8443`). Sur le réseau local, le mot de passe circule alors en clair : réservez ce mode au réseau de confiance ou à Tailscale. Relancer `install.sh` sans `--no-tls` revient en HTTPS.
- Le script est **idempotent** : le relancer met à jour le code sans écraser `/etc/nova/nova.env`, les unités gérées ni la base.
- Personnalisation : `--minecraft-dir`, `--discord-dir`, `--managed-units`, `--file-roots`, `--port`, `--terminal-cwd`, `--terminal-runas` (terminal sous un utilisateur Fedora au lieu de `nova`), `--ai-dir` (dossier NOVA AI Studio). Voir `sudo ./scripts/install.sh --help`.

Mise à jour / désinstallation :

```bash
sudo ./scripts/update.sh                # code + dépendances + helpers, configuration conservée
sudo ./scripts/uninstall.sh --dry-run   # affiche ce qui serait supprimé, ne modifie rien
sudo ./scripts/uninstall.sh             # retire service, code, helpers, sudoers, ACL ; garde les données
sudo ./scripts/uninstall.sh --purge     # suppression totale (données, configuration, compte nova)
```

Le désinstalleur retire aussi les éléments prévus par NEON (broker, `/etc/pam.d/nova`,
groupes `nova-*`) s'ils existent, et ne touche jamais Minecraft, Discord, Playit ni
Tailscale. Options : `--backup <dossier>` (archive tar.gz de `/etc/nova` et
`/var/lib/nova`, mode 600), `--deploy-dir`, `--remove-ollama`, `--yes`. Comme le
script vit dans le dépôt et que `/opt/nova` est supprimé, copiez-le d'abord hors de
ce dossier :

```bash
sudo cp /home/bcailliez/nova-deploy/desinstaller.sh /root/
sudo bash /root/desinstaller.sh --dry-run
sudo bash /root/desinstaller.sh --purge
```

---

## Application Windows (Electron)

> Détails complets : [docs/WINDOWS.md](docs/WINDOWS.md)

L'application Windows embarque l'interface NOVA dans une fenêtre native. Elle se connecte au serveur Fedora de deux façons : **SSH** (recommandée, comme Celestech Server Manager : adresse, port 22, utilisateur `bcailliez`, mot de passe ou clé privée, tunnel local vers le port de NOVA, clé d'hôte vérifiée) ou **adresse directe HTTP(S)** (certificat du serveur accepté automatiquement).

```powershell
cd desktop
npm install
npm run dist:win        # génère release\NOVA-Server-Manager-Setup-1.0.0.exe (NSIS x64)
```

Pour construire l'installateur sans droits administrateur, double-cliquez sur **`construire-installateur.bat`** à la racine : il utilise le Node.js 20 portable installé par `installer-nova.bat` et écrit `desktop\release\NOVA-Server-Manager-Setup-<version>.exe`.

Pour lancer NOVA sur Windows, double-cliquez sur **`installer-nova.bat`** à la racine du dossier : il installe Node.js 20 si besoin en version portable dans `%LOCALAPPDATA%\NOVA\node20` (archive ZIP incluse dans `node20/`, sinon téléchargée depuis nodejs.org et vérifiée par empreinte SHA-256), **sans aucun droit administrateur**, puis appelle `lancer-nova.bat` qui installe les dépendances au premier lancement et ouvre l'application. Ensuite, **`lancer-nova.bat`** suffit pour les lancements suivants : il ouvre la version du dossier (`desktop\release\win-unpacked`, sinon les sources via Electron avec `npm install` pour Electron et `ssh2`, sinon l'application installée).

- Au premier lancement, un **écran local de connexion** propose l'onglet **Connexion SSH (recommandée)** : adresse `192.168.1.35`, port `22`, utilisateur `bcailliez`, mot de passe Linux ou clé privée, port NOVA détecté automatiquement (`9090`, `8443`, puis les autres ports en écoute sur le serveur) si le champ est laissé vide. À la première connexion, l'empreinte de la clé SSH du serveur est affichée (comme Celestech Server Manager) ; une clé modifiée ensuite est refusée. L'application teste le tunnel puis charge l'interface. L'onglet **Adresse HTTPS / HTTP** reste disponible (adresse directe, certificat accepté automatiquement, sans approbation).
- Démarrage automatique avec Windows (case à cocher dans Paramètres → Serveur), notifications système, plein écran F11, menu « Adresse du serveur… » (Ctrl+,).
- Mises à jour automatiques via `electron-updater` : définissez `NOVA_UPDATE_URL` (HTTPS, dépôt générique `latest.yml`) avant le build ou `updateUrl` dans `settings.json`.
- L'archive fournie ne contient **pas** l'exécutable : il doit être construit sous Windows avec les commandes ci-dessus (l'installateur NSIS nécessite Windows ou Wine).

---

## Développement local

```bash
# Backend Rust (recommandé) — rustc/cargo 1.80+ (rustup ou paquet cargo)
cd rust
cargo build --release --locked
NOVA_DATA_DIR=/tmp/nova-dev NOVA_USE_SUDO=false NOVA_COOKIE_SECURE=false \
NOVA_METRICS_ENABLED=false NOVA_NOTIFICATIONS_ENABLED=false \
NOVA_FILE_ROOTS_RAW=/tmp NOVA_FRONTEND_DIST="$PWD/../frontend/dist" \
NOVA_ADMIN_PASSWORD='MotDePasseSolide!2026' \
  ./target/release/nova-server               # http://127.0.0.1:8443 (NOVA_HOST/NOVA_PORT)
# CLI comptes : ./target/release/nova-server create-admin|list-users|set-password ...

# Backend Python (référence / repli)
python3 -m venv .venv
.venv/bin/pip install -r backend/requirements.txt
cd backend
NOVA_DATA_DIR=/tmp/nova-dev NOVA_USE_SUDO=false NOVA_COOKIE_SECURE=false \
NOVA_METRICS_ENABLED=false NOVA_NOTIFICATIONS_ENABLED=false \
NOVA_FILE_ROOTS_RAW=/tmp NOVA_ADMIN_PASSWORD='MotDePasseSolide!2026' \
  ../.venv/bin/python -m app.server            # http://127.0.0.1:8443

# Frontend (proxy /api → http://127.0.0.1:8000, /ws → ws://127.0.0.1:8000)
cd frontend
npm ci
npm run dev                                    # http://localhost:5173
npm run build                                  # dist/ servi par FastAPI

# Application Windows en développement
cd desktop && npm install && npm start
```

En développement, démarrez le backend sur le port `8000` (`NOVA_PORT=8000`, sans TLS) pour utiliser le proxy Vite, ou compilez le frontend (`npm run build`) et ouvrez directement `http://127.0.0.1:8443/`.

NOVA AI Studio est activé par défaut (`NOVA_AI_ENABLED=true`, visible dans le menu principal). Dans le backend Rust, le moteur de neurones (MLP, entraînement, évaluation, fichiers `.npz` compatibles NumPy) est écrit en Rust natif ; `python3` reste utilisé pour exécuter les scripts des projets, créer un venv par projet et lancer Ruff s'il est installé.

Comptes :

```bash
# Backend Rust
cd rust && NOVA_ADMIN_PASSWORD='...' ./target/release/nova-server create-admin --username admin
./target/release/nova-server list-users
# Backend Python (repli)
cd backend && NOVA_ADMIN_PASSWORD='...' ../.venv/bin/python -m app.cli create-admin --username admin
```

---

## Tests

```bash
# Backend : 80 tests (auth, permissions, fichiers, terminal PTY, RCON, backups, notifications, alimentation, monitoring, réseau, updates, NOVA AI Studio)
cd backend && ../.venv/bin/python -m pytest

# Frontend : vérification TypeScript + build de production
cd frontend && npx tsc --noEmit && npm run build

# Helpers root : 37 vérifications (allowlists, injections, archives Discord sans secrets, refus de traversée de chemin/liens)
#   testés dans un espace utilisateur isolé ; voir docs/SECURITY.md

# Backend Rust : compilation + test de fumée HTTP/WebSocket (94 vérifications) contre un serveur lancé
cd rust && cargo build --release --locked
#   puis, serveur démarré sur un port de test : python ../rust/tests/smoke_rust.py http://127.0.0.1:18080
```

Les tests utilisent des adaptateurs simulés pour systemd/DNF (pas de vrai serveur Fedora dans la CI) et de **vrais** serveurs RCON/TCP/HTTP, de vrais PTY et de vrais fichiers d'archive.

---

## Sécurité

> Modèle complet : [docs/SECURITY.md](docs/SECURITY.md)

- **Mots de passe** : Argon2id, politique de longueur et de complexité, verrouillage temporaire après 5 échecs.
- **Sessions** : jeton aléatoire 256 bits stocké haché (SHA-256) en SQLite, cookie `nova_session` HttpOnly / Secure / SameSite=Strict, expiration glissante, liste et révocation.
- **CSRF** : jeton par session (`nova_csrf`) à renvoyer dans l'en-tête `X-CSRF-Token` pour toute mutation ; vérification d'origine.
- **Rôles** : `viewer` (lecture), `operator` (actions), `admin` (utilisateurs, audit, paramètres). Contrôle côté serveur sur chaque route, héritage récursif.
- **Root contrôlé** : 5 helpers + commandes de diagnostic en lecture seule, allowlist des unités systemd (`/etc/nova/managed-units`), arguments validés, aucun shell root, aucun `NOPASSWD: ALL`.
- **Secrets** : `.env` et jetons jamais servis ni sauvegardés en clair, filtre de rédaction dans les journaux, `rcon.password` masqué, `/etc/nova/nova.env` en `0640 root:nova`.
- **Réseau** : HTTPS par défaut avec certificat auto-signé ; l'application Windows accepte automatiquement le certificat du seul serveur configuré (aucune approbation) et refuse les autres hôtes. Elle peut aussi se connecter par **tunnel SSH** (comme Celestech Server Manager) : le port NOVA reste sur `127.0.0.1`, la clé d'hôte SSH est vérifiée et le mot de passe SSH n'est mémorisé que chiffré par Windows (DPAPI) ou gardé en mémoire. HTTP sans chiffrement disponible avec `--no-tls` (à réserver au réseau local de confiance ou à Tailscale). CSP stricte, HSTS quand TLS est actif, aucune ressource externe chargée par l'interface.
- **Alimentation** : double confirmation (texte exact + mot de passe), délais limités à 0/1/5/10/15/30/60 minutes.
- **Sauvegardes** : restauration avec confirmation forte, extraction sécurisée (pas de `..`, pas de liens), sauvegarde de sécurité automatique avant écrasement.
- **NOVA AI Studio** : permissions `ai.view` (consultation) et `ai.use` (création, exécution, entraînement), jamais root, terminal sans shell (allowlist `python` / `pip`), venv isolé par projet, limites CPU / RAM / priorité (nice), environnement nettoyé de tout secret `NOVA_*`, assistant local qui ne modifie jamais le code automatiquement.

---

## Documentation

- [docs/INSTALL_FEDORA.md](docs/INSTALL_FEDORA.md) — installation, TLS/Tailscale, firewalld, SELinux, service, sauvegardes, dépannage.
- [docs/WINDOWS.md](docs/WINDOWS.md) — construction de l'installateur `.exe`, connexion au serveur, mises à jour automatiques.
- [docs/AI_STUDIO.md](docs/AI_STUDIO.md) — guide complet de NOVA AI Studio : éditeur, datasets, entraînement, modèles, assistant, limites et dépannage.
- [docs/SECURITY.md](docs/SECURITY.md) — modèle de menaces, permissions, helpers, gestion des secrets, vérifications.

---

## Licence

MIT — usage personnel et professionnel.

## NEON (1.1.0)

Thème par défaut `neon`, IA locale Ollama, broker root avec PAM, palette de
commandes (Ctrl+K) et terminal sous l'identité de l'utilisateur.

Documentation : `docs/NEON-DESIGN.md`, `docs/AUTH-FEDORA.md`,
`docs/LOCAL-AI.md`, `docs/AGENT.md`, `docs/INSTALL_FEDORA.md`.

Vérification sur Fedora :

    bash scripts/verify-fedora.sh
