# NOVA Server Manager

> [Français](README.md) · [English](README.en.md) · [Español](README.es.md) · [Deutsch](README.de.md) · [Italiano](README.it.md) · [Português](README.pt.md) · [Nederlands](README.nl.md) · [Polski](README.pl.md) · [Türkçe](README.tr.md) · [Русский](README.ru.md) · [Українська](README.uk.md) · [日本語](README.ja.md) · **中文**

**从浏览器或 Windows 管理 Fedora 服务器的完整仪表板。**

systemd 服务、真实终端、Minecraft 控制台、Discord 机器人、Playit 隧道、文件、网络、更新、备份、本地 AI：全部集中在一个现代且安全的界面中。

[![MIT 许可证](https://img.shields.io/badge/licence-MIT-blue.svg)](LICENSE)
[![版本 1.1.0 NEON](https://img.shields.io/badge/version-1.1.0%20NEON-7c5cff.svg)](CHANGELOG.md)
[![后端 Rust](https://img.shields.io/badge/backend-Rust%20%2B%20Axum-orange.svg)](rust/)
[![前端 React](https://img.shields.io/badge/frontend-React%20%2B%20TypeScript-61dafb.svg)](frontend/)
[![Windows Electron](https://img.shields.io/badge/windows-Electron%20%2B%20NSIS-2b2e3a.svg)](desktop/)

---

## 为什么选择 NOVA

- **一个工具**，替代十个 SSH 窗口、YAML 文件和系统命令。
- **没有假界面**：每个按钮都调用后端的真实 API。
- **默认安全**：HTTPS、Argon2id、CSRF、角色、审计日志、受限的 root 辅助程序。
- **为 Fedora Server 而设计**：界面由服务器提供，可通过本地网络或 Tailscale 以 HTTPS 访问。
- **也支持 Windows 和 Linux**：Electron 应用支持 SSH 连接和加密隧道，无需开放任何端口。

---

## 目录

- [功能](#功能)
- [架构](#架构)
- [从 GitHub 安装](#从-github-安装)
- [在 Fedora Server 上安装](#在-fedora-server-上安装)
- [Windows 应用](#windows-应用)
- [Linux 应用](#linux-应用)
- [音乐](#音乐)
- [NOVA AI Studio（制作中）](#nova-ai-studio制作中)
- [AI 帮助](#ai-帮助)
- [维护模式](#维护模式)
- [公开状态、日志和修复](#公开状态日志和修复)
- [硬件](#硬件)
- [本地开发](#本地开发)
- [测试](#测试)
- [安全性](#安全性)
- [文档](#文档)
- [许可](#许可)

---

## 功能

| 领域 | NOVA 能做什么 |
| --- | --- |
| **仪表板** | 受管服务的状态、CPU / RAM / 磁盘 / 网络的实时数值、最近活动、告警。 |
| **systemd 服务** | 列表、搜索、详情（PID、运行时间、内存、片段）、启动 / 停止 / 重启（**仅限允许的单元**）、实时日志。 |
| **终端** | 真实 PTY 终端（bash、sh、zsh、fish），多标签页，调整大小，历史，全屏。仅限有权限的角色。 |
| **Minecraft** | 服务器状态、真实 RCON 控制台、快捷命令、编辑 `server.properties`、文件、日志、systemd 操作。 |
| **音乐** | 服务器的音频库与**在线来源**（YouTube、Spotify、SoundCloud 等，通过 `yt-dlp`），持久队列，关闭界面后仍继续播放，导入文件。 |
| **音频** | 列出服务器的音频输出（ALSA 声卡：jack、HDMI 等），并选择音乐使用的输出。 |
| **Discord** | 机器人状态、日志、重启、备份 / 恢复，**从不读取或复制 `.env` 和令牌**。 |
| **Playit** | 隧道状态、公网地址、日志、systemd 操作。 |
| **监控** | 实时与历史图表、进程、温度、网络、RAM / 磁盘告警阈值。 |
| **文件** | 安全的多个根目录浏览器：读取、编辑、上传、下载、重命名、复制、移动、删除、搜索。 |
| **NOVA AI Studio** | **制作中（alpha）**：Python 编辑器、隔离的项目、数据集、NumPy 神经网络、训练、模型、本地助手。默认关闭：见 [NOVA AI Studio](#nova-ai-studio制作中)。 |
| **网络** | 接口、监听端口、Tailscale、firewalld、诊断（ip、route、DNS、ss、nmcli）。 |
| **NOVA 诊断** | 单一报告：健康评分（0-100）、建议、资源、服务、网络和版本。可复制或下载为 Markdown。 |
| **更新** | `dnf check-update`、软件包列表、历史、带跟踪的更新执行。 |
| **备份** | Minecraft 世界、配置、模组、NOVA 配置、Discord 机器人、选定的文件。恢复需要强确认。 |
| **电源** | 延迟或立即关机和重启。强确认：精确文本 + 密码 + 延迟。 |
| **通知** | 持久通知中心（SQLite）、实时流、浏览器和 Windows。 |
| **设置** | 主题 Dark、Light、Midnight、`neon`（默认）、自定义；**语言**标签页（13 种语言：FR、EN、ES、DE、IT、PT、NL、PL、TR、RU、UK、JA、ZH；菜单、页面标题和通用按钮在所有语言中均已翻译；页面正文仅在 FR 和 EN 中完整翻译）；**Alpha 模式**（制作中的功能）；用户、会话、审计；用于从仓库更新 NOVA 的**更新**标签页。 |

### NEON（版本 1.1.0）

- 默认主题 `neon` 和 `neon-light` 变体，对比度由脚本检查。
- **使用 PAM 的 root 代理**：守护进程 `nova-broker`、组 `nova-admin`、`nova-operator`、`nova-viewer`。
- **本地 Ollama AI** 和命令面板（Ctrl+K）。
- 以 Linux 用户身份运行的终端。

详情：[CHANGELOG.md](CHANGELOG.md)、[docs/NEON-DESIGN.md](docs/NEON-DESIGN.md)、[docs/AUTH-FEDORA.md](docs/AUTH-FEDORA.md)、[docs/LOCAL-AI.md](docs/LOCAL-AI.md)。

---

## 架构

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

- **只有一个后端**提供 API、WebSocket、终端和编译后的界面：Rust 可执行文件 `nova-server`（Axum，目录 `rust/`）。Python FastAPI 后端（`backend/`）保留为参考和安装时的回退方案。
- 服务以系统用户 **`nova`** 运行，没有 root shell，也没有密码。
- 特权操作通过 **5 个 root 辅助程序**（参数经过校验）和严格限制的 `sudoers` 列表执行。
- Discord 机器人的目录**从不**出现在文件管理器的根目录中。

### 目录结构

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

## 从 GitHub 安装

有两个程序可以直接从 GitHub 发布版安装 NOVA，无需克隆仓库：

| 系统 | 程序 | 作用 |
| --- | --- | --- |
| **Fedora Server** | `installer-nova-github.sh` | 下载最新发布版（或 `main`），校验压缩包，然后运行 `scripts/install.sh`。 |
| **Windows** | `installer-nova-github.bat` | 下载最新发布版的安装程序 `NOVA-Server-Manager-Setup-*.exe` 并运行它。 |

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

- **私有仓库**：运行前请导出 `GITHUB_TOKEN`（只读令牌，作用域「Contents: read」）。
- Linux 选项：`--repo owner/depot`、`--ref <tag|branche>`、`--keep`、`-h`。Windows 选项：`-Repo`、`-Ref`、`-Check`。
- 现有配置（/etc/nova）和数据（/var/lib/nova）会保留。

---

## 在 Fedora Server 上安装

> 完整指南：[docs/INSTALL_FEDORA.md](docs/INSTALL_FEDORA.md)

```bash
# 1. Copier le dossier du projet sur le serveur Fedora, puis :
cd nova

# 2. Prérequis
sudo dnf install -y python3 python3-pip python3-virtualenv openssl sudo policycoreutils acl

# 3. Installation (ouvre le port 8443/tcp dans firewalld)
sudo ./scripts/install.sh --admin-user nova-admin
#   Mode non interactif : NOVA_ADMIN_PASSWORD='...' sudo -E ./scripts/install.sh
```

最后，脚本会显示访问地址（例如 `https://192.0.2.10:8443`）、管理员账户和建议步骤。

它还会写一份需要填写的摘要：`/etc/nova/nova-installation.txt`。该文件列出 IP 地址、端口、管理员账户、目录（Minecraft、Discord、音乐、文件）以及所有需要手动填写的内容。安装完成后，脚本会显示「INSTALLATION TERMINÉE SUR FEDORA」，然后自动打开这个文件（在终端中用 `less`）。文件中不包含任何密码。

```bash
sudo less /etc/nova/nova-installation.txt
```

- **默认 HTTPS**：自动生成自签名证书。Windows 应用会接受已配置服务器的证书，无需批准任何内容。
- **无证书的 HTTP**（可选）：`sudo ./scripts/install.sh --no-tls`。仅用于可信的本地网络或 Tailscale。
- **幂等**：再次运行 `install.sh` 会更新代码，而不覆盖 `/etc/nova/nova.env`、受管单元和数据库。
- **自定义**：`--minecraft-dir`、`--discord-dir`、`--managed-units`、`--file-roots`、`--port`、`--terminal-cwd`、`--terminal-runas`、`--ai-dir`。见 `sudo ./scripts/install.sh --help`。

### 更新与卸载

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

选项：`--backup <dossier>`、`--deploy-dir`、`--remove-ollama`、`--yes`。卸载程序从不触碰 Minecraft、Discord、Playit 或 Tailscale。

在 Fedora 上校验：`bash scripts/verify-fedora.sh`。

---

## Windows 应用

> 完整指南：[docs/WINDOWS.md](docs/WINDOWS.md)

Windows 应用把 NOVA 界面封装在本机窗口中。有两种连接方式：

- **SSH（推荐）**：地址、端口 22、用户 `nova-admin`、密码或私钥。应用会校验主机密钥，建立到 NOVA 端口的本地隧道，并拒绝被修改的密钥。无需开放任何端口。
- **HTTPS / HTTP 直接地址**：服务器的证书会被自动接受。

```powershell
cd desktop
npm install
npm run dist:win        # génère release\NOVA-Server-Manager-Setup-1.1.1.exe (NSIS x64)
```

无需管理员权限：双击根目录中的 **`construire-installateur.bat`**。启动应用时使用 **`installer-nova.bat`**（需要时安装便携版 Node.js 20），之后使用 **`lancer-nova.bat`**。

- 首次启动：本地窗口 **「连接到服务器」**，包含 **SSH 连接** 标签页（地址 `192.0.2.10`、端口 `22`、用户 `nova-admin`）和 **HTTPS / HTTP 地址** 标签页。这些值只是示例：请替换为你服务器的值。
- 随 Windows 启动、系统通知、F11 全屏、通过 `electron-updater` 从仓库的 GitHub 发布版自动更新（菜单 **文件 → 检查更新…**）。
- 安装程序默认未签名：首次启动时 SmartScreen 可能显示警告。

---

## Linux 应用

同一个 Electron 应用也可以为 Linux 构建：**AppImage**（单一可执行文件）和 **`.deb`** 包，x64。

```bash
# Sur le serveur ou le poste Linux (Node.js 20+, dpkg et fakeroot pour le .deb)
sudo dnf install -y nodejs npm dpkg fakeroot    # Fedora
./construire-installateur-linux.sh
```

结果在 `desktop/release/` 中：`NOVA-Server-Manager-1.1.1-linux-x86_64.AppImage` 和 `nova-desktop_1.1.1_amd64.deb`，以及 `linux-unpacked/` 文件夹。

```bash
chmod +x desktop/release/NOVA-Server-Manager-*-linux-x86_64.AppImage
./desktop/release/NOVA-Server-Manager-*-linux-x86_64.AppImage
# ou
sudo dpkg -i desktop/release/nova-desktop_*_amd64.deb
```

- Linux 构建**必须**在 Linux 上进行：AppImage 工具和 `dpkg` 在 Windows 上不存在。在 Windows 上只能构建 `.exe` 安装程序。
- 应用以相同方式连接服务器：SSH（加密隧道）或 HTTPS / HTTP 地址。
- 没有桌面应用时，界面仍可在浏览器中访问：这是服务器的默认访问方式，见 [在 Fedora Server 上安装](#在-fedora-server-上安装)。

---

## 音乐

**音乐** 标签页播放服务器的音频文件和**在线来源**（YouTube、Spotify、SoundCloud 等，通过 `yt-dlp`），具有持久队列，关闭界面后仍继续播放。完整指南：[docs/MUSIQUE.md](docs/MUSIQUE.md)。

```bash
sudo ./scripts/install.sh --music-dir /srv/musique   # défaut : /home/nova-admin/Musique
```

- **独立引擎** `nova-music.service`（Python + FFmpeg）：只监听 **127.0.0.1:8787**，使用共享令牌 `NOVA_MUSIC_ENGINE_TOKEN`。
- **在线来源**：在「在线音乐」区域粘贴链接或歌曲名。`yt-dlp` 解析流；Spotify 提供标题和封面，然后在 YouTube 上找到对应的音频（DRM）。播放列表最多 25 首。曲目记录在 `/var/lib/nova/music/online.json`。
- **后端**：在认证、CSRF 和权限校验后转发 `/api/music/*`。`music.view` 读取，`music.manage` 执行操作（队列、播放、导入、在线来源）。
- **音频输出**：存在服务器的声卡就用它，否则解码到空输出（状态和进度保持真实）。**音频** 标签页列出检测到的输出（`/proc/asound/pcm`），可选择播放音乐的输出；选择会被保存并在不重启服务的情况下生效。
- **安装**：`install.sh` 添加 ffmpeg/ffprobe 和 `yt-dlp`，设置音乐目录的 ACL 并启用服务。没有 `yt-dlp` 时本地播放仍然可用，在线来源被禁用。`uninstall.sh` 从不删除你的音频文件。

---

## NOVA AI Studio（制作中）

集成在主菜单中的 AI 模块，**仍在制作中**。它**默认关闭**，名称为「IA en cours de fabrication」。

**要查看它：** 设置 → 界面 → **Alpha 模式**。Alpha 模式会比其他所有人先显示未完成的功能。

> **注意：** alpha 版本可能仍有缺陷。不要在生产环境中使用。AI 页面中会有横幅提醒。

启用 Alpha 模式后：

- Monaco **Python 编辑器**、隔离的项目、受控的 Python 终端（无 shell，每个项目独立 venv，CPU / RAM 限制）。
- **数据集**：导入 CSV / JSON / TXT，编辑，切分。
- NumPy 多层**神经网络**：分类、回归、后台训练（暂停 / 继续 / 停止）、SVG 可视化。
- **模型**：评估、比较、导出。
- 确定性的**本地助手**：只提供建议，从不自动应用。
- **故障隔离**：某个面板或页面出错时只显示本地消息。菜单和 NOVA 的其他部分仍可使用（不再出现白屏）。
- **本地 Ollama AI**：见 [docs/LOCAL-AI.md](docs/LOCAL-AI.md)。

在 Rust 后端中，神经网络引擎用原生 Rust 编写。`python3` 用于运行项目的脚本。完整指南：[docs/AI_STUDIO.md](docs/AI_STUDIO.md)。

在服务器端，该模块由 `NOVA_AI_ENABLED` 控制（在 `.env.example` 中默认开启）。Alpha 模式是每个用户自己的显示偏好。

不会自动创建项目：工作室启动时没有项目，由你自己创建。要恢复以前的行为，请设置 `NOVA_AI_SEED_DEFAULT_PROJECT=true`。

---

## AI 帮助

NOVA 提供一个 **帮助** 按钮（左下角）。AI 不在 NOVA 内部，也不会给应用添加任何模型：它运行在一个独立服务中，**https://github.com/benny232-232/nova-help-ai**。

- **代理集群**：路由器选择有用的代理（`services`、`network`、`ai`、`files`、`diagnostic`、`general`），然后每个代理在 `knowledge/` 指南中查找。
- **没有本地模型**：服务可以用 GitHub Models（服务端的 `GITHUB_TOKEN`）撰写回答。没有令牌时，它返回指南中的段落。
- **NOVA 端**：界面调用 `POST /api/help/ask`；后端（Python 和 Rust）转发到服务的 `POST /v1/chat`。需要权限：`system.view`。

在服务器的 `/etc/nova/nova.env` 中配置：

```bash
NOVA_HELP_AI_URL=http://127.0.0.1:8090
NOVA_HELP_AI_KEY=une-cle-longue-et-aleatoire   # même valeur que NOVA_HELP_API_KEY du service
# NOVA_HELP_AI_TIMEOUT_SECONDS=30
```

没有 `NOVA_HELP_AI_URL` 时，路由返回 `503`，按钮显示「Aide indisponible」。

---

## 维护模式

**诊断** 页面中 **维护模式** 卡片里的全局开关（权限 `settings.manage`，即管理员）：

- 在所有页面顶部向所有用户显示**横幅**，包含消息和预计结束时间；
- 服务和资源的**自动告警**被**暂停**（状态仍被跟踪，但不发送通知）；
- **诊断** 中会增加一条提醒维护的建议。

**自动结束**（30 分钟、1 小时、2 小时或无）可以避免忘记关闭该模式。

状态保存在 `$NOVA_DATA_DIR/maintenance.json`，以便两个后端（Python 和 Rust）读取相同内容。路由：`GET /api/maintenance`（`system.view`）和 `POST /api/maintenance`（`settings.manage`）。

---

## 公开状态、日志和修复

- **公开状态**：页面 `/statut` **无需登录**即可打开，显示受管服务的运行状态、版本以及可能的维护。它读取 `GET /api/public/status`，不暴露路径、IP 或账户。**默认禁用**：在 `/etc/nova/nova.env` 中设置 `NOVA_PUBLIC_STATUS=true`，然后重启 `nova.service`。没有该变量时，路由返回 `404`，页面显示「statut public désactivé」。
- **日志**：页面 `/journal` 按天（今天、昨天、更早）汇总最近的事件。它基于已保存的通知。
- **一键诊断**：**诊断** 页面中的 *Diagnostic en un clic* 卡片列出已停止或失败的受管服务，并在确认后提供 **启动** 或 **重启**。需要权限 `services.manage`，并使用现有路由 `POST /api/services/{unit}/action`。

---

## 硬件

**硬件** 标签页（页面 `/hardware`，路由 `GET /api/hardware`，权限 `system.view`）显示服务器的部件：

- **处理器**：型号、物理核心、线程、频率、缓存、架构、温度；
- **内存**：总量、已用、可用、交换；
- **主板与 BIOS**：机器、主板、BIOS 版本与日期、系统、内核、主机名；
- **磁盘**：型号、容量、SSD 或 HDD；
- **显卡**：`lspci` 和 `nvidia-smi`；
- **网卡**：名称、MAC 地址、状态。

读取是**只读**的，不需要特殊权限：`/proc`、`/sys/class/dmi/id`，以及已安装时的 `lsblk`、`lspci` 和 `nvidia-smi`。缺失的内容显示为「—」。

---

## 本地开发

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

账户：

```bash
cd rust && NOVA_ADMIN_PASSWORD='...' ./target/release/nova-server create-admin --username admin
./target/release/nova-server list-users
```

---

## 测试

GitHub Actions 的 CI（`.github/workflows/ci.yml`）在每次推送到 `main` 以及每个 pull request 时运行以下检查：前端（类型 + 构建）、Python 后端（pytest）、broker、音乐引擎和 Rust 后端（在 Ubuntu 上执行 `cargo check` + `cargo test`）。不需要任何密钥。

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

测试使用 systemd 和 DNF 的模拟适配器，以及**真实的** RCON / TCP / HTTP 服务器、真实的 PTY 和真实的压缩包。

---

## 安全性

> 完整模型：[docs/SECURITY.md](docs/SECURITY.md)

- **密码**：Argon2id、复杂度策略、连续 5 次失败后临时锁定。
- **会话**：256 位令牌在 SQLite 中哈希存储，cookie `nova_session` 为 HttpOnly / Secure / SameSite=Strict，可撤销。
- **CSRF**：每个会话一个令牌，所有修改操作都要在 `X-CSRF-Token` 中回传。
- **角色**：`viewer`（读取）、`operator`（操作）、`admin`（用户、审计、设置）。每个路由都在服务端校验。
- **受控 root**：5 个辅助程序、systemd 单元允许清单、参数校验，绝无 `NOPASSWD: ALL`。
- **密钥**：`.env` 和令牌从不被提供或明文保存，`rcon.password` 被遮蔽，`/etc/nova/nova.env` 为 `0640 root:nova`。
- **网络**：默认 HTTPS、严格 CSP、启用 TLS 时使用 HSTS，界面不加载任何外部资源。
- **NOVA AI Studio**：权限 `ai.view` 和 `ai.use`，从不使用 root，终端无 shell，每个项目独立 venv，环境清除所有 `NOVA_*` 密钥。

---

## 文档

| 文档 | 内容 |
| --- | --- |
| [docs/INSTALL_FEDORA.md](docs/INSTALL_FEDORA.md) | 安装、TLS / Tailscale、firewalld、SELinux、服务、故障排查 |
| [docs/WINDOWS.md](docs/WINDOWS.md) | `.exe` 安装程序、SSH 或直接连接、自动更新 |
| [docs/AI_STUDIO.md](docs/AI_STUDIO.md) | NOVA AI Studio 完整指南 |
| [docs/MUSIQUE.md](docs/MUSIQUE.md) | 音乐模块：引擎、服务、API、故障排查 |
| [docs/LOCAL-AI.md](docs/LOCAL-AI.md) | 本地 Ollama AI |
| [docs/SECURITY.md](docs/SECURITY.md) | 威胁模型、权限、辅助程序、密钥 |
| [docs/NEON-DESIGN.md](docs/NEON-DESIGN.md) | NEON 主题、调色板和组件 |
| [docs/AUTH-FEDORA.md](docs/AUTH-FEDORA.md) | root 代理与 PAM |
| [docs/AGENT.md](docs/AGENT.md) | 代理与命令面板 |

---

## 许可

[MIT](LICENSE) — Benjamin Cailliez。个人和专业用途。
