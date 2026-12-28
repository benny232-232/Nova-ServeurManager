# NOVA Server Manager

> [Français](README.md) · [English](README.en.md) · [Español](README.es.md) · [Deutsch](README.de.md) · **Italiano** · [Português](README.pt.md) · [Nederlands](README.nl.md) · [Polski](README.pl.md) · [Türkçe](README.tr.md) · [Русский](README.ru.md) · [Українська](README.uk.md) · [日本語](README.ja.md) · [中文](README.zh.md)

**La dashboard completa per amministrare un server Fedora dal browser o da Windows.**

Servizi systemd, terminale reale, console Minecraft, bot Discord, tunnel Playit, file, rete, aggiornamenti, backup, IA locale: tutto riunito in un'unica interfaccia, moderna e sicura.

[![Licenza MIT](https://img.shields.io/badge/licence-MIT-blue.svg)](LICENSE)
[![Versione 1.1.0 NEON](https://img.shields.io/badge/version-1.1.0%20NEON-7c5cff.svg)](CHANGELOG.md)
[![Backend Rust](https://img.shields.io/badge/backend-Rust%20%2B%20Axum-orange.svg)](rust/)
[![Frontend React](https://img.shields.io/badge/frontend-React%20%2B%20TypeScript-61dafb.svg)](frontend/)
[![Windows Electron](https://img.shields.io/badge/windows-Electron%20%2B%20NSIS-2b2e3a.svg)](desktop/)

---

## Perché NOVA?

- **Un solo strumento** al posto di dieci finestre SSH, file YAML e comandi di sistema.
- **Zero simulazioni**: ogni pulsante chiama una vera API del backend.
- **Sicuro per impostazione predefinita**: HTTPS, Argon2id, CSRF, ruoli, registro di audit, helper root limitati.
- **Pensato per Fedora Server**: l'interfaccia è servita dal server, accessibile via HTTPS dalla rete locale o da Tailscale.
- **Anche su Windows e Linux**: un'applicazione Electron con connessione SSH e tunnel cifrato, senza aprire alcuna porta.

---

## Sommario

- [Funzionalità](#funzionalità)
- [Architettura](#architettura)
- [Installazione da GitHub](#installazione-da-github)
- [Installazione su Fedora Server](#installazione-su-fedora-server)
- [Applicazione Windows](#applicazione-windows)
- [Applicazione Linux](#applicazione-linux)
- [Musica](#musica)
- [NOVA AI Studio (in preparazione)](#nova-ai-studio-in-preparazione)
- [Assistenza IA](#assistenza-ia)
- [Modalità manutenzione](#modalità-manutenzione)
- [Stato pubblico, diario e riparazione](#stato-pubblico-diario-e-riparazione)
- [Hardware](#hardware)
- [Sviluppo locale](#sviluppo-locale)
- [Test](#test)
- [Sicurezza](#sicurezza)
- [Documentazione](#documentazione)
- [Licenza](#licenza)

---

## Funzionalità

| Ambito | Cosa fa NOVA |
| --- | --- |
| **Dashboard** | Stato dei servizi gestiti, CPU / RAM / disco / rete in tempo reale, attività recente, avvisi. |
| **Servizi systemd** | Elenco, ricerca, dettagli (PID, uptime, memoria, frammento), avvio / arresto / riavvio **limitati alle unità autorizzate**, log in diretta. |
| **Terminale** | Vero terminale PTY (bash, sh, zsh, fish) a più schede, ridimensionamento, cronologia, schermo intero, solo per i ruoli autorizzati. |
| **Minecraft** | Stato del server, console RCON reale, comandi rapidi, modifica di `server.properties`, file, log, azioni systemd. |
| **Musica** | Libreria audio del server, sorgenti online (YouTube, Spotify, SoundCloud… tramite `yt-dlp`), coda persistente, riproduzione che continua con un servizio dedicato anche a interfaccia chiusa, importazione di file. |
| **Audio** | Elenco delle uscite audio del server (schede ALSA: jack, HDMI…) e scelta dell'uscita usata dalla musica. |
| **Discord** | Stato del bot, log, riavvio, backup / ripristino **senza mai leggere né copiare `.env` o i token**. |
| **Playit** | Stato del tunnel, indirizzo pubblico, log, azioni systemd. |
| **Monitoring** | Grafici in tempo reale e storici, processi, temperature, rete, soglie di avviso RAM / disco. |
| **File** | Navigatore multi-radice sicuro: lettura, modifica, caricamento, download, rinomina, copia, spostamento, eliminazione, ricerca. |
| **NOVA AI Studio** | **In preparazione (alpha)**: editor Python, progetti isolati, dataset, reti neurali NumPy, addestramento, modelli, assistente locale. Chiuso per impostazione predefinita: vedi [NOVA AI Studio](#nova-ai-studio-in-preparazione). |
| **Rete** | Interfacce, porte in ascolto, Tailscale, firewalld, diagnostica (ip, route, DNS, ss, nmcli). |
| **Diagnostica NOVA** | Un unico rapporto: punteggio di salute (0-100), raccomandazioni, risorse, servizi, rete e versione. Copia o download in Markdown. |
| **Aggiornamenti** | `dnf check-update`, elenco dei pacchetti, cronologia, avvio degli aggiornamenti con monitoraggio. |
| **Backup** | Mondo Minecraft, configurazione, mod, configurazione NOVA, bot Discord, file scelti. Ripristino con conferma forte. |
| **Alimentazione** | Spegnimento e riavvio ritardati o immediati. Conferma forte: testo esatto + password + ritardo. |
| **Notifiche** | Centro persistente (SQLite), flusso in tempo reale, browser e Windows. |
| **Impostazioni** | Temi Dark, Light, Midnight, `neon` (predefinito), personalizzato; scheda **Lingua** (13 lingue: FR, EN, ES, DE, IT, PT, NL, PL, TR, RU, UK, JA, ZH; menu, titoli di pagina e pulsanti comuni tradotti ovunque; contenuti delle pagine tradotti interamente solo in FR e EN); **Modalità Alpha** (funzioni in preparazione); utenti, sessioni, audit; scheda **Aggiornamento** per aggiornare NOVA dal repository git. |

### NEON (versione 1.1.0)

- Tema `neon` predefinito e variante `neon-light`, contrasto verificato da script.
- **Broker root con PAM**: demone `nova-broker`, gruppi `nova-admin`, `nova-operator`, `nova-viewer`.
- **IA locale Ollama** e palette dei comandi (Ctrl+K).
- Terminale sotto l'identità dell'utente Linux.

Dettagli: [CHANGELOG.md](CHANGELOG.md), [docs/NEON-DESIGN.md](docs/NEON-DESIGN.md), [docs/AUTH-FEDORA.md](docs/AUTH-FEDORA.md), [docs/LOCAL-AI.md](docs/LOCAL-AI.md).

---

## Architettura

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

- **Un solo backend** serve l'API, i WebSocket, il terminale e l'interfaccia compilata: l'eseguibile Rust `nova-server` (Axum, cartella `rust/`). Il backend Python FastAPI (`backend/`) resta il riferimento e il ripiego dell'installazione.
- Il servizio gira con l'utente di sistema **`nova`**, senza shell root e senza password.
- Le azioni privilegiate passano per **5 helper root** con argomenti validati e una lista `sudoers` rigorosamente limitata.
- La cartella del bot Discord non è **mai** tra le radici del gestore di file.

### Struttura delle cartelle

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

## Installazione da GitHub

Due programmi installano NOVA direttamente dalle release GitHub, senza clonare il repository:

| Sistema | Programma | Cosa fa |
| --- | --- | --- |
| **Fedora Server** | `installer-nova-github.sh` | Scarica l'ultima release (o `main`), verifica l'archivio, poi avvia `scripts/install.sh`. |
| **Windows** | `installer-nova-github.bat` | Scarica l'installer `NOVA-Server-Manager-Setup-*.exe` dell'ultima release e lo avvia. |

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

- **Repository privato**: esportate `GITHUB_TOKEN` (token in sola lettura, ambito « Contents: read ») prima di avviare il programma.
- Opzioni Linux: `--repo owner/depot`, `--ref <tag|branche>`, `--keep`, `-h`. Opzioni Windows: `-Repo`, `-Ref`, `-Check`.
- La configurazione esistente (/etc/nova) e i dati (/var/lib/nova) sono conservati.

---

## Installazione su Fedora Server

> Guida completa: [docs/INSTALL_FEDORA.md](docs/INSTALL_FEDORA.md)

```bash
# 1. Copier le dossier du projet sur le serveur Fedora, puis :
cd nova

# 2. Prérequis
sudo dnf install -y python3 python3-pip python3-virtualenv openssl sudo policycoreutils acl

# 3. Installation (ouvre le port 8443/tcp dans firewalld)
sudo ./scripts/install.sh --admin-user nova-admin
#   Mode non interactif : NOVA_ADMIN_PASSWORD='...' sudo -E ./scripts/install.sh
```

Alla fine, lo script mostra l'indirizzo di accesso (per esempio `https://192.0.2.10:8443`), l'account amministratore e i passi consigliati.

Scrive anche un riepilogo da completare: `/etc/nova/nova-installation.txt`. Questo file elenca l'indirizzo IP, la porta, l'account admin, le cartelle (Minecraft, Discord, musica, file) e tutto ciò che resta da inserire a mano. Quando l'installazione è finita, lo script mostra « INSTALLATION TERMINÉE SUR FEDORA » e poi apre questo file automaticamente (con `less` in un terminale). Non contiene alcuna password.

```bash
sudo less /etc/nova/nova-installation.txt
```

- **HTTPS per impostazione predefinita**: certificato auto-firmato generato automaticamente. L'applicazione Windows accetta il certificato del server configurato: nulla da approvare.
- **HTTP senza certificato** (opzionale): `sudo ./scripts/install.sh --no-tls`. Da riservare alla rete locale fidata o a Tailscale.
- **Idempotente**: rilanciare `install.sh` aggiorna il codice senza sovrascrivere `/etc/nova/nova.env`, le unità gestite né il database.
- **Personalizzazione**: `--minecraft-dir`, `--discord-dir`, `--managed-units`, `--file-roots`, `--port`, `--terminal-cwd`, `--terminal-runas`, `--ai-dir`. Vedi `sudo ./scripts/install.sh --help`.

### Aggiornamento e disinstallazione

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

Opzioni: `--backup <dossier>`, `--deploy-dir`, `--remove-ollama`, `--yes`. Il disinstallatore non tocca mai Minecraft, Discord, Playit né Tailscale.

Verifica su Fedora: `bash scripts/verify-fedora.sh`.

---

## Applicazione Windows

> Guida completa: [docs/WINDOWS.md](docs/WINDOWS.md)

L'applicazione Windows incorpora l'interfaccia NOVA in una finestra nativa. Due modalità di connessione:

- **SSH (consigliato)**: indirizzo, porta 22, utente `nova-admin`, password o chiave privata. L'applicazione verifica la chiave dell'host, crea un tunnel locale verso la porta di NOVA e rifiuta una chiave modificata. Nessuna porta da aprire.
- **Indirizzo diretto HTTPS / HTTP**: certificato del server accettato automaticamente.

```powershell
cd desktop
npm install
npm run dist:win        # génère release\NOVA-Server-Manager-Setup-1.1.1.exe (NSIS x64)
```

Senza diritti di amministratore: fate doppio clic su **`construire-installateur.bat`** nella radice. Per avviare l'applicazione: **`installer-nova.bat`** (installa Node.js 20 portatile se serve), poi **`lancer-nova.bat`** agli avvii successivi.

- Primo avvio: schermata locale **« Connessione al server »** con le schede **Connessione SSH** (indirizzo `192.0.2.10`, porta `22`, utente `nova-admin`) e **Indirizzo HTTPS / HTTP**. Questi valori sono esempi: sostituiteli con quelli del vostro server.
- Avvio automatico con Windows, notifiche di sistema, schermo intero F11, aggiornamenti automatici tramite `electron-updater` dalle release GitHub del repository (menu **File → Cerca aggiornamenti…**).
- L'installer non è firmato per impostazione predefinita: SmartScreen può mostrare un avviso al primo avvio.

---

## Applicazione Linux

La stessa applicazione Electron si compila per Linux: **AppImage** (eseguibile unico) e pacchetto **`.deb`**, in x64.

```bash
# Sur le serveur ou le poste Linux (Node.js 20+, dpkg et fakeroot pour le .deb)
sudo dnf install -y nodejs npm dpkg fakeroot    # Fedora
./construire-installateur-linux.sh
```

Risultato in `desktop/release/`: `NOVA-Server-Manager-1.1.1-linux-x86_64.AppImage` e `nova-desktop_1.1.1_amd64.deb`, più la cartella `linux-unpacked/`.

```bash
chmod +x desktop/release/NOVA-Server-Manager-*-linux-x86_64.AppImage
./desktop/release/NOVA-Server-Manager-*-linux-x86_64.AppImage
# ou
sudo dpkg -i desktop/release/nova-desktop_*_amd64.deb
```

- La compilazione Linux **deve** avvenire su Linux: gli strumenti AppImage e `dpkg` non esistono su Windows. Su Windows è possibile solo l'installer `.exe`.
- L'applicazione si connette al server allo stesso modo: SSH (tunnel cifrato) o indirizzo HTTPS / HTTP.
- Senza applicazione desktop, l'interfaccia resta accessibile nel browser: è la modalità di accesso predefinita del server, vedi [Installazione](#installazione-su-fedora-server).

---

## Musica

La scheda **Musica** legge i file audio del server **e le sorgenti online** (YouTube, Spotify, SoundCloud… tramite `yt-dlp`), con una coda persistente e una riproduzione che continua quando l'interfaccia è chiusa. Guida completa: [docs/MUSIQUE.md](docs/MUSIQUE.md).

```bash
sudo ./scripts/install.sh --music-dir /srv/musique   # défaut : /home/nova-admin/Musique
```

- **Motore autonomo** `nova-music.service` (Python + FFmpeg): ascolta **solo su 127.0.0.1:8787**, token condiviso `NOVA_MUSIC_ENGINE_TOKEN`.
- **Sorgenti online**: incollate un link o il nome di un brano nella sezione della musica online. `yt-dlp` risolve il flusso; Spotify fornisce titolo e copertina, poi l'audio corrispondente viene trovato su YouTube (DRM). Playlist limitate a 25 brani. I brani sono memorizzati in `/var/lib/nova/music/online.json`.
- **Backend**: inoltra `/api/music/*` dopo autenticazione, CSRF e permessi. `music.view` legge, `music.manage` agisce (coda, riproduzione, importazione, sorgenti online).
- **Uscita audio**: scheda audio del server se esiste, altrimenti decodifica verso un'uscita nulla (stato e avanzamento restano reali). La scheda **Audio** elenca le uscite rilevate (`/proc/asound/pcm`) e permette di scegliere quella che riproduce la musica; la scelta viene salvata e applicata senza riavviare il servizio.
- **Installazione**: `install.sh` aggiunge ffmpeg/ffprobe e `yt-dlp`, l'ACL della cartella musicale e attiva il servizio. Senza `yt-dlp`, la riproduzione locale resta disponibile e le sorgenti online si disattivano. `uninstall.sh` non elimina mai i vostri file audio.

---

## NOVA AI Studio (in preparazione)

Modulo di IA integrato nel menu principale, **ancora in preparazione**. È **chiuso per impostazione predefinita** e si chiama « IA in preparazione ».

**Per vederlo:** Impostazioni → Interfaccia → **Modalità Alpha**. La modalità Alpha mostra le funzioni non finite prima di tutti gli altri.

> **Attenzione:** la versione alpha può ancora avere bug. Non usatela in produzione. Un banner lo ricorda nelle pagine IA.

Quando la modalità Alpha è attiva:

- **Editor Python** Monaco, progetti isolati, terminale Python controllato (senza shell, venv per progetto, limiti CPU / RAM).
- **Dataset**: importazione CSV / JSON / TXT, modifica, suddivisione.
- **Reti neurali** multistrato NumPy: classificazione, regressione, addestramento in background (pausa / ripresa / arresto), visualizzazione SVG.
- **Modelli**: valutazione, confronto, esportazione.
- **Assistente locale** deterministico: suggerisce, non applica mai automaticamente.
- **Isolamento dei guasti**: un errore in un pannello o in una pagina mostra un messaggio locale. Il menu e il resto di NOVA restano utilizzabili (niente più schermata bianca).

- **IA locale Ollama**: vedi [docs/LOCAL-AI.md](docs/LOCAL-AI.md).

Nel backend Rust, il motore di reti neurali è scritto in Rust nativo. `python3` serve a eseguire gli script dei progetti. Guida completa: [docs/AI_STUDIO.md](docs/AI_STUDIO.md).

Lato server, il modulo resta pilotato da `NOVA_AI_ENABLED` (attivato per impostazione predefinita in `.env.example`). La modalità Alpha è una preferenza di visualizzazione propria di ogni utente.

Nessun progetto viene creato automaticamente: lo studio parte senza progetto e voi create il vostro. Per ritrovare il vecchio comportamento, mettete `NOVA_AI_SEED_DEFAULT_PROJECT=true`.

---

## Assistenza IA

NOVA propone un pulsante **Aiuto** (in basso a sinistra). L'IA non vive in NOVA e non aggiunge alcun modello all'applicazione: gira in un servizio separato, **https://github.com/benny232-232/nova-help-ai**.

- **Sciame di agenti**: un router sceglie l'agente utile (`services`, `network`, `ai`, `files`, `diagnostic`, `general`), poi ogni agente cerca nella guida `knowledge/`.
- **Senza modello locale**: il servizio può scrivere con GitHub Models (`GITHUB_TOKEN` lato servizio). Senza token, restituisce i passaggi della guida.
- **Lato NOVA**: l'interfaccia chiama `POST /api/help/ask`; il backend (Python e Rust) inoltra verso `POST /v1/chat` del servizio. Permesso richiesto: `system.view`.

Configurazione sul server, in `/etc/nova/nova.env`:

```bash
NOVA_HELP_AI_URL=http://127.0.0.1:8090
NOVA_HELP_AI_KEY=une-cle-longue-et-aleatoire   # même valeur que NOVA_HELP_API_KEY du service
# NOVA_HELP_AI_TIMEOUT_SECONDS=30
```

Senza `NOVA_HELP_AI_URL`, la rotta risponde `503` e il pulsante mostra « Aiuto non disponibile ».

---

## Modalità manutenzione

Un interruttore globale, nella scheda **Modalità manutenzione** della pagina **Diagnostica** (permesso `settings.manage`, quindi amministratore):

- un **banner** appare in cima a tutte le pagine per tutti gli utenti, con il messaggio e la fine prevista;
- gli **avvisi automatici** di servizi e risorse sono **in pausa** (gli stati restano monitorati, senza notifica);
- la **diagnostica** aggiunge una raccomandazione che ricorda la manutenzione.

La **fine automatica** (30 min, 1 h, 2 h o nessuna) evita di dimenticare di spegnere la modalità.

Lo stato è salvato in `$NOVA_DATA_DIR/maintenance.json` perché i due backend (Python e Rust) leggano la stessa cosa. Rotte: `GET /api/maintenance` (`system.view`) e `POST /api/maintenance` (`settings.manage`).

---

## Stato pubblico, diario e riparazione

- **Stato pubblico**: la pagina `/statut` si apre **senza connessione** e mostra lo stato attivo dei servizi gestiti, la versione e un'eventuale manutenzione. Legge `GET /api/public/status`, che non espone né percorsi, né IP, né account. **Disattivata per impostazione predefinita**: mettete `NOVA_PUBLIC_STATUS=true` in `/etc/nova/nova.env` e riavviate `nova.service`. Senza questa variabile, la rotta risponde `404` e la pagina mostra « stato pubblico disattivato ».
- **Diario**: la pagina `/journal` raggruppa gli eventi recenti per giorno (oggi, ieri, più vecchi). Si basa sulle notifiche già registrate.
- **Diagnostica in un clic**: nella pagina **Diagnostica**, la scheda *Diagnostica in un clic* elenca i servizi gestiti fermi o in errore e propone **Avvia** o **Riavvia**, con una conferma. Chiede il permesso `services.manage` e usa la rotta esistente `POST /api/services/{unit}/action`.

---

## Hardware

La scheda **Hardware** (pagina `/hardware`, rotta `GET /api/hardware`, permesso `system.view`) mostra i componenti del server:

- **Processore**: modello, core fisici, thread, frequenza, cache, architettura, temperatura;
- **Memoria**: totale, usata, disponibile, swap;
- **Scheda madre e BIOS**: macchina, scheda, versione e data del BIOS, sistema, kernel, nome host;
- **Dischi**: modello, dimensione, SSD o HDD;
- **Schede grafiche**: `lspci` e `nvidia-smi`;
- **Schede di rete**: nome, indirizzo MAC, stato.

La lettura è in **sola lettura** e senza privilegi particolari: `/proc`, `/sys/class/dmi/id`, poi `lsblk`, `lspci` e `nvidia-smi` se installati. Ciò che manca viene mostrato come « — ».

---

## Sviluppo locale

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

Account:

```bash
cd rust && NOVA_ADMIN_PASSWORD='...' ./target/release/nova-server create-admin --username admin
./target/release/nova-server list-users
```

---

## Test

La CI GitHub Actions (`.github/workflows/ci.yml`) lancia queste verifiche a ogni push su `main` e a ogni pull request: frontend (tipi + build), backend Python (pytest), broker, motore musicale e backend Rust (`cargo check` + `cargo test` su Ubuntu). Nessun segreto è necessario.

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

I test usano adattatori simulati per systemd e DNF, e **veri** server RCON / TCP / HTTP, veri PTY e veri archivi.

---

## Sicurezza

> Modello completo: [docs/SECURITY.md](docs/SECURITY.md)

- **Password**: Argon2id, politica di complessità, blocco temporaneo dopo 5 tentativi falliti.
- **Sessioni**: token a 256 bit con hash in SQLite, cookie `nova_session` HttpOnly / Secure / SameSite=Strict, revoca.
- **CSRF**: token per sessione da rinviare in `X-CSRF-Token` per ogni modifica.
- **Ruoli**: `viewer` (lettura), `operator` (azioni), `admin` (utenti, audit, impostazioni). Controllo lato server su ogni rotta.
- **Root controllato**: 5 helper, allowlist delle unità systemd, argomenti validati, nessun `NOPASSWD: ALL`.
- **Segreti**: `.env` e token mai serviti né salvati in chiaro, `rcon.password` mascherata, `/etc/nova/nova.env` in `0640 root:nova`.
- **Rete**: HTTPS per impostazione predefinita, CSP rigorosa, HSTS quando TLS è attivo, nessuna risorsa esterna caricata dall'interfaccia.
- **NOVA AI Studio**: permessi `ai.view` e `ai.use`, mai root, terminale senza shell, venv isolato per progetto, ambiente ripulito da ogni segreto `NOVA_*`.

---

## Documentazione

| Documento | Contenuto |
| --- | --- |
| [docs/INSTALL_FEDORA.md](docs/INSTALL_FEDORA.md) | Installazione, TLS / Tailscale, firewalld, SELinux, servizio, risoluzione dei problemi |
| [docs/WINDOWS.md](docs/WINDOWS.md) | Installer `.exe`, connessione SSH o diretta, aggiornamenti automatici |
| [docs/AI_STUDIO.md](docs/AI_STUDIO.md) | Guida completa di NOVA AI Studio |
| [docs/MUSIQUE.md](docs/MUSIQUE.md) | Modulo Musica: motore, servizio, API, risoluzione dei problemi |
| [docs/LOCAL-AI.md](docs/LOCAL-AI.md) | IA locale Ollama |
| [docs/SECURITY.md](docs/SECURITY.md) | Modello di minacce, permessi, helper, segreti |
| [docs/NEON-DESIGN.md](docs/NEON-DESIGN.md) | Tema NEON, palette e componenti |
| [docs/AUTH-FEDORA.md](docs/AUTH-FEDORA.md) | Broker root e PAM |
| [docs/AGENT.md](docs/AGENT.md) | Agente e palette dei comandi |

---

## Licenza

[MIT](LICENSE) — Benjamin Cailliez. Uso personale e professionale.
