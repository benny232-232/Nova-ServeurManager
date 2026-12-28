# NOVA Server Manager

> [Français](README.md) · [English](README.en.md) · [Español](README.es.md) · [Deutsch](README.de.md) · [Italiano](README.it.md) · [Português](README.pt.md) · [Nederlands](README.nl.md) · **Polski** · [Türkçe](README.tr.md) · [Русский](README.ru.md) · [Українська](README.uk.md) · [日本語](README.ja.md) · [中文](README.zh.md)

**Kompletny panel do zarządzania serwerem Fedora z przeglądarki lub z Windows.**

Usługi systemd, prawdziwy terminal, konsola Minecraft, bot Discord, tunel Playit, pliki, sieć, aktualizacje, kopie zapasowe, lokalna AI: wszystko zebrane w jednym, nowoczesnym i bezpiecznym interfejsie.

[![Licencja MIT](https://img.shields.io/badge/licence-MIT-blue.svg)](LICENSE)
[![Wersja 1.1.0 NEON](https://img.shields.io/badge/version-1.1.0%20NEON-7c5cff.svg)](CHANGELOG.md)
[![Backend Rust](https://img.shields.io/badge/backend-Rust%20%2B%20Axum-orange.svg)](rust/)
[![Frontend React](https://img.shields.io/badge/frontend-React%20%2B%20TypeScript-61dafb.svg)](frontend/)
[![Windows Electron](https://img.shields.io/badge/windows-Electron%20%2B%20NSIS-2b2e3a.svg)](desktop/)

---

## Dlaczego NOVA?

- **Jedno narzędzie** zamiast dziesięciu okien SSH, plików YAML i poleceń systemowych.
- **Zero makiet**: każdy przycisk wywołuje prawdziwe API backendu.
- **Bezpieczny domyślnie**: HTTPS, Argon2id, CSRF, role, dziennik audytu, ograniczone helpery root.
- **Stworzony dla Fedora Server**: interfejs jest serwowany przez serwer i dostępny przez HTTPS z sieci lokalnej lub Tailscale.
- **Także na Windows i Linux**: aplikacja Electron z połączeniem SSH i szyfrowanym tunelem, bez otwierania żadnego portu.

---

## Spis treści

- [Funkcje](#funkcje)
- [Architektura](#architektura)
- [Instalacja z GitHuba](#instalacja-z-githuba)
- [Instalacja na Fedora Server](#instalacja-na-fedora-server)
- [Aplikacja Windows](#aplikacja-windows)
- [Aplikacja Linux](#aplikacja-linux)
- [Muzyka](#muzyka)
- [NOVA AI Studio (w budowie)](#nova-ai-studio-w-budowie)
- [Pomoc AI](#pomoc-ai)
- [Tryb konserwacji](#tryb-konserwacji)
- [Publiczny status, dziennik i naprawa](#publiczny-status-dziennik-i-naprawa)
- [Sprzęt](#sprzęt)
- [Rozwój lokalny](#rozwój-lokalny)
- [Testy](#testy)
- [Bezpieczeństwo](#bezpieczeństwo)
- [Dokumentacja](#dokumentacja)
- [Licencja](#licencja)

---

## Funkcje

| Obszar | Co robi NOVA |
| --- | --- |
| **Panel** | Stan zarządzanych usług, CPU / RAM / dysk / sieć w czasie rzeczywistym, ostatnia aktywność, alerty. |
| **Usługi systemd** | Lista, wyszukiwanie, szczegóły (PID, uptime, pamięć, fragment), uruchamianie / zatrzymywanie / restart **tylko dla dozwolonych jednostek**, logi na żywo. |
| **Terminal** | Prawdziwy terminal PTY (bash, sh, zsh, fish) z wieloma kartami, zmianą rozmiaru, historią, pełnym ekranem, dla uprawnionych ról. |
| **Minecraft** | Stan serwera, prawdziwa konsola RCON, szybkie polecenia, edycja `server.properties`, pliki, logi, akcje systemd. |
| **Muzyka** | Biblioteka audio serwera, źródła online (YouTube, Spotify, SoundCloud… przez `yt-dlp`), trwała kolejka, ciągłe odtwarzanie przez osobną usługę nawet po zamknięciu interfejsu, import plików. |
| **Audio** | Lista wyjść audio serwera (karty dźwiękowe ALSA: jack, HDMI…) i wybór wyjścia używanego przez muzykę. |
| **Discord** | Stan bota, logi, restart, kopia zapasowa / przywracanie **bez czytania i kopiowania `.env` ani tokenów**. |
| **Playit** | Stan tunelu, publiczny adres, logi, akcje systemd. |
| **Monitoring** | Wykresy czasu rzeczywistego i historyczne, procesy, temperatury, sieć, progi alertów RAM / dysk. |
| **Pliki** | Bezpieczna przeglądarka wielu katalogów głównych: odczyt, edycja, wysyłanie, pobieranie, zmiana nazwy, kopiowanie, przenoszenie, usuwanie, wyszukiwanie. |
| **NOVA AI Studio** | **W budowie (alfa)**: edytor Python, izolowane projekty, zbiory danych, sieci neuronowe NumPy, trening, modele, lokalny asystent. Domyślnie zamknięty: zobacz [NOVA AI Studio](#nova-ai-studio-w-budowie). |
| **Sieć** | Interfejsy, nasłuchujące porty, Tailscale, firewalld, diagnostyka (ip, route, DNS, ss, nmcli). |
| **Diagnostyka NOVA** | Jeden raport: ocena stanu (0-100), zalecenia, zasoby, usługi, sieć i wersja. Kopiowanie lub pobieranie w Markdown. |
| **Aktualizacje** | `dnf check-update`, lista pakietów, historia, uruchamianie aktualizacji ze śledzeniem. |
| **Kopie zapasowe** | Świat Minecraft, konfiguracja, mody, konfiguracja NOVA, bot Discord, wybrane pliki. Przywracanie z mocnym potwierdzeniem. |
| **Zasilanie** | Opóźnione lub natychmiastowe wyłączenie i restart. Mocne potwierdzenie: dokładny tekst + hasło + opóźnienie. |
| **Powiadomienia** | Trwałe centrum (SQLite), strumień czasu rzeczywistego, przeglądarka i Windows. |
| **Ustawienia** | Motywy Dark, Light, Midnight, `neon` (domyślny), własny; karta **Język** (13 języków: FR, EN, ES, DE, IT, PT, NL, PL, TR, RU, UK, JA, ZH; menu, tytuły stron i wspólne przyciski przetłumaczone wszędzie; treść stron w pełni przetłumaczona tylko na FR i EN) ; **tryb alfa** (funkcje w budowie) ; użytkownicy, sesje, audyt ; karta **Aktualizacja** do aktualizacji NOVA z repozytorium git. |

### NEON (wersja 1.1.0)

- Motyw `neon` domyślny i wariant `neon-light`, kontrast sprawdzany skryptem.
- **Broker root z PAM**: demon `nova-broker`, grupy `nova-admin`, `nova-operator`, `nova-viewer`.
- **Lokalna AI Ollama** i paleta poleceń (Ctrl+K).
- Terminal pod tożsamością użytkownika Linux.

Szczegóły: [CHANGELOG.md](CHANGELOG.md), [docs/NEON-DESIGN.md](docs/NEON-DESIGN.md), [docs/AUTH-FEDORA.md](docs/AUTH-FEDORA.md), [docs/LOCAL-AI.md](docs/LOCAL-AI.md).

---

## Architektura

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

- **Jeden backend** obsługuje API, WebSockety, terminal i skompilowany interfejs: plik wykonywalny Rust `nova-server` (Axum, katalog `rust/`). Backend Python FastAPI (`backend/`) pozostaje referencją i rozwiązaniem zapasowym instalacji.
- Usługa działa jako systemowy użytkownik **`nova`**, bez powłoki root i bez hasła.
- Akcje uprzywilejowane przechodzą przez **5 helperów root** z walidowanymi argumentami i ściśle ograniczoną listą `sudoers`.
- Katalog bota Discord **nigdy** nie znajduje się w katalogach głównych menedżera plików.

### Struktura katalogów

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

## Instalacja z GitHuba

Dwa programy instalują NOVA bezpośrednio z wydań GitHub, bez klonowania repozytorium:

| System | Program | Co robi |
| --- | --- | --- |
| **Fedora Server** | `installer-nova-github.sh` | Pobiera najnowsze wydanie (lub `main`), sprawdza archiwum, a następnie uruchamia `scripts/install.sh`. |
| **Windows** | `installer-nova-github.bat` | Pobiera instalator `NOVA-Server-Manager-Setup-*.exe` z najnowszego wydania i uruchamia go. |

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

- **Prywatne repozytorium**: wyeksportuj `GITHUB_TOKEN` (token tylko do odczytu, zakres „Contents: read”) przed uruchomieniem programu.
- Opcje Linux: `--repo owner/depot`, `--ref <tag|branche>`, `--keep`, `-h`. Opcje Windows: `-Repo`, `-Ref`, `-Check`.
- Istniejąca konfiguracja (/etc/nova) i dane (/var/lib/nova) są zachowywane.

---

## Instalacja na Fedora Server

> Pełny przewodnik: [docs/INSTALL_FEDORA.md](docs/INSTALL_FEDORA.md)

```bash
# 1. Copier le dossier du projet sur le serveur Fedora, puis :
cd nova

# 2. Prérequis
sudo dnf install -y python3 python3-pip python3-virtualenv openssl sudo policycoreutils acl

# 3. Installation (ouvre le port 8443/tcp dans firewalld)
sudo ./scripts/install.sh --admin-user nova-admin
#   Mode non interactif : NOVA_ADMIN_PASSWORD='...' sudo -E ./scripts/install.sh
```

Na końcu skrypt wyświetla adres dostępu (na przykład `https://192.0.2.10:8443`), konto administratora i zalecane kroki.

Zapisuje też podsumowanie do uzupełnienia: `/etc/nova/nova-installation.txt`. Ten plik zawiera adres IP, port, konto administratora, katalogi (Minecraft, Discord, muzyka, pliki) i wszystko, co trzeba uzupełnić ręcznie. Po zakończeniu instalacji skrypt wyświetla „INSTALLATION TERMINÉE SUR FEDORA”, a następnie otwiera ten plik automatycznie (za pomocą `less` w terminalu). Nie zawiera żadnego hasła.

```bash
sudo less /etc/nova/nova-installation.txt
```

- **HTTPS domyślnie**: certyfikat z podpisem własnym generowany automatycznie. Aplikacja Windows akceptuje certyfikat skonfigurowanego serwera: nic nie trzeba zatwierdzać.
- **HTTP bez certyfikatu** (opcjonalnie): `sudo ./scripts/install.sh --no-tls`. Tylko dla zaufanej sieci lokalnej lub Tailscale.
- **Idempotentny**: ponowne uruchomienie `install.sh` aktualizuje kod bez nadpisywania `/etc/nova/nova.env`, zarządzanych jednostek ani bazy.
- **Personalizacja**: `--minecraft-dir`, `--discord-dir`, `--managed-units`, `--file-roots`, `--port`, `--terminal-cwd`, `--terminal-runas`, `--ai-dir`. Zobacz `sudo ./scripts/install.sh --help`.

### Aktualizacja i dezinstalacja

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

Opcje: `--backup <katalog>`, `--deploy-dir`, `--remove-ollama`, `--yes`. Deinstalator nigdy nie dotyka Minecraft, Discord, Playit ani Tailscale.

Weryfikacja na Fedora: `bash scripts/verify-fedora.sh`.

---

## Aplikacja Windows

> Pełny przewodnik: [docs/WINDOWS.md](docs/WINDOWS.md)

Aplikacja Windows osadza interfejs NOVA w natywnym oknie. Dwa tryby połączenia:

- **SSH (zalecany)**: adres, port 22, użytkownik `nova-admin`, hasło lub klucz prywatny. Aplikacja sprawdza klucz hosta, tworzy lokalny tunel do portu NOVA i odrzuca zmieniony klucz. Żadnego portu do otwarcia.
- **Bezpośredni adres HTTPS / HTTP**: certyfikat serwera akceptowany automatycznie.

```powershell
cd desktop
npm install
npm run dist:win        # génère release\NOVA-Server-Manager-Setup-1.1.1.exe (NSIS x64)
```

Bez uprawnień administratora: kliknij dwukrotnie **`construire-installateur.bat`** w katalogu głównym. Aby uruchomić aplikację: **`installer-nova.bat`** (instaluje przenośny Node.js 20, jeśli trzeba), potem **`lancer-nova.bat`** przy kolejnych uruchomieniach.

- Pierwsze uruchomienie: lokalny ekran **„Połączenie z serwerem”** z kartami **Połączenie SSH** (adres `192.0.2.10`, port `22`, użytkownik `nova-admin`) i **Adres HTTPS / HTTP**. Te wartości są przykładami: zastąp je wartościami swojego serwera.
- Automatyczne uruchamianie z Windows, powiadomienia systemowe, pełny ekran F11, automatyczne aktualizacje przez `electron-updater` z wydań GitHub repozytorium (menu **Plik → Sprawdź aktualizacje…**).
- Instalator nie jest domyślnie podpisany: SmartScreen może pokazać ostrzeżenie przy pierwszym uruchomieniu.

---

## Aplikacja Linux

Ta sama aplikacja Electron buduje się dla Linuksa: **AppImage** (jeden plik wykonywalny) i pakiet **`.deb`**, w x64.

```bash
# Sur le serveur ou le poste Linux (Node.js 20+, dpkg et fakeroot pour le .deb)
sudo dnf install -y nodejs npm dpkg fakeroot    # Fedora
./construire-installateur-linux.sh
```

Wynik w `desktop/release/`: `NOVA-Server-Manager-1.1.1-linux-x86_64.AppImage` i `nova-desktop_1.1.1_amd64.deb`, plus katalog `linux-unpacked/`.

```bash
chmod +x desktop/release/NOVA-Server-Manager-*-linux-x86_64.AppImage
./desktop/release/NOVA-Server-Manager-*-linux-x86_64.AppImage
# ou
sudo dpkg -i desktop/release/nova-desktop_*_amd64.deb
```

- Budowanie Linuksa **musi** odbywać się na Linuksie: narzędzia AppImage i `dpkg` nie istnieją na Windows. Na Windows możliwy jest tylko instalator `.exe`.
- Aplikacja łączy się z serwerem w ten sam sposób: SSH (szyfrowany tunel) lub adres HTTPS / HTTP.
- Bez aplikacji desktopowej interfejs pozostaje dostępny w przeglądarce: to domyślny tryb dostępu serwera, zobacz [Instalacja](#instalacja-na-fedora-server).

---

## Muzyka

Karta **Muzyka** czyta pliki audio serwera **i źródła online** (YouTube, Spotify, SoundCloud… przez `yt-dlp`), z trwałą kolejką i odtwarzaniem, które trwa po zamknięciu interfejsu. Pełny przewodnik: [docs/MUSIQUE.md](docs/MUSIQUE.md).

```bash
sudo ./scripts/install.sh --music-dir /srv/musique   # défaut : /home/nova-admin/Musique
```

- **Samodzielny silnik** `nova-music.service` (Python + FFmpeg): nasłuchuje tylko **127.0.0.1:8787**, wspólny token `NOVA_MUSIC_ENGINE_TOKEN`.
- **Źródła online**: wklej link lub nazwę utworu w sekcji „Muzyka online”. `yt-dlp` rozwiązuje strumień; Spotify podaje tytuł i okładkę, potem odpowiednie audio jest znajdowane na YouTube (DRM). Playlisty ograniczone do 25 utworów. Utwory zapamiętane w `/var/lib/nova/music/online.json`.
- **Backend**: przekazuje `/api/music/*` po uwierzytelnieniu, CSRF i sprawdzeniu uprawnień. `music.view` czyta, `music.manage` działa (kolejka, odtwarzanie, import, źródła online).
- **Wyjście audio**: karta dźwiękowa serwera, jeśli istnieje, inaczej dekodowanie do wyjścia null (stan i postęp pozostają prawdziwe). Karta **Audio** listuje wykryte wyjścia (`/proc/asound/pcm`) i pozwala wybrać to, które gra muzykę; wybór jest zapamiętywany i stosowany bez restartu usługi.
- **Instalacja**: `install.sh` dodaje ffmpeg/ffprobe i `yt-dlp`, ACL katalogu muzyki i włącza usługę. Bez `yt-dlp` odtwarzanie lokalne pozostaje dostępne, a źródła online są wyłączone. `uninstall.sh` nigdy nie usuwa twoich plików audio.

---

## NOVA AI Studio (w budowie)

Moduł AI zintegrowany z menu głównym, **nadal w budowie**. Jest **domyślnie zamknięty** i nazywa się „IA w budowie”.

**Aby go zobaczyć:** Ustawienia → Interfejs → **Tryb alfa**. Tryb alfa pokazuje niedokończone funkcje przed wszystkimi.

> **Uwaga:** wersja alfa może mieć jeszcze błędy. Nie używaj jej w produkcji. Przypomina o tym baner na stronach AI.

Gdy tryb alfa jest aktywny:

- **Edytor Python** Monaco, izolowane projekty, kontrolowany terminal Python (bez powłoki, venv na projekt, limity CPU / RAM).
- **Zbiory danych**: import CSV / JSON / TXT, edycja, dzielenie.
- **Sieci neuronowe** wielowarstwowe NumPy: klasyfikacja, regresja, trening w tle (pauza / wznowienie / stop), wizualizacja SVG.
- **Modele**: ocena, porównanie, eksport.
- **Lokalny asystent** deterministyczny: sugeruje, nigdy nie stosuje automatycznie.
- **Izolacja awarii**: błąd w panelu lub na stronie pokazuje lokalny komunikat. Menu i reszta NOVA pozostają użyteczne (koniec białego ekranu).
- **Lokalna AI Ollama**: zobacz [docs/LOCAL-AI.md](docs/LOCAL-AI.md).

W backendzie Rust silnik neuronów jest napisany natywnie w Rust. `python3` służy do uruchamiania skryptów projektów. Pełny przewodnik: [docs/AI_STUDIO.md](docs/AI_STUDIO.md).

Po stronie serwera moduł jest sterowany przez `NOVA_AI_ENABLED` (domyślnie włączony w `.env.example`). Tryb alfa to preferencja wyświetlania każdego użytkownika.

Żaden projekt nie jest tworzony automatycznie: studio startuje bez projektów i tworzysz swój. Aby przywrócić poprzednie zachowanie, ustaw `NOVA_AI_SEED_DEFAULT_PROJECT=true`.

---

## Pomoc AI

NOVA ma przycisk **Pomoc** (na dole po lewej). AI nie mieszka w NOVA i nie dodaje żadnego modelu do aplikacji: działa w osobnej usłudze, **https://github.com/benny232-232/nova-help-ai**.

- **Rój agentów**: router wybiera przydatnego agenta (`services`, `network`, `ai`, `files`, `diagnostic`, `general`), a potem każdy agent szuka w przewodniku `knowledge/`.
- **Bez lokalnego modelu**: usługa może pisać z GitHub Models (`GITHUB_TOKEN` po stronie usługi). Bez tokena zwraca fragmenty przewodnika.
- **Po stronie NOVA**: interfejs wywołuje `POST /api/help/ask`; backend (Python i Rust) przekazuje do `POST /v1/chat` usługi. Wymagane uprawnienie: `system.view`.

Konfiguracja na serwerze, w `/etc/nova/nova.env`:

```bash
NOVA_HELP_AI_URL=http://127.0.0.1:8090
NOVA_HELP_AI_KEY=une-cle-longue-et-aleatoire   # même valeur que NOVA_HELP_API_KEY du service
# NOVA_HELP_AI_TIMEOUT_SECONDS=30
```

Bez `NOVA_HELP_AI_URL` trasa zwraca `503`, a przycisk pokazuje „Pomoc niedostępna”.

---

## Tryb konserwacji

Globalny przełącznik w karcie **Tryb konserwacji** na stronie **Diagnostyka** (uprawnienie `settings.manage`, czyli administrator):

- **baner** wyświetla się u góry wszystkich stron dla wszystkich użytkowników, z komunikatem i planowanym końcem;
- **automatyczne alerty** usług i zasobów są **wstrzymane** (stany są nadal śledzone, bez powiadomień);
- **diagnostyka** dodaje zalecenie przypominające o konserwacji.

**Automatyczny koniec** (30 min, 1 h, 2 h lub brak) pozwala nie zapomnieć wyłączyć trybu.

Stan jest zapisany w `$NOVA_DATA_DIR/maintenance.json`, aby oba backendy (Python i Rust) czytały to samo. Trasy: `GET /api/maintenance` (`system.view`) i `POST /api/maintenance` (`settings.manage`).

---

## Publiczny status, dziennik i naprawa

- **Publiczny status**: strona `/statut` otwiera się **bez logowania** i pokazuje aktywny stan zarządzanych usług, wersję i ewentualną konserwację. Czyta `GET /api/public/status`, które nie ujawnia ścieżek, IP ani konta. **Domyślnie wyłączone**: ustaw `NOVA_PUBLIC_STATUS=true` w `/etc/nova/nova.env` i zrestartuj `nova.service`. Bez tej zmiennej trasa zwraca `404`, a strona pokazuje „publiczny status wyłączony”.
- **Dziennik**: strona `/journal` grupuje ostatnie zdarzenia według dnia (dziś, wczoraj, starsze). Opiera się na już zapisanych powiadomieniach.
- **Diagnostyka jednym kliknięciem**: na stronie **Diagnostyka** karta *Diagnostyka jednym kliknięciem* listuje zatrzymane lub błędne zarządzane usługi i proponuje **Uruchom** lub **Uruchom ponownie**, z potwierdzeniem. Wymaga uprawnienia `services.manage` i używa istniejącej trasy `POST /api/services/{unit}/action`.

---

## Sprzęt

Karta **Sprzęt** (strona `/hardware`, trasa `GET /api/hardware`, uprawnienie `system.view`) pokazuje komponenty serwera:

- **Procesor**: model, rdzenie fizyczne, wątki, częstotliwość, cache, architektura, temperatura;
- **Pamięć**: całkowita, używana, dostępna, swap;
- **Płyta główna i BIOS**: maszyna, płyta, wersja i data BIOS, system, jądro, nazwa hosta;
- **Dyski**: model, rozmiar, SSD lub HDD;
- **Karty graficzne**: `lspci` i `nvidia-smi`;
- **Karty sieciowe**: nazwa, adres MAC, stan.

Odczyt jest **tylko do odczytu** i bez specjalnych uprawnień: `/proc`, `/sys/class/dmi/id`, potem `lsblk`, `lspci` i `nvidia-smi`, jeśli są zainstalowane. Czego brakuje, pokazuje „—”.

---

## Rozwój lokalny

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

Konta:

```bash
cd rust && NOVA_ADMIN_PASSWORD='...' ./target/release/nova-server create-admin --username admin
./target/release/nova-server list-users
```

---

## Testy

CI GitHub Actions (`.github/workflows/ci.yml`) uruchamia te weryfikacje przy każdym pushu na `main` i przy każdym pull requeście: frontend (typy + build), backend Python (pytest), broker, silnik muzyczny i backend Rust (`cargo check` + `cargo test` na Ubuntu). Żaden sekret nie jest potrzebny.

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

Testy używają symulowanych adapterów dla systemd i DNF oraz **prawdziwych** serwerów RCON / TCP / HTTP, prawdziwych PTY i prawdziwych archiwów.

---

## Bezpieczeństwo

> Pełny model: [docs/SECURITY.md](docs/SECURITY.md)

- **Hasła**: Argon2id, polityka złożoności, tymczasowa blokada po 5 niepowodzeniach.
- **Sesje**: tokeny 256 bitów hashowane w SQLite, cookie `nova_session` HttpOnly / Secure / SameSite=Strict, unieważnianie.
- **CSRF**: token na sesję do wysłania w `X-CSRF-Token` dla każdej zmiany.
- **Role**: `viewer` (odczyt), `operator` (akcje), `admin` (użytkownicy, audyt, ustawienia). Kontrola po stronie serwera na każdej trasie.
- **Kontrolowany root**: 5 helperów, allowlista jednostek systemd, walidowane argumenty, żadnego `NOPASSWD: ALL`.
- **Sekrety**: `.env` i tokeny nigdy nie są serwowane ani zapisywane w czystym tekście, `rcon.password` maskowane, `/etc/nova/nova.env` w `0640 root:nova`.
- **Sieć**: HTTPS domyślnie, ścisłe CSP, HSTS gdy TLS jest aktywny, żadne zasoby zewnętrzne nie są ładowane przez interfejs.
- **NOVA AI Studio**: uprawnienia `ai.view` i `ai.use`, nigdy root, terminal bez powłoki, venv izolowany na projekt, środowisko oczyszczone z każdego sekretu `NOVA_*`.

---

## Dokumentacja

| Dokument | Zawartość |
| --- | --- |
| [docs/INSTALL_FEDORA.md](docs/INSTALL_FEDORA.md) | Instalacja, TLS / Tailscale, firewalld, SELinux, usługa, rozwiązywanie problemów |
| [docs/WINDOWS.md](docs/WINDOWS.md) | Instalator `.exe`, połączenie SSH lub bezpośrednie, automatyczne aktualizacje |
| [docs/AI_STUDIO.md](docs/AI_STUDIO.md) | Pełny przewodnik po NOVA AI Studio |
| [docs/MUSIQUE.md](docs/MUSIQUE.md) | Moduł Muzyka: silnik, usługa, API, rozwiązywanie problemów |
| [docs/LOCAL-AI.md](docs/LOCAL-AI.md) | Lokalna AI Ollama |
| [docs/SECURITY.md](docs/SECURITY.md) | Model zagrożeń, uprawnienia, helpery, sekrety |
| [docs/NEON-DESIGN.md](docs/NEON-DESIGN.md) | Motyw NEON, paleta i komponenty |
| [docs/AUTH-FEDORA.md](docs/AUTH-FEDORA.md) | Broker root i PAM |
| [docs/AGENT.md](docs/AGENT.md) | Agent i paleta poleceń |

---

## Licencja

[MIT](LICENSE) — Benjamin Cailliez. Użytek prywatny i zawodowy.
