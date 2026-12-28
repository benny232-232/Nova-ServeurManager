# NOVA Server Manager

> [Français](README.md) · [English](README.en.md) · [Español](README.es.md) · **Deutsch** · [Italiano](README.it.md) · [Português](README.pt.md) · [Nederlands](README.nl.md) · [Polski](README.pl.md) · [Türkçe](README.tr.md) · [Русский](README.ru.md) · [Українська](README.uk.md) · [日本語](README.ja.md) · [中文](README.zh.md)

**Das komplette Dashboard, um einen Fedora-Server im Browser oder unter Windows zu verwalten.**

systemd-Dienste, echtes Terminal, Minecraft-Konsole, Discord-Bot, Playit-Tunnel, Dateien, Netzwerk, Updates, Backups, lokale KI: alles in einer einzigen, modernen und sicheren Oberfläche.

[![MIT-Lizenz](https://img.shields.io/badge/licence-MIT-blue.svg)](LICENSE)
[![Version 1.1.0 NEON](https://img.shields.io/badge/version-1.1.0%20NEON-7c5cff.svg)](CHANGELOG.md)
[![Backend Rust](https://img.shields.io/badge/backend-Rust%20%2B%20Axum-orange.svg)](rust/)
[![Frontend React](https://img.shields.io/badge/frontend-React%20%2B%20TypeScript-61dafb.svg)](frontend/)
[![Windows Electron](https://img.shields.io/badge/windows-Electron%20%2B%20NSIS-2b2e3a.svg)](desktop/)

---

## Warum NOVA?

- **Ein einziges Werkzeug** statt zehn SSH-Fenster, YAML-Dateien und Systembefehle.
- **Keine Attrappen**: jede Schaltfläche ruft eine echte API des Backends auf.
- **Standardmäßig sicher**: HTTPS, Argon2id, CSRF, Rollen, Audit-Log, begrenzte Root-Helfer.
- **Für Fedora Server gedacht**: die Oberfläche wird vom Server ausgeliefert und ist per HTTPS im lokalen Netz oder über Tailscale erreichbar.
- **Auch für Windows und Linux**: eine Electron-App mit SSH-Verbindung und verschlüsseltem Tunnel, ohne einen Port zu öffnen.

---

## Inhalt

- [Funktionen](#funktionen)
- [Architektur](#architektur)
- [Installation von GitHub](#installation-von-github)
- [Installation auf Fedora Server](#installation-auf-fedora-server)
- [Windows-Anwendung](#windows-anwendung)
- [Linux-Anwendung](#linux-anwendung)
- [Musik](#musik)
- [NOVA AI Studio (in Arbeit)](#nova-ai-studio-in-arbeit)
- [KI-Hilfe](#ki-hilfe)
- [Wartungsmodus](#wartungsmodus)
- [Öffentlicher Status, Journal und Reparatur](#öffentlicher-status-journal-und-reparatur)
- [Hardware](#hardware)
- [Lokale Entwicklung](#lokale-entwicklung)
- [Tests](#tests)
- [Sicherheit](#sicherheit)
- [Dokumentation](#dokumentation)
- [Lizenz](#lizenz)

---

## Funktionen

| Bereich | Was NOVA macht |
| --- | --- |
| **Dashboard** | Zustand der verwalteten Dienste, CPU / RAM / Festplatte / Netzwerk in Echtzeit, letzte Aktivität, Warnungen. |
| **systemd-Dienste** | Liste, Suche, Details (PID, Uptime, Speicher, Fragment), Start / Stopp / Neustart **nur für erlaubte Units**, Live-Logs. |
| **Terminal** | Echtes PTY-Terminal (bash, sh, zsh, fish) mit mehreren Tabs, Größenänderung, Verlauf, Vollbild, nur für berechtigte Rollen. |
| **Minecraft** | Serverstatus, echte RCON-Konsole, Schnellbefehle, Bearbeitung von `server.properties`, Dateien, Logs, systemd-Aktionen. |
| **Musik** | Audiobibliothek des Servers, Online-Quellen (YouTube, Spotify, SoundCloud… über `yt-dlp`), dauerhafte Warteschlange, Wiedergabe läuft über einen eigenen Dienst weiter, auch wenn die Oberfläche geschlossen ist, Dateiimport. |
| **Audio** | Liste der Audioausgänge des Servers (ALSA-Karten: Jack, HDMI…) und Auswahl des Ausgangs für die Musik. |
| **Discord** | Bot-Status, Logs, Neustart, Backup / Wiederherstellung, **ohne `.env` oder Tokens zu lesen oder zu kopieren**. |
| **Playit** | Tunnelstatus, öffentliche Adresse, Logs, systemd-Aktionen. |
| **Monitoring** | Echtzeit- und Verlaufsdiagramme, Prozesse, Temperaturen, Netzwerk, Warnschwellen für RAM / Festplatte. |
| **Dateien** | Sicherer Dateibrowser mit mehreren Wurzeln: lesen, bearbeiten, hochladen, herunterladen, umbenennen, kopieren, verschieben, löschen, suchen. |
| **NOVA AI Studio** | **In Arbeit (Alpha)**: Python-Editor, isolierte Projekte, Datasets, neuronale Netze mit NumPy, Training, Modelle, lokaler Assistent. Standardmäßig geschlossen: siehe [NOVA AI Studio](#nova-ai-studio-in-arbeit). |
| **Netzwerk** | Schnittstellen, lauschende Ports, Tailscale, firewalld, Diagnose (ip, route, DNS, ss, nmcli). |
| **NOVA-Diagnose** | Ein Bericht: Gesundheitsnote (0-100), Empfehlungen, Ressourcen, Dienste, Netzwerk und Version. Kopieren oder als Markdown herunterladen. |
| **Updates** | `dnf check-update`, Paketliste, Verlauf, Start der Updates mit Verfolgung. |
| **Backups** | Minecraft-Welt, Konfiguration, Mods, NOVA-Konfiguration, Discord-Bot, ausgewählte Dateien. Wiederherstellung mit starker Bestätigung. |
| **Energie** | Verzögertes oder sofortiges Herunterfahren und Neustarten. Starke Bestätigung: exakter Text + Passwort + Verzögerung. |
| **Benachrichtigungen** | Dauerhaftes Zentrum (SQLite), Echtzeit-Stream, Browser und Windows. |
| **Einstellungen** | Themes Dark, Light, Midnight, `neon` (Standard), benutzerdefiniert; Tab **Sprache** (13 Sprachen: FR, EN, ES, DE, IT, PT, NL, PL, TR, RU, UK, JA, ZH; Menüs, Seitentitel und gemeinsame Schaltflächen überall übersetzt; Seiteninhalte nur auf FR und EN vollständig übersetzt); **Alpha-Modus** (Funktionen in Arbeit); Benutzer, Sitzungen, Audit; Tab **Update**, um NOVA aus dem Git-Repository zu aktualisieren. |

### NEON (Version 1.1.0)

- Theme `neon` als Standard und Variante `neon-light`, Kontrast per Skript geprüft.
- **Root-Broker mit PAM**: Daemon `nova-broker`, Gruppen `nova-admin`, `nova-operator`, `nova-viewer`.
- **Lokale KI Ollama** und Befehlspalette (Ctrl+K).
- Terminal unter der Identität des Linux-Benutzers.

Details: [CHANGELOG.md](CHANGELOG.md), [docs/NEON-DESIGN.md](docs/NEON-DESIGN.md), [docs/AUTH-FEDORA.md](docs/AUTH-FEDORA.md), [docs/LOCAL-AI.md](docs/LOCAL-AI.md).

---

## Architektur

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

- **Ein einziges Backend** liefert die API, die WebSockets, das Terminal und die kompilierte Oberfläche: die Rust-Binärdatei `nova-server` (Axum, Ordner `rust/`). Das Python-FastAPI-Backend (`backend/`) bleibt die Referenz und der Rückfallweg der Installation.
- Der Dienst läuft mit dem Systembenutzer **`nova`**, ohne Root-Shell und ohne Passwort.
- Privilegierte Aktionen laufen über **5 Root-Helfer** mit geprüften Argumenten und einer streng begrenzten `sudoers`-Liste.
- Der Ordner des Discord-Bots ist **niemals** in den Wurzeln des Dateimanagers.

### Verzeichnisstruktur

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

## Installation von GitHub

Zwei Programme installieren NOVA direkt aus den GitHub-Releases, ohne das Repository zu klonen:

| System | Programm | Was es macht |
| --- | --- | --- |
| **Fedora Server** | `installer-nova-github.sh` | Lädt die letzte Release (oder `main`), prüft das Archiv und startet dann `scripts/install.sh`. |
| **Windows** | `installer-nova-github.bat` | Lädt den Installer `NOVA-Server-Manager-Setup-*.exe` der letzten Release und startet ihn. |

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

- **Privates Repository**: exportieren Sie `GITHUB_TOKEN` (Nur-Lese-Token, Bereich „Contents: read“), bevor Sie das Programm starten.
- Linux-Optionen: `--repo owner/depot`, `--ref <tag|branche>`, `--keep`, `-h`. Windows-Optionen: `-Repo`, `-Ref`, `-Check`.
- Die bestehende Konfiguration (/etc/nova) und die Daten (/var/lib/nova) bleiben erhalten.

---

## Installation auf Fedora Server

> Vollständige Anleitung: [docs/INSTALL_FEDORA.md](docs/INSTALL_FEDORA.md)

```bash
# 1. Copier le dossier du projet sur le serveur Fedora, puis :
cd nova

# 2. Prérequis
sudo dnf install -y python3 python3-pip python3-virtualenv openssl sudo policycoreutils acl

# 3. Installation (ouvre le port 8443/tcp dans firewalld)
sudo ./scripts/install.sh --admin-user nova-admin
#   Mode non interactif : NOVA_ADMIN_PASSWORD='...' sudo -E ./scripts/install.sh
```

Am Ende zeigt das Skript die Zugriffsadresse (zum Beispiel `https://192.0.2.10:8443`), das Administratorkonto und die empfohlenen Schritte.

Es schreibt außerdem eine Zusammenfassung zum Ausfüllen: `/etc/nova/nova-installation.txt`. Diese Datei listet die IP-Adresse, den Port, das Admin-Konto, die Ordner (Minecraft, Discord, Musik, Dateien) und alles, was noch von Hand eingetragen werden muss. Wenn die Installation fertig ist, zeigt das Skript „INSTALLATION TERMINÉE SUR FEDORA“ und öffnet diese Datei automatisch (mit `less` in einem Terminal). Sie enthält kein Passwort.

```bash
sudo less /etc/nova/nova-installation.txt
```

- **HTTPS standardmäßig**: selbstsigniertes Zertifikat, automatisch erzeugt. Die Windows-App akzeptiert das Zertifikat des konfigurierten Servers: nichts zu bestätigen.
- **HTTP ohne Zertifikat** (optional): `sudo ./scripts/install.sh --no-tls`. Nur für vertrauenswürdige lokale Netze oder Tailscale.
- **Idempotent**: ein erneutes `install.sh` aktualisiert den Code, ohne `/etc/nova/nova.env`, die verwalteten Units oder die Datenbank zu überschreiben.
- **Anpassung**: `--minecraft-dir`, `--discord-dir`, `--managed-units`, `--file-roots`, `--port`, `--terminal-cwd`, `--terminal-runas`, `--ai-dir`. Siehe `sudo ./scripts/install.sh --help`.

### Aktualisierung und Deinstallation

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

Optionen: `--backup <dossier>`, `--deploy-dir`, `--remove-ollama`, `--yes`. Das Deinstallationsprogramm berührt niemals Minecraft, Discord, Playit oder Tailscale.

Prüfung auf Fedora: `bash scripts/verify-fedora.sh`.

---

## Windows-Anwendung

> Vollständige Anleitung: [docs/WINDOWS.md](docs/WINDOWS.md)

Die Windows-App bettet die NOVA-Oberfläche in ein natives Fenster ein. Zwei Verbindungsmodi:

- **SSH (empfohlen)**: Adresse, Port 22, Benutzer `nova-admin`, Passwort oder privater Schlüssel. Die App prüft den Host-Schlüssel, baut einen lokalen Tunnel zum NOVA-Port und lehnt einen geänderten Schlüssel ab. Kein Port muss geöffnet werden.
- **Direkte HTTPS-/HTTP-Adresse**: Zertifikat des Servers wird automatisch akzeptiert.

```powershell
cd desktop
npm install
npm run dist:win        # génère release\NOVA-Server-Manager-Setup-1.1.1.exe (NSIS x64)
```

Ohne Administratorrechte: Doppelklick auf **`construire-installateur.bat`** im Stammordner. Zum Starten der App: **`installer-nova.bat`** (installiert bei Bedarf Node.js 20 portabel), danach bei weiteren Starts **`lancer-nova.bat`**.

- Erster Start: lokaler Bildschirm **„Verbindung zum Server“** mit den Tabs **SSH-Verbindung** (Adresse `192.0.2.10`, Port `22`, Benutzer `nova-admin`) und **HTTPS-/HTTP-Adresse**. Diese Werte sind Beispiele: ersetzen Sie sie durch die Ihres Servers.
- Automatischer Start mit Windows, Systembenachrichtigungen, Vollbild F11, automatische Updates über `electron-updater` aus den GitHub-Releases des Repositories (Menü **Datei → Nach Updates suchen…**).
- Der Installer ist standardmäßig nicht signiert: SmartScreen kann beim ersten Start eine Warnung zeigen.

---

## Linux-Anwendung

Dieselbe Electron-App wird für Linux gebaut: **AppImage** (eine einzige ausführbare Datei) und Paket **`.deb`**, in x64.

```bash
# Sur le serveur ou le poste Linux (Node.js 20+, dpkg et fakeroot pour le .deb)
sudo dnf install -y nodejs npm dpkg fakeroot    # Fedora
./construire-installateur-linux.sh
```

Ergebnis in `desktop/release/`: `NOVA-Server-Manager-1.1.1-linux-x86_64.AppImage` und `nova-desktop_1.1.1_amd64.deb`, dazu der Ordner `linux-unpacked/`.

```bash
chmod +x desktop/release/NOVA-Server-Manager-*-linux-x86_64.AppImage
./desktop/release/NOVA-Server-Manager-*-linux-x86_64.AppImage
# ou
sudo dpkg -i desktop/release/nova-desktop_*_amd64.deb
```

- Der Linux-Build **muss** unter Linux erfolgen: die Werkzeuge für AppImage und `dpkg` gibt es unter Windows nicht. Unter Windows ist nur der Installer `.exe` möglich.
- Die App verbindet sich auf dieselbe Weise mit dem Server: SSH (verschlüsselter Tunnel) oder HTTPS-/HTTP-Adresse.
- Ohne Desktop-App bleibt die Oberfläche im Browser erreichbar: das ist der Standardzugang des Servers, siehe [Installation](#installation-auf-fedora-server).

---

## Musik

Der Tab **Musik** liest die Audiodateien des Servers **und die Online-Quellen** (YouTube, Spotify, SoundCloud… über `yt-dlp`), mit dauerhafter Warteschlange und Wiedergabe, die weiterläuft, wenn die Oberfläche geschlossen ist. Vollständige Anleitung: [docs/MUSIQUE.md](docs/MUSIQUE.md).

```bash
sudo ./scripts/install.sh --music-dir /srv/musique   # défaut : /home/nova-admin/Musique
```

- **Eigenständige Engine** `nova-music.service` (Python + FFmpeg): sie hört **nur auf 127.0.0.1:8787**, geteiltes Token `NOVA_MUSIC_ENGINE_TOKEN`.
- **Online-Quellen**: fügen Sie einen Link oder den Titel eines Liedes im Abschnitt für Online-Musik ein. `yt-dlp` löst den Stream auf; Spotify liefert Titel und Cover, dann wird das passende Audio auf YouTube gefunden (DRM). Playlists sind auf 25 Titel begrenzt. Titel werden in `/var/lib/nova/music/online.json` gespeichert.
- **Backend**: leitet `/api/music/*` nach Authentifizierung, CSRF und Berechtigungen weiter. `music.view` liest, `music.manage` handelt (Warteschlange, Wiedergabe, Import, Online-Quellen).
- **Audioausgang**: Soundkarte des Servers, falls vorhanden, sonst Dekodierung auf einen Null-Ausgang (Status und Fortschritt bleiben echt). Der Tab **Audio** listet die erkannten Ausgänge (`/proc/asound/pcm`) und erlaubt die Auswahl des Ausgangs für die Musik; die Auswahl wird gespeichert und ohne Neustart des Dienstes angewendet.
- **Installation**: `install.sh` fügt ffmpeg/ffprobe und `yt-dlp` hinzu, setzt die ACL des Musikordners und aktiviert den Dienst. Ohne `yt-dlp` bleibt die lokale Wiedergabe verfügbar und die Online-Quellen werden deaktiviert. `uninstall.sh` löscht niemals Ihre Audiodateien.

---

## NOVA AI Studio (in Arbeit)

Ein KI-Modul im Hauptmenü, **noch in Arbeit**. Es ist **standardmäßig geschlossen** und heißt „KI in Arbeit“.

**So sehen Sie es:** Einstellungen → Oberfläche → **Alpha-Modus**. Der Alpha-Modus zeigt unfertige Funktionen vor allen anderen.

> **Achtung:** Die Alpha-Version kann noch Fehler haben. Verwenden Sie sie nicht in der Produktion. Ein Banner erinnert auf den KI-Seiten daran.

Wenn der Alpha-Modus aktiv ist:

- **Python-Editor** Monaco, isolierte Projekte, kontrolliertes Python-Terminal (ohne Shell, venv pro Projekt, CPU- / RAM-Grenzen).
- **Datasets**: Import CSV / JSON / TXT, Bearbeitung, Aufteilung.
- **Neuronale Netze** mehrschichtig mit NumPy: Klassifikation, Regression, Training im Hintergrund (Pause / Fortsetzen / Stopp), SVG-Visualisierung.
- **Modelle**: Bewertung, Vergleich, Export.
- **Lokaler Assistent** deterministisch: schlägt vor, wendet nie automatisch an.
- **Fehlerisolierung**: ein Fehler in einem Panel oder einer Seite zeigt eine lokale Meldung. Menü und der Rest von NOVA bleiben nutzbar (kein weißer Bildschirm mehr).

- **Lokale KI Ollama**: siehe [docs/LOCAL-AI.md](docs/LOCAL-AI.md).

Im Rust-Backend ist die Engine für neuronale Netze in nativem Rust geschrieben. `python3` dient zum Ausführen der Projektskripte. Vollständige Anleitung: [docs/AI_STUDIO.md](docs/AI_STUDIO.md).

Serverseitig wird das Modul weiterhin von `NOVA_AI_ENABLED` gesteuert (standardmäßig aktiv in `.env.example`). Der Alpha-Modus ist eine Anzeigeeinstellung pro Benutzer.

Es wird kein Projekt automatisch erstellt: das Studio startet ohne Projekt, und Sie erstellen Ihr eigenes. Für das alte Verhalten setzen Sie `NOVA_AI_SEED_DEFAULT_PROJECT=true`.

---

## KI-Hilfe

NOVA bietet eine Schaltfläche **Hilfe** (unten links). Die KI lebt nicht in NOVA und fügt der App kein Modell hinzu: sie läuft in einem getrennten Dienst, **https://github.com/benny232-232/nova-help-ai**.

- **Agentenschwarm**: ein Router wählt den nützlichen Agenten (`services`, `network`, `ai`, `files`, `diagnostic`, `general`), dann sucht jeder Agent im Leitfaden `knowledge/`.
- **Ohne lokales Modell**: der Dienst kann mit GitHub Models schreiben (`GITHUB_TOKEN` auf Dienstseite). Ohne Token gibt er die Passagen des Leitfadens zurück.
- **Auf NOVA-Seite**: die Oberfläche ruft `POST /api/help/ask`; das Backend (Python und Rust) leitet an `POST /v1/chat` des Dienstes weiter. Erforderliche Berechtigung: `system.view`.

Konfiguration auf dem Server, in `/etc/nova/nova.env`:

```bash
NOVA_HELP_AI_URL=http://127.0.0.1:8090
NOVA_HELP_AI_KEY=une-cle-longue-et-aleatoire   # même valeur que NOVA_HELP_API_KEY du service
# NOVA_HELP_AI_TIMEOUT_SECONDS=30
```

Ohne `NOVA_HELP_AI_URL` antwortet die Route mit `503` und die Schaltfläche zeigt „Hilfe nicht verfügbar“.

---

## Wartungsmodus

Ein globaler Schalter in der Karte **Wartungsmodus** der Seite **Diagnose** (Berechtigung `settings.manage`, also Administrator):

- ein **Banner** erscheint oben auf allen Seiten für alle Benutzer, mit Nachricht und geplantem Ende;
- die automatischen **Warnungen** zu Diensten und Ressourcen sind **pausiert** (Zustände werden weiter verfolgt, ohne Benachrichtigung);
- die **Diagnose** fügt eine Empfehlung hinzu, die an die Wartung erinnert.

Das **automatische Ende** (30 Min., 1 Std., 2 Std. oder keines) verhindert, dass man vergisst, den Modus zu beenden.

Der Zustand wird in `$NOVA_DATA_DIR/maintenance.json` gespeichert, damit beide Backends (Python und Rust) dasselbe lesen. Routen: `GET /api/maintenance` (`system.view`) und `POST /api/maintenance` (`settings.manage`).

---

## Öffentlicher Status, Journal und Reparatur

- **Öffentlicher Status**: die Seite `/statut` öffnet sich **ohne Anmeldung** und zeigt den aktiven Zustand der verwalteten Dienste, die Version und eine eventuelle Wartung. Sie liest `GET /api/public/status`, das weder Pfad noch IP noch Konto preisgibt. **Standardmäßig deaktiviert**: setzen Sie `NOVA_PUBLIC_STATUS=true` in `/etc/nova/nova.env` und starten Sie `nova.service` neu. Ohne diese Variable antwortet die Route mit `404` und die Seite zeigt „öffentlicher Status deaktiviert“.
- **Journal**: die Seite `/journal` gruppiert die letzten Ereignisse pro Tag (heute, gestern, älter). Sie nutzt die bereits gespeicherten Benachrichtigungen.
- **Diagnose mit einem Klick**: auf der Seite **Diagnose** listet die Karte *Diagnose mit einem Klick* gestoppte oder fehlgeschlagene verwaltete Dienste und bietet **Starten** oder **Neustarten**, mit Bestätigung. Sie verlangt die Berechtigung `services.manage` und nutzt die bestehende Route `POST /api/services/{unit}/action`.

---

## Hardware

Der Tab **Hardware** (Seite `/hardware`, Route `GET /api/hardware`, Berechtigung `system.view`) zeigt die Komponenten des Servers:

- **Prozessor**: Modell, physische Kerne, Threads, Frequenz, Cache, Architektur, Temperatur;
- **Speicher**: gesamt, belegt, verfügbar, Swap;
- **Mainboard und BIOS**: Rechner, Board, BIOS-Version und -Datum, System, Kernel, Hostname;
- **Laufwerke**: Modell, Größe, SSD oder HDD;
- **Grafikkarten**: `lspci` und `nvidia-smi`;
- **Netzwerkkarten**: Name, MAC-Adresse, Status.

Das Lesen ist **schreibgeschützt** und ohne besondere Rechte: `/proc`, `/sys/class/dmi/id`, dann `lsblk`, `lspci` und `nvidia-smi`, falls installiert. Fehlendes wird als „—“ angezeigt.

---

## Lokale Entwicklung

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

Konten:

```bash
cd rust && NOVA_ADMIN_PASSWORD='...' ./target/release/nova-server create-admin --username admin
./target/release/nova-server list-users
```

---

## Tests

Die CI von GitHub Actions (`.github/workflows/ci.yml`) führt diese Prüfungen bei jedem Push auf `main` und bei jedem Pull Request aus: Frontend (Typen + Build), Python-Backend (pytest), Broker, Musik-Engine und Rust-Backend (`cargo check` + `cargo test` unter Ubuntu). Keine Secrets nötig.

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

Die Tests nutzen simulierte Adapter für systemd und DNF sowie **echte** RCON- / TCP- / HTTP-Server, echte PTYs und echte Archive.

---

## Sicherheit

> Vollständiges Modell: [docs/SECURITY.md](docs/SECURITY.md)

- **Passwörter**: Argon2id, Komplexitätsrichtlinie, temporäre Sperre nach 5 Fehlversuchen.
- **Sitzungen**: 256-Bit-Token, in SQLite gehasht, Cookie `nova_session` HttpOnly / Secure / SameSite=Strict, Widerruf.
- **CSRF**: Token pro Sitzung, das bei jeder Änderung in `X-CSRF-Token` zurückgesendet wird.
- **Rollen**: `viewer` (lesen), `operator` (Aktionen), `admin` (Benutzer, Audit, Einstellungen). Serverseitige Prüfung auf jeder Route.
- **Kontrolliertes Root**: 5 Helfer, Allowlist der systemd-Units, geprüfte Argumente, kein `NOPASSWD: ALL`.
- **Secrets**: `.env` und Tokens werden nie ausgeliefert oder im Klartext gespeichert, `rcon.password` maskiert, `/etc/nova/nova.env` mit `0640 root:nova`.
- **Netzwerk**: HTTPS standardmäßig, strikte CSP, HSTS bei aktivem TLS, keine externen Ressourcen von der Oberfläche geladen.
- **NOVA AI Studio**: Berechtigungen `ai.view` und `ai.use`, niemals Root, Terminal ohne Shell, venv pro Projekt isoliert, Umgebung von jedem `NOVA_*`-Secret bereinigt.

---

## Dokumentation

| Dokument | Inhalt |
| --- | --- |
| [docs/INSTALL_FEDORA.md](docs/INSTALL_FEDORA.md) | Installation, TLS / Tailscale, firewalld, SELinux, Dienst, Fehlerbehebung |
| [docs/WINDOWS.md](docs/WINDOWS.md) | Installer `.exe`, SSH- oder direkte Verbindung, automatische Updates |
| [docs/AI_STUDIO.md](docs/AI_STUDIO.md) | Vollständige Anleitung von NOVA AI Studio |
| [docs/MUSIQUE.md](docs/MUSIQUE.md) | Modul Musik: Engine, Dienst, API, Fehlerbehebung |
| [docs/LOCAL-AI.md](docs/LOCAL-AI.md) | Lokale KI Ollama |
| [docs/SECURITY.md](docs/SECURITY.md) | Bedrohungsmodell, Berechtigungen, Helfer, Secrets |
| [docs/NEON-DESIGN.md](docs/NEON-DESIGN.md) | Theme NEON, Palette und Komponenten |
| [docs/AUTH-FEDORA.md](docs/AUTH-FEDORA.md) | Root-Broker und PAM |
| [docs/AGENT.md](docs/AGENT.md) | Agent und Befehlspalette |

---

## Lizenz

[MIT](LICENSE) — Benjamin Cailliez. Persönliche und berufliche Nutzung.
