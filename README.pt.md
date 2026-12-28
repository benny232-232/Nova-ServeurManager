# NOVA Server Manager

> [Français](README.md) · [English](README.en.md) · [Español](README.es.md) · [Deutsch](README.de.md) · [Italiano](README.it.md) · **Português** · [Nederlands](README.nl.md) · [Polski](README.pl.md) · [Türkçe](README.tr.md) · [Русский](README.ru.md) · [Українська](README.uk.md) · [日本語](README.ja.md) · [中文](README.zh.md)

**O painel completo para administrar um servidor Fedora pelo navegador ou pelo Windows.**

Serviços systemd, terminal real, consola Minecraft, bot Discord, túnel Playit, ficheiros, rede, atualizações, cópias de segurança, IA local: tudo reunido numa interface única, moderna e segura.

[![Licença MIT](https://img.shields.io/badge/licence-MIT-blue.svg)](LICENSE)
[![Versão 1.1.0 NEON](https://img.shields.io/badge/version-1.1.0%20NEON-7c5cff.svg)](CHANGELOG.md)
[![Backend Rust](https://img.shields.io/badge/backend-Rust%20%2B%20Axum-orange.svg)](rust/)
[![Frontend React](https://img.shields.io/badge/frontend-React%20%2B%20TypeScript-61dafb.svg)](frontend/)
[![Windows Electron](https://img.shields.io/badge/windows-Electron%20%2B%20NSIS-2b2e3a.svg)](desktop/)

---

## Por que usar o NOVA?

- **Uma só ferramenta** no lugar de dez janelas SSH, ficheiros YAML e comandos de sistema.
- **Zero maquete** : cada botão chama uma API real do backend.
- **Seguro por defeito** : HTTPS, Argon2id, CSRF, funções, registo de auditoria, helpers root limitados.
- **Pensado para Fedora Server** : a interface é servida pelo servidor, acessível por HTTPS na rede local ou por Tailscale.
- **Também em Windows e Linux** : uma aplicação Electron com ligação SSH e túnel cifrado, sem abrir nenhuma porta.

---

## Índice

- [Funcionalidades](#funcionalidades)
- [Arquitetura](#arquitetura)
- [Instalação a partir do GitHub](#instalação-a-partir-do-github)
- [Instalação no Fedora Server](#instalação-no-fedora-server)
- [Aplicação Windows](#aplicação-windows)
- [Aplicação Linux](#aplicação-linux)
- [Música](#música)
- [NOVA AI Studio (em desenvolvimento)](#nova-ai-studio-em-desenvolvimento)
- [Ajuda com IA](#ajuda-com-ia)
- [Modo de manutenção](#modo-de-manutenção)
- [Status público, diário e reparos](#status-público-diário-e-reparos)
- [Hardware](#hardware)
- [Desenvolvimento local](#desenvolvimento-local)
- [Testes](#testes)
- [Segurança](#segurança)
- [Documentação](#documentação)
- [Licença](#licença)

---

## Funcionalidades

| Domínio | O que o NOVA faz |
| --- | --- |
| **Painel** | Estado dos serviços geridos, CPU / RAM / disco / rede em tempo real, atividade recente, alertas. |
| **Serviços systemd** | Lista, pesquisa, detalhe (PID, uptime, memória, fragment), arranque / paragem / reinício **limitados às unidades autorizadas**, registos em direto. |
| **Terminal** | Terminal PTY real (bash, sh, zsh, fish) com vários separadores, redimensionamento, histórico, ecrã inteiro, para as funções autorizadas. |
| **Minecraft** | Estado do servidor, consola RCON real, comandos rápidos, edição de `server.properties`, ficheiros, registos, ações systemd. |
| **Música** | Biblioteca áudio do servidor, fontes online (YouTube, Spotify, SoundCloud… via `yt-dlp`), fila persistente, reprodução contínua por um serviço dedicado mesmo com a interface fechada, importação de ficheiros. |
| **Áudio** | Lista das saídas de áudio do servidor (placas de som ALSA: jack, HDMI…) e escolha da saída usada pela música. |
| **Discord** | Estado do bot, registos, reinício, cópia de segurança / restauro **sem nunca ler nem copiar `.env` ou os tokens**. |
| **Playit** | Estado do túnel, endereço público, registos, ações systemd. |
| **Monitorização** | Gráficos em tempo real e históricos, processos, temperaturas, rede, limiares de alerta de RAM / disco. |
| **Ficheiros** | Navegador multi-raiz seguro: leitura, edição, upload, descarregamento, renomeação, cópia, movimento, eliminação, pesquisa. |
| **NOVA AI Studio** | **Em desenvolvimento (alpha)** : editor Python, projetos isolados, datasets, redes neuronais NumPy, treino, modelos, assistente local. Fechado por defeito: ver [NOVA AI Studio](#nova-ai-studio-em-desenvolvimento). |
| **Rede** | Interfaces, portas à escuta, Tailscale, firewalld, diagnósticos (ip, route, DNS, ss, nmcli). |
| **Diagnóstico NOVA** | Relatório único: nota de saúde (0-100), recomendações, recursos, serviços, rede e versão. Cópia ou descarregamento em Markdown. |
| **Atualizações** | `dnf check-update`, lista dos pacotes, histórico, lançamento das atualizações com acompanhamento. |
| **Cópias de segurança** | Mundo Minecraft, configuração, mods, configuração NOVA, bot Discord, ficheiros escolhidos. Restauro com confirmação forte. |
| **Energia** | Desligamento e reinício diferidos ou imediatos. Confirmação forte: texto exato + palavra-passe + atraso. |
| **Notificações** | Centro persistente (SQLite), fluxo em tempo real, navegador e Windows. |
| **Definições** | Temas Dark, Light, Midnight, `neon` (por defeito), personalizado ; separador **Idioma** (13 idiomas: FR, EN, ES, DE, IT, PT, NL, PL, TR, RU, UK, JA, ZH ; menus, títulos de página e botões comuns traduzidos em todo o lado ; conteúdo das páginas totalmente traduzido apenas em FR e EN) ; **modo Alpha** (funções em desenvolvimento) ; utilizadores, sessões, auditoria ; separador **Atualização** para atualizar o NOVA a partir do repositório git. |

### NEON (versão 1.1.0)

- Tema `neon` por defeito e variante `neon-light`, contraste verificado por script.
- **Broker root com PAM** : daemon `nova-broker`, grupos `nova-admin`, `nova-operator`, `nova-viewer`.
- **IA local Ollama** e paleta de comandos (Ctrl+K).
- Terminal com a identidade do utilizador Linux.

Detalhes: [CHANGELOG.md](CHANGELOG.md), [docs/NEON-DESIGN.md](docs/NEON-DESIGN.md), [docs/AUTH-FEDORA.md](docs/AUTH-FEDORA.md), [docs/LOCAL-AI.md](docs/LOCAL-AI.md).

---

## Arquitetura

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

- **Um só backend** serve a API, os WebSockets, o terminal e a interface compilada: o executável Rust `nova-server` (Axum, pasta `rust/`). O backend Python FastAPI (`backend/`) continua a ser a referência e o recurso de reserva da instalação.
- O serviço corre com o utilizador de sistema **`nova`**, sem shell root e sem palavra-passe.
- As ações privilegiadas passam por **5 helpers root** com argumentos validados e uma lista `sudoers` estritamente limitada.
- A pasta do bot Discord **nunca** está nas raízes do gestor de ficheiros.

### Estrutura de pastas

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

## Instalação a partir do GitHub

Dois programas instalam o NOVA diretamente a partir das releases GitHub, sem clonar o repositório:

| Sistema | Programa | O que faz |
| --- | --- | --- |
| **Fedora Server** | `installer-nova-github.sh` | Descarrega a última release (ou `main`), verifica o arquivo e depois lança `scripts/install.sh`. |
| **Windows** | `installer-nova-github.bat` | Descarrega o instalador `NOVA-Server-Manager-Setup-*.exe` da última release e lança-o. |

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

- **Repositório privado** : exporte `GITHUB_TOKEN` (token só de leitura, âmbito « Contents: read ») antes de lançar o programa.
- Opções Linux: `--repo owner/depot`, `--ref <tag|branche>`, `--keep`, `-h`. Opções Windows: `-Repo`, `-Ref`, `-Check`.
- A configuração existente (/etc/nova) e os dados (/var/lib/nova) são conservados.

---

## Instalação no Fedora Server

> Guia completo: [docs/INSTALL_FEDORA.md](docs/INSTALL_FEDORA.md)

```bash
# 1. Copier le dossier du projet sur le serveur Fedora, puis :
cd nova

# 2. Prérequis
sudo dnf install -y python3 python3-pip python3-virtualenv openssl sudo policycoreutils acl

# 3. Installation (ouvre le port 8443/tcp dans firewalld)
sudo ./scripts/install.sh --admin-user nova-admin
#   Mode non interactif : NOVA_ADMIN_PASSWORD='...' sudo -E ./scripts/install.sh
```

No fim, o script mostra o endereço de acesso (por exemplo `https://192.0.2.10:8443`), a conta de administrador e os passos recomendados.

Escreve também um resumo a preencher: `/etc/nova/nova-installation.txt`. Este ficheiro lista o endereço IP, a porta, a conta admin, as pastas (Minecraft, Discord, música, ficheiros) e tudo o que falta indicar à mão. Quando a instalação termina, o script mostra « INSTALLATION TERMINÉE SUR FEDORA » e depois abre esse ficheiro automaticamente (com `less` num terminal). Não contém nenhuma palavra-passe.

```bash
sudo less /etc/nova/nova-installation.txt
```

- **HTTPS por defeito** : certificado autoassinado gerado automaticamente. A aplicação Windows aceita o certificado do servidor configurado: nada para aprovar.
- **HTTP sem certificado** (opcional): `sudo ./scripts/install.sh --no-tls`. A reservar à rede local de confiança ou ao Tailscale.
- **Idempotente** : relançar `install.sh` atualiza o código sem substituir `/etc/nova/nova.env`, as unidades geridas nem a base de dados.
- **Personalização** : `--minecraft-dir`, `--discord-dir`, `--managed-units`, `--file-roots`, `--port`, `--terminal-cwd`, `--terminal-runas`, `--ai-dir`. Ver `sudo ./scripts/install.sh --help`.

### Atualização e desinstalação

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

Opções: `--backup <dossier>`, `--deploy-dir`, `--remove-ollama`, `--yes`. O desinstalador nunca toca no Minecraft, no Discord, no Playit nem no Tailscale.

Verificação no Fedora: `bash scripts/verify-fedora.sh`.

---

## Aplicação Windows

> Guia completo: [docs/WINDOWS.md](docs/WINDOWS.md)

A aplicação Windows inclui a interface NOVA numa janela nativa. Dois modos de ligação:

- **SSH (recomendado)** : endereço, porta 22, utilizador `nova-admin`, palavra-passe ou chave privada. A aplicação verifica a chave do servidor, cria um túnel local para a porta do NOVA e recusa uma chave modificada. Nenhuma porta a abrir.
- **Endereço direto HTTPS / HTTP** : certificado do servidor aceite automaticamente.

```powershell
cd desktop
npm install
npm run dist:win        # génère release\NOVA-Server-Manager-Setup-1.1.1.exe (NSIS x64)
```

Sem direitos de administrador: faça duplo clique em **`construire-installateur.bat`** na raiz. Para lançar a aplicação: **`installer-nova.bat`** (instala o Node.js 20 portátil se for preciso), depois **`lancer-nova.bat`** nos arranques seguintes.

- Primeiro arranque: ecrã local **« Ligação ao servidor »** com os separadores **Ligação SSH** (endereço `192.0.2.10`, porta `22`, utilizador `nova-admin`) e **Endereço HTTPS / HTTP**. Estes valores são exemplos: substitua-os pelos do seu servidor.
- Arranque automático com o Windows, notificações do sistema, ecrã inteiro F11, atualizações automáticas via `electron-updater` a partir das releases GitHub do repositório (menu **Ficheiro → Procurar atualizações…**).
- O instalador não está assinado por defeito: o SmartScreen pode mostrar um aviso no primeiro arranque.

---

## Aplicação Linux

A mesma aplicação Electron compila-se para Linux: **AppImage** (executável único) e pacote **`.deb`**, em x64.

```bash
# Sur le serveur ou le poste Linux (Node.js 20+, dpkg et fakeroot pour le .deb)
sudo dnf install -y nodejs npm dpkg fakeroot    # Fedora
./construire-installateur-linux.sh
```

Resultado em `desktop/release/` : `NOVA-Server-Manager-1.1.1-linux-x86_64.AppImage` e `nova-desktop_1.1.1_amd64.deb`, mais a pasta `linux-unpacked/`.

```bash
chmod +x desktop/release/NOVA-Server-Manager-*-linux-x86_64.AppImage
./desktop/release/NOVA-Server-Manager-*-linux-x86_64.AppImage
# ou
sudo dpkg -i desktop/release/nova-desktop_*_amd64.deb
```

- A compilação Linux **deve** ser feita em Linux: as ferramentas AppImage e `dpkg` não existem no Windows. No Windows, só é possível o instalador `.exe`.
- A aplicação liga-se ao servidor da mesma forma: SSH (túnel cifrado) ou endereço HTTPS / HTTP.
- Sem aplicação de ambiente de trabalho, a interface continua acessível no navegador: é o modo de acesso por defeito do servidor, ver [Instalação](#instalação-no-fedora-server).

---

## Música

O separador **Música** lê os ficheiros áudio do servidor **e as fontes online** (YouTube, Spotify, SoundCloud… via `yt-dlp`), com uma fila persistente e uma reprodução que continua quando a interface está fechada. Guia completo: [docs/MUSIQUE.md](docs/MUSIQUE.md).

```bash
sudo ./scripts/install.sh --music-dir /srv/musique   # défaut : /home/nova-admin/Musique
```

- **Motor autónomo** `nova-music.service` (Python + FFmpeg): escuta **127.0.0.1:8787** apenas, token partilhado `NOVA_MUSIC_ENGINE_TOKEN`.
- **Fontes online** : cole um link ou o nome de uma música na secção « Músicas online ». O `yt-dlp` resolve o fluxo; o Spotify fornece título e capa, depois o áudio correspondente é encontrado no YouTube (DRM). Listas limitadas a 25 faixas. Faixas memorizadas em `/var/lib/nova/music/online.json`.
- **Backend** : reencaminha `/api/music/*` após autenticação, CSRF e permissões. `music.view` lê, `music.manage` age (fila, reprodução, importação, fontes online).
- **Saída de áudio** : placa de som do servidor se existir, senão descodificação para uma saída nula (o estado e o progresso continuam reais). O separador **Áudio** lista as saídas detetadas (`/proc/asound/pcm`) e permite escolher a que reproduz a música; a escolha é guardada e aplicada sem reiniciar o serviço.
- **Instalação** : `install.sh` acrescenta ffmpeg/ffprobe e `yt-dlp`, a ACL da pasta musical e ativa o serviço. Sem `yt-dlp`, a reprodução local continua disponível e as fontes online desativam-se. `uninstall.sh` nunca elimina os seus ficheiros áudio.

---

## NOVA AI Studio (em desenvolvimento)

Módulo de IA integrado no menu principal, **ainda em desenvolvimento**. Está **fechado por defeito** e chama-se « IA em desenvolvimento ».

**Para o ver:** Definições → Interface → **Modo Alpha**. O modo Alpha mostra as funções não terminadas antes de todos.

> **Atenção:** a versão alpha pode ainda ter bugs. Não a utilize em produção. Uma faixa lembra-o nas páginas de IA.

Quando o modo Alpha está ativo:

- **Editor Python** Monaco, projetos isolados, terminal Python controlado (sem shell, venv por projeto, limites CPU / RAM).
- **Datasets** : importação CSV / JSON / TXT, edição, divisão.
- **Redes neuronais** multicamada NumPy: classificação, regressão, treino em segundo plano (pausa / retoma / paragem), visualização SVG.
- **Modelos** : avaliação, comparação, exportação.
- **Assistente local** determinista: sugere, nunca aplica automaticamente.
- **Isolamento de falhas** : um erro num painel ou numa página mostra uma mensagem local. O menu e o resto do NOVA continuam utilizáveis (fim do ecrã branco).
- **IA local Ollama** : ver [docs/LOCAL-AI.md](docs/LOCAL-AI.md).

No backend Rust, o motor de redes neuronais está escrito em Rust nativo. `python3` serve para executar os scripts dos projetos. Guia completo: [docs/AI_STUDIO.md](docs/AI_STUDIO.md).

Do lado do servidor, o módulo continua pilotado por `NOVA_AI_ENABLED` (ativado por defeito em `.env.example`). O modo Alpha é uma preferência de visualização própria de cada utilizador.

Nenhum projeto é criado automaticamente: o estúdio arranca sem projeto e você cria o seu. Para recuperar o comportamento antigo, coloque `NOVA_AI_SEED_DEFAULT_PROJECT=true`.

---

## Ajuda com IA

O NOVA propõe um botão **Ajuda** (em baixo à esquerda). A IA não vive dentro do NOVA e não acrescenta nenhum modelo à aplicação: corre num serviço separado, **https://github.com/benny232-232/nova-help-ai**.

- **Enxame de agentes** : um router escolhe o agente útil (`services`, `network`, `ai`, `files`, `diagnostic`, `general`), e depois cada agente procura no guia `knowledge/`.
- **Sem modelo local** : o serviço pode redigir com GitHub Models (`GITHUB_TOKEN` do lado do serviço). Sem token, devolve as passagens do guia.
- **Do lado do NOVA** : a interface chama `POST /api/help/ask` ; o backend (Python e Rust) reencaminha para `POST /v1/chat` do serviço. Permissão necessária: `system.view`.

Configuração no servidor, em `/etc/nova/nova.env`:

```bash
NOVA_HELP_AI_URL=http://127.0.0.1:8090
NOVA_HELP_AI_KEY=une-cle-longue-et-aleatoire   # même valeur que NOVA_HELP_API_KEY du service
# NOVA_HELP_AI_TIMEOUT_SECONDS=30
```

Sem `NOVA_HELP_AI_URL`, a rota responde `503` e o botão mostra « Aide indisponible ».

---

## Modo de manutenção

Um interruptor global, no cartão **Modo de manutenção** da página **Diagnóstico** (permissão `settings.manage`, portanto administrador):

- uma **faixa** aparece no topo de todas as páginas para todos os utilizadores, com a mensagem e o fim previsto;
- os **alertas automáticos** de serviços e de recursos ficam **em pausa** (os estados continuam a ser seguidos, sem notificação);
- o **diagnóstico** acrescenta uma recomendação que lembra a manutenção.

O **fim automático** (30 min, 1 h, 2 h ou nenhum) evita esquecer desligar o modo.

O estado é guardado em `$NOVA_DATA_DIR/maintenance.json` para que os dois backends (Python e Rust) leiam a mesma coisa. Rotas: `GET /api/maintenance` (`system.view`) e `POST /api/maintenance` (`settings.manage`).

---

## Status público, diário e reparos

- **Status público** : a página `/statut` abre **sem ligação** e mostra o estado ativo dos serviços geridos, a versão e uma eventual manutenção. Lê `GET /api/public/status`, que não expõe nem caminho, nem IP, nem conta. **Desativada por defeito**: coloque `NOVA_PUBLIC_STATUS=true` em `/etc/nova/nova.env` e depois reinicie `nova.service`. Sem esta variável, a rota responde `404` e a página mostra « statut public désactivé ».
- **Diário** : a página `/journal` agrupa os eventos recentes por dia (hoje, ontem, mais antigo). Baseia-se nas notificações já registadas.
- **Diagnóstico num clique** : na página **Diagnóstico**, o cartão *Diagnóstico num clique* lista os serviços geridos parados ou em falha e propõe **Iniciar** ou **Reiniciar**, com uma confirmação. Pede a permissão `services.manage` e usa a rota existente `POST /api/services/{unit}/action`.

---

## Hardware

O separador **Hardware** (página `/hardware`, rota `GET /api/hardware`, permissão `system.view`) mostra os componentes do servidor:

- **Processador** : modelo, núcleos físicos, threads, frequência, cache, arquitetura, temperatura ;
- **Memória** : total, usada, disponível, swap ;
- **Placa-mãe e BIOS** : máquina, placa, versão e data da BIOS, sistema, kernel, nome do anfitrião ;
- **Discos** : modelo, tamanho, SSD ou HDD ;
- **Placas gráficas** : `lspci` e `nvidia-smi` ;
- **Placas de rede** : nome, endereço MAC, estado.

A leitura é **só de leitura** e sem privilégio especial: `/proc`, `/sys/class/dmi/id`, depois `lsblk`, `lspci` e `nvidia-smi` se estiverem instalados. O que falta aparece como « — ».

---

## Desenvolvimento local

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

Contas:

```bash
cd rust && NOVA_ADMIN_PASSWORD='...' ./target/release/nova-server create-admin --username admin
./target/release/nova-server list-users
```

---

## Testes

O CI GitHub Actions (`.github/workflows/ci.yml`) lança estas verificações a cada push em `main` e a cada pull request: frontend (tipos + build), backend Python (pytest), broker, motor musical e backend Rust (`cargo check` + `cargo test` em Ubuntu). Nenhum segredo é necessário.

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

Os testes usam adaptadores simulados para systemd e DNF, e **verdadeiros** servidores RCON / TCP / HTTP, verdadeiros PTY e verdadeiros arquivos.

---

## Segurança

> Modelo completo: [docs/SECURITY.md](docs/SECURITY.md)

- **Palavras-passe** : Argon2id, política de complexidade, bloqueio temporário após 5 falhas.
- **Sessões** : tokens de 256 bits com hash em SQLite, cookie `nova_session` HttpOnly / Secure / SameSite=Strict, revogação.
- **CSRF** : token por sessão a devolver em `X-CSRF-Token` para qualquer alteração.
- **Funções** : `viewer` (leitura), `operator` (ações), `admin` (utilizadores, auditoria, definições). Controlo do lado do servidor em cada rota.
- **Root controlado** : 5 helpers, allowlist das unidades systemd, argumentos validados, nenhum `NOPASSWD: ALL`.
- **Segredos** : `.env` e tokens nunca servidos nem guardados em claro, `rcon.password` mascarado, `/etc/nova/nova.env` em `0640 root:nova`.
- **Rede** : HTTPS por defeito, CSP estrita, HSTS quando o TLS está ativo, nenhum recurso externo carregado pela interface.
- **NOVA AI Studio** : permissões `ai.view` e `ai.use`, nunca root, terminal sem shell, venv isolado por projeto, ambiente limpo de qualquer segredo `NOVA_*`.

---

## Documentação

| Documento | Conteúdo |
| --- | --- |
| [docs/INSTALL_FEDORA.md](docs/INSTALL_FEDORA.md) | Instalação, TLS / Tailscale, firewalld, SELinux, serviço, resolução de problemas |
| [docs/WINDOWS.md](docs/WINDOWS.md) | Instalador `.exe`, ligação SSH ou direta, atualizações automáticas |
| [docs/AI_STUDIO.md](docs/AI_STUDIO.md) | Guia completo do NOVA AI Studio |
| [docs/MUSIQUE.md](docs/MUSIQUE.md) | Módulo Música: motor, serviço, API, resolução de problemas |
| [docs/LOCAL-AI.md](docs/LOCAL-AI.md) | IA local Ollama |
| [docs/SECURITY.md](docs/SECURITY.md) | Modelo de ameaças, permissões, helpers, segredos |
| [docs/NEON-DESIGN.md](docs/NEON-DESIGN.md) | Tema NEON, paleta e componentes |
| [docs/AUTH-FEDORA.md](docs/AUTH-FEDORA.md) | Broker root e PAM |
| [docs/AGENT.md](docs/AGENT.md) | Agente e paleta de comandos |

---

## Licença

[MIT](LICENSE) — Benjamin Cailliez. Uso pessoal e profissional.
