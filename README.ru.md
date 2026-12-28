# NOVA Server Manager

> [Français](README.md) · [English](README.en.md) · [Español](README.es.md) · [Deutsch](README.de.md) · [Italiano](README.it.md) · [Português](README.pt.md) · [Nederlands](README.nl.md) · [Polski](README.pl.md) · [Türkçe](README.tr.md) · **Русский** · [Українська](README.uk.md) · [日本語](README.ja.md) · [中文](README.zh.md)

**Полноценная панель управления сервером Fedora из браузера или из Windows.**

Службы systemd, настоящий терминал, консоль Minecraft, бот Discord, туннель Playit, файлы, сеть, обновления, резервные копии, локальный ИИ: всё в одном современном и защищённом интерфейсе.

[![Лицензия MIT](https://img.shields.io/badge/licence-MIT-blue.svg)](LICENSE)
[![Версия 1.1.0 NEON](https://img.shields.io/badge/version-1.1.0%20NEON-7c5cff.svg)](CHANGELOG.md)
[![Бэкенд Rust](https://img.shields.io/badge/backend-Rust%20%2B%20Axum-orange.svg)](rust/)
[![Фронтенд React](https://img.shields.io/badge/frontend-React%20%2B%20TypeScript-61dafb.svg)](frontend/)
[![Windows Electron](https://img.shields.io/badge/windows-Electron%20%2B%20NSIS-2b2e3a.svg)](desktop/)

---

## Почему NOVA ?

- **Один инструмент** вместо десяти окон SSH, файлов YAML и системных команд.
- **Без макетов**: каждая кнопка вызывает реальный API бэкенда.
- **Защищено по умолчанию**: HTTPS, Argon2id, CSRF, роли, журнал аудита, ограниченные root-хелперы.
- **Создано для Fedora Server**: интерфейс раздаёт сам сервер, доступ по HTTPS из локальной сети или через Tailscale.
- **Также на Windows и Linux**: приложение Electron с подключением по SSH и шифрованным туннелем, без открытия портов.

---

## Содержание

- [Возможности](#возможности)
- [Архитектура](#архитектура)
- [Установка с GitHub](#установка-с-github)
- [Установка на Fedora Server](#установка-на-fedora-server)
- [Приложение для Windows](#приложение-для-windows)
- [Приложение для Linux](#приложение-для-linux)
- [Музыка](#музыка)
- [NOVA AI Studio (в разработке)](#nova-ai-studio-в-разработке)
- [ИИ-помощь](#ии-помощь)
- [Режим обслуживания](#режим-обслуживания)
- [Публичный статус, журнал и исправление](#публичный-статус-журнал-и-исправление)
- [Оборудование](#оборудование)
- [Локальная разработка](#локальная-разработка)
- [Тесты](#тесты)
- [Безопасность](#безопасность)
- [Документация](#документация)
- [Лицензия](#лицензия)

---

## Возможности

| Область | Что делает NOVA |
| --- | --- |
| **Панель управления** | Состояние управляемых служб, CPU / RAM / диск / сеть в реальном времени, недавняя активность, оповещения. |
| **Службы systemd** | Список, поиск, подробности (PID, uptime, память, фрагмент), запуск / остановка / перезапуск **только для разрешённых юнитов**, журналы в реальном времени. |
| **Терминал** | Настоящий терминал PTY (bash, sh, zsh, fish) с несколькими вкладками, изменением размера, историей, полноэкранным режимом, для разрешённых ролей. |
| **Minecraft** | Состояние сервера, настоящая консоль RCON, быстрые команды, правка `server.properties`, файлы, журналы, действия systemd. |
| **Музыка** | Аудиотека сервера, онлайн-источники (YouTube, Spotify, SoundCloud… через `yt-dlp`), постоянная очередь, непрерывное воспроизведение отдельной службой даже при закрытом интерфейсе, импорт файлов. |
| **Аудио** | Список аудиовыходов сервера (звуковые карты ALSA: jack, HDMI…) и выбор выхода для музыки. |
| **Discord** | Состояние бота, журналы, перезапуск, резервное копирование / восстановление **без чтения и копирования `.env` или токенов**. |
| **Playit** | Состояние туннеля, публичный адрес, журналы, действия systemd. |
| **Мониторинг** | Графики в реальном времени и за прошлое, процессы, температуры, сеть, пороги оповещений по RAM / диску. |
| **Файлы** | Защищённый файловый менеджер с несколькими корнями: чтение, правка, загрузка, скачивание, переименование, копирование, перемещение, удаление, поиск. |
| **NOVA AI Studio** | **В разработке (alpha)**: редактор Python, изолированные проекты, датасеты, нейросети на NumPy, обучение, модели, локальный помощник. Закрыто по умолчанию: см. [NOVA AI Studio](#nova-ai-studio-в-разработке). |
| **Сеть** | Интерфейсы, открытые порты, Tailscale, firewalld, диагностика (ip, route, DNS, ss, nmcli). |
| **Диагностика NOVA** | Единый отчёт: оценка состояния (0-100), рекомендации, ресурсы, службы, сеть и версия. Копирование или скачивание в Markdown. |
| **Обновления** | `dnf check-update`, список пакетов, история, запуск обновлений с отслеживанием. |
| **Резервные копии** | Мир Minecraft, конфигурация, моды, конфигурация NOVA, бот Discord, выбранные файлы. Восстановление с серьёзным подтверждением. |
| **Питание** | Отложенное или немедленное выключение и перезагрузка. Серьёзное подтверждение: точный текст + пароль + задержка. |
| **Уведомления** | Постоянный центр (SQLite), поток в реальном времени, браузер и Windows. |
| **Настройки** | Темы Dark, Light, Midnight, `neon` (по умолчанию), своя; вкладка **Язык** (13 языков: FR, EN, ES, DE, IT, PT, NL, PL, TR, RU, UK, JA, ZH; меню, заголовки страниц и общие кнопки переведены везде; содержимое страниц полностью переведено только на FR и EN); **режим Alpha** (функции в разработке); пользователи, сессии, аудит; вкладка **Обновление** для обновления NOVA из git-репозитория. |

### NEON (версия 1.1.0)

- Тема `neon` по умолчанию и вариант `neon-light`, контраст проверяется скриптом.
- **Root-брокер с PAM**: демон `nova-broker`, группы `nova-admin`, `nova-operator`, `nova-viewer`.
- **Локальный ИИ Ollama** и палитра команд (Ctrl+K).
- Терминал от имени пользователя Linux.

Подробнее: [CHANGELOG.md](CHANGELOG.md), [docs/NEON-DESIGN.md](docs/NEON-DESIGN.md), [docs/AUTH-FEDORA.md](docs/AUTH-FEDORA.md), [docs/LOCAL-AI.md](docs/LOCAL-AI.md).

---

## Архитектура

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

- **Единый бэкенд** обслуживает API, WebSocket, терминал и собранный интерфейс: исполняемый файл Rust `nova-server` (Axum, каталог `rust/`). Бэкенд Python FastAPI (`backend/`) остаётся эталоном и запасным вариантом установки.
- Служба работает под системным пользователем **`nova`**, без root-shell и без пароля.
- Привилегированные действия проходят через **5 root-хелперов** с проверкой аргументов и строго ограниченным списком `sudoers`.
- Каталог бота Discord **никогда** не входит в корни файлового менеджера.

### Структура каталогов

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

## Установка с GitHub

Две программы устанавливают NOVA напрямую из релизов GitHub, без клонирования репозитория:

| Система | Программа | Что она делает |
| --- | --- | --- |
| **Fedora Server** | `installer-nova-github.sh` | Скачивает последний релиз (или `main`), проверяет архив, затем запускает `scripts/install.sh`. |
| **Windows** | `installer-nova-github.bat` | Скачивает установщик `NOVA-Server-Manager-Setup-*.exe` последнего релиза и запускает его. |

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

- **Приватный репозиторий**: задайте `GITHUB_TOKEN` (токен только на чтение, область «Contents: read») перед запуском программы.
- Параметры Linux: `--repo owner/depot`, `--ref <tag|branche>`, `--keep`, `-h`. Параметры Windows: `-Repo`, `-Ref`, `-Check`.
- Существующая конфигурация (/etc/nova) и данные (/var/lib/nova) сохраняются.

---

## Установка на Fedora Server

> Полное руководство: [docs/INSTALL_FEDORA.md](docs/INSTALL_FEDORA.md)

```bash
# 1. Copier le dossier du projet sur le serveur Fedora, puis :
cd nova

# 2. Prérequis
sudo dnf install -y python3 python3-pip python3-virtualenv openssl sudo policycoreutils acl

# 3. Installation (ouvre le port 8443/tcp dans firewalld)
sudo ./scripts/install.sh --admin-user nova-admin
#   Mode non interactif : NOVA_ADMIN_PASSWORD='...' sudo -E ./scripts/install.sh
```

В конце скрипт показывает адрес доступа (например `https://192.0.2.10:8443`), учётную запись администратора и рекомендуемые шаги.

Он также записывает памятку для заполнения: `/etc/nova/nova-installation.txt`. Этот файл содержит IP-адрес, порт, учётную запись admin, каталоги (Minecraft, Discord, музыка, файлы) и всё, что нужно указать вручную. Когда установка завершена, скрипт выводит «INSTALLATION TERMINÉE SUR FEDORA» и затем автоматически открывает этот файл (через `less` в терминале). Паролей в нём нет.

```bash
sudo less /etc/nova/nova-installation.txt
```

- **HTTPS по умолчанию**: самоподписанный сертификат создаётся автоматически. Приложение Windows принимает сертификат настроенного сервера: подтверждать ничего не нужно.
- **HTTP без сертификата** (необязательно): `sudo ./scripts/install.sh --no-tls`. Только для доверенной локальной сети или Tailscale.
- **Идемпотентность**: повторный запуск `install.sh` обновляет код, не перезаписывая `/etc/nova/nova.env`, управляемые юниты и базу данных.
- **Настройка**: `--minecraft-dir`, `--discord-dir`, `--managed-units`, `--file-roots`, `--port`, `--terminal-cwd`, `--terminal-runas`, `--ai-dir`. См. `sudo ./scripts/install.sh --help`.

### Обновление и удаление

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

Параметры: `--backup <dossier>`, `--deploy-dir`, `--remove-ollama`, `--yes`. Деинсталлятор никогда не трогает Minecraft, Discord, Playit и Tailscale.

Проверка на Fedora: `bash scripts/verify-fedora.sh`.

---

## Приложение для Windows

> Полное руководство: [docs/WINDOWS.md](docs/WINDOWS.md)

Приложение Windows встраивает интерфейс NOVA в нативное окно. Два режима подключения:

- **SSH (рекомендуется)**: адрес, порт 22, пользователь `nova-admin`, пароль или приватный ключ. Приложение проверяет ключ хоста, создаёт локальный туннель к порту NOVA и отклоняет изменённый ключ. Открывать порты не нужно.
- **Прямой адрес HTTPS / HTTP**: сертификат сервера принимается автоматически.

```powershell
cd desktop
npm install
npm run dist:win        # génère release\NOVA-Server-Manager-Setup-1.1.1.exe (NSIS x64)
```

Без прав администратора: дважды щёлкните по **`construire-installateur.bat`** в корне. Для запуска приложения: **`installer-nova.bat`** (при необходимости устанавливает портативный Node.js 20), затем **`lancer-nova.bat`** при следующих запусках.

- Первый запуск: локальный экран **«Подключение к серверу»** с вкладками **Подключение по SSH** (адрес `192.0.2.10`, порт `22`, пользователь `nova-admin`) и **Адрес HTTPS / HTTP**. Эти значения — примеры: замените их на значения вашего сервера.
- Автозапуск с Windows, системные уведомления, полноэкранный режим F11, автоматические обновления через `electron-updater` из релизов GitHub репозитория (меню **Файл → Проверить обновления…**).
- Установщик по умолчанию не подписан: SmartScreen может показать предупреждение при первом запуске.

---

## Приложение для Linux

То же приложение Electron собирается для Linux: **AppImage** (один исполняемый файл) и пакет **`.deb`**, x64.

```bash
# Sur le serveur ou le poste Linux (Node.js 20+, dpkg et fakeroot pour le .deb)
sudo dnf install -y nodejs npm dpkg fakeroot    # Fedora
./construire-installateur-linux.sh
```

Результат в `desktop/release/`: `NOVA-Server-Manager-1.1.1-linux-x86_64.AppImage` и `nova-desktop_1.1.1_amd64.deb`, плюс каталог `linux-unpacked/`.

```bash
chmod +x desktop/release/NOVA-Server-Manager-*-linux-x86_64.AppImage
./desktop/release/NOVA-Server-Manager-*-linux-x86_64.AppImage
# ou
sudo dpkg -i desktop/release/nova-desktop_*_amd64.deb
```

- Сборка Linux **должна** выполняться на Linux: инструментов AppImage и `dpkg` нет в Windows. В Windows возможен только установщик `.exe`.
- Приложение подключается к серверу так же: SSH (шифрованный туннель) или адрес HTTPS / HTTP.
- Без настольного приложения интерфейс доступен в браузере: это режим доступа сервера по умолчанию, см. [Установка](#установка-на-fedora-server).

---

## Музыка

Вкладка **Музыка** воспроизводит аудиофайлы сервера **и онлайн-источники** (YouTube, Spotify, SoundCloud… через `yt-dlp`), с постоянной очередью и воспроизведением, которое продолжается при закрытом интерфейсе. Полное руководство: [docs/MUSIQUE.md](docs/MUSIQUE.md).

```bash
sudo ./scripts/install.sh --music-dir /srv/musique   # défaut : /home/nova-admin/Musique
```

- **Отдельный движок** `nova-music.service` (Python + FFmpeg): слушает только **127.0.0.1:8787**, общий токен `NOVA_MUSIC_ENGINE_TOKEN`.
- **Онлайн-источники**: вставьте ссылку или название песни в раздел «Музыка онлайн». `yt-dlp` находит поток; Spotify даёт название и обложку, затем соответствующий аудиопоток находится на YouTube (DRM). Плейлисты ограничены 25 треками. Треки хранятся в `/var/lib/nova/music/online.json`.
- **Бэкенд**: проксирует `/api/music/*` после аутентификации, CSRF и проверки прав. `music.view` читает, `music.manage` действует (очередь, воспроизведение, импорт, онлайн-источники).
- **Аудиовыход**: звуковая карта сервера, если она есть, иначе декодирование в пустой выход (состояние и прогресс остаются настоящими). Вкладка **Аудио** показывает найденные выходы (`/proc/asound/pcm`) и позволяет выбрать тот, что играет музыку; выбор сохраняется и применяется без перезапуска службы.
- **Установка**: `install.sh` добавляет ffmpeg/ffprobe и `yt-dlp`, ACL для музыкального каталога и включает службу. Без `yt-dlp` локальное воспроизведение остаётся доступным, а онлайн-источники отключаются. `uninstall.sh` никогда не удаляет ваши аудиофайлы.

---

## NOVA AI Studio (в разработке)

Модуль ИИ, встроенный в главное меню, **ещё в разработке**. Он **закрыт по умолчанию** и называется «ИИ в разработке».

**Как его увидеть:** Настройки → Интерфейс → **Режим Alpha**. Режим Alpha показывает незавершённые функции раньше всех.

> **Внимание:** альфа-версия может ещё содержать ошибки. Не используйте её в продакшене. Баннер напоминает об этом на страницах ИИ.

Когда режим Alpha включён:

- **Редактор Python** Monaco, изолированные проекты, контролируемый Python-терминал (без shell, venv для каждого проекта, лимиты CPU / RAM).
- **Датасеты**: импорт CSV / JSON / TXT, редактирование, разбиение.
- **Нейросети** многослойные на NumPy: классификация, регрессия, обучение в фоне (пауза / продолжение / остановка), визуализация SVG.
- **Модели**: оценка, сравнение, экспорт.
- **Локальный помощник** детерминированный: предлагает, никогда не применяет автоматически.
- **Изоляция сбоев**: ошибка в панели или на странице показывает локальное сообщение. Меню и остальная часть NOVA остаются рабочими (больше никакого белого экрана).
- **Локальный ИИ Ollama**: см. [docs/LOCAL-AI.md](docs/LOCAL-AI.md).

В бэкенде Rust движок нейросетей написан на нативном Rust. `python3` используется для запуска скриптов проектов. Полное руководство: [docs/AI_STUDIO.md](docs/AI_STUDIO.md).

На стороне сервера модуль управляется `NOVA_AI_ENABLED` (включён по умолчанию в `.env.example`). Режим Alpha — личная настройка отображения каждого пользователя.

Проекты не создаются автоматически: студия запускается без проектов, и вы создаёте свой. Чтобы вернуть прежнее поведение, задайте `NOVA_AI_SEED_DEFAULT_PROJECT=true`.

---

## ИИ-помощь

NOVA предлагает кнопку **Помощь** (внизу слева). ИИ не живёт в NOVA и не добавляет моделей в приложение: он работает в отдельной службе, **https://github.com/benny232-232/nova-help-ai**.

- **Рой агентов**: маршрутизатор выбирает полезного агента (`services`, `network`, `ai`, `files`, `diagnostic`, `general`), затем каждый агент ищет в руководстве `knowledge/`.
- **Без локальной модели**: служба может писать через GitHub Models (`GITHUB_TOKEN` на стороне службы). Без токена она возвращает фрагменты руководства.
- **Со стороны NOVA**: интерфейс вызывает `POST /api/help/ask`; бэкенд (Python и Rust) проксирует в `POST /v1/chat` службы. Нужно право: `system.view`.

Настройка на сервере, в `/etc/nova/nova.env`:

```bash
NOVA_HELP_AI_URL=http://127.0.0.1:8090
NOVA_HELP_AI_KEY=une-cle-longue-et-aleatoire   # même valeur que NOVA_HELP_API_KEY du service
# NOVA_HELP_AI_TIMEOUT_SECONDS=30
```

Без `NOVA_HELP_AI_URL` маршрут отвечает `503`, а кнопка показывает «Помощь недоступна».

---

## Режим обслуживания

Глобальный переключатель в карточке **Режим обслуживания** на странице **Диагностика** (право `settings.manage`, то есть администратор):

- **баннер** отображается вверху всех страниц для всех пользователей, с сообщением и ожидаемым окончанием;
- **автоматические оповещения** о службах и ресурсах **приостановлены** (состояния продолжают отслеживаться, без уведомлений);
- **диагностика** добавляет рекомендацию, напоминающую об обслуживании.

**Автоматическое завершение** (30 мин, 1 ч, 2 ч или нет) помогает не забыть выключить режим.

Состояние хранится в `$NOVA_DATA_DIR/maintenance.json`, чтобы оба бэкенда (Python и Rust) читали одно и то же. Маршруты: `GET /api/maintenance` (`system.view`) и `POST /api/maintenance` (`settings.manage`).

---

## Публичный статус, журнал и исправление

- **Публичный статус**: страница `/statut` открывается **без входа** и показывает активное состояние управляемых служб, версию и возможное обслуживание. Она читает `GET /api/public/status`, который не раскрывает ни пути, ни IP, ни учётные записи. **Отключено по умолчанию**: задайте `NOVA_PUBLIC_STATUS=true` в `/etc/nova/nova.env` и перезапустите `nova.service`. Без этой переменной маршрут отвечает `404`, а страница показывает «публичный статус отключён».
- **Журнал**: страница `/journal` группирует недавние события по дням (сегодня, вчера, раньше). Она использует уже сохранённые уведомления.
- **Диагностика в один клик**: на странице **Диагностика** карточка *Диагностика в один клик* перечисляет управляемые службы, остановленные или в сбое, и предлагает **Запустить** или **Перезапустить** с подтверждением. Требуется право `services.manage` и используется существующий маршрут `POST /api/services/{unit}/action`.

---

## Оборудование

Вкладка **Оборудование** (страница `/hardware`, маршрут `GET /api/hardware`, право `system.view`) показывает компоненты сервера:

- **Процессор**: модель, физические ядра, потоки, частота, кэш, архитектура, температура;
- **Память**: всего, занято, свободно, swap;
- **Материнская плата и BIOS**: машина, плата, версия и дата BIOS, система, ядро, имя хоста;
- **Диски**: модель, размер, SSD или HDD;
- **Графические карты**: `lspci` и `nvidia-smi`;
- **Сетевые карты**: имя, MAC-адрес, состояние.

Чтение только **для чтения** и без особых привилегий: `/proc`, `/sys/class/dmi/id`, затем `lsblk`, `lspci` и `nvidia-smi`, если они установлены. Отсутствующие данные показываются как « — ».

---

## Локальная разработка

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

Учётные записи:

```bash
cd rust && NOVA_ADMIN_PASSWORD='...' ./target/release/nova-server create-admin --username admin
./target/release/nova-server list-users
```

---

## Тесты

CI GitHub Actions (`.github/workflows/ci.yml`) запускает эти проверки при каждом push в `main` и каждом pull request: фронтенд (типы + сборка), бэкенд Python (pytest), брокер, музыкальный движок и бэкенд Rust (`cargo check` + `cargo test` на Ubuntu). Секреты не нужны.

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

Тесты используют имитационные адаптеры для systemd и DNF, и **настоящие** серверы RCON / TCP / HTTP, настоящие PTY и настоящие архивы.

---

## Безопасность

> Полная модель: [docs/SECURITY.md](docs/SECURITY.md)

- **Пароли**: Argon2id, политика сложности, временная блокировка после 5 неудач.
- **Сессии**: 256-битные токены, хешированные в SQLite, cookie `nova_session` HttpOnly / Secure / SameSite=Strict, отзыв.
- **CSRF**: токен на сессию, передаётся в `X-CSRF-Token` для любого изменения.
- **Роли**: `viewer` (чтение), `operator` (действия), `admin` (пользователи, аудит, настройки). Проверка на сервере для каждого маршрута.
- **Контролируемый root**: 5 хелперов, allowlist юнитов systemd, проверенные аргументы, никакого `NOPASSWD: ALL`.
- **Секреты**: `.env` и токены никогда не отдаются и не сохраняются в открытом виде, `rcon.password` маскируется, `/etc/nova/nova.env` с правами `0640 root:nova`.
- **Сеть**: HTTPS по умолчанию, строгий CSP, HSTS при активном TLS, никаких внешних ресурсов, загружаемых интерфейсом.
- **NOVA AI Studio**: права `ai.view` и `ai.use`, никогда не root, терминал без shell, изолированный venv для проекта, окружение очищено от любых секретов `NOVA_*`.

---

## Документация

| Документ | Содержание |
| --- | --- |
| [docs/INSTALL_FEDORA.md](docs/INSTALL_FEDORA.md) | Установка, TLS / Tailscale, firewalld, SELinux, служба, устранение неполадок |
| [docs/WINDOWS.md](docs/WINDOWS.md) | Установщик `.exe`, подключение по SSH или напрямую, автоматические обновления |
| [docs/AI_STUDIO.md](docs/AI_STUDIO.md) | Полное руководство по NOVA AI Studio |
| [docs/MUSIQUE.md](docs/MUSIQUE.md) | Модуль Музыка: движок, служба, API, устранение неполадок |
| [docs/LOCAL-AI.md](docs/LOCAL-AI.md) | Локальный ИИ Ollama |
| [docs/SECURITY.md](docs/SECURITY.md) | Модель угроз, права, хелперы, секреты |
| [docs/NEON-DESIGN.md](docs/NEON-DESIGN.md) | Тема NEON, палитра и компоненты |
| [docs/AUTH-FEDORA.md](docs/AUTH-FEDORA.md) | Root-брокер и PAM |
| [docs/AGENT.md](docs/AGENT.md) | Агент и палитра команд |

---

## Лицензия

[MIT](LICENSE) — Benjamin Cailliez. Личное и профессиональное использование.
