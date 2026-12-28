# NOVA Server Manager

> [Français](README.md) · [English](README.en.md) · [Español](README.es.md) · [Deutsch](README.de.md) · [Italiano](README.it.md) · [Português](README.pt.md) · [Nederlands](README.nl.md) · [Polski](README.pl.md) · [Türkçe](README.tr.md) · [Русский](README.ru.md) · [Українська](README.uk.md) · **日本語** · [中文](README.zh.md)

**ブラウザまたは Windows から Fedora サーバーを管理するための総合ダッシュボード。**

systemd サービス、本物のターミナル、Minecraft コンソール、Discord ボット、Playit トンネル、ファイル、ネットワーク、更新、バックアップ、ローカル AI。すべてを 1 つのモダンで安全なインターフェースにまとめました。

[![ライセンス MIT](https://img.shields.io/badge/licence-MIT-blue.svg)](LICENSE)
[![バージョン 1.1.0 NEON](https://img.shields.io/badge/version-1.1.0%20NEON-7c5cff.svg)](CHANGELOG.md)
[![バックエンド Rust](https://img.shields.io/badge/backend-Rust%20%2B%20Axum-orange.svg)](rust/)
[![フロントエンド React](https://img.shields.io/badge/frontend-React%20%2B%20TypeScript-61dafb.svg)](frontend/)
[![Windows Electron](https://img.shields.io/badge/windows-Electron%20%2B%20NSIS-2b2e3a.svg)](desktop/)

---

## NOVA を使う理由

- SSH ウィンドウ、YAML ファイル、システムコマンドを 10 個並べる代わりに **1 つのツール**。
- **モックなし**：すべてのボタンはバックエンドの実際の API を呼びます。
- **既定で安全**：HTTPS、Argon2id、CSRF、ロール、監査ログ、制限された root ヘルパー。
- **Fedora Server 向けに設計**：インターフェースはサーバーから配信され、ローカルネットワークまたは Tailscale 経由で HTTPS で利用できます。
- **Windows と Linux にも対応**：Electron アプリが SSH 接続と暗号化トンネルを提供し、ポートを開く必要はありません。

---

## 目次

- [機能](#機能)
- [アーキテクチャ](#アーキテクチャ)
- [GitHub からのインストール](#github-からのインストール)
- [Fedora Server へのインストール](#fedora-server-へのインストール)
- [Windows アプリケーション](#windows-アプリケーション)
- [Linux アプリケーション](#linux-アプリケーション)
- [音楽](#音楽)
- [NOVA AI Studio（製作中）](#nova-ai-studio製作中)
- [AI ヘルプ](#ai-ヘルプ)
- [メンテナンスモード](#メンテナンスモード)
- [公開ステータス、ジャーナル、修復](#公開ステータスジャーナル修復)
- [ハードウェア](#ハードウェア)
- [ローカル開発](#ローカル開発)
- [テスト](#テスト)
- [セキュリティ](#セキュリティ)
- [ドキュメント](#ドキュメント)
- [ライセンス](#ライセンス)

---

## 機能

| 分野 | NOVA ができること |
| --- | --- |
| **ダッシュボード** | 管理対象サービスの状態、CPU / RAM / ディスク / ネットワークのリアルタイム値、最近のアクティビティ、アラート。 |
| **systemd サービス** | 一覧、検索、詳細（PID、稼働時間、メモリ、フラグメント）、開始 / 停止 / 再起動は **許可されたユニットのみ**、ライブログ。 |
| **ターミナル** | 本物の PTY ターミナル（bash、sh、zsh、fish）、マルチタブ、リサイズ、履歴、フルスクリーン。許可されたロールのみ。 |
| **Minecraft** | サーバー状態、実際の RCON コンソール、クイックコマンド、`server.properties` の編集、ファイル、ログ、systemd 操作。 |
| **音楽** | サーバーのオーディオライブラリと **オンラインソース**（YouTube、Spotify、SoundCloud など、`yt-dlp` 経由）、永続キュー、インターフェースを閉じても続く再生、ファイルのインポート。 |
| **オーディオ** | サーバーのオーディオ出力（ALSA サウンドカード：jack、HDMI など）の一覧と、音楽が使う出力の選択。 |
| **Discord** | ボットの状態、ログ、再起動、バックアップ / 復元。**`.env` やトークンを読んだりコピーしたりしません**。 |
| **Playit** | トンネルの状態、公開アドレス、ログ、systemd 操作。 |
| **モニタリング** | リアルタイムと履歴のグラフ、プロセス、温度、ネットワーク、RAM / ディスクのアラートしきい値。 |
| **ファイル** | 複数ルートの安全なブラウザ：読み取り、編集、アップロード、ダウンロード、名前変更、コピー、移動、削除、検索。 |
| **NOVA AI Studio** | **製作中（アルファ）**：Python エディタ、分離されたプロジェクト、データセット、NumPy のニューラルネットワーク、学習、モデル、ローカルアシスタント。既定では非表示：[NOVA AI Studio](#nova-ai-studio製作中) を参照。 |
| **ネットワーク** | インターフェース、待ち受けポート、Tailscale、firewalld、診断（ip、route、DNS、ss、nmcli）。 |
| **NOVA 診断** | 1 つのレポート：健全性スコア（0-100）、推奨事項、リソース、サービス、ネットワーク、バージョン。Markdown でコピーまたはダウンロード。 |
| **更新** | `dnf check-update`、パッケージ一覧、履歴、追跡付きの更新実行。 |
| **バックアップ** | Minecraft ワールド、設定、MOD、NOVA 設定、Discord ボット、選択したファイル。強い確認付きの復元。 |
| **電源** | 遅延または即時のシャットダウンと再起動。強い確認：正確な文字列 + パスワード + 遅延。 |
| **通知** | 永続センター（SQLite）、リアルタイムストリーム、ブラウザと Windows。 |
| **設定** | テーマ Dark、Light、Midnight、`neon`（既定）、カスタム；**言語**タブ（13 言語：FR、EN、ES、DE、IT、PT、NL、PL、TR、RU、UK、JA、ZH。メニュー、ページタイトル、共通ボタンはすべての言語で翻訳済み。ページ本文が完全に翻訳されているのは FR と EN のみ）；**アルファモード**（製作中の機能）；ユーザー、セッション、監査；リポジトリから NOVA を更新する **更新**タブ。 |

### NEON（バージョン 1.1.0）

- 既定のテーマ `neon` と `neon-light` バリアント。コントラストはスクリプトで検証。
- **PAM を使う root ブローカー**：デーモン `nova-broker`、グループ `nova-admin`、`nova-operator`、`nova-viewer`。
- **ローカル Ollama AI** とコマンドパレット（Ctrl+K）。
- Linux ユーザーの ID で動くターミナル。

詳細：[CHANGELOG.md](CHANGELOG.md)、[docs/NEON-DESIGN.md](docs/NEON-DESIGN.md)、[docs/AUTH-FEDORA.md](docs/AUTH-FEDORA.md)、[docs/LOCAL-AI.md](docs/LOCAL-AI.md)。

---

## アーキテクチャ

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

- **バックエンドは 1 つだけ**で、API、WebSocket、ターミナル、コンパイル済みインターフェースを配信します：Rust 実行ファイル `nova-server`（Axum、フォルダー `rust/`）。Python FastAPI バックエンド（`backend/`）はリファレンスとインストール時のフォールバックとして残ります。
- サービスはシステムユーザー **`nova`** で動作し、root シェルもパスワードもありません。
- 特権操作は **5 つの root ヘルパー**（引数を検証）と厳しく制限された `sudoers` リストを経由します。
- Discord ボットのフォルダーはファイルマネージャーのルートに **決して** 含まれません。

### ディレクトリ構成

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

## GitHub からのインストール

2 つのプログラムが、リポジトリをクローンせずに GitHub のリリースから NOVA を直接インストールします。

| システム | プログラム | 動作 |
| --- | --- | --- |
| **Fedora Server** | `installer-nova-github.sh` | 最新リリース（または `main`）をダウンロードし、アーカイブを検証してから `scripts/install.sh` を実行します。 |
| **Windows** | `installer-nova-github.bat` | 最新リリースのインストーラー `NOVA-Server-Manager-Setup-*.exe` をダウンロードして実行します。 |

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

- **プライベートリポジトリ**：実行前に `GITHUB_TOKEN`（読み取り専用、スコープ「Contents: read」）を設定してください。
- Linux のオプション：`--repo owner/depot`、`--ref <tag|branche>`、`--keep`、`-h`。Windows のオプション：`-Repo`、`-Ref`、`-Check`。
- 既存の設定（/etc/nova）とデータ（/var/lib/nova）は保持されます。

---

## Fedora Server へのインストール

> 完全なガイド：[docs/INSTALL_FEDORA.md](docs/INSTALL_FEDORA.md)

```bash
# 1. Copier le dossier du projet sur le serveur Fedora, puis :
cd nova

# 2. Prérequis
sudo dnf install -y python3 python3-pip python3-virtualenv openssl sudo policycoreutils acl

# 3. Installation (ouvre le port 8443/tcp dans firewalld)
sudo ./scripts/install.sh --admin-user nova-admin
#   Mode non interactif : NOVA_ADMIN_PASSWORD='...' sudo -E ./scripts/install.sh
```

最後に、スクリプトはアクセスアドレス（例：`https://192.0.2.10:8443`）、管理者アカウント、推奨手順を表示します。

また、記入用の概要を `/etc/nova/nova-installation.txt` に書き出します。このファイルには IP アドレス、ポート、管理者アカウント、フォルダー（Minecraft、Discord、音楽、ファイル）と、手作業で設定する必要がある項目が並びます。インストールが終わると、スクリプトは「INSTALLATION TERMINÉE SUR FEDORA」と表示し、このファイルを自動で開きます（ターミナルでは `less`）。パスワードは含まれません。

```bash
sudo less /etc/nova/nova-installation.txt
```

- **既定で HTTPS**：自己署名証明書を自動生成。Windows アプリは設定済みサーバーの証明書を受け入れるため、承認作業はありません。
- **証明書なしの HTTP**（任意）：`sudo ./scripts/install.sh --no-tls`。信頼できるローカルネットワークまたは Tailscale でのみ使用してください。
- **冪等**：`install.sh` を再実行すると、`/etc/nova/nova.env`、管理ユニット、データベースを上書きせずにコードを更新します。
- **カスタマイズ**：`--minecraft-dir`、`--discord-dir`、`--managed-units`、`--file-roots`、`--port`、`--terminal-cwd`、`--terminal-runas`、`--ai-dir`。`sudo ./scripts/install.sh --help` を参照。

### アップデートとアンインストール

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

オプション：`--backup <dossier>`、`--deploy-dir`、`--remove-ollama`、`--yes`。アンインストーラーは Minecraft、Discord、Playit、Tailscale に決して触れません。

Fedora での検証：`bash scripts/verify-fedora.sh`。

---

## Windows アプリケーション

> 完全なガイド：[docs/WINDOWS.md](docs/WINDOWS.md)

Windows アプリは NOVA のインターフェースをネイティブウィンドウに組み込みます。接続方法は 2 つです。

- **SSH（推奨）**：アドレス、ポート 22、ユーザー `nova-admin`、パスワードまたは秘密鍵。アプリはホスト鍵を検証し、NOVA のポートへのローカルトンネルを作成し、変更された鍵を拒否します。開くポートはありません。
- **HTTPS / HTTP の直接アドレス**：サーバーの証明書は自動的に受け入れられます。

```powershell
cd desktop
npm install
npm run dist:win        # génère release\NOVA-Server-Manager-Setup-1.1.1.exe (NSIS x64)
```

管理者権限なしで：ルートの **`construire-installateur.bat`** をダブルクリックします。アプリを起動するには **`installer-nova.bat`**（必要なら Node.js 20 ポータブルをインストール）を使い、次回からは **`lancer-nova.bat`** を使います。

- 初回起動：ローカル画面 **「サーバーへの接続」** が開き、タブ **SSH 接続**（アドレス `192.0.2.10`、ポート `22`、ユーザー `nova-admin`）と **HTTPS / HTTP アドレス** があります。値は例です。自分のサーバーの値に置き換えてください。
- Windows と同時に起動、システム通知、F11 でフルスクリーン、リポジトリの GitHub リリースから `electron-updater` による自動更新（メニュー **ファイル → アップデートを確認…**）。
- インストーラーは既定では署名されていないため、初回起動時に SmartScreen が警告を表示することがあります。

---

## Linux アプリケーション

同じ Electron アプリを Linux 向けにもビルドできます：**AppImage**（単一実行ファイル）と **`.deb`** パッケージ、x64。

```bash
# Sur le serveur ou le poste Linux (Node.js 20+, dpkg et fakeroot pour le .deb)
sudo dnf install -y nodejs npm dpkg fakeroot    # Fedora
./construire-installateur-linux.sh
```

結果は `desktop/release/` に出力されます：`NOVA-Server-Manager-1.1.1-linux-x86_64.AppImage` と `nova-desktop_1.1.1_amd64.deb`、さらに `linux-unpacked/` フォルダー。

```bash
chmod +x desktop/release/NOVA-Server-Manager-*-linux-x86_64.AppImage
./desktop/release/NOVA-Server-Manager-*-linux-x86_64.AppImage
# ou
sudo dpkg -i desktop/release/nova-desktop_*_amd64.deb
```

- Linux ビルドは **必ず** Linux 上で行います。AppImage ツールと `dpkg` は Windows にありません。Windows では `.exe` インストーラーだけが可能です。
- アプリは同じ方法でサーバーに接続します：SSH（暗号化トンネル）または HTTPS / HTTP アドレス。
- デスクトップアプリがなくても、インターフェースはブラウザーで開けます。これがサーバーの既定のアクセス方法です。[Fedora Server へのインストール](#fedora-server-へのインストール) を参照してください。

---

## 音楽

**音楽** タブはサーバーのオーディオファイルと **オンラインソース**（YouTube、Spotify、SoundCloud など、`yt-dlp` 経由）を再生し、永続キューと、インターフェースを閉じても続く再生を提供します。完全なガイド：[docs/MUSIQUE.md](docs/MUSIQUE.md)。

```bash
sudo ./scripts/install.sh --music-dir /srv/musique   # défaut : /home/nova-admin/Musique
```

- **独立したエンジン** `nova-music.service`（Python + FFmpeg）：**127.0.0.1:8787** だけを待ち受け、共有トークン `NOVA_MUSIC_ENGINE_TOKEN` を使います。
- **オンラインソース**：「オンライン音楽」セクションにリンクまたは曲名を貼り付けます。`yt-dlp` がストリームを解決します。Spotify はタイトルとカバーを提供し、対応する音声を YouTube で探します（DRM）。プレイリストは 25 曲まで。曲は `/var/lib/nova/music/online.json` に保存されます。
- **バックエンド**：認証、CSRF、権限の後に `/api/music/*` を中継します。`music.view` は読み取り、`music.manage` は操作（キュー、再生、インポート、オンラインソース）。
- **オーディオ出力**：サーバーにサウンドカードがあればそれを使い、なければヌル出力にデコードします（状態と進行状況は実際のまま）。**オーディオ** タブは検出された出力（`/proc/asound/pcm`）を一覧し、音楽を再生する出力を選べます。選択は保存され、サービスを再起動せずに適用されます。
- **インストール**：`install.sh` が ffmpeg/ffprobe と `yt-dlp` を追加し、音楽フォルダーの ACL を設定し、サービスを有効にします。`yt-dlp` がなければローカル再生は使え、オンラインソースは無効になります。`uninstall.sh` はオーディオファイルを決して削除しません。

---

## NOVA AI Studio（製作中）

メインメニューに統合された AI モジュールで、**まだ製作中**です。**既定では非表示**で、「IA en cours de fabrication」という名前です。

**表示するには：** 設定 → インターフェース → **アルファモード**。アルファモードは未完成の機能を誰よりも早く表示します。

> **注意：** アルファ版にはまだバグがある可能性があります。本番環境では使わないでください。AI ページにはその旨のバナーが表示されます。

アルファモードが有効なとき：

- Monaco の **Python エディタ**、分離されたプロジェクト、制御された Python ターミナル（シェルなし、プロジェクトごとの venv、CPU / RAM 制限）。
- **データセット**：CSV / JSON / TXT のインポート、編集、分割。
- NumPy の多層 **ニューラルネットワーク**：分類、回帰、バックグラウンド学習（一時停止 / 再開 / 停止）、SVG 表示。
- **モデル**：評価、比較、エクスポート。
- 決定論的な **ローカルアシスタント**：提案はしますが、自動では適用しません。
- **障害の分離**：パネルやページのエラーはローカルメッセージを表示します。メニューと NOVA の残りは使い続けられます（白い画面はもう出ません）。
- **ローカル Ollama AI**：[docs/LOCAL-AI.md](docs/LOCAL-AI.md) を参照。

Rust バックエンドでは、ニューラルエンジンはネイティブ Rust で書かれています。`python3` はプロジェクトのスクリプト実行に使います。完全なガイド：[docs/AI_STUDIO.md](docs/AI_STUDIO.md)。

サーバー側では、モジュールは `NOVA_AI_ENABLED` で制御されます（`.env.example` では既定で有効）。アルファモードはユーザーごとの表示設定です。

プロジェクトは自動作成されません。スタジオはプロジェクトなしで始まり、自分で作成します。以前の動作に戻すには `NOVA_AI_SEED_DEFAULT_PROJECT=true` を設定します。

---

## AI ヘルプ

NOVA には **ヘルプ** ボタン（左下）があります。AI は NOVA の中にはなく、アプリにモデルを追加しません。別のサービス **https://github.com/benny232-232/nova-help-ai** で動作します。

- **エージェントの群れ**：ルーターが有用なエージェント（`services`、`network`、`ai`、`files`、`diagnostic`、`general`）を選び、各エージェントが `knowledge/` ガイドを検索します。
- **ローカルモデルなし**：サービスは GitHub Models（サービス側の `GITHUB_TOKEN`）で文章を作れます。トークンがなければガイドの抜粋を返します。
- **NOVA 側**：インターフェースは `POST /api/help/ask` を呼び、バックエンド（Python と Rust）がサービスの `POST /v1/chat` に中継します。必要な権限：`system.view`。

サーバーの `/etc/nova/nova.env` での設定：

```bash
NOVA_HELP_AI_URL=http://127.0.0.1:8090
NOVA_HELP_AI_KEY=une-cle-longue-et-aleatoire   # même valeur que NOVA_HELP_API_KEY du service
# NOVA_HELP_AI_TIMEOUT_SECONDS=30
```

`NOVA_HELP_AI_URL` がない場合、ルートは `503` を返し、ボタンは「Aide indisponible」と表示します。

---

## メンテナンスモード

**診断** ページの **メンテナンスモード** カードにあるグローバルスイッチ（権限 `settings.manage`、つまり管理者）：

- すべてのページの上部に、すべてのユーザー向けの **バナー** が表示され、メッセージと終了予定が示されます。
- サービスとリソースの **自動アラート** は **一時停止** します（状態は追跡されますが通知はありません）。
- **診断** にメンテナンスを思い出す推奨事項が追加されます。

**自動終了**（30 分、1 時間、2 時間、またはなし）で、モードを切り忘れるのを防ぎます。

状態は `$NOVA_DATA_DIR/maintenance.json` に保存され、両方のバックエンド（Python と Rust）が同じ内容を読みます。ルート：`GET /api/maintenance`（`system.view`）と `POST /api/maintenance`（`settings.manage`）。

---

## 公開ステータス、ジャーナル、修復

- **公開ステータス**：ページ `/statut` は **ログインなし** で開き、管理対象サービスの稼働状態、バージョン、メンテナンスの有無を表示します。`GET /api/public/status` を読み、パス、IP、アカウントは公開しません。**既定では無効**：`/etc/nova/nova.env` で `NOVA_PUBLIC_STATUS=true` を設定し、`nova.service` を再起動してください。この変数がないとルートは `404` を返し、ページは「statut public désactivé」と表示します。
- **ジャーナル**：ページ `/journal` は最近のイベントを日ごと（今日、昨日、それ以前）にまとめます。既に記録された通知を使います。
- **ワンクリック診断**：**診断** ページの *Diagnostic en un clic* カードは、停止または失敗した管理対象サービスを一覧し、確認付きで **開始** または **再起動** を提案します。権限 `services.manage` が必要で、既存のルート `POST /api/services/{unit}/action` を使います。

---

## ハードウェア

**ハードウェア** タブ（ページ `/hardware`、ルート `GET /api/hardware`、権限 `system.view`）はサーバーの構成部品を表示します。

- **プロセッサ**：モデル、物理コア、スレッド、周波数、キャッシュ、アーキテクチャ、温度；
- **メモリ**：合計、使用中、空き、スワップ；
- **マザーボードと BIOS**：マシン、ボード、BIOS のバージョンと日付、システム、カーネル、ホスト名；
- **ディスク**：モデル、サイズ、SSD か HDD か；
- **グラフィックカード**：`lspci` と `nvidia-smi`；
- **ネットワークカード**：名前、MAC アドレス、状態。

読み取りは **読み取り専用** で特別な権限は不要です：`/proc`、`/sys/class/dmi/id`、そしてインストールされていれば `lsblk`、`lspci`、`nvidia-smi`。見つからない項目は「—」と表示されます。

---

## ローカル開発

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

アカウント：

```bash
cd rust && NOVA_ADMIN_PASSWORD='...' ./target/release/nova-server create-admin --username admin
./target/release/nova-server list-users
```

---

## テスト

GitHub Actions の CI（`.github/workflows/ci.yml`）は、`main` への push と pull request のたびに次の検証を実行します：フロントエンド（型 + ビルド）、Python バックエンド（pytest）、ブローカー、音楽エンジン、Rust バックエンド（Ubuntu で `cargo check` + `cargo test`）。シークレットは不要です。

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

テストは systemd と DNF の模擬アダプター、そして **本物** の RCON / TCP / HTTP サーバー、本物の PTY、本物のアーカイブを使います。

---

## セキュリティ

> 完全なモデル：[docs/SECURITY.md](docs/SECURITY.md)

- **パスワード**：Argon2id、複雑性ポリシー、5 回失敗後の一時ロック。
- **セッション**：SQLite にハッシュ化して保存する 256 ビットトークン、cookie `nova_session` は HttpOnly / Secure / SameSite=Strict、失効可能。
- **CSRF**：セッションごとのトークンをすべての変更操作で `X-CSRF-Token` に付けて送信。
- **ロール**：`viewer`（読み取り）、`operator`（操作）、`admin`（ユーザー、監査、設定）。すべてのルートでサーバー側が検証。
- **制御された root**：5 つのヘルパー、systemd ユニットの許可リスト、検証済み引数、`NOPASSWD: ALL` は一切なし。
- **シークレット**：`.env` とトークンは提供も平文保存もされず、`rcon.password` はマスクされ、`/etc/nova/nova.env` は `0640 root:nova`。
- **ネットワーク**：既定で HTTPS、厳格な CSP、TLS が有効なときは HSTS、インターフェースは外部リソースを読み込みません。
- **NOVA AI Studio**：権限 `ai.view` と `ai.use`、root にはならず、シェルなしのターミナル、プロジェクトごとの分離 venv、`NOVA_*` のシークレットを除いた環境。

---

## ドキュメント

| ドキュメント | 内容 |
| --- | --- |
| [docs/INSTALL_FEDORA.md](docs/INSTALL_FEDORA.md) | インストール、TLS / Tailscale、firewalld、SELinux、サービス、トラブルシューティング |
| [docs/WINDOWS.md](docs/WINDOWS.md) | `.exe` インストーラー、SSH または直接接続、自動更新 |
| [docs/AI_STUDIO.md](docs/AI_STUDIO.md) | NOVA AI Studio の完全ガイド |
| [docs/MUSIQUE.md](docs/MUSIQUE.md) | 音楽モジュール：エンジン、サービス、API、トラブルシューティング |
| [docs/LOCAL-AI.md](docs/LOCAL-AI.md) | ローカル Ollama AI |
| [docs/SECURITY.md](docs/SECURITY.md) | 脅威モデル、権限、ヘルパー、シークレット |
| [docs/NEON-DESIGN.md](docs/NEON-DESIGN.md) | NEON テーマ、パレット、コンポーネント |
| [docs/AUTH-FEDORA.md](docs/AUTH-FEDORA.md) | root ブローカーと PAM |
| [docs/AGENT.md](docs/AGENT.md) | エージェントとコマンドパレット |

---

## ライセンス

[MIT](LICENSE) — Benjamin Cailliez。個人利用と業務利用。
