# NOVA Server Manager

> [Français](README.md) · [English](README.en.md) · [Español](README.es.md) · [Deutsch](README.de.md) · [Italiano](README.it.md) · [Português](README.pt.md) · [Nederlands](README.nl.md) · [Polski](README.pl.md) · [Türkçe](README.tr.md) · [Русский](README.ru.md) · **Українська** · [日本語](README.ja.md) · [中文](README.zh.md)

**Повноцінна панель керування сервером Fedora із браузера або з Windows.**

Служби systemd, справжній термінал, консоль Minecraft, бот Discord, тунель Playit, файли, мережа, оновлення, резервні копії, локальний ШІ: усе в одному сучасному та захищеному інтерфейсі.

[![Ліцензія MIT](https://img.shields.io/badge/licence-MIT-blue.svg)](LICENSE)
[![Версія 1.1.0 NEON](https://img.shields.io/badge/version-1.1.0%20NEON-7c5cff.svg)](CHANGELOG.md)
[![Бекенд Rust](https://img.shields.io/badge/backend-Rust%20%2B%20Axum-orange.svg)](rust/)
[![Фронтенд React](https://img.shields.io/badge/frontend-React%20%2B%20TypeScript-61dafb.svg)](frontend/)
[![Windows Electron](https://img.shields.io/badge/windows-Electron%20%2B%20NSIS-2b2e3a.svg)](desktop/)

---

## Чому NOVA ?

- **Один інструмент** замість десяти вікон SSH, файлів YAML і системних команд.
- **Без макетів**: кожна кнопка викликає справжній API бекенду.
- **Захищено за замовчуванням**: HTTPS, Argon2id, CSRF, ролі, журнал аудиту, обмежені root-хелпери.
- **Створено для Fedora Server**: інтерфейс роздає сам сервер, доступний через HTTPS із локальної мережі або через Tailscale.
- **Також на Windows і Linux**: застосунок Electron із підключенням через SSH і зашифрованим тунелем, без відкриття портів.

---

## Зміст

- [Можливості](#можливості)
- [Архітектура](#архітектура)
- [Встановлення з GitHub](#встановлення-з-github)
- [Встановлення на Fedora Server](#встановлення-на-fedora-server)
- [Застосунок для Windows](#застосунок-для-windows)
- [Застосунок для Linux](#застосунок-для-linux)
- [Музика](#музика)
- [NOVA AI Studio (у розробці)](#nova-ai-studio-у-розробці)
- [Довідка ШІ](#довідка-ші)
- [Режим обслуговування](#режим-обслуговування)
- [Публічний статус, журнал і виправлення](#публічний-статус-журнал-і-виправлення)
- [Обладнання](#обладнання)
- [Локальна розробка](#локальна-розробка)
- [Тести](#тести)
- [Безпека](#безпека)
- [Документація](#документація)
- [Ліцензія](#ліцензія)

---

## Можливості

| Галузь | Що робить NOVA |
| --- | --- |
| **Панель керування** | Стан керованих служб, CPU / RAM / диск / мережа в реальному часі, нещодавня активність, оповіщення. |
| **Служби systemd** | Список, пошук, подробиці (PID, uptime, пам'ять, фрагмент), запуск / зупинка / перезапуск **лише для дозволених юнітів**, журнали в реальному часі. |
| **Термінал** | Справжній термінал PTY (bash, sh, zsh, fish) із кількома вкладками, зміною розміру, історією, повноекранним режимом, для дозволених ролей. |
| **Minecraft** | Стан сервера, справжня консоль RCON, швидкі команди, редагування `server.properties`, файли, журнали, дії systemd. |
| **Музика** | Аудіотека сервера, онлайн-джерела (YouTube, Spotify, SoundCloud… через `yt-dlp`), постійна черга, безперервне відтворення окремою службою навіть із закритим інтерфейсом, імпорт файлів. |
| **Аудіо** | Список аудіовиходів сервера (звукові карти ALSA: jack, HDMI…) і вибір виходу, який використовує музика. |
| **Discord** | Стан бота, журнали, перезапуск, резервне копіювання / відновлення **без читання й копіювання `.env` або токенів**. |
| **Playit** | Стан тунелю, публічна адреса, журнали, дії systemd. |
| **Моніторинг** | Графіки в реальному часі та за минуле, процеси, температури, мережа, пороги оповіщень щодо RAM / диска. |
| **Файли** | Захищений файловий менеджер із кількома коренями: читання, редагування, завантаження, викачування, перейменування, копіювання, переміщення, видалення, пошук. |
| **NOVA AI Studio** | **У розробці (alpha)**: редактор Python, ізольовані проєкти, датасети, нейромережі на NumPy, навчання, моделі, локальний помічник. Закрито за замовчуванням: див. [NOVA AI Studio](#nova-ai-studio-у-розробці). |
| **Мережа** | Інтерфейси, відкриті порти, Tailscale, firewalld, діагностика (ip, route, DNS, ss, nmcli). |
| **Діагностика NOVA** | Єдиний звіт: оцінка стану (0-100), рекомендації, ресурси, служби, мережа та версія. Копіювання або викачування в Markdown. |
| **Оновлення** | `dnf check-update`, список пакетів, історія, запуск оновлень із відстеженням. |
| **Резервні копії** | Світ Minecraft, конфігурація, моди, конфігурація NOVA, бот Discord, вибрані файли. Відновлення з серйозним підтвердженням. |
| **Живлення** | Відкладене або негайне вимкнення й перезавантаження. Серйозне підтвердження: точний текст + пароль + затримка. |
| **Сповіщення** | Постійний центр (SQLite), потік у реальному часі, браузер і Windows. |
| **Налаштування** | Теми Dark, Light, Midnight, `neon` (за замовчуванням), власна; вкладка **Мова** (13 мов: FR, EN, ES, DE, IT, PT, NL, PL, TR, RU, UK, JA, ZH; меню, заголовки сторінок і спільні кнопки перекладено всюди; вміст сторінок повністю перекладено лише на FR і EN); **режим Alpha** (функції в розробці); користувачі, сесії, аудит; вкладка **Оновлення** для оновлення NOVA з git-репозиторію. |

### NEON (версія 1.1.0)

- Тема `neon` за замовчуванням і варіант `neon-light`, контраст перевіряється скриптом.
- **Root-брокер із PAM**: демон `nova-broker`, групи `nova-admin`, `nova-operator`, `nova-viewer`.
- **Локальний ШІ Ollama** та палітра команд (Ctrl+K).
- Термінал від імені користувача Linux.

Деталі: [CHANGELOG.md](CHANGELOG.md), [docs/NEON-DESIGN.md](docs/NEON-DESIGN.md), [docs/AUTH-FEDORA.md](docs/AUTH-FEDORA.md), [docs/LOCAL-AI.md](docs/LOCAL-AI.md).

---

## Архітектура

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

- **Єдиний бекенд** обслуговує API, WebSocket, термінал і зібраний інтерфейс: виконуваний файл Rust `nova-server` (Axum, каталог `rust/`). Бекенд Python FastAPI (`backend/`) залишається еталоном і запасним варіантом встановлення.
- Служба працює під системним користувачем **`nova`**, без root-shell і без пароля.
- Привілейовані дії проходять через **5 root-хелперів** із перевіркою аргументів і суворо обмеженим списком `sudoers`.
- Каталог бота Discord **ніколи** не входить до коренів файлового менеджера.

### Структура каталогів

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

## Встановлення з GitHub

Дві програми встановлюють NOVA напряму з релізів GitHub, без клонування репозиторію:

| Система | Програма | Що вона робить |
| --- | --- | --- |
| **Fedora Server** | `installer-nova-github.sh` | Завантажує останній реліз (або `main`), перевіряє архів, потім запускає `scripts/install.sh`. |
| **Windows** | `installer-nova-github.bat` | Завантажує інсталятор `NOVA-Server-Manager-Setup-*.exe` останнього релізу й запускає його. |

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

- **Приватний репозиторій**: задайте `GITHUB_TOKEN` (токен лише на читання, область «Contents: read») перед запуском програми.
- Параметри Linux: `--repo owner/depot`, `--ref <tag|branche>`, `--keep`, `-h`. Параметри Windows: `-Repo`, `-Ref`, `-Check`.
- Наявна конфігурація (/etc/nova) і дані (/var/lib/nova) зберігаються.

---

## Встановлення на Fedora Server

> Повний посібник: [docs/INSTALL_FEDORA.md](docs/INSTALL_FEDORA.md)

```bash
# 1. Copier le dossier du projet sur le serveur Fedora, puis :
cd nova

# 2. Prérequis
sudo dnf install -y python3 python3-pip python3-virtualenv openssl sudo policycoreutils acl

# 3. Installation (ouvre le port 8443/tcp dans firewalld)
sudo ./scripts/install.sh --admin-user nova-admin
#   Mode non interactif : NOVA_ADMIN_PASSWORD='...' sudo -E ./scripts/install.sh
```

Наприкінці скрипт показує адресу доступу (наприклад `https://192.0.2.10:8443`), обліковий запис адміністратора та рекомендовані кроки.

Він також записує пам'ятку для заповнення: `/etc/nova/nova-installation.txt`. Цей файл містить IP-адресу, порт, обліковий запис admin, каталоги (Minecraft, Discord, музика, файли) і все, що треба вказати вручну. Коли встановлення завершено, скрипт виводить «INSTALLATION TERMINÉE SUR FEDORA» і потім автоматично відкриває цей файл (через `less` у терміналі). Паролів у ньому немає.

```bash
sudo less /etc/nova/nova-installation.txt
```

- **HTTPS за замовчуванням**: самопідписаний сертифікат створюється автоматично. Застосунок Windows приймає сертифікат налаштованого сервера: підтверджувати нічого не треба.
- **HTTP без сертифіката** (необов'язково): `sudo ./scripts/install.sh --no-tls`. Лише для довіреної локальної мережі або Tailscale.
- **Ідемпотентність**: повторний запуск `install.sh` оновлює код, не перезаписуючи `/etc/nova/nova.env`, керовані юніти та базу даних.
- **Налаштування**: `--minecraft-dir`, `--discord-dir`, `--managed-units`, `--file-roots`, `--port`, `--terminal-cwd`, `--terminal-runas`, `--ai-dir`. Див. `sudo ./scripts/install.sh --help`.

### Оновлення та видалення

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

Параметри: `--backup <dossier>`, `--deploy-dir`, `--remove-ollama`, `--yes`. Деінсталятор ніколи не чіпає Minecraft, Discord, Playit і Tailscale.

Перевірка на Fedora: `bash scripts/verify-fedora.sh`.

---

## Застосунок для Windows

> Повний посібник: [docs/WINDOWS.md](docs/WINDOWS.md)

Застосунок Windows вбудовує інтерфейс NOVA у нативне вікно. Два режими підключення:

- **SSH (рекомендовано)**: адреса, порт 22, користувач `nova-admin`, пароль або приватний ключ. Застосунок перевіряє ключ хоста, створює локальний тунель до порту NOVA і відхиляє змінений ключ. Відкривати порти не треба.
- **Пряма адреса HTTPS / HTTP**: сертифікат сервера приймається автоматично.

```powershell
cd desktop
npm install
npm run dist:win        # génère release\NOVA-Server-Manager-Setup-1.1.1.exe (NSIS x64)
```

Без прав адміністратора: двічі клацніть **`construire-installateur.bat`** у корені. Для запуску застосунку: **`installer-nova.bat`** (за потреби встановлює портативний Node.js 20), потім **`lancer-nova.bat`** для наступних запусків.

- Перший запуск: локальний екран **«Підключення до сервера»** із вкладками **Підключення SSH** (адреса `192.0.2.10`, порт `22`, користувач `nova-admin`) і **Адреса HTTPS / HTTP**. Ці значення — приклади: замініть їх на значення вашого сервера.
- Автозапуск із Windows, системні сповіщення, повноекранний режим F11, автоматичні оновлення через `electron-updater` із релізів GitHub репозиторію (меню **Файл → Перевірити оновлення…**).
- Інсталятор за замовчуванням не підписаний: SmartScreen може показати попередження під час першого запуску.

---

## Застосунок для Linux

Той самий застосунок Electron збирається для Linux: **AppImage** (один виконуваний файл) і пакет **`.deb`**, x64.

```bash
# Sur le serveur ou le poste Linux (Node.js 20+, dpkg et fakeroot pour le .deb)
sudo dnf install -y nodejs npm dpkg fakeroot    # Fedora
./construire-installateur-linux.sh
```

Результат у `desktop/release/`: `NOVA-Server-Manager-1.1.1-linux-x86_64.AppImage` і `nova-desktop_1.1.1_amd64.deb`, плюс каталог `linux-unpacked/`.

```bash
chmod +x desktop/release/NOVA-Server-Manager-*-linux-x86_64.AppImage
./desktop/release/NOVA-Server-Manager-*-linux-x86_64.AppImage
# ou
sudo dpkg -i desktop/release/nova-desktop_*_amd64.deb
```

- Збірка Linux **має** виконуватися на Linux: інструментів AppImage та `dpkg` немає у Windows. У Windows можливий лише інсталятор `.exe`.
- Застосунок підключається до сервера так само: SSH (зашифрований тунель) або адреса HTTPS / HTTP.
- Без настільного застосунку інтерфейс доступний у браузері: це режим доступу сервера за замовчуванням, див. [Встановлення](#встановлення-на-fedora-server).

---

## Музика

Вкладка **Музика** відтворює аудіофайли сервера **й онлайн-джерела** (YouTube, Spotify, SoundCloud… через `yt-dlp`), із постійною чергою та відтворенням, яке триває навіть із закритим інтерфейсом. Повний посібник: [docs/MUSIQUE.md](docs/MUSIQUE.md).

```bash
sudo ./scripts/install.sh --music-dir /srv/musique   # défaut : /home/nova-admin/Musique
```

- **Окремий двигун** `nova-music.service` (Python + FFmpeg): слухає лише **127.0.0.1:8787**, спільний токен `NOVA_MUSIC_ENGINE_TOKEN`.
- **Онлайн-джерела**: вставте посилання або назву пісні в розділ «Музика онлайн». `yt-dlp` знаходить потік; Spotify дає назву й обкладинку, потім відповідний аудіопотік знаходиться на YouTube (DRM). Плейлисти обмежені 25 треками. Треки зберігаються в `/var/lib/nova/music/online.json`.
- **Бекенд**: проксіює `/api/music/*` після автентифікації, CSRF і перевірки прав. `music.view` читає, `music.manage` діє (черга, відтворення, імпорт, онлайн-джерела).
- **Аудіовихід**: звукова карта сервера, якщо вона є, інакше декодування в порожній вихід (стан і прогрес залишаються справжніми). Вкладка **Аудіо** показує знайдені виходи (`/proc/asound/pcm`) і дає змогу вибрати той, що відтворює музику; вибір зберігається й застосовується без перезапуску служби.
- **Встановлення**: `install.sh` додає ffmpeg/ffprobe і `yt-dlp`, ACL для музичного каталогу та вмикає службу. Без `yt-dlp` локальне відтворення залишається доступним, а онлайн-джерела вимикаються. `uninstall.sh` ніколи не видаляє ваші аудіофайли.

---

## NOVA AI Studio (у розробці)

Модуль ШІ, вбудований у головне меню, **ще в розробці**. Він **закритий за замовчуванням** і називається «ШІ у розробці».

**Як його побачити:** Налаштування → Інтерфейс → **Режим Alpha**. Режим Alpha показує незавершені функції раніше за всіх.

> **Увага:** альфа-версія може ще містити помилки. Не використовуйте її у продакшені. Банер нагадує про це на сторінках ШІ.

Коли режим Alpha увімкнено:

- **Редактор Python** Monaco, ізольовані проєкти, контрольований Python-термінал (без shell, venv для кожного проєкту, ліміти CPU / RAM).
- **Датасети**: імпорт CSV / JSON / TXT, редагування, розбиття.
- **Нейромережі** багатошарові на NumPy: класифікація, регресія, навчання у фоні (пауза / продовження / зупинка), візуалізація SVG.
- **Моделі**: оцінювання, порівняння, експорт.
- **Локальний помічник** детермінований: пропонує, ніколи не застосовує автоматично.
- **Ізоляція збоїв**: помилка в панелі або на сторінці показує локальне повідомлення. Меню та решта NOVA залишаються робочими (більше жодного білого екрана).
- **Локальний ШІ Ollama**: див. [docs/LOCAL-AI.md](docs/LOCAL-AI.md).

У бекенді Rust двигун нейромереж написаний нативним Rust. `python3` використовується для запуску скриптів проєктів. Повний посібник: [docs/AI_STUDIO.md](docs/AI_STUDIO.md).

На боці сервера модуль керується `NOVA_AI_ENABLED` (увімкнений за замовчуванням у `.env.example`). Режим Alpha — особисте налаштування відображення кожного користувача.

Проєкти не створюються автоматично: студія запускається без проєктів, і ви створюєте свій. Щоб повернути попередню поведінку, задайте `NOVA_AI_SEED_DEFAULT_PROJECT=true`.

---

## Довідка ШІ

NOVA пропонує кнопку **Довідка** (внизу ліворуч). ШІ не живе в NOVA і не додає моделей до застосунку: він працює в окремій службі, **https://github.com/benny232-232/nova-help-ai**.

- **Рій агентів**: маршрутизатор вибирає корисного агента (`services`, `network`, `ai`, `files`, `diagnostic`, `general`), потім кожен агент шукає в посібнику `knowledge/`.
- **Без локальної моделі**: служба може писати через GitHub Models (`GITHUB_TOKEN` на боці служби). Без токена вона повертає фрагменти посібника.
- **З боку NOVA**: інтерфейс викликає `POST /api/help/ask`; бекенд (Python і Rust) проксіює в `POST /v1/chat` служби. Потрібне право: `system.view`.

Налаштування на сервері, у `/etc/nova/nova.env`:

```bash
NOVA_HELP_AI_URL=http://127.0.0.1:8090
NOVA_HELP_AI_KEY=une-cle-longue-et-aleatoire   # même valeur que NOVA_HELP_API_KEY du service
# NOVA_HELP_AI_TIMEOUT_SECONDS=30
```

Без `NOVA_HELP_AI_URL` маршрут відповідає `503`, а кнопка показує «Довідка недоступна».

---

## Режим обслуговування

Глобальний перемикач у картці **Режим обслуговування** на сторінці **Діагностика** (право `settings.manage`, тобто адміністратор):

- **банер** відображається вгорі всіх сторінок для всіх користувачів, із повідомленням і очікуваним завершенням;
- **автоматичні оповіщення** про служби й ресурси **призупинені** (стани далі відстежуються, без сповіщень);
- **діагностика** додає рекомендацію, що нагадує про обслуговування.

**Автоматичне завершення** (30 хв, 1 год, 2 год або жодного) допомагає не забути вимкнути режим.

Стан зберігається в `$NOVA_DATA_DIR/maintenance.json`, щоб обидва бекенди (Python і Rust) читали одне й те саме. Маршрути: `GET /api/maintenance` (`system.view`) і `POST /api/maintenance` (`settings.manage`).

---

## Публічний статус, журнал і виправлення

- **Публічний статус**: сторінка `/statut` відкривається **без входу** і показує активний стан керованих служб, версію та можливе обслуговування. Вона читає `GET /api/public/status`, який не розкриває ні шляхів, ні IP, ні облікових записів. **Вимкнено за замовчуванням**: задайте `NOVA_PUBLIC_STATUS=true` у `/etc/nova/nova.env` і перезапустіть `nova.service`. Без цієї змінної маршрут відповідає `404`, а сторінка показує «публічний статус вимкнено».
- **Журнал**: сторінка `/journal` групує нещодавні події за днями (сьогодні, вчора, раніше). Вона спирається на вже збережені сповіщення.
- **Діагностика в один клік**: на сторінці **Діагностика** картка *Діагностика в один клік* перелічує керовані служби, зупинені або в збої, і пропонує **Запустити** або **Перезапустити** з підтвердженням. Потрібне право `services.manage`, і використовується наявний маршрут `POST /api/services/{unit}/action`.

---

## Обладнання

Вкладка **Обладнання** (сторінка `/hardware`, маршрут `GET /api/hardware`, право `system.view`) показує компоненти сервера:

- **Процесор**: модель, фізичні ядра, потоки, частота, кеш, архітектура, температура;
- **Пам'ять**: усього, зайнято, вільно, swap;
- **Материнська плата й BIOS**: машина, плата, версія та дата BIOS, система, ядро, ім'я хоста;
- **Диски**: модель, розмір, SSD або HDD;
- **Графічні карти**: `lspci` і `nvidia-smi`;
- **Мережеві карти**: ім'я, MAC-адреса, стан.

Читання **лише для читання** і без особливих привілеїв: `/proc`, `/sys/class/dmi/id`, потім `lsblk`, `lspci` і `nvidia-smi`, якщо вони встановлені. Те, чого немає, показується як « — ».

---

## Локальна розробка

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

Облікові записи:

```bash
cd rust && NOVA_ADMIN_PASSWORD='...' ./target/release/nova-server create-admin --username admin
./target/release/nova-server list-users
```

---

## Тести

CI GitHub Actions (`.github/workflows/ci.yml`) запускає ці перевірки на кожен push у `main` і кожен pull request: фронтенд (типи + збірка), бекенд Python (pytest), брокер, музичний двигун і бекенд Rust (`cargo check` + `cargo test` на Ubuntu). Секрети не потрібні.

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

Тести використовують імітаційні адаптери для systemd та DNF, і **справжні** сервери RCON / TCP / HTTP, справжні PTY і справжні архіви.

---

## Безпека

> Повна модель: [docs/SECURITY.md](docs/SECURITY.md)

- **Паролі**: Argon2id, політика складності, тимчасове блокування після 5 невдач.
- **Сесії**: 256-бітні токени, хешовані в SQLite, cookie `nova_session` HttpOnly / Secure / SameSite=Strict, відкликання.
- **CSRF**: токен на сесію, передається в `X-CSRF-Token` для будь-якої зміни.
- **Ролі**: `viewer` (читання), `operator` (дії), `admin` (користувачі, аудит, налаштування). Перевірка на сервері для кожного маршруту.
- **Керований root**: 5 хелперів, allowlist юнітів systemd, перевірені аргументи, жодного `NOPASSWD: ALL`.
- **Секрети**: `.env` і токени ніколи не віддаються й не зберігаються у відкритому вигляді, `rcon.password` маскується, `/etc/nova/nova.env` із правами `0640 root:nova`.
- **Мережа**: HTTPS за замовчуванням, суворий CSP, HSTS при активному TLS, жодних зовнішніх ресурсів, які завантажує інтерфейс.
- **NOVA AI Studio**: права `ai.view` і `ai.use`, ніколи не root, термінал без shell, ізольований venv для проєкту, оточення очищене від будь-яких секретів `NOVA_*`.

---

## Документація

| Документ | Зміст |
| --- | --- |
| [docs/INSTALL_FEDORA.md](docs/INSTALL_FEDORA.md) | Встановлення, TLS / Tailscale, firewalld, SELinux, служба, усунення неполадок |
| [docs/WINDOWS.md](docs/WINDOWS.md) | Інсталятор `.exe`, підключення через SSH або напряму, автоматичні оновлення |
| [docs/AI_STUDIO.md](docs/AI_STUDIO.md) | Повний посібник із NOVA AI Studio |
| [docs/MUSIQUE.md](docs/MUSIQUE.md) | Модуль Музика: двигун, служба, API, усунення неполадок |
| [docs/LOCAL-AI.md](docs/LOCAL-AI.md) | Локальний ШІ Ollama |
| [docs/SECURITY.md](docs/SECURITY.md) | Модель загроз, права, хелпери, секрети |
| [docs/NEON-DESIGN.md](docs/NEON-DESIGN.md) | Тема NEON, палітра та компоненти |
| [docs/AUTH-FEDORA.md](docs/AUTH-FEDORA.md) | Root-брокер і PAM |
| [docs/AGENT.md](docs/AGENT.md) | Агент і палітра команд |

---

## Ліцензія

[MIT](LICENSE) — Benjamin Cailliez. Особисте та професійне використання.
