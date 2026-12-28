# NOVA Server Manager

> [Français](README.md) · [English](README.en.md) · **Español** · [Deutsch](README.de.md) · [Italiano](README.it.md) · [Português](README.pt.md) · [Nederlands](README.nl.md) · [Polski](README.pl.md) · [Türkçe](README.tr.md) · [Русский](README.ru.md) · [Українська](README.uk.md) · [日本語](README.ja.md) · [中文](README.zh.md)

**El panel completo para administrar un servidor Fedora desde el navegador o desde Windows.**

Servicios systemd, terminal real, consola de Minecraft, bot de Discord, túnel de Playit, archivos, red, actualizaciones, copias de seguridad, IA local: todo reunido en una interfaz única, moderna y segura.

[![Licencia MIT](https://img.shields.io/badge/licence-MIT-blue.svg)](LICENSE)
[![Versión 1.1.0 NEON](https://img.shields.io/badge/version-1.1.0%20NEON-7c5cff.svg)](CHANGELOG.md)
[![Backend Rust](https://img.shields.io/badge/backend-Rust%20%2B%20Axum-orange.svg)](rust/)
[![Frontend React](https://img.shields.io/badge/frontend-React%20%2B%20TypeScript-61dafb.svg)](frontend/)
[![Windows Electron](https://img.shields.io/badge/windows-Electron%20%2B%20NSIS-2b2e3a.svg)](desktop/)

---

## ¿Por qué NOVA?

- **Una sola herramienta** en lugar de diez ventanas SSH, archivos YAML y comandos del sistema.
- **Cero maqueta**: cada botón llama a una API real del backend.
- **Seguro por defecto**: HTTPS, Argon2id, CSRF, roles, registro de auditoría, helpers root limitados.
- **Pensado para Fedora Server**: la interfaz la sirve el servidor y se accede por HTTPS desde la red local o Tailscale.
- **También en Windows y Linux**: una aplicación Electron con conexión SSH y túnel cifrado, sin abrir ningún puerto.

---

## Índice

- [Funcionalidades](#funcionalidades)
- [Arquitectura](#arquitectura)
- [Instalación desde GitHub](#instalación-desde-github)
- [Instalación en Fedora Server](#instalación-en-fedora-server)
- [Aplicación Windows](#aplicación-windows)
- [Aplicación Linux](#aplicación-linux)
- [Música](#música)
- [NOVA AI Studio (en fabricación)](#nova-ai-studio-en-fabricación)
- [Ayuda IA](#ayuda-ia)
- [Modo mantenimiento](#modo-mantenimiento)
- [Estado público, diario y reparación](#estado-público-diario-y-reparación)
- [Hardware](#hardware)
- [Desarrollo local](#desarrollo-local)
- [Pruebas](#pruebas)
- [Seguridad](#seguridad)
- [Documentación](#documentación)
- [Licencia](#licencia)

---

## Funcionalidades

| Área | Qué hace NOVA |
| --- | --- |
| **Panel** | Estado de los servicios gestionados, CPU / RAM / disco / red en tiempo real, actividad reciente, alertas. |
| **Servicios systemd** | Lista, búsqueda, detalle (PID, uptime, memoria, fragment), inicio / parada / reinicio **limitados a las unidades autorizadas**, registros en directo. |
| **Terminal** | Terminal PTY real (bash, sh, zsh, fish) con varias pestañas, redimensionamiento, historial, pantalla completa, para los roles autorizados. |
| **Minecraft** | Estado del servidor, consola RCON real, comandos rápidos, edición de `server.properties`, archivos, registros, acciones systemd. |
| **Música** | Biblioteca de audio del servidor, fuentes en línea (YouTube, Spotify, SoundCloud… mediante `yt-dlp`), cola persistente, reproducción continua por un servicio dedicado incluso con la interfaz cerrada, importación de archivos. |
| **Audio** | Lista de las salidas de audio del servidor (tarjetas de sonido ALSA: jack, HDMI…) y elección de la salida que usa la música. |
| **Discord** | Estado del bot, registros, reinicio, copia de seguridad / restauración **sin leer ni copiar nunca `.env` ni los tokens**. |
| **Playit** | Estado del túnel, dirección pública, registros, acciones systemd. |
| **Monitorización** | Gráficos en tiempo real e históricos, procesos, temperaturas, red, umbrales de alerta de RAM / disco. |
| **Archivos** | Navegador multi-raíz seguro: lectura, edición, subida, descarga, cambio de nombre, copia, movimiento, borrado, búsqueda. |
| **NOVA AI Studio** | **En fabricación (alfa)**: editor Python, proyectos aislados, datasets, redes neuronales NumPy, entrenamiento, modelos, asistente local. Cerrado por defecto: ver [NOVA AI Studio](#nova-ai-studio-en-fabricación). |
| **Red** | Interfaces, puertos en escucha, Tailscale, firewalld, diagnósticos (ip, route, DNS, ss, nmcli). |
| **Diagnóstico NOVA** | Informe único: nota de salud (0-100), recomendaciones, recursos, servicios, red y versión. Copia o descarga en Markdown. |
| **Actualizaciones** | `dnf check-update`, lista de paquetes, historial, inicio de las actualizaciones con seguimiento. |
| **Copias de seguridad** | Mundo de Minecraft, configuración, mods, configuración de NOVA, bot de Discord, archivos elegidos. Restauración con confirmación fuerte. |
| **Alimentación** | Apagado y reinicio diferidos o inmediatos. Confirmación fuerte: texto exacto + contraseña + retardo. |
| **Notificaciones** | Centro persistente (SQLite), flujo en tiempo real, navegador y Windows. |
| **Ajustes** | Temas Dark, Light, Midnight, `neon` (por defecto), personalizado; pestaña **Idioma** (13 idiomas: FR, EN, ES, DE, IT, PT, NL, PL, TR, RU, UK, JA, ZH; menús, títulos de página y botones comunes traducidos en todas partes; contenido de las páginas totalmente traducido solo en FR y EN); **modo Alfa** (funciones en fabricación); usuarios, sesiones, auditoría; pestaña **Actualización** para actualizar NOVA desde el repositorio git. |

### NEON (versión 1.1.0)

- Tema `neon` por defecto y variante `neon-light`, contraste verificado por un script.
- **Broker root con PAM**: demonio `nova-broker`, grupos `nova-admin`, `nova-operator`, `nova-viewer`.
- **IA local Ollama** y paleta de comandos (Ctrl+K).
- Terminal bajo la identidad del usuario Linux.

Detalles: [CHANGELOG.md](CHANGELOG.md), [docs/NEON-DESIGN.md](docs/NEON-DESIGN.md), [docs/AUTH-FEDORA.md](docs/AUTH-FEDORA.md), [docs/LOCAL-AI.md](docs/LOCAL-AI.md).

---

## Arquitectura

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

- **Un solo backend** sirve la API, los WebSockets, el terminal y la interfaz compilada: el ejecutable Rust `nova-server` (Axum, carpeta `rust/`). El backend Python FastAPI (`backend/`) sigue siendo la referencia y el respaldo de la instalación.
- El servicio se ejecuta con el usuario del sistema **`nova`**, sin shell root y sin contraseña.
- Las acciones privilegiadas pasan por **5 helpers root** con argumentos validados y una lista `sudoers` estrictamente limitada.
- La carpeta del bot de Discord **nunca** está en las raíces del gestor de archivos.

### Árbol de carpetas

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

## Instalación desde GitHub

Dos programas instalan NOVA directamente desde las releases de GitHub, sin clonar el repositorio:

| Sistema | Programa | Qué hace |
| --- | --- | --- |
| **Fedora Server** | `installer-nova-github.sh` | Descarga la última release (o `main`), verifica el archivo y luego ejecuta `scripts/install.sh`. |
| **Windows** | `installer-nova-github.bat` | Descarga el instalador `NOVA-Server-Manager-Setup-*.exe` de la última release y lo ejecuta. |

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

- **Repositorio privado**: exporte `GITHUB_TOKEN` (token de solo lectura, alcance "Contents: read") antes de ejecutar el programa.
- Opciones Linux: `--repo owner/depot`, `--ref <tag|rama>`, `--keep`, `-h`. Opciones Windows: `-Repo`, `-Ref`, `-Check`.
- La configuración existente (/etc/nova) y los datos (/var/lib/nova) se conservan.

---

## Instalación en Fedora Server

> Guía completa: [docs/INSTALL_FEDORA.md](docs/INSTALL_FEDORA.md)

```bash
# 1. Copier le dossier du projet sur le serveur Fedora, puis :
cd nova

# 2. Prérequis
sudo dnf install -y python3 python3-pip python3-virtualenv openssl sudo policycoreutils acl

# 3. Installation (ouvre le port 8443/tcp dans firewalld)
sudo ./scripts/install.sh --admin-user nova-admin
#   Mode non interactif : NOVA_ADMIN_PASSWORD='...' sudo -E ./scripts/install.sh
```

Al final, el script muestra la dirección de acceso (por ejemplo `https://192.0.2.10:8443`), la cuenta de administrador y los pasos recomendados.

También escribe un resumen por completar: `/etc/nova/nova-installation.txt`. Este archivo enumera la dirección IP, el puerto, la cuenta admin, las carpetas (Minecraft, Discord, música, archivos) y todo lo que queda por rellenar a mano. Cuando la instalación termina, el script muestra « INSTALLATION TERMINÉE SUR FEDORA » y luego abre este archivo automáticamente (con `less` en un terminal). No contiene ninguna contraseña.

```bash
sudo less /etc/nova/nova-installation.txt
```

- **HTTPS por defecto**: certificado autofirmado generado automáticamente. La aplicación Windows acepta el certificado del servidor configurado: nada que aprobar.
- **HTTP sin certificado** (opcional): `sudo ./scripts/install.sh --no-tls`. Reservado a la red local de confianza o a Tailscale.
- **Idempotente**: volver a ejecutar `install.sh` actualiza el código sin sobrescribir `/etc/nova/nova.env`, las unidades gestionadas ni la base de datos.
- **Personalización**: `--minecraft-dir`, `--discord-dir`, `--managed-units`, `--file-roots`, `--port`, `--terminal-cwd`, `--terminal-runas`, `--ai-dir`. Ver `sudo ./scripts/install.sh --help`.

### Actualización y desinstalación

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

Opciones: `--backup <carpeta>`, `--deploy-dir`, `--remove-ollama`, `--yes`. El desinstalador nunca toca Minecraft, Discord, Playit ni Tailscale.

Verificación en Fedora: `bash scripts/verify-fedora.sh`.

---

## Aplicación Windows

> Guía completa: [docs/WINDOWS.md](docs/WINDOWS.md)

La aplicación Windows integra la interfaz de NOVA en una ventana nativa. Dos modos de conexión:

- **SSH (recomendado)**: dirección, puerto 22, usuario `nova-admin`, contraseña o clave privada. La aplicación verifica la clave del host, crea un túnel local hacia el puerto de NOVA y rechaza una clave modificada. Ningún puerto que abrir.
- **Dirección directa HTTPS / HTTP**: certificado del servidor aceptado automáticamente.

```powershell
cd desktop
npm install
npm run dist:win        # génère release\NOVA-Server-Manager-Setup-1.1.1.exe (NSIS x64)
```

Sin derechos de administrador: haz doble clic en **`construire-installateur.bat`** en la raíz. Para lanzar la aplicación: **`installer-nova.bat`** (instala Node.js 20 portátil si hace falta), luego **`lancer-nova.bat`** en los siguientes lanzamientos.

- Primer lanzamiento: pantalla local **« Conexión al servidor »** con las pestañas **Conexión SSH** (dirección `192.0.2.10`, puerto `22`, usuario `nova-admin`) y **Dirección HTTPS / HTTP**. Estos valores son ejemplos: sustitúyelos por los de tu servidor.
- Inicio automático con Windows, notificaciones del sistema, pantalla completa F11, actualizaciones automáticas mediante `electron-updater` desde las releases de GitHub del repositorio (menú **Archivo → Buscar actualizaciones…**).
- El instalador no está firmado por defecto: SmartScreen puede mostrar un aviso en el primer lanzamiento.

---

## Aplicación Linux

La misma aplicación Electron se compila para Linux: **AppImage** (ejecutable único) y paquete **`.deb`**, en x64.

```bash
# Sur le serveur ou le poste Linux (Node.js 20+, dpkg et fakeroot pour le .deb)
sudo dnf install -y nodejs npm dpkg fakeroot    # Fedora
./construire-installateur-linux.sh
```

Resultado en `desktop/release/`: `NOVA-Server-Manager-1.1.1-linux-x86_64.AppImage` y `nova-desktop_1.1.1_amd64.deb`, más la carpeta `linux-unpacked/`.

```bash
chmod +x desktop/release/NOVA-Server-Manager-*-linux-x86_64.AppImage
./desktop/release/NOVA-Server-Manager-*-linux-x86_64.AppImage
# ou
sudo dpkg -i desktop/release/nova-desktop_*_amd64.deb
```

- La compilación Linux **debe** hacerse en Linux: las herramientas AppImage y `dpkg` no existen en Windows. En Windows, solo es posible el instalador `.exe`.
- La aplicación se conecta al servidor de la misma forma: SSH (túnel cifrado) o dirección HTTPS / HTTP.
- Sin aplicación de escritorio, la interfaz sigue accesible en el navegador: es el modo de acceso por defecto del servidor, ver [Instalación](#instalación-en-fedora-server).

---

## Música

La pestaña **Música** lee los archivos de audio del servidor **y las fuentes en línea** (YouTube, Spotify, SoundCloud… mediante `yt-dlp`), con una cola persistente y una reproducción que continúa cuando la interfaz está cerrada. Guía completa: [docs/MUSIQUE.md](docs/MUSIQUE.md).

```bash
sudo ./scripts/install.sh --music-dir /srv/musique   # défaut : /home/nova-admin/Musique
```

- **Motor autónomo** `nova-music.service` (Python + FFmpeg): escucha en **127.0.0.1:8787** solamente, token compartido `NOVA_MUSIC_ENGINE_TOKEN`.
- **Fuentes en línea**: pega un enlace o el nombre de una canción en la sección « Músicas en línea ». `yt-dlp` resuelve el flujo; Spotify aporta el título y la carátula, luego el audio correspondiente se busca en YouTube (DRM). Listas limitadas a 25 títulos. Pistas memorizadas en `/var/lib/nova/music/online.json`.
- **Backend**: retransmite `/api/music/*` tras autenticación, CSRF y permisos. `music.view` lee, `music.manage` actúa (cola, reproducción, importación, fuentes en línea).
- **Salida de audio**: tarjeta de sonido del servidor si existe, si no, decodificación hacia una salida nula (el estado y el progreso siguen siendo reales). La pestaña **Audio** lista las salidas detectadas (`/proc/asound/pcm`) y permite elegir la que reproduce la música; la elección se guarda y se aplica sin reiniciar el servicio.
- **Instalación**: `install.sh` añade ffmpeg/ffprobe y `yt-dlp`, la ACL de la carpeta musical y activa el servicio. Sin `yt-dlp`, la reproducción local sigue disponible y las fuentes en línea se desactivan. `uninstall.sh` nunca borra tus archivos de audio.

---

## NOVA AI Studio (en fabricación)

Módulo de IA integrado en el menú principal, **todavía en fabricación**. Está **cerrado por defecto** y se llama « IA en cours de fabrication ».

**Para verlo:** Ajustes → Interfaz → **Modo Alfa**. El modo Alfa muestra las funciones sin terminar antes que a nadie.

> **Atención:** la versión alfa puede tener todavía errores. No la uses en producción. Un aviso lo recuerda en las páginas de IA.

Cuando el modo Alfa está activo:

- **Editor Python** Monaco, proyectos aislados, terminal Python controlado (sin shell, venv por proyecto, límites de CPU / RAM).
- **Datasets**: importación CSV / JSON / TXT, edición, división.
- **Redes neuronales** multicapa NumPy: clasificación, regresión, entrenamiento en segundo plano (pausa / reanudación / parada), visualización SVG.
- **Modelos**: evaluación, comparación, exportación.
- **Asistente local** determinista: sugiere, nunca aplica automáticamente.
- **Aislamiento de fallos**: un error en un panel o en una página muestra un mensaje local. El menú y el resto de NOVA siguen utilizables (se acabó la pantalla en blanco).
- **IA local Ollama**: ver [docs/LOCAL-AI.md](docs/LOCAL-AI.md).

En el backend Rust, el motor de redes neuronales está escrito en Rust nativo. `python3` sirve para ejecutar los scripts de los proyectos. Guía completa: [docs/AI_STUDIO.md](docs/AI_STUDIO.md).

En el servidor, el módulo sigue pilotado por `NOVA_AI_ENABLED` (activado por defecto en `.env.example`). El modo Alfa es una preferencia de visualización propia de cada usuario.

No se crea ningún proyecto automáticamente: el estudio arranca sin proyecto y tú creas el tuyo. Para recuperar el comportamiento anterior, pon `NOVA_AI_SEED_DEFAULT_PROJECT=true`.

---

## Ayuda IA

NOVA ofrece un botón **Ayuda** (abajo a la izquierda). La IA no vive en NOVA y no añade ningún modelo a la aplicación: se ejecuta en un servicio separado, **https://github.com/benny232-232/nova-help-ai**.

- **Enjambre de agentes**: un enrutador elige el agente útil (`services`, `network`, `ai`, `files`, `diagnostic`, `general`), luego cada agente busca en la guía `knowledge/`.
- **Sin modelo local**: el servicio puede redactar con GitHub Models (`GITHUB_TOKEN` en el lado del servicio). Sin token, devuelve los pasajes de la guía.
- **En el lado de NOVA**: la interfaz llama a `POST /api/help/ask`; el backend (Python y Rust) retransmite hacia `POST /v1/chat` del servicio. Permiso necesario: `system.view`.

Configuración en el servidor, en `/etc/nova/nova.env`:

```bash
NOVA_HELP_AI_URL=http://127.0.0.1:8090
NOVA_HELP_AI_KEY=une-cle-longue-et-aleatoire   # même valeur que NOVA_HELP_API_KEY du service
# NOVA_HELP_AI_TIMEOUT_SECONDS=30
```

Sin `NOVA_HELP_AI_URL`, la ruta responde `503` y el botón muestra « Aide indisponible ».

---

## Modo mantenimiento

Un interruptor global, en la tarjeta **Modo mantenimiento** de la página **Diagnóstico** (permiso `settings.manage`, es decir administrador):

- un **banner** aparece en la parte superior de todas las páginas para todos los usuarios, con el mensaje y el final previsto;
- las **alertas automáticas** de servicios y de recursos quedan **en pausa** (los estados se siguen vigilando, sin notificación);
- el **diagnóstico** añade una recomendación que recuerda el mantenimiento.

El **final automático** (30 min, 1 h, 2 h o ninguno) evita olvidar desactivar el modo.

El estado se guarda en `$NOVA_DATA_DIR/maintenance.json` para que los dos backends (Python y Rust) lean lo mismo. Rutas: `GET /api/maintenance` (`system.view`) y `POST /api/maintenance` (`settings.manage`).

---

## Estado público, diario y reparación

- **Estado público**: la página `/statut` se abre **sin conexión** y muestra el estado activo de los servicios gestionados, la versión y un posible mantenimiento. Lee `GET /api/public/status`, que no expone ni ruta, ni IP, ni cuenta. **Desactivada por defecto**: pon `NOVA_PUBLIC_STATUS=true` en `/etc/nova/nova.env` y reinicia `nova.service`. Sin esta variable, la ruta responde `404` y la página muestra « statut public désactivé ».
- **Diario**: la página `/journal` agrupa los eventos recientes por día (hoy, ayer, más antiguo). Se apoya en las notificaciones ya registradas.
- **Diagnóstico en un clic**: en la página **Diagnóstico**, la tarjeta *Diagnóstico en un clic* lista los servicios gestionados detenidos o en fallo y propone **Iniciar** o **Reiniciar**, con una confirmación. Pide el permiso `services.manage` y usa la ruta existente `POST /api/services/{unit}/action`.

---

## Hardware

La pestaña **Hardware** (página `/hardware`, ruta `GET /api/hardware`, permiso `system.view`) muestra los componentes del servidor:

- **Procesador**: modelo, núcleos físicos, hilos, frecuencia, caché, arquitectura, temperatura;
- **Memoria**: total, usada, disponible, swap;
- **Placa base y BIOS**: máquina, placa, versión y fecha de la BIOS, sistema, núcleo, nombre de host;
- **Discos**: modelo, tamaño, SSD o HDD;
- **Tarjetas gráficas**: `lspci` y `nvidia-smi`;
- **Tarjetas de red**: nombre, dirección MAC, estado.

La lectura es de **solo lectura** y sin privilegio especial: `/proc`, `/sys/class/dmi/id`, luego `lsblk`, `lspci` y `nvidia-smi` si están instalados. Lo que falta se muestra como « — ».

---

## Desarrollo local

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

Cuentas:

```bash
cd rust && NOVA_ADMIN_PASSWORD='...' ./target/release/nova-server create-admin --username admin
./target/release/nova-server list-users
```

---

## Pruebas

La CI de GitHub Actions (`.github/workflows/ci.yml`) ejecuta estas verificaciones en cada push a `main` y en cada pull request: frontend (tipos + build), backend Python (pytest), broker, motor musical y backend Rust (`cargo check` + `cargo test` en Ubuntu). No hace falta ningún secreto.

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

Las pruebas usan adaptadores simulados para systemd y DNF, y servidores RCON / TCP / HTTP **reales**, PTY reales y archivos comprimidos reales.

---

## Seguridad

> Modelo completo: [docs/SECURITY.md](docs/SECURITY.md)

- **Contraseñas**: Argon2id, política de complejidad, bloqueo temporal tras 5 fallos.
- **Sesiones**: tokens de 256 bits con hash en SQLite, cookie `nova_session` HttpOnly / Secure / SameSite=Strict, revocación.
- **CSRF**: token por sesión que se debe enviar en `X-CSRF-Token` para toda mutación.
- **Roles**: `viewer` (lectura), `operator` (acciones), `admin` (usuarios, auditoría, ajustes). Control en el servidor en cada ruta.
- **Root controlado**: 5 helpers, lista blanca de unidades systemd, argumentos validados, ningún `NOPASSWD: ALL`.
- **Secretos**: `.env` y tokens nunca servidos ni guardados en claro, `rcon.password` enmascarado, `/etc/nova/nova.env` en `0640 root:nova`.
- **Red**: HTTPS por defecto, CSP estricta, HSTS cuando TLS está activo, ningún recurso externo cargado por la interfaz.
- **NOVA AI Studio**: permisos `ai.view` y `ai.use`, nunca root, terminal sin shell, venv aislado por proyecto, entorno limpio de todo secreto `NOVA_*`.

---

## Documentación

| Documento | Contenido |
| --- | --- |
| [docs/INSTALL_FEDORA.md](docs/INSTALL_FEDORA.md) | Instalación, TLS / Tailscale, firewalld, SELinux, servicio, resolución de problemas |
| [docs/WINDOWS.md](docs/WINDOWS.md) | Instalador `.exe`, conexión SSH o directa, actualizaciones automáticas |
| [docs/AI_STUDIO.md](docs/AI_STUDIO.md) | Guía completa de NOVA AI Studio |
| [docs/MUSIQUE.md](docs/MUSIQUE.md) | Módulo Música: motor, servicio, API, resolución de problemas |
| [docs/LOCAL-AI.md](docs/LOCAL-AI.md) | IA local Ollama |
| [docs/SECURITY.md](docs/SECURITY.md) | Modelo de amenazas, permisos, helpers, secretos |
| [docs/NEON-DESIGN.md](docs/NEON-DESIGN.md) | Tema NEON, paleta y componentes |
| [docs/AUTH-FEDORA.md](docs/AUTH-FEDORA.md) | Broker root y PAM |
| [docs/AGENT.md](docs/AGENT.md) | Agente y paleta de comandos |

---

## Licencia

[MIT](LICENSE) — Benjamin Cailliez. Uso personal y profesional.
