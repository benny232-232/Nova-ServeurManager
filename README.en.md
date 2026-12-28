# NOVA Server Manager

> [Français](README.md) · **English** · [Español](README.es.md) · [Deutsch](README.de.md) · [Italiano](README.it.md) · [Português](README.pt.md) · [Nederlands](README.nl.md) · [Polski](README.pl.md) · [Türkçe](README.tr.md) · [Русский](README.ru.md) · [Українська](README.uk.md) · [日本語](README.ja.md) · [中文](README.zh.md)

**The complete dashboard to administer a Fedora server from the browser or from Windows.**

systemd services, a real terminal, the Minecraft console, the Discord bot, the Playit tunnel, files, network, updates, backups, local AI: everything in one modern and secure interface.

[![MIT License](https://img.shields.io/badge/licence-MIT-blue.svg)](LICENSE)
[![Version 1.1.0 NEON](https://img.shields.io/badge/version-1.1.0%20NEON-7c5cff.svg)](CHANGELOG.md)
[![Rust backend](https://img.shields.io/badge/backend-Rust%20%2B%20Axum-orange.svg)](rust/)
[![React frontend](https://img.shields.io/badge/frontend-React%20%2B%20TypeScript-61dafb.svg)](frontend/)
[![Windows Electron](https://img.shields.io/badge/windows-Electron%20%2B%20NSIS-2b2e3a.svg)](desktop/)

---

## Why NOVA?

- **One tool** instead of ten SSH windows, YAML files and system commands.
- **No mock-up**: every button calls a real backend API.
- **Secure by default**: HTTPS, Argon2id, CSRF, roles, audit log, limited root helpers.
- **Built for Fedora Server**: the interface is served by the server and reachable over HTTPS from the local network or Tailscale.
- **Also on Windows and Linux**: an Electron application with SSH connection and encrypted tunnel, without opening any port.

---

## Table of contents

- [Features](#features)
- [Architecture](#architecture)
- [Installation from GitHub](#installation-from-github)
- [Installation on Fedora Server](#installation-on-fedora-server)
- [Windows application](#windows-application)
- [Linux application](#linux-application)
- [Music](#music)
- [NOVA AI Studio (work in progress)](#nova-ai-studio-work-in-progress)
- [AI help](#ai-help)
- [Maintenance mode](#maintenance-mode)
- [Public status, journal and repair](#public-status-journal-and-repair)
- [Hardware](#hardware)
- [Local development](#local-development)
- [Tests](#tests)
- [Security](#security)
- [Documentation](#documentation)
- [License](#license)

---

## Features

| Area | What NOVA does |
| --- | --- |
| **Dashboard** | Status of managed services, real-time CPU / RAM / disk / network, recent activity, alerts. |
| **systemd services** | List, search, detail (PID, uptime, memory, fragment), start / stop / restart **limited to allowed units**, live logs. |
| **Terminal** | Real PTY terminal (bash, sh, zsh, fish) with tabs, resizing, history, full screen, for the allowed roles. |
| **Minecraft** | Server state, real RCON console, quick commands, `server.properties` editing, files, logs, systemd actions. |
| **Music** | Audio library of the server, online sources (YouTube, Spotify, SoundCloud… through `yt-dlp`), persistent queue, continuous playback by a dedicated service even when the interface is closed, file import. |
| **Audio** | List of the server audio outputs (ALSA sound cards: jack, HDMI…) and choice of the output used by the music. |
| **Discord** | Bot status, logs, restart, backup / restore **without ever reading or copying `.env` or the tokens**. |
| **Playit** | Tunnel status, public address, logs, systemd actions. |
| **Monitoring** | Real-time and historical charts, processes, temperatures, network, RAM / disk alert thresholds. |
| **Files** | Secure multi-root browser: read, edit, upload, download, rename, copy, move, delete, search. |
| **NOVA AI Studio** | **Work in progress (alpha)**: Python editor, isolated projects, datasets, NumPy neural networks, training, models, local assistant. Closed by default: see [NOVA AI Studio](#nova-ai-studio-work-in-progress). |
| **Network** | Interfaces, listening ports, Tailscale, firewalld, diagnostics (ip, route, DNS, ss, nmcli). |
| **NOVA diagnostic** | One report: health score (0-100), recommendations, resources, services, network and version. Copy or download as Markdown. |
| **Updates** | `dnf check-update`, package list, history, running the updates with progress. |
| **Backups** | Minecraft world, configuration, mods, NOVA configuration, Discord bot, chosen files. Restore with strong confirmation. |
| **Power** | Delayed or immediate shutdown and reboot. Strong confirmation: exact text + password + delay. |
| **Notifications** | Persistent centre (SQLite), real-time stream, browser and Windows. |
| **Settings** | Dark, Light, Midnight, `neon` (default) and custom themes; **Language** tab (13 languages: FR, EN, ES, DE, IT, PT, NL, PL, TR, RU, UK, JA, ZH; menus, page titles and common buttons translated everywhere; page content fully translated in FR and EN only); **Alpha mode** (features being built); users, sessions, audit; **Update** tab to update NOVA from the git repository. |

### NEON (version 1.1.0)

- `neon` theme by default and `neon-light` variant, contrast checked by a script.
- **Root broker with PAM**: `nova-broker` daemon, `nova-admin`, `nova-operator`, `nova-viewer` groups.
- **Local Ollama AI** and command palette (Ctrl+K).
- Terminal under the identity of the Linux user.

Details: [CHANGELOG.md](CHANGELOG.md), [docs/NEON-DESIGN.md](docs/NEON-DESIGN.md), [docs/AUTH-FEDORA.md](docs/AUTH-FEDORA.md), [docs/LOCAL-AI.md](docs/LOCAL-AI.md).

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

- **A single backend** serves the API, the WebSockets, the terminal and the compiled interface: the Rust executable `nova-server` (Axum, `rust/` folder). The Python FastAPI backend (`backend/`) remains the reference and the installation fallback.
- The service runs with the system user **`nova`**, without root shell and without password.
- Privileged actions go through **5 root helpers** with validated arguments and a strictly limited `sudoers` list.
- The Discord bot folder is **never** part of the file manager roots.

### Directory tree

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
└── README.md
```

---

## Installation from GitHub

Two programs install NOVA directly from the GitHub releases, without cloning the repository:

| System | Program | What it does |
| --- | --- | --- |
| **Fedora Server** | `installer-nova-github.sh` | Downloads the latest release (or `main`), checks the archive, then runs `scripts/install.sh`. |
| **Windows** | `installer-nova-github.bat` | Downloads the `NOVA-Server-Manager-Setup-*.exe` installer of the latest release and runs it. |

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

- **Private repository**: export `GITHUB_TOKEN` (read-only token, "Contents: read" scope) before running the program.
- Linux options: `--repo owner/depot`, `--ref <tag|branch>`, `--keep`, `-h`. Windows options: `-Repo`, `-Ref`, `-Check`.
- The existing configuration (/etc/nova) and data (/var/lib/nova) are kept.

---

## Installation on Fedora Server

> Full guide: [docs/INSTALL_FEDORA.md](docs/INSTALL_FEDORA.md)

```bash
# 1. Copier le dossier du projet sur le serveur Fedora, puis :
cd nova

# 2. Prérequis
sudo dnf install -y python3 python3-pip python3-virtualenv openssl sudo policycoreutils acl

# 3. Installation (ouvre le port 8443/tcp dans firewalld)
sudo ./scripts/install.sh --admin-user nova-admin
#   Mode non interactif : NOVA_ADMIN_PASSWORD='...' sudo -E ./scripts/install.sh
```

At the end, the script shows the access address (for example `https://192.0.2.10:8443`), the administrator account and the recommended steps.

It also writes a summary to fill in: `/etc/nova/nova-installation.txt`. This file lists the IP address, the port, the admin account, the folders (Minecraft, Discord, music, files) and everything left to fill in by hand. When the installation is finished, the script shows "INSTALLATION TERMINÉE SUR FEDORA" and then opens this file automatically (with `less` in a terminal). It contains no password.

```bash
sudo less /etc/nova/nova-installation.txt
```

- **HTTPS by default**: self-signed certificate generated automatically. The Windows application accepts the certificate of the configured server: nothing to approve.
- **HTTP without certificate** (optional): `sudo ./scripts/install.sh --no-tls`. Keep it for the trusted local network or Tailscale.
- **Idempotent**: running `install.sh` again updates the code without overwriting `/etc/nova/nova.env`, the managed units or the database.
- **Customisation**: `--minecraft-dir`, `--discord-dir`, `--managed-units`, `--file-roots`, `--port`, `--terminal-cwd`, `--terminal-runas`, `--ai-dir`. See `sudo ./scripts/install.sh --help`.

### Update and uninstall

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

Options: `--backup <folder>`, `--deploy-dir`, `--remove-ollama`, `--yes`. The uninstaller never touches Minecraft, Discord, Playit or Tailscale.

Check on Fedora: `bash scripts/verify-fedora.sh`.

---

## Windows application

> Full guide: [docs/WINDOWS.md](docs/WINDOWS.md)

The Windows application embeds the NOVA interface in a native window. Two connection modes:

- **SSH (recommended)**: address, port 22, user `nova-admin`, password or private key. The application checks the host key, creates a local tunnel to the NOVA port and refuses a modified key. No port to open.
- **Direct HTTPS / HTTP address**: server certificate accepted automatically.

```powershell
cd desktop
npm install
npm run dist:win        # génère release\NOVA-Server-Manager-Setup-1.1.1.exe (NSIS x64)
```

Without administrator rights: double-click **`construire-installateur.bat`** at the root. To start the application: **`installer-nova.bat`** (installs portable Node.js 20 if needed), then **`lancer-nova.bat`** on the next launches.

- First launch: local **"Server connection"** screen with the **SSH connection** tab (address `192.0.2.10`, port `22`, user `nova-admin`) and the **HTTPS / HTTP address** tab. These values are examples: replace them with those of your server.
- Automatic start with Windows, system notifications, full screen F11, automatic updates through `electron-updater` from the GitHub releases of the repository (menu **File → Check for updates…**).
- The installer is not signed by default: SmartScreen may show a warning on the first launch.

---

## Linux application

The same Electron application builds for Linux: **AppImage** (single executable) and **`.deb`** package, in x64.

```bash
# Sur le serveur ou le poste Linux (Node.js 20+, dpkg et fakeroot pour le .deb)
sudo dnf install -y nodejs npm dpkg fakeroot    # Fedora
./construire-installateur-linux.sh
```

Result in `desktop/release/`: `NOVA-Server-Manager-1.1.1-linux-x86_64.AppImage` and `nova-desktop_1.1.1_amd64.deb`, plus the `linux-unpacked/` folder.

```bash
chmod +x desktop/release/NOVA-Server-Manager-*-linux-x86_64.AppImage
./desktop/release/NOVA-Server-Manager-*-linux-x86_64.AppImage
# ou
sudo dpkg -i desktop/release/nova-desktop_*_amd64.deb
```

- The Linux build **must** be done on Linux: the AppImage tools and `dpkg` do not exist on Windows. On Windows, only the `.exe` installer is possible.
- The application connects to the server in the same way: SSH (encrypted tunnel) or HTTPS / HTTP address.
- Without a desktop application, the interface stays available in the browser: it is the default access mode of the server, see [Installation](#installation-on-fedora-server).

---

## Music

The **Music** tab reads the audio files of the server **and the online sources** (YouTube, Spotify, SoundCloud… through `yt-dlp`), with a persistent queue and playback that continues when the interface is closed. Full guide: [docs/MUSIQUE.md](docs/MUSIQUE.md).

```bash
sudo ./scripts/install.sh --music-dir /srv/musique   # défaut : /home/nova-admin/Musique
```

- **Standalone engine** `nova-music.service` (Python + FFmpeg): listens on **127.0.0.1:8787** only, shared token `NOVA_MUSIC_ENGINE_TOKEN`.
- **Online sources**: paste a link or the name of a song in the "Online music" section. `yt-dlp` resolves the stream; Spotify provides the title and cover, then the matching audio is found on YouTube (DRM). Playlists limited to 25 tracks. Tracks remembered in `/var/lib/nova/music/online.json`.
- **Backend**: relays `/api/music/*` after authentication, CSRF and permissions. `music.view` reads, `music.manage` acts (queue, playback, import, online sources).
- **Audio output**: sound card of the server if it exists, otherwise decoding to a null output (state and progress stay real). The **Audio** tab lists the detected outputs (`/proc/asound/pcm`) and lets you choose the one that plays the music; the choice is kept and applied without restarting the service.
- **Installation**: `install.sh` adds ffmpeg/ffprobe and `yt-dlp`, the ACL of the music folder and enables the service. Without `yt-dlp`, local playback remains available and online sources are disabled. `uninstall.sh` never deletes your audio files.

---

## NOVA AI Studio (work in progress)

AI module integrated into the main menu, **still being built**. It is **closed by default** and is named "IA en cours de fabrication".

**To see it:** Settings → Interface → **Alpha mode**. Alpha mode shows unfinished features before everyone else.

> **Warning:** the alpha version may still have bugs. Do not use it in production. A banner reminds you of this in the AI pages.

When alpha mode is active:

- Monaco **Python editor**, isolated projects, controlled Python terminal (no shell, venv per project, CPU / RAM limits).
- **Datasets**: CSV / JSON / TXT import, editing, splitting.
- **Neural networks** multilayer NumPy: classification, regression, background training (pause / resume / stop), SVG visualisation.
- **Models**: evaluation, comparison, export.
- **Local assistant** deterministic: suggests, never applies automatically.
- **Failure isolation**: an error in a panel or a page shows a local message. The menu and the rest of NOVA stay usable (no more white screen).
- **Local Ollama AI**: see [docs/LOCAL-AI.md](docs/LOCAL-AI.md).

In the Rust backend, the neural engine is written in native Rust. `python3` runs the project scripts. Full guide: [docs/AI_STUDIO.md](docs/AI_STUDIO.md).

On the server side, the module is still controlled by `NOVA_AI_ENABLED` (enabled by default in `.env.example`). Alpha mode is a display preference of each user.

No project is created automatically: the studio starts with no project and you create your own. To get the old behaviour back, set `NOVA_AI_SEED_DEFAULT_PROJECT=true`.

---

## AI help

NOVA offers a **Help** button (bottom left). The AI does not live in NOVA and adds no model to the application: it runs in a separate service, **https://github.com/benny232-232/nova-help-ai**.

- **Agent swarm**: a router picks the useful agent (`services`, `network`, `ai`, `files`, `diagnostic`, `general`), then each agent searches the `knowledge/` guide.
- **Without a local model**: the service can write with GitHub Models (`GITHUB_TOKEN` on the service side). Without a token, it returns the passages of the guide.
- **On the NOVA side**: the interface calls `POST /api/help/ask`; the backend (Python and Rust) relays to `POST /v1/chat` of the service. Required permission: `system.view`.

Configuration on the server, in `/etc/nova/nova.env`:

```bash
NOVA_HELP_AI_URL=http://127.0.0.1:8090
NOVA_HELP_AI_KEY=une-cle-longue-et-aleatoire   # même valeur que NOVA_HELP_API_KEY du service
# NOVA_HELP_AI_TIMEOUT_SECONDS=30
```

Without `NOVA_HELP_AI_URL`, the route answers `503` and the button shows "Aide indisponible".

---

## Maintenance mode

A global switch, in the **Maintenance mode** card of the **Diagnostic** page (`settings.manage` permission, so administrator):

- a **banner** appears at the top of every page for all users, with the message and the planned end;
- the automatic **service and resource alerts** are **paused** (states are still tracked, without notification);
- the **diagnostic** adds a recommendation that recalls the maintenance.

The **automatic end** (30 min, 1 h, 2 h or none) avoids forgetting to switch the mode off.

The state is stored in `$NOVA_DATA_DIR/maintenance.json` so that both backends (Python and Rust) read the same thing. Routes: `GET /api/maintenance` (`system.view`) and `POST /api/maintenance` (`settings.manage`).

---

## Public status, journal and repair

- **Public status**: the `/statut` page opens **without logging in** and shows the active state of the managed services, the version and any maintenance. It reads `GET /api/public/status`, which exposes neither path, IP nor account. **Disabled by default**: set `NOVA_PUBLIC_STATUS=true` in `/etc/nova/nova.env` then restart `nova.service`. Without this variable, the route answers `404` and the page shows "statut public désactivé".
- **Journal**: the `/journal` page groups recent events by day (today, yesterday, older). It relies on the notifications already recorded.
- **One-click diagnostic**: in the **Diagnostic** page, the *One-click diagnostic* card lists the managed services that are stopped or failed and offers **Start** or **Restart**, with a confirmation. It requires the `services.manage` permission and uses the existing route `POST /api/services/{unit}/action`.

---

## Hardware

The **Hardware** tab (page `/hardware`, route `GET /api/hardware`, permission `system.view`) shows the components of the server:

- **Processor**: model, physical cores, threads, frequency, cache, architecture, temperature;
- **Memory**: total, used, available, swap;
- **Motherboard and BIOS**: machine, board, BIOS version and date, system, kernel, host name;
- **Disks**: model, size, SSD or HDD;
- **Graphics cards**: `lspci` and `nvidia-smi`;
- **Network cards**: name, MAC address, state.

Reading is **read-only** and needs no special privilege: `/proc`, `/sys/class/dmi/id`, then `lsblk`, `lspci` and `nvidia-smi` if they are installed. What is missing shows "—".

---

## Local development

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

Accounts:

```bash
cd rust && NOVA_ADMIN_PASSWORD='...' ./target/release/nova-server create-admin --username admin
./target/release/nova-server list-users
```

---

## Tests

The GitHub Actions CI (`.github/workflows/ci.yml`) runs these checks on every push to `main` and on every pull request: frontend (types + build), Python backend (pytest), broker, music engine and Rust backend (`cargo check` + `cargo test` on Ubuntu). No secret is needed.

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

The tests use simulated adapters for systemd and DNF, and **real** RCON / TCP / HTTP servers, real PTY and real archives.

---

## Security

> Full model: [docs/SECURITY.md](docs/SECURITY.md)

- **Passwords**: Argon2id, complexity policy, temporary lockout after 5 failures.
- **Sessions**: 256-bit tokens hashed in SQLite, `nova_session` cookie HttpOnly / Secure / SameSite=Strict, revocation.
- **CSRF**: per-session token to send in `X-CSRF-Token` for every mutation.
- **Roles**: `viewer` (read), `operator` (actions), `admin` (users, audit, settings). Server-side check on every route.
- **Controlled root**: 5 helpers, systemd unit allowlist, validated arguments, no `NOPASSWD: ALL`.
- **Secrets**: `.env` and tokens never served nor backed up in clear text, `rcon.password` masked, `/etc/nova/nova.env` in `0640 root:nova`.
- **Network**: HTTPS by default, strict CSP, HSTS when TLS is active, no external resource loaded by the interface.
- **NOVA AI Studio**: `ai.view` and `ai.use` permissions, never root, terminal without shell, venv isolated per project, environment cleaned of every `NOVA_*` secret.

---

## Documentation

| Document | Content |
| --- | --- |
| [docs/INSTALL_FEDORA.md](docs/INSTALL_FEDORA.md) | Installation, TLS / Tailscale, firewalld, SELinux, service, troubleshooting |
| [docs/WINDOWS.md](docs/WINDOWS.md) | `.exe` installer, SSH or direct connection, automatic updates |
| [docs/AI_STUDIO.md](docs/AI_STUDIO.md) | Full guide of NOVA AI Studio |
| [docs/MUSIQUE.md](docs/MUSIQUE.md) | Music module: engine, service, API, troubleshooting |
| [docs/LOCAL-AI.md](docs/LOCAL-AI.md) | Local Ollama AI |
| [docs/SECURITY.md](docs/SECURITY.md) | Threat model, permissions, helpers, secrets |
| [docs/NEON-DESIGN.md](docs/NEON-DESIGN.md) | NEON theme, palette and components |
| [docs/AUTH-FEDORA.md](docs/AUTH-FEDORA.md) | Root broker and PAM |
| [docs/AGENT.md](docs/AGENT.md) | Agent and command palette |

---

## License

[MIT](LICENSE) — Benjamin Cailliez. Personal and professional use.
