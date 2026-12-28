# NOVA Server Manager

> [Français](README.md) · [English](README.en.md) · [Español](README.es.md) · [Deutsch](README.de.md) · [Italiano](README.it.md) · [Português](README.pt.md) · **Nederlands** · [Polski](README.pl.md) · [Türkçe](README.tr.md) · [Русский](README.ru.md) · [Українська](README.uk.md) · [日本語](README.ja.md) · [中文](README.zh.md)

**Het complete dashboard om een Fedora-server te beheren vanuit de browser of vanuit Windows.**

Systemd-services, een echte terminal, Minecraft-console, Discord-bot, Playit-tunnel, bestanden, netwerk, updates, back-ups, lokale AI: alles in één moderne en veilige interface.

[![MIT-licentie](https://img.shields.io/badge/licence-MIT-blue.svg)](LICENSE)
[![Versie 1.1.0 NEON](https://img.shields.io/badge/version-1.1.0%20NEON-7c5cff.svg)](CHANGELOG.md)
[![Backend Rust](https://img.shields.io/badge/backend-Rust%20%2B%20Axum-orange.svg)](rust/)
[![Frontend React](https://img.shields.io/badge/frontend-React%20%2B%20TypeScript-61dafb.svg)](frontend/)
[![Windows Electron](https://img.shields.io/badge/windows-Electron%20%2B%20NSIS-2b2e3a.svg)](desktop/)

---

## Waarom NOVA?

- **Eén gereedschap** in plaats van tien SSH-vensters, YAML-bestanden en systeemcommando's.
- **Geen nepinterface** : elke knop roept een echte API van de backend aan.
- **Standaard beveiligd** : HTTPS, Argon2id, CSRF, rollen, auditlogboek, beperkte root-helpers.
- **Gemaakt voor Fedora Server** : de interface wordt door de server geleverd en is via HTTPS bereikbaar op het lokale netwerk of via Tailscale.
- **Ook op Windows en Linux** : een Electron-toepassing met SSH-verbinding en versleutelde tunnel, zonder een poort te openen.

---

## Inhoud

- [Functies](#functies)
- [Architectuur](#architectuur)
- [Installatie vanaf GitHub](#installatie-vanaf-github)
- [Installatie op Fedora Server](#installatie-op-fedora-server)
- [Windows-toepassing](#windows-toepassing)
- [Linux-toepassing](#linux-toepassing)
- [Muziek](#muziek)
- [NOVA AI Studio (in ontwikkeling)](#nova-ai-studio-in-ontwikkeling)
- [AI-hulp](#ai-hulp)
- [Onderhoudsmodus](#onderhoudsmodus)
- [Openbare status, logboek en herstel](#openbare-status-logboek-en-herstel)
- [Hardware](#hardware)
- [Lokale ontwikkeling](#lokale-ontwikkeling)
- [Tests](#tests)
- [Beveiliging](#beveiliging)
- [Documentatie](#documentatie)
- [Licentie](#licentie)

---

## Functies

| Domein | Wat NOVA doet |
| --- | --- |
| **Dashboard** | Status van de beheerde services, CPU / RAM / schijf / netwerk in realtime, recente activiteit, meldingen. |
| **Systemd-services** | Lijst, zoeken, detail (PID, uptime, geheugen, fragment), starten / stoppen / herstarten **beperkt tot de toegestane units**, live logboeken. |
| **Terminal** | Echte PTY-terminal (bash, sh, zsh, fish) met meerdere tabbladen, formaatwijziging, geschiedenis, volledig scherm, voor bevoegde rollen. |
| **Minecraft** | Serverstatus, echte RCON-console, snelle opdrachten, bewerken van `server.properties`, bestanden, logboeken, systemd-acties. |
| **Muziek** | Audiobibliotheek van de server, onlinebronnen (YouTube, Spotify, SoundCloud… via `yt-dlp`), blijvende wachtrij, doorlopende afspeling door een aparte service ook met gesloten interface, bestanden importeren. |
| **Audio** | Lijst van de audio-uitgangen van de server (ALSA-geluidskaarten: jack, HDMI…) en keuze van de uitgang die de muziek gebruikt. |
| **Discord** | Status van de bot, logboeken, herstart, back-up / herstel **zonder ooit `.env` of de tokens te lezen of te kopiëren**. |
| **Playit** | Status van de tunnel, openbaar adres, logboeken, systemd-acties. |
| **Monitoring** | Grafieken in realtime en historisch, processen, temperaturen, netwerk, drempels voor RAM / schijf. |
| **Bestanden** | Veilige bestandsbrowser met meerdere wortels: lezen, bewerken, uploaden, downloaden, hernoemen, kopiëren, verplaatsen, verwijderen, zoeken. |
| **NOVA AI Studio** | **In ontwikkeling (alpha)** : Python-editor, geïsoleerde projecten, datasets, NumPy-neurale netwerken, training, modellen, lokale assistent. Standaard gesloten: zie [NOVA AI Studio](#nova-ai-studio-in-ontwikkeling). |
| **Netwerk** | Interfaces, luisterende poorten, Tailscale, firewalld, diagnoses (ip, route, DNS, ss, nmcli). |
| **NOVA-diagnose** | Eén rapport: gezondheidsscore (0-100), aanbevelingen, resources, services, netwerk en versie. Kopiëren of downloaden als Markdown. |
| **Updates** | `dnf check-update`, pakketlijst, geschiedenis, updates starten met opvolging. |
| **Back-ups** | Minecraft-wereld, configuratie, mods, NOVA-configuratie, Discord-bot, gekozen bestanden. Herstel met sterke bevestiging. |
| **Voeding** | Uitstellen of onmiddellijk uitschakelen en herstarten. Sterke bevestiging: exacte tekst + wachtwoord + vertraging. |
| **Meldingen** | Blijvend centrum (SQLite), realtime stroom, browser en Windows. |
| **Instellingen** | Thema's Dark, Light, Midnight, `neon` (standaard), aangepast ; tabblad **Taal** (13 talen: FR, EN, ES, DE, IT, PT, NL, PL, TR, RU, UK, JA, ZH ; menu's, paginatitels en algemene knoppen overal vertaald ; paginainhoud volledig vertaald in alleen FR en EN) ; **Alpha-modus** (functies in ontwikkeling) ; gebruikers, sessies, audit ; tabblad **Update** om NOVA bij te werken vanuit de git-repository. |

### NEON (versie 1.1.0)

- Standaardthema `neon` en variant `neon-light`, contrast gecontroleerd door een script.
- **Root-broker met PAM** : daemon `nova-broker`, groepen `nova-admin`, `nova-operator`, `nova-viewer`.
- **Lokale AI Ollama** en opdrachtenpalet (Ctrl+K).
- Terminal onder de identiteit van de Linux-gebruiker.

Details: [CHANGELOG.md](CHANGELOG.md), [docs/NEON-DESIGN.md](docs/NEON-DESIGN.md), [docs/AUTH-FEDORA.md](docs/AUTH-FEDORA.md), [docs/LOCAL-AI.md](docs/LOCAL-AI.md).

---

## Architectuur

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

- **Eén backend** levert de API, de WebSockets, de terminal en de gecompileerde interface: het Rust-programma `nova-server` (Axum, map `rust/`). De Python FastAPI-backend (`backend/`) blijft de referentie en de terugvaloptie van de installatie.
- De service draait met de systeemgebruiker **`nova`**, zonder root-shell en zonder wachtwoord.
- Bevoorrechte acties gaan via **5 root-helpers** met gevalideerde argumenten en een strikt beperkte `sudoers`-lijst.
- De map van de Discord-bot staat **nooit** in de wortels van de bestandsbeheerder.

### Bestandsstructuur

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

## Installatie vanaf GitHub

Twee programma's installeren NOVA rechtstreeks vanuit de GitHub-releases, zonder de repository te klonen:

| Systeem | Programma | Wat het doet |
| --- | --- | --- |
| **Fedora Server** | `installer-nova-github.sh` | Downloadt de laatste release (of `main`), controleert het archief en start daarna `scripts/install.sh`. |
| **Windows** | `installer-nova-github.bat` | Downloadt het installatieprogramma `NOVA-Server-Manager-Setup-*.exe` van de laatste release en start het. |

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

- **Particuliere repository** : exporteer `GITHUB_TOKEN` (token met alleen leesrecht, bereik « Contents: read ») voordat u het programma start.
- Linux-opties: `--repo owner/depot`, `--ref <tag|branche>`, `--keep`, `-h`. Windows-opties: `-Repo`, `-Ref`, `-Check`.
- De bestaande configuratie (/etc/nova) en gegevens (/var/lib/nova) blijven bewaard.

---

## Installatie op Fedora Server

> Volledige gids: [docs/INSTALL_FEDORA.md](docs/INSTALL_FEDORA.md)

```bash
# 1. Copier le dossier du projet sur le serveur Fedora, puis :
cd nova

# 2. Prérequis
sudo dnf install -y python3 python3-pip python3-virtualenv openssl sudo policycoreutils acl

# 3. Installation (ouvre le port 8443/tcp dans firewalld)
sudo ./scripts/install.sh --admin-user nova-admin
#   Mode non interactif : NOVA_ADMIN_PASSWORD='...' sudo -E ./scripts/install.sh
```

Op het einde toont het script het toegangsadres (bijvoorbeeld `https://192.0.2.10:8443`), het beheerdersaccount en de aanbevolen stappen.

Het schrijft ook een overzicht om in te vullen: `/etc/nova/nova-installation.txt`. Dat bestand vermeldt het IP-adres, de poort, het adminaccount, de mappen (Minecraft, Discord, muziek, bestanden) en alles wat u nog handmatig moet invullen. Wanneer de installatie klaar is, toont het script « INSTALLATION TERMINÉE SUR FEDORA » en opent het dat bestand daarna automatisch (met `less` in een terminal). Het bevat geen enkel wachtwoord.

```bash
sudo less /etc/nova/nova-installation.txt
```

- **HTTPS standaard** : zelfondertekend certificaat dat automatisch wordt aangemaakt. De Windows-toepassing accepteert het certificaat van de ingestelde server: niets goed te keuren.
- **HTTP zonder certificaat** (optioneel): `sudo ./scripts/install.sh --no-tls`. Alleen voor het vertrouwde lokale netwerk of Tailscale.
- **Idempotent** : `install.sh` opnieuw uitvoeren werkt de code bij zonder `/etc/nova/nova.env`, de beheerde units of de database te overschrijven.
- **Aanpassing** : `--minecraft-dir`, `--discord-dir`, `--managed-units`, `--file-roots`, `--port`, `--terminal-cwd`, `--terminal-runas`, `--ai-dir`. Zie `sudo ./scripts/install.sh --help`.

### Bijwerken en verwijderen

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

Opties: `--backup <dossier>`, `--deploy-dir`, `--remove-ollama`, `--yes`. Het verwijderprogramma raakt Minecraft, Discord, Playit en Tailscale nooit aan.

Controle op Fedora: `bash scripts/verify-fedora.sh`.

---

## Windows-toepassing

> Volledige gids: [docs/WINDOWS.md](docs/WINDOWS.md)

De Windows-toepassing bevat de NOVA-interface in een native venster. Twee verbindingsmodi:

- **SSH (aanbevolen)** : adres, poort 22, gebruiker `nova-admin`, wachtwoord of privésleutel. De toepassing controleert de hostsleutel, maakt een lokale tunnel naar de NOVA-poort en weigert een gewijzigde sleutel. Geen poort te openen.
- **Rechtstreeks adres HTTPS / HTTP** : certificaat van de server automatisch geaccepteerd.

```powershell
cd desktop
npm install
npm run dist:win        # génère release\NOVA-Server-Manager-Setup-1.1.1.exe (NSIS x64)
```

Zonder beheerdersrechten: dubbelklik op **`construire-installateur.bat`** in de hoofdmap. Om de toepassing te starten: **`installer-nova.bat`** (installeert Node.js 20 draagbaar indien nodig), daarna **`lancer-nova.bat`** bij de volgende starts.

- Eerste start: lokaal scherm **« Verbinding met de server »** met de tabbladen **SSH-verbinding** (adres `192.0.2.10`, poort `22`, gebruiker `nova-admin`) en **HTTPS / HTTP-adres**. Die waarden zijn voorbeelden: vervang ze door die van uw server.
- Automatisch starten met Windows, systeemmeldingen, volledig scherm F11, automatische updates via `electron-updater` vanuit de GitHub-releases van de repository (menu **Bestand → Updates zoeken…**).
- Het installatieprogramma is standaard niet ondertekend: SmartScreen kan bij de eerste start een waarschuwing tonen.

---

## Linux-toepassing

Dezelfde Electron-toepassing bouwt voor Linux: **AppImage** (één uitvoerbaar bestand) en **`.deb`-pakket**, in x64.

```bash
# Sur le serveur ou le poste Linux (Node.js 20+, dpkg et fakeroot pour le .deb)
sudo dnf install -y nodejs npm dpkg fakeroot    # Fedora
./construire-installateur-linux.sh
```

Resultaat in `desktop/release/` : `NOVA-Server-Manager-1.1.1-linux-x86_64.AppImage` en `nova-desktop_1.1.1_amd64.deb`, plus de map `linux-unpacked/`.

```bash
chmod +x desktop/release/NOVA-Server-Manager-*-linux-x86_64.AppImage
./desktop/release/NOVA-Server-Manager-*-linux-x86_64.AppImage
# ou
sudo dpkg -i desktop/release/nova-desktop_*_amd64.deb
```

- De Linux-build **moet** op Linux gebeuren: de AppImage- en `dpkg`-hulpprogramma's bestaan niet op Windows. Op Windows is alleen het `.exe`-installatieprogramma mogelijk.
- De toepassing verbindt met de server op dezelfde manier: SSH (versleutelde tunnel) of HTTPS / HTTP-adres.
- Zonder bureaubladtoepassing blijft de interface bereikbaar in de browser: dat is de standaardtoegang van de server, zie [Installatie](#installatie-op-fedora-server).

---

## Muziek

Het tabblad **Muziek** leest de audiobestanden van de server **en de onlinebronnen** (YouTube, Spotify, SoundCloud… via `yt-dlp`), met een blijvende wachtrij en een afspeling die doorgaat wanneer de interface gesloten is. Volledige gids: [docs/MUSIQUE.md](docs/MUSIQUE.md).

```bash
sudo ./scripts/install.sh --music-dir /srv/musique   # défaut : /home/nova-admin/Musique
```

- **Aparte motor** `nova-music.service` (Python + FFmpeg): luistert **alleen** op **127.0.0.1:8787**, gedeeld token `NOVA_MUSIC_ENGINE_TOKEN`.
- **Onlinebronnen** : plak een link of de naam van een lied in de sectie « Muziek online ». `yt-dlp` haalt de stream op; Spotify levert titel en hoes, daarna wordt de bijhorende audio op YouTube gezocht (DRM). Afspeellijsten beperkt tot 25 nummers. Nummers bewaard in `/var/lib/nova/music/online.json`.
- **Backend** : geeft `/api/music/*` door na authenticatie, CSRF en permissies. `music.view` leest, `music.manage` handelt (wachtrij, afspeling, import, onlinebronnen).
- **Audio-uitgang** : geluidskaart van de server als die bestaat, anders decoderen naar een nuluitgang (status en voortgang blijven echt). Het tabblad **Audio** toont de gevonden uitgangen (`/proc/asound/pcm`) en laat kiezen welke de muziek afspeelt; de keuze wordt bewaard en toegepast zonder de service te herstarten.
- **Installatie** : `install.sh` voegt ffmpeg/ffprobe en `yt-dlp` toe, de ACL van de muziekmap, en activeert de service. Zonder `yt-dlp` blijft lokale afspeling beschikbaar en worden de onlinebronnen uitgeschakeld. `uninstall.sh` verwijdert nooit uw audiobestanden.

---

## NOVA AI Studio (in ontwikkeling)

AI-module in het hoofdmenu, **nog in ontwikkeling**. Ze is **standaard gesloten** en heet « IA en cours de fabrication ».

**Om ze te zien:** Instellingen → Interface → **Alpha-modus**. De Alpha-modus toont de onafgewerkte functies voor iedereen.

> **Let op:** de alpha-versie kan nog fouten bevatten. Gebruik ze niet in productie. Een band herinnert eraan op de AI-pagina's.

Wanneer de Alpha-modus actief is:

- **Python-editor** Monaco, geïsoleerde projecten, gecontroleerde Python-terminal (zonder shell, venv per project, limieten voor CPU / RAM).
- **Datasets** : CSV / JSON / TXT importeren, bewerken, opsplitsen.
- **Neurale netwerken** met meerdere lagen in NumPy: classificatie, regressie, training op de achtergrond (pauzeren / hervatten / stoppen), SVG-visualisatie.
- **Modellen** : evaluatie, vergelijking, export.
- **Lokale assistent** deterministisch: stelt voor, past nooit automatisch toe.
- **Foutisolatie** : een fout in een paneel of pagina toont een lokale melding. Het menu en de rest van NOVA blijven bruikbaar (geen wit scherm meer).
- **Lokale AI Ollama** : zie [docs/LOCAL-AI.md](docs/LOCAL-AI.md).

In de Rust-backend is de neurale motor in native Rust geschreven. `python3` dient om de scripts van de projecten uit te voeren. Volledige gids: [docs/AI_STUDIO.md](docs/AI_STUDIO.md).

Aan de serverkant blijft de module gestuurd door `NOVA_AI_ENABLED` (standaard geactiveerd in `.env.example`). De Alpha-modus is een weergavevoorkeur per gebruiker.

Er wordt automatisch geen project aangemaakt: de studio start zonder project en u maakt het uwe. Om het oude gedrag terug te krijgen, zet u `NOVA_AI_SEED_DEFAULT_PROJECT=true`.

---

## AI-hulp

NOVA heeft een knop **Hulp** (links onderaan). De AI zit niet in NOVA en voegt geen model aan de toepassing toe: ze draait in een aparte service, **https://github.com/benny232-232/nova-help-ai**.

- **Agentenzwerm** : een router kiest de nuttige agent (`services`, `network`, `ai`, `files`, `diagnostic`, `general`), daarna zoekt elke agent in de gids `knowledge/`.
- **Zonder lokaal model** : de service kan schrijven met GitHub Models (`GITHUB_TOKEN` aan de kant van de service). Zonder token geeft ze de passages van de gids terug.
- **Aan de NOVA-kant** : de interface roept `POST /api/help/ask` aan ; de backend (Python en Rust) geeft door naar `POST /v1/chat` van de service. Vereiste permissie: `system.view`.

Configuratie op de server, in `/etc/nova/nova.env`:

```bash
NOVA_HELP_AI_URL=http://127.0.0.1:8090
NOVA_HELP_AI_KEY=une-cle-longue-et-aleatoire   # même valeur que NOVA_HELP_API_KEY du service
# NOVA_HELP_AI_TIMEOUT_SECONDS=30
```

Zonder `NOVA_HELP_AI_URL` antwoordt de route met `503` en toont de knop « Aide indisponible ».

---

## Onderhoudsmodus

Een globale schakelaar, in de kaart **Onderhoudsmodus** van de pagina **Diagnose** (permissie `settings.manage`, dus beheerder):

- een **band** verschijnt bovenaan alle pagina's voor alle gebruikers, met de melding en het voorziene einde;
- de **automatische meldingen** van services en resources staan **op pauze** (de status wordt nog gevolgd, zonder melding);
- de **diagnose** voegt een aanbeveling toe die aan het onderhoud herinnert.

Het **automatische einde** (30 min, 1 u, 2 u of geen) voorkomt dat u vergeet de modus uit te schakelen.

De status wordt bewaard in `$NOVA_DATA_DIR/maintenance.json` zodat beide backends (Python en Rust) hetzelfde lezen. Routes: `GET /api/maintenance` (`system.view`) en `POST /api/maintenance` (`settings.manage`).

---

## Openbare status, logboek en herstel

- **Openbare status** : de pagina `/statut` opent **zonder verbinding** en toont de actieve status van de beheerde services, de versie en een eventueel onderhoud. Ze leest `GET /api/public/status`, die noch pad, noch IP, noch account toont. **Standaard uitgeschakeld**: zet `NOVA_PUBLIC_STATUS=true` in `/etc/nova/nova.env` en herstart daarna `nova.service`. Zonder die variabele antwoordt de route met `404` en toont de pagina « statut public désactivé ».
- **Logboek** : de pagina `/journal` groepeert de recente gebeurtenissen per dag (vandaag, gisteren, ouder). Ze steunt op de al opgeslagen meldingen.
- **Diagnose met één klik** : op de pagina **Diagnose** toont de kaart *Diagnostic en un clic* de gestopte of mislukte beheerde services en stelt **Starten** of **Herstarten** voor, met bevestiging. Ze vraagt de permissie `services.manage` en gebruikt de bestaande route `POST /api/services/{unit}/action`.

---

## Hardware

Het tabblad **Hardware** (pagina `/hardware`, route `GET /api/hardware`, permissie `system.view`) toont de onderdelen van de server:

- **Processor** : model, fysieke kernen, threads, frequentie, cache, architectuur, temperatuur ;
- **Geheugen** : totaal, gebruikt, beschikbaar, swap ;
- **Moederbord en BIOS** : machine, bord, BIOS-versie en -datum, systeem, kernel, hostnaam ;
- **Schijven** : model, grootte, SSD of HDD ;
- **Grafische kaarten** : `lspci` en `nvidia-smi` ;
- **Netwerkkaarten** : naam, MAC-adres, status.

Het lezen is **alleen-lezen** en zonder bijzondere rechten: `/proc`, `/sys/class/dmi/id`, daarna `lsblk`, `lspci` en `nvidia-smi` als ze geïnstalleerd zijn. Wat ontbreekt, verschijnt als « — ».

---

## Lokale ontwikkeling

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

De GitHub Actions-CI (`.github/workflows/ci.yml`) voert deze controles uit bij elke push op `main` en bij elke pull request: frontend (types + build), Python-backend (pytest), broker, muziekmotor en Rust-backend (`cargo check` + `cargo test` op Ubuntu). Er is geen geheim nodig.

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

De tests gebruiken gesimuleerde adapters voor systemd en DNF, en **echte** RCON- / TCP- / HTTP-servers, echte PTY's en echte archieven.

---

## Beveiliging

> Volledig model: [docs/SECURITY.md](docs/SECURITY.md)

- **Wachtwoorden** : Argon2id, complexiteitsbeleid, tijdelijke blokkering na 5 fouten.
- **Sessies** : 256-bits tokens gehasht in SQLite, cookie `nova_session` HttpOnly / Secure / SameSite=Strict, intrekking.
- **CSRF** : token per sessie dat bij elke wijziging in `X-CSRF-Token` moet terugkomen.
- **Rollen** : `viewer` (lezen), `operator` (acties), `admin` (gebruikers, audit, instellingen). Controle aan de serverkant op elke route.
- **Gecontroleerde root** : 5 helpers, allowlist van de systemd-units, gevalideerde argumenten, geen `NOPASSWD: ALL`.
- **Geheimen** : `.env` en tokens nooit geleverd of in klare tekst bewaard, `rcon.password` verborgen, `/etc/nova/nova.env` in `0640 root:nova`.
- **Netwerk** : HTTPS standaard, strikte CSP, HSTS wanneer TLS actief is, geen externe bron geladen door de interface.
- **NOVA AI Studio** : permissies `ai.view` en `ai.use`, nooit root, terminal zonder shell, geïsoleerde venv per project, omgeving vrij van elk `NOVA_*`-geheim.

---

## Documentatie

| Document | Inhoud |
| --- | --- |
| [docs/INSTALL_FEDORA.md](docs/INSTALL_FEDORA.md) | Installatie, TLS / Tailscale, firewalld, SELinux, service, probleemoplossing |
| [docs/WINDOWS.md](docs/WINDOWS.md) | `.exe`-installatieprogramma, SSH- of directe verbinding, automatische updates |
| [docs/AI_STUDIO.md](docs/AI_STUDIO.md) | Volledige gids van NOVA AI Studio |
| [docs/MUSIQUE.md](docs/MUSIQUE.md) | Muziekmodule: motor, service, API, probleemoplossing |
| [docs/LOCAL-AI.md](docs/LOCAL-AI.md) | Lokale AI Ollama |
| [docs/SECURITY.md](docs/SECURITY.md) | Dreigingsmodel, permissies, helpers, geheimen |
| [docs/NEON-DESIGN.md](docs/NEON-DESIGN.md) | NEON-thema, palet en componenten |
| [docs/AUTH-FEDORA.md](docs/AUTH-FEDORA.md) | Root-broker en PAM |
| [docs/AGENT.md](docs/AGENT.md) | Agent en opdrachtenpalet |

---

## Licentie

[MIT](LICENSE) — Benjamin Cailliez. Persoonlijk en professioneel gebruik.
