# NOVA Server Manager

> [Français](README.md) · [English](README.en.md) · [Español](README.es.md) · [Deutsch](README.de.md) · [Italiano](README.it.md) · [Português](README.pt.md) · [Nederlands](README.nl.md) · [Polski](README.pl.md) · [Türkçe](README.tr.md) · [Русский](README.ru.md) · [Українська](README.uk.md) · [日本語](README.ja.md) · [中文](README.zh.md)
>
> **Français** (cette page) — choisissez une langue ci-dessus.

**Le tableau de bord complet pour administrer un serveur Fedora depuis le navigateur ou depuis Windows.**

Services systemd, terminal réel, console Minecraft, bot Discord, tunnel Playit, fichiers, réseau, mises à jour, sauvegardes, IA locale : tout est réuni dans une interface unique, moderne et sécurisée.

[![Licence MIT](https://img.shields.io/badge/licence-MIT-blue.svg)](LICENSE)
[![Version 1.1.0 NEON](https://img.shields.io/badge/version-1.1.0%20NEON-7c5cff.svg)](CHANGELOG.md)
[![Backend Rust](https://img.shields.io/badge/backend-Rust%20%2B%20Axum-orange.svg)](rust/)
[![Frontend React](https://img.shields.io/badge/frontend-React%20%2B%20TypeScript-61dafb.svg)](frontend/)
[![Windows Electron](https://img.shields.io/badge/windows-Electron%20%2B%20NSIS-2b2e3a.svg)](desktop/)

---

## Pourquoi NOVA ?

- **Un seul outil** à la place de dix fenêtres SSH, fichiers YAML et commandes système.
- **Zéro maquette** : chaque bouton appelle une API réelle du backend.
- **Sécurisé par défaut** : HTTPS, Argon2id, CSRF, rôles, journal d'audit, helpers root limités.
- **Pensé pour Fedora Server** : l'interface est servie par le serveur, accessible en HTTPS depuis le réseau local ou Tailscale.
- **Aussi sur Windows et Linux** : une application Electron avec connexion SSH et tunnel chiffré, sans ouvrir aucun port.

---

## Sommaire

- [Fonctionnalités](#fonctionnalités)
- [Architecture](#architecture)
- [Installation depuis GitHub](#installation-depuis-github)
- [Installation sur Fedora Server](#installation-sur-fedora-server)
- [Application Windows](#application-windows)
- [Application Linux](#application-linux)
- [Musique](#musique)
- [NOVA AI Studio (en cours de fabrication)](#nova-ai-studio-en-cours-de-fabrication)
- [Aide IA](#aide-ia)
- [Mode maintenance](#mode-maintenance)
- [Statut public, journal et réparation](#statut-public-journal-et-réparation)
- [Matériel](#matériel)
- [Développement local](#développement-local)
- [Tests](#tests)
- [Sécurité](#sécurité)
- [Documentation](#documentation)
- [Licence](#licence)

---

## Fonctionnalités

| Domaine | Ce que fait NOVA |
| --- | --- |
| **Tableau de bord** | État des services gérés, CPU / RAM / disque / réseau en temps réel, activité récente, alertes. |
| **Services systemd** | Liste, recherche, détail (PID, uptime, mémoire, fragment), démarrage / arrêt / redémarrage **limités aux unités autorisées**, journaux en direct. |
| **Terminal** | Vrai terminal PTY (bash, sh, zsh, fish) multi-onglets, redimensionnement, historique, plein écran, aux rôles autorisés. |
| **Minecraft** | État du serveur, console RCON réelle, commandes rapides, édition de `server.properties`, fichiers, journaux, actions systemd. |
| **Musique** | Bibliothèque audio du serveur, sources en ligne (YouTube, Spotify, SoundCloud… via `yt-dlp`), file d'attente persistante, lecture continue par un service dédié même interface fermée, import de fichiers. |
| **Audio** | Liste des sorties audio du serveur (cartes son ALSA : jack, HDMI…) et choix de la sortie utilisée par la musique. |
| **Discord** | État du bot, journaux, redémarrage, sauvegarde / restauration **sans jamais lire ni copier `.env` ou les jetons**. |
| **Playit** | État du tunnel, adresse publique, journaux, actions systemd. |
| **Monitoring** | Graphiques temps réel et historiques, processus, températures, réseau, seuils d'alerte RAM / disque. |
| **Fichiers** | Navigateur multi-racines sécurisé : lecture, édition, upload, téléchargement, renommage, copie, déplacement, suppression, recherche. |
| **NOVA AI Studio** | **En cours de fabrication (alpha)** : éditeur Python, projets isolés, datasets, réseaux de neurones NumPy, entraînement, modèles, assistant local. Fermé par défaut : voir [NOVA AI Studio](#nova-ai-studio-en-cours-de-fabrication). |
| **Réseau** | Interfaces, ports en écoute, Tailscale, firewalld, diagnostics (ip, route, DNS, ss, nmcli). |
| **Diagnostic NOVA** | Rapport unique : note de santé (0-100), recommandations, ressources, services, réseau et version. Copie ou téléchargement en Markdown. |
| **Mises à jour** | `dnf check-update`, liste des paquets, historique, lancement des mises à jour avec suivi. |
| **Sauvegardes** | Monde Minecraft, configuration, mods, configuration NOVA, bot Discord, fichiers choisis. Restauration avec confirmation forte. |
| **Alimentation** | Extinction et redémarrage différés ou immédiats. Confirmation forte : texte exact + mot de passe + délai. |
| **Notifications** | Centre persistant (SQLite), flux temps réel, navigateur et Windows. |
| **Paramètres** | Thèmes Dark, Light, Midnight, `neon` (par défaut), personnalisé ; onglet **Langue** (13 langues : FR, EN, ES, DE, IT, PT, NL, PL, TR, RU, UK, JA, ZH ; menus, titres de page et boutons communs traduits partout ; contenu des pages entièrement traduit en FR et EN seulement) ; **mode Alpha** (fonctions en fabrication) ; utilisateurs, sessions, audit ; onglet **Mise à jour** pour mettre à jour NOVA depuis le dépôt git. |

### NEON (version 1.1.0)

- Thème `neon` par défaut et variante `neon-light`, contraste vérifié par script.
- **Broker root avec PAM** : démon `nova-broker`, groupes `nova-admin`, `nova-operator`, `nova-viewer`.
- **IA locale Ollama** et palette de commandes (Ctrl+K).
- Terminal sous l'identité de l'utilisateur Linux.

Détails : [CHANGELOG.md](CHANGELOG.md), [docs/NEON-DESIGN.md](docs/NEON-DESIGN.md), [docs/AUTH-FEDORA.md](docs/AUTH-FEDORA.md), [docs/LOCAL-AI.md](docs/LOCAL-AI.md).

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

- **Un seul backend** sert l'API, les WebSockets, le terminal et l'interface compilée : l'exécutable Rust `nova-server` (Axum, dossier `rust/`). Le backend Python FastAPI (`backend/`) reste la référence et le repli de l'installation.
- Le service tourne avec l'utilisateur système **`nova`**, sans shell root et sans mot de passe.
- Les actions privilégiées passent par **5 helpers root** à arguments validés et une liste `sudoers` strictement limitée.
- Le dossier du bot Discord n'est **jamais** dans les racines du gestionnaire de fichiers.

### Arborescence

```
nova/
├── rust/                    # Backend Rust (Axum) — binaire nova-server
│   ├── src/                 # API, WebSocket, auth, services, monitoring, IA, fichiers, terminal
│   ├── templates/nova/      # Modèles de projets NOVA AI Studio
│   └── tests/smoke_rust.py  # Test de fumée HTTP/WebSocket
├── backend/                 # Backend Python FastAPI (référence et repli)
│   ├── app/                 # API, IA, sécurité, services, terminal
│   └── tests/               # Tests pytest
├── frontend/                # React 18 + TypeScript + Tailwind + Vite
│   └── src/                 # 16 pages réelles, composants, thèmes, i18n
├── desktop/                 # Application Electron (Windows NSIS, Linux AppImage / deb)
├── music-engine/            # Moteur audio autonome (nova-music.service, FFmpeg, yt-dlp)
├── broker/                  # Démon root nova-broker (PAM, socket SO_PEERCRED)
├── scripts/                 # install.sh, update.sh, uninstall.sh, nova.service, helpers root
├── .github/workflows/       # Release : installateur Windows + paquets Linux
├── installer-nova-github.sh  # Installation directe depuis GitHub (serveur)
├── installer-nova-github.bat # Installation directe depuis GitHub (Windows)
├── docs/                    # Installation, Windows, sécurité, IA, NEON
├── .env.example             # Toutes les variables NOVA_*
├── README.<langue>.md       # Traductions : en, es, de, it, pt, nl, pl, tr, ru, uk, ja, zh
└── README.md                # Version française (page d'accueil)
```

---

## Installation depuis GitHub

Deux programmes installent NOVA directement depuis les releases GitHub, sans cloner le dépôt :

| Système | Programme | Ce qu'il fait |
| --- | --- | --- |
| **Fedora Server** | `installer-nova-github.sh` | Télécharge la dernière release (ou `main`), vérifie l'archive, puis lance `scripts/install.sh`. |
| **Windows** | `installer-nova-github.bat` | Télécharge l'installateur `NOVA-Server-Manager-Setup-*.exe` de la dernière release et le lance. |

```bash
# Fedora Server (les options de install.sh sont transmises : --admin-user, --with-ai...)
curl -fsSL -o installer-nova-github.sh \
  https://raw.githubusercontent.com/benny232-232/Nova-ServeurManager/main/installer-nova-github.sh
chmod +x installer-nova-github.sh
sudo ./installer-nova-github.sh --admin-user nova-admin

# Voir la version disponible sans rien installer
./installer-nova-github.sh --check
```

```bat
:: Windows : double-cliquez sur installer-nova-github.bat
:: ou en ligne de commande :
installer-nova-github.bat -Check
installer-nova-github.bat -Ref v1.1.0
```

- **Dépôt privé** : exportez `GITHUB_TOKEN` (jeton en lecture seule, portée « Contents: read ») avant de lancer le programme.
- Options Linux : `--repo owner/depot`, `--ref <tag|branche>`, `--keep`, `-h`. Options Windows : `-Repo`, `-Ref`, `-Check`.
- La configuration existante (/etc/nova) et les données (/var/lib/nova) sont conservées.

---

## Installation sur Fedora Server

> Guide complet : [docs/INSTALL_FEDORA.md](docs/INSTALL_FEDORA.md)

```bash
# 1. Copier le dossier du projet sur le serveur Fedora, puis :
cd nova

# 2. Prérequis
sudo dnf install -y python3 python3-pip python3-virtualenv openssl sudo policycoreutils acl

# 3. Installation (ouvre le port 8443/tcp dans firewalld)
sudo ./scripts/install.sh --admin-user nova-admin
#   Mode non interactif : NOVA_ADMIN_PASSWORD='...' sudo -E ./scripts/install.sh
```

À la fin, le script affiche l'adresse d'accès (par exemple `https://192.0.2.10:8443`), le compte administrateur et les étapes recommandées.

Il écrit aussi un récapitulatif à remplir : `/etc/nova/nova-installation.txt`. Ce fichier liste l'adresse IP, le port, le compte admin, les dossiers (Minecraft, Discord, musique, fichiers) et tout ce qu'il reste à renseigner à la main. Quand l'installation est terminée, le script affiche « INSTALLATION TERMINÉE SUR FEDORA » puis ouvre ce fichier automatiquement (avec `less` dans un terminal). Il ne contient aucun mot de passe.

```bash
sudo less /etc/nova/nova-installation.txt
```

- **HTTPS par défaut** : certificat auto-signé généré automatiquement. L'application Windows accepte le certificat du serveur configuré : rien à approuver.
- **HTTP sans certificat** (optionnel) : `sudo ./scripts/install.sh --no-tls`. À réserver au réseau local de confiance ou à Tailscale.
- **Idempotent** : relancer `install.sh` met à jour le code sans écraser `/etc/nova/nova.env`, les unités gérées ni la base.
- **Personnalisation** : `--minecraft-dir`, `--discord-dir`, `--managed-units`, `--file-roots`, `--port`, `--terminal-cwd`, `--terminal-runas`, `--ai-dir`. Voir `sudo ./scripts/install.sh --help`.

### Mise à jour et désinstallation

```bash
sudo ./scripts/update.sh                # code + dépendances + helpers, configuration conservée
sudo ./scripts/update-github.sh         # même mise à jour, téléchargée depuis GitHub (release latest)
sudo ./scripts/update-github.sh --check # compare seulement la version locale et celle de GitHub

# Dépôt privé : exportez un jeton GitHub en lecture seule avant la mise à jour
export GITHUB_TOKEN=ghp_...   # portée « Contents: read » ; jamais affiché par le script
sudo ./scripts/uninstall.sh --dry-run   # affiche ce qui serait supprimé, ne modifie rien
sudo ./scripts/uninstall.sh             # retire service, code, helpers, sudoers, ACL ; garde les données
sudo ./scripts/uninstall.sh --purge     # suppression totale (données, configuration, compte nova)
```

Options : `--backup <dossier>`, `--deploy-dir`, `--remove-ollama`, `--yes`. Le désinstalleur ne touche jamais Minecraft, Discord, Playit ni Tailscale.

Vérification sur Fedora : `bash scripts/verify-fedora.sh`.

---

## Application Windows

> Guide complet : [docs/WINDOWS.md](docs/WINDOWS.md)

L'application Windows embarque l'interface NOVA dans une fenêtre native. Deux modes de connexion :

- **SSH (recommandé)** : adresse, port 22, utilisateur `nova-admin`, mot de passe ou clé privée. L'application vérifie la clé d'hôte, crée un tunnel local vers le port de NOVA et refuse une clé modifiée. Aucun port à ouvrir.
- **Adresse directe HTTPS / HTTP** : certificat du serveur accepté automatiquement.

```powershell
cd desktop
npm install
npm run dist:win        # génère release\NOVA-Server-Manager-Setup-1.1.1.exe (NSIS x64)
```

Sans droits administrateur : double-cliquez sur **`construire-installateur.bat`** à la racine. Pour lancer l'application : **`installer-nova.bat`** (installe Node.js 20 portable si besoin), puis **`lancer-nova.bat`** aux lancements suivants.

- Premier lancement : écran local **« Connexion au serveur »** avec les onglets **Connexion SSH** (adresse `192.0.2.10`, port `22`, utilisateur `nova-admin`) et **Adresse HTTPS / HTTP**. Ces valeurs sont des exemples : remplacez-les par celles de votre serveur.
- Démarrage automatique avec Windows, notifications système, plein écran F11, mises à jour automatiques via `electron-updater` depuis les releases GitHub du dépôt (menu **Fichier → Rechercher des mises à jour…**).
- L'installateur n'est pas signé par défaut : SmartScreen peut afficher un avertissement au premier lancement.

---

## Application Linux

La même application Electron se construit pour Linux : **AppImage** (exécutable unique) et paquet **`.deb`**, en x64.

```bash
# Sur le serveur ou le poste Linux (Node.js 20+, dpkg et fakeroot pour le .deb)
sudo dnf install -y nodejs npm dpkg fakeroot    # Fedora
./construire-installateur-linux.sh
```

Résultat dans `desktop/release/` : `NOVA-Server-Manager-1.1.1-linux-x86_64.AppImage` et `nova-desktop_1.1.1_amd64.deb`, plus le dossier `linux-unpacked/`.

```bash
chmod +x desktop/release/NOVA-Server-Manager-*-linux-x86_64.AppImage
./desktop/release/NOVA-Server-Manager-*-linux-x86_64.AppImage
# ou
sudo dpkg -i desktop/release/nova-desktop_*_amd64.deb
```

- La construction Linux **doit** se faire sur Linux : les outils AppImage et `dpkg` n'existent pas sur Windows. Sur Windows, seul l'installateur `.exe` est possible.
- L'application se connecte au serveur de la même façon : SSH (tunnel chiffré) ou adresse HTTPS / HTTP.
- Sans application de bureau, l'interface reste accessible dans le navigateur : c'est le mode d'accès par défaut du serveur, voir [Installation](#installation-sur-fedora-server).

---

## Musique

L'onglet **Musique** lit les fichiers audio du serveur **et les sources en ligne** (YouTube, Spotify, SoundCloud… via `yt-dlp`), avec une file d'attente persistante et une lecture qui continue quand l'interface est fermée. Guide complet : [docs/MUSIQUE.md](docs/MUSIQUE.md).

```bash
sudo ./scripts/install.sh --music-dir /srv/musique   # défaut : /home/nova-admin/Musique
```

- **Moteur autonome** `nova-music.service` (Python + FFmpeg) : écoute **127.0.0.1:8787** seulement, jeton partagé `NOVA_MUSIC_ENGINE_TOKEN`.
- **Sources en ligne** : collez un lien ou le nom d'une chanson dans la section « Musiques en ligne ». `yt-dlp` résout le flux ; Spotify fournit titre et pochette, puis l'audio correspondant est retrouvé sur YouTube (DRM). Playlists limitées à 25 titres. Pistes mémorisées dans `/var/lib/nova/music/online.json`.
- **Backend** : relaie `/api/music/*` après authentification, CSRF et permissions. `music.view` lit, `music.manage` agit (file, lecture, import, sources en ligne).
- **Sortie audio** : carte son du serveur si elle existe, sinon décodage vers une sortie nulle (l'état et la progression restent réels). L'onglet **Audio** liste les sorties détectées (`/proc/asound/pcm`) et permet de choisir celle qui joue la musique ; le choix est gardé et appliqué sans redémarrer le service.
- **Installation** : `install.sh` ajoute ffmpeg/ffprobe et `yt-dlp`, l'ACL du dossier musical et active le service. Sans `yt-dlp`, la lecture locale reste disponible et les sources en ligne se désactivent. `uninstall.sh` ne supprime jamais vos fichiers audio.

---

## NOVA AI Studio (en cours de fabrication)

Module d'IA intégré au menu principal, **encore en fabrication**. Il est **fermé par défaut** et se nomme « IA en cours de fabrication ».

**Pour le voir :** Paramètres → Interface → **Mode Alpha**. Le mode Alpha affiche les fonctions non terminées avant tout le monde.

> **Attention :** la version alpha peut encore avoir des bugs. Ne l'utilisez pas en production. Un bandeau le rappelle dans les pages IA.

Quand le mode Alpha est actif :

- **Éditeur Python** Monaco, projets isolés, terminal Python contrôlé (sans shell, venv par projet, limites CPU / RAM).
- **Datasets** : import CSV / JSON / TXT, édition, découpage.
- **Réseaux de neurones** multicouches NumPy : classification, régression, entraînement en arrière-plan (pause / reprise / arrêt), visualisation SVG.
- **Modèles** : évaluation, comparaison, export.
- **Assistant local** déterministe : suggère, n'applique jamais automatiquement.
- **Isolation des pannes** : une erreur dans un panneau ou une page affiche un message local. Le menu et le reste de NOVA restent utilisables (plus d'écran blanc).
- **IA locale Ollama** : voir [docs/LOCAL-AI.md](docs/LOCAL-AI.md).

Dans le backend Rust, le moteur de neurones est écrit en Rust natif. `python3` sert à exécuter les scripts des projets. Guide complet : [docs/AI_STUDIO.md](docs/AI_STUDIO.md).

Côté serveur, le module reste piloté par `NOVA_AI_ENABLED` (activé par défaut dans `.env.example`). Le mode Alpha est une préférence d'affichage propre à chaque utilisateur.

Aucun projet n'est créé automatiquement : le studio démarre sans projet et vous créez le vôtre. Pour retrouver l'ancien comportement, mettez `NOVA_AI_SEED_DEFAULT_PROJECT=true`.

---

## Aide IA

NOVA propose un bouton **Aide** (en bas à gauche). L'IA ne vit pas dans NOVA et n'ajoute aucun modèle à l'application : elle tourne dans un service séparé, **https://github.com/benny232-232/nova-help-ai**.

- **Essaim d'agents** : un routeur choisit l'agent utile (`services`, `network`, `ai`, `files`, `diagnostic`, `general`), puis chaque agent cherche dans le guide `knowledge/`.
- **Sans modèle local** : le service peut rédiger avec GitHub Models (`GITHUB_TOKEN` côté service). Sans jeton, il renvoie les passages du guide.
- **Côté NOVA** : l'interface appelle `POST /api/help/ask` ; le backend (Python et Rust) relaie vers `POST /v1/chat` du service. Permission requise : `system.view`.

Configuration sur le serveur, dans `/etc/nova/nova.env` :

```bash
NOVA_HELP_AI_URL=http://127.0.0.1:8090
NOVA_HELP_AI_KEY=une-cle-longue-et-aleatoire   # même valeur que NOVA_HELP_API_KEY du service
# NOVA_HELP_AI_TIMEOUT_SECONDS=30
```

Sans `NOVA_HELP_AI_URL`, la route répond `503` et le bouton affiche « Aide indisponible ».

---

## Mode maintenance

Un interrupteur global, dans la carte **Mode maintenance** de la page **Diagnostic** (permission `settings.manage`, donc administrateur) :

- un **bandeau** s'affiche en haut de toutes les pages pour tous les utilisateurs, avec le message et la fin prévue ;
- les **alertes automatiques** de services et de ressources sont **en pause** (les états restent suivis, sans notification) ;
- le **diagnostic** ajoute une recommandation qui rappelle la maintenance.

La **fin automatique** (30 min, 1 h, 2 h ou aucune) évite d'oublier de couper le mode.

L'état est stocké dans `$NOVA_DATA_DIR/maintenance.json` pour que les deux backends (Python et Rust) lisent la même chose. Routes : `GET /api/maintenance` (`system.view`) et `POST /api/maintenance` (`settings.manage`).

---

## Statut public, journal et réparation

- **Statut public** : la page `/statut` s'ouvre **sans connexion** et montre l'état actif des services gérés, la version et une éventuelle maintenance. Elle lit `GET /api/public/status`, qui n'expose ni chemin, ni IP, ni compte. **Désactivée par défaut** : mettez `NOVA_PUBLIC_STATUS=true` dans `/etc/nova/nova.env` puis redémarrez `nova.service`. Sans cette variable, la route répond `404` et la page affiche « statut public désactivé ».
- **Journal de bord** : la page `/journal` regroupe les événements récents par jour (aujourd'hui, hier, plus ancien). Elle s'appuie sur les notifications déjà enregistrées.
- **Diagnostic en un clic** : dans la page **Diagnostic**, la carte *Diagnostic en un clic* liste les services gérés arrêtés ou en échec et propose **Démarrer** ou **Redémarrer**, avec une confirmation. Elle demande la permission `services.manage` et utilise la route existante `POST /api/services/{unit}/action`.

---

## Matériel

L'onglet **Matériel** (page `/hardware`, route `GET /api/hardware`, permission `system.view`) montre les composants du serveur :

- **Processeur** : modèle, cœurs physiques, threads, fréquence, cache, architecture, température ;
- **Mémoire** : total, utilisée, disponible, swap ;
- **Carte mère et BIOS** : machine, carte, version et date du BIOS, système, noyau, nom d'hôte ;
- **Disques** : modèle, taille, SSD ou HDD ;
- **Cartes graphiques** : `lspci` et `nvidia-smi` ;
- **Cartes réseau** : nom, adresse MAC, état.

La lecture est en **lecture seule** et sans privilège particulier : `/proc`, `/sys/class/dmi/id`, puis `lsblk`, `lspci` et `nvidia-smi` s'ils sont installés. Ce qui manque s'affiche « — ».

---

## Développement local

```bash
# Backend Rust (recommandé) — rustc / cargo 1.80+
cd rust
cargo build --release --locked
NOVA_DATA_DIR=/tmp/nova-dev NOVA_USE_SUDO=false NOVA_COOKIE_SECURE=false \
NOVA_METRICS_ENABLED=false NOVA_NOTIFICATIONS_ENABLED=false \
NOVA_FILE_ROOTS_RAW=/tmp NOVA_FRONTEND_DIST="$PWD/../frontend/dist" \
NOVA_ADMIN_PASSWORD='MotDePasseSolide!2026' \
  ./target/release/nova-server               # http://127.0.0.1:8443

# Backend Python (référence / repli)
python3 -m venv .venv
.venv/bin/pip install -r backend/requirements.txt
cd backend && ../.venv/bin/python -m app.server

# Frontend (proxy /api → http://127.0.0.1:8000)
cd frontend
npm ci
npm run dev                                    # http://localhost:5173
npm run build                                  # dist/ servi par le backend

# Application Windows en développement
cd desktop && npm install && npm start
```

Comptes :

```bash
cd rust && NOVA_ADMIN_PASSWORD='...' ./target/release/nova-server create-admin --username admin
./target/release/nova-server list-users
```

---

## Tests

La CI GitHub Actions (`.github/workflows/ci.yml`) lance ces vérifications à chaque push sur `main` et à chaque pull request : frontend (types + build), backend Python (pytest), broker, moteur musical et backend Rust (`cargo check` + `cargo test` sur Ubuntu). Aucun secret n'est nécessaire.

```bash
# Backend Python : 80 tests (auth, permissions, fichiers, terminal PTY, RCON, backups, notifications, IA…)
cd backend && ../.venv/bin/python -m pytest

# Frontend : vérification TypeScript + build de production
cd frontend && npx tsc --noEmit && npm run build

# Broker : 43 tests avec doubles
python3 -m pytest broker/tests

# Moteur musical : tests de fumée (sans ffmpeg ni yt-dlp, avec doubles)
python3 music-engine/test_engine.py

# Backend Rust : compilation + test de fumée HTTP/WebSocket
cd rust && cargo build --release --locked
python ../rust/tests/smoke_rust.py http://127.0.0.1:18080
```

Les tests utilisent des adaptateurs simulés pour systemd et DNF, et de **vrais** serveurs RCON / TCP / HTTP, de vrais PTY et de vraies archives.

---

## Sécurité

> Modèle complet : [docs/SECURITY.md](docs/SECURITY.md)

- **Mots de passe** : Argon2id, politique de complexité, verrouillage temporaire après 5 échecs.
- **Sessions** : jetons 256 bits hachés en SQLite, cookie `nova_session` HttpOnly / Secure / SameSite=Strict, révocation.
- **CSRF** : jeton par session à renvoyer dans `X-CSRF-Token` pour toute mutation.
- **Rôles** : `viewer` (lecture), `operator` (actions), `admin` (utilisateurs, audit, paramètres). Contrôle côté serveur sur chaque route.
- **Root contrôlé** : 5 helpers, allowlist des unités systemd, arguments validés, aucun `NOPASSWD: ALL`.
- **Secrets** : `.env` et jetons jamais servis ni sauvegardés en clair, `rcon.password` masqué, `/etc/nova/nova.env` en `0640 root:nova`.
- **Réseau** : HTTPS par défaut, CSP stricte, HSTS quand TLS est actif, aucune ressource externe chargée par l'interface.
- **NOVA AI Studio** : permissions `ai.view` et `ai.use`, jamais root, terminal sans shell, venv isolé par projet, environnement nettoyé de tout secret `NOVA_*`.

---

## Documentation

| Document | Contenu |
| --- | --- |
| [docs/INSTALL_FEDORA.md](docs/INSTALL_FEDORA.md) | Installation, TLS / Tailscale, firewalld, SELinux, service, dépannage |
| [docs/WINDOWS.md](docs/WINDOWS.md) | Installateur `.exe`, connexion SSH ou directe, mises à jour automatiques |
| [docs/AI_STUDIO.md](docs/AI_STUDIO.md) | Guide complet de NOVA AI Studio |
| [docs/MUSIQUE.md](docs/MUSIQUE.md) | Module Musique : moteur, service, API, dépannage |
| [docs/LOCAL-AI.md](docs/LOCAL-AI.md) | IA locale Ollama |
| [docs/SECURITY.md](docs/SECURITY.md) | Modèle de menaces, permissions, helpers, secrets |
| [docs/NEON-DESIGN.md](docs/NEON-DESIGN.md) | Thème NEON, palette et composants |
| [docs/AUTH-FEDORA.md](docs/AUTH-FEDORA.md) | Broker root et PAM |
| [docs/AGENT.md](docs/AGENT.md) | Agent et palette de commandes |

### README dans d'autres langues

| Langue | README |
| --- | --- |
| English | [README.en.md](README.en.md) |
| Español | [README.es.md](README.es.md) |
| Deutsch | [README.de.md](README.de.md) |
| Italiano | [README.it.md](README.it.md) |
| Português | [README.pt.md](README.pt.md) |
| Nederlands | [README.nl.md](README.nl.md) |
| Polski | [README.pl.md](README.pl.md) |
| Türkçe | [README.tr.md](README.tr.md) |
| Русский | [README.ru.md](README.ru.md) |
| Українська | [README.uk.md](README.uk.md) |
| 日本語 | [README.ja.md](README.ja.md) |
| 中文 | [README.zh.md](README.zh.md) |

---

## Licence

[MIT](LICENSE) — Benjamin Cailliez. Usage personnel et professionnel.
