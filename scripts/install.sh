#!/bin/bash
# ============================================================================
# NOVA Server Manager - installation sur Fedora Server
#
# Ce script installe :
#   - l'utilisateur système dédié "nova" (sans accès root, sans mot de passe)
#   - le backend Rust (Axum, binaire nova-server) + l'interface Web compilée dans /opt/nova
#     (le backend Python FastAPI reste installé comme référence / repli)
#   - la configuration dans /etc/nova (nova.env, unités gérées ; HTTPS par défaut, HTTP avec --no-tls)
#   - les données dans /var/lib/nova (base SQLite, sauvegardes)
#   - les helpers root contrôlés dans /usr/local/sbin + sudoers limité
#   - le service systemd nova.service
#   - le terminal PTY (sous l'utilisateur système, ou sous l'utilisateur choisi avec --terminal-runas)
#
# Usage : sudo ./scripts/install.sh [options]
# ============================================================================
set -euo pipefail

PROJECT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SERVICE_USER="nova"
SERVICE_GROUP="nova"
INSTALL_DIR="/opt/nova"
CONFIG_DIR="/etc/nova"
DATA_DIR="/var/lib/nova"
BACKUP_DIR="$DATA_DIR/backups"
BACKUP_STAGING_DIR="$BACKUP_DIR/staging"
UNIT_PATH="/etc/systemd/system/nova.service"
SUDOERS_FILE="/etc/sudoers.d/nova"
# Broker root (phase 2) : démon local, socket Unix, authentification PAM Linux.
BROKER_LIB_DIR="/usr/local/lib/nova"
BROKER_BIN="$BROKER_LIB_DIR/nova_broker.py"
BROKER_CONFIG_FILE="/etc/nova/broker.toml"
BROKER_UNIT_PATH="/etc/systemd/system/nova-broker.service"
BROKER_RUN_DIR="/run/nova"
BROKER_SOCKET="$BROKER_RUN_DIR/broker.sock"
PAM_SERVICE_FILE="/etc/pam.d/nova"
TMPFILES_FILE="/etc/tmpfiles.d/nova-broker.conf"
BROKER_USERS="${NOVA_BROKER_USERS:-}"
BROKER_READY=0
# Moteur IA local (phase 3) : Ollama, installé seulement avec --with-ai.
WITH_AI=0
AI_READY=0
# Module Musique : moteur audio autonome (service systemd séparé, ffmpeg).
MUSIC_DIR="${NOVA_MUSIC_ROOT:-/home/nova-admin/Musique}"
MUSIC_ENGINE_DIR="$INSTALL_DIR/music-engine"
MUSIC_ENV_FILE="$CONFIG_DIR/music.env"
MUSIC_UNIT_PATH="/etc/systemd/system/nova-music.service"
MUSIC_DATA_DIR="$DATA_DIR/music"
MUSIC_PORT="${NOVA_MUSIC_ENGINE_PORT:-8787}"
MUSIC_READY=0

ADMIN_USER="${NOVA_ADMIN_USERNAME:-admin}"
PORT="${NOVA_PORT:-8443}"
MINECRAFT_DIR="${NOVA_MINECRAFT_DIR:-/home/nova-admin/minecraft/celestech}"
DISCORD_DIR="${NOVA_DISCORD_DIR:-/home/nova-admin/bots/discord}"
TERMINAL_CWD="${NOVA_TERMINAL_CWD:-/home/nova-admin}"
TERMINAL_RUNAS_USER="${NOVA_TERMINAL_RUNAS_USER:-}"
TERMINAL_SHELL_WRAPPER="/usr/local/sbin/nova-terminal-shell"
TERMINAL_NOVA_WRAPPER="/usr/local/sbin/nova-terminal-shell-nova"
AI_DIR="${NOVA_AI_DIR:-}"
FILE_ROOTS="${NOVA_FILE_ROOTS_RAW:-$MINECRAFT_DIR:/srv:/opt}"
MANAGED_UNITS="${NOVA_MANAGED_UNITS_RAW:-celestech.service,discord-bot.service,playit.service}"
FORCE_ADMIN_PASSWORD=0
USE_TLS="${NOVA_TLS:-1}"
if [[ -n "${NOVA_PORT:-}" ]]; then PORT_EXPLICIT=1; else PORT_EXPLICIT=0; fi

usage() {
  cat <<'EOF'
Usage : sudo ./scripts/install.sh [options]

Options :
  --admin-user <nom>       Compte administrateur initial (défaut : admin)
  --port <port>            Port d'écoute (défaut : 8443, ou le port déjà configuré ;
                           évitez 9090, déjà utilisé par Cockpit sur Fedora Server)
  --no-tls                 Désactiver TLS : HTTP direct sans certificat (http://<ip>:<port>)
  --tls                    Activer HTTPS avec certificat auto-signé (comportement par défaut :
                           l'application Windows accepte ce certificat automatiquement, rien à approuver)
  --minecraft-dir <chemin> Dossier du serveur Minecraft (défaut : /home/nova-admin/minecraft/celestech)
  --discord-dir <chemin>   Dossier du bot Discord (défaut : /home/nova-admin/bots/discord)
  --terminal-cwd <chemin>  Répertoire initial du terminal (défaut : /home/nova-admin)
  --terminal-runas <nom>   Ajouter un choix « <nom> » dans le terminal (shell sous cet utilisateur Linux),
                           en plus du choix « nova » (compte du service)
                           au lieu de l'utilisateur système nova (droits de cet utilisateur)
  --ai-dir <chemin>        Dossier des projets NOVA AI Studio (défaut : /var/lib/nova/ai)
  --music-dir <chemin>     Dossier musical autorisé (défaut : /home/nova-admin/Musique)
  --file-roots <chemins>   Dossiers autorisés du gestionnaire de fichiers, séparés par ":"
  --managed-units <liste>  Unités systemd gérables, séparées par des virgules
  --reset-admin-password   Redéfinir le mot de passe du compte administrateur
  --broker-users <liste>   Comptes humains autorisés à utiliser le broker root, séparés par
                           des virgules : nom (rôle operator par défaut) ou nom:role, avec
                           role = admin, operator ou viewer. Défaut : aucun compte ajouté.
                           Le compte système nova n'est jamais ajouté au broker.
  --with-ai                Installer le moteur IA local Ollama (optionnel, confirmation demandée).
                           Sans cette option, rien n'est installé.
  -h, --help               Afficher cette aide

Variables : NOVA_ADMIN_PASSWORD (mode non interactif), NOVA_ADMIN_USERNAME, NOVA_TLS=0 (comme --no-tls),
            NOVA_AI_CONFIRM=1 (accepte l'installation d'Ollama sans question, pour --with-ai).

Le script est idempotent : relancé, il met à jour le code et les helpers sans
écraser /etc/nova/nova.env, /etc/nova/managed-units ni la base de données.
EOF
}

step() { printf '\n\033[1;36m==> %s\033[0m\n' "$*"; }
warn() { printf '\033[1;33m[attention] %s\033[0m\n' "$*"; }
die()  { printf '\033[1;31m[erreur] %s\033[0m\n' "$*" >&2; exit 1; }
set_env() { # set_env CLE VALEUR FICHIER : remplace ou ajoute CLE=VALEUR
  local key="$1" value="$2" file="$3"
  if grep -q "^${key}=" "$file"; then
    sed -i "s|^${key}=.*|${key}=${value}|" "$file"
  else
    printf '%s=%s\n' "$key" "$value" >> "$file"
  fi
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --admin-user) ADMIN_USER="${2:?Valeur manquante}"; shift 2 ;;
    --port) PORT="${2:?Valeur manquante}"; PORT_EXPLICIT=1; shift 2 ;;
    --minecraft-dir) MINECRAFT_DIR="${2:?Valeur manquante}"; shift 2 ;;
    --discord-dir) DISCORD_DIR="${2:?Valeur manquante}"; shift 2 ;;
    --terminal-cwd) TERMINAL_CWD="${2:?Valeur manquante}"; shift 2 ;;
    --terminal-runas) TERMINAL_RUNAS_USER="${2:?Valeur manquante}"; shift 2 ;;
    --ai-dir) AI_DIR="${2:?Valeur manquante}"; shift 2 ;;
    --music-dir) MUSIC_DIR="${2:?Valeur manquante}"; shift 2 ;;
    --file-roots) FILE_ROOTS="${2:?Valeur manquante}"; shift 2 ;;
    --managed-units) MANAGED_UNITS="${2:?Valeur manquante}"; shift 2 ;;
    --reset-admin-password) FORCE_ADMIN_PASSWORD=1; shift ;;
    --broker-users) BROKER_USERS="${2:?Valeur manquante}"; shift 2 ;;
    --with-ai) WITH_AI=1; shift ;;
    --tls) USE_TLS=1; shift ;;
    --no-tls) USE_TLS=0; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Option inconnue : $1" >&2; usage; exit 2 ;;
  esac
done

[[ ${EUID} -eq 0 ]] || die "Exécutez ce script avec sudo (ou en root)."
# Option --terminal-runas : le terminal s'ouvre sous cet utilisateur Linux au lieu de "nova".
RUNAS_HOME=""
if [[ -n "$TERMINAL_RUNAS_USER" ]]; then
  [[ "$TERMINAL_RUNAS_USER" =~ ^[a-zA-Z_][a-zA-Z0-9_.-]{0,31}$ ]] || die "Nom d'utilisateur Linux invalide : $TERMINAL_RUNAS_USER"
  id -u "$TERMINAL_RUNAS_USER" >/dev/null 2>&1 || die "Utilisateur Linux introuvable : $TERMINAL_RUNAS_USER"
  RUNAS_HOME="$(getent passwd "$TERMINAL_RUNAS_USER" | cut -d: -f6)"
  [[ -n "$RUNAS_HOME" && -d "$RUNAS_HOME" ]] || die "Dossier personnel introuvable pour $TERMINAL_RUNAS_USER."
  # Le répertoire initial du terminal doit rester dans le home de cet utilisateur.
  if [[ -z "$TERMINAL_CWD" || "$TERMINAL_CWD" != "$RUNAS_HOME"* ]]; then TERMINAL_CWD="$RUNAS_HOME"; fi
fi
if [[ -n "$AI_DIR" ]]; then
  AI_DIR="${AI_DIR%/}"
  [[ -n "$AI_DIR" && "$AI_DIR" != "/" ]] || die "Choisissez un sous-dossier pour l'IA (pas la racine /)."
  [[ "$AI_DIR" =~ ^/[A-Za-z0-9._/-]+$ ]] || die "Chemin du dossier IA invalide : chemin absolu sans espace (ex. /home/nova-admin/nova)."
  [[ ! "$AI_DIR" =~ (^|/)\.\.(/|$) ]] || die "Le chemin du dossier IA ne doit pas contenir '..'."
fi
MUSIC_DIR="${MUSIC_DIR%/}"
[[ -n "$MUSIC_DIR" && "$MUSIC_DIR" != "/" ]] || die "Choisissez un sous-dossier pour la musique (pas la racine /)."
[[ "$MUSIC_DIR" == /* ]] || die "Le dossier musical doit être un chemin absolu (ex. /home/nova-admin/Musique)."
[[ "$MUSIC_DIR" =~ ^/[A-Za-z0-9._/-]+$ ]] || die "Chemin du dossier musical invalide : chemin absolu sans espace (ex. /home/nova-admin/Musique)."
[[ ! "$MUSIC_DIR" =~ (^|/)\.\.(/|$) ]] || die "Le chemin du dossier musical ne doit pas contenir '..'."
[[ "$ADMIN_USER" =~ ^[A-Za-z0-9_.-]{3,32}$ ]] || die "Nom d'administrateur invalide (3 à 32 caractères : lettres, chiffres, . _ -)."
# Option --broker-users : liste "nom" ou "nom:role" (admin|operator|viewer).
if [[ -n "$BROKER_USERS" ]]; then
  IFS=',' read -ra BROKER_USER_ENTRIES <<< "$BROKER_USERS"
  for entry in "${BROKER_USER_ENTRIES[@]}"; do
    entry="${entry// /}"
    [[ -z "$entry" ]] && continue
    broker_name="${entry%%:*}"
    broker_role="operator"
    [[ "$entry" == *:* ]] && broker_role="${entry##*:}"
    [[ "$broker_name" =~ ^[a-zA-Z_][a-zA-Z0-9_.-]{0,31}$ ]] || die "Nom de compte invalide pour --broker-users : $broker_name"
    case "$broker_role" in admin|operator|viewer) ;; *) die "Rôle invalide pour $broker_name : $broker_role (admin, operator ou viewer)." ;; esac
  done
fi
# Réutilise le port déjà configuré dans /etc/nova/nova.env si --port n'est pas fourni.
if [[ "$PORT_EXPLICIT" -eq 0 && -f "$CONFIG_DIR/nova.env" ]]; then
  EXISTING_PORT="$(grep -E '^NOVA_PORT=' "$CONFIG_DIR/nova.env" | tail -n1 | cut -d= -f2 | tr -d '[:space:]' || true)"
  if [[ "$EXISTING_PORT" =~ ^[0-9]{2,5}$ ]]; then PORT="$EXISTING_PORT"; fi
fi
[[ "$PORT" =~ ^[0-9]{2,5}$ ]] && (( PORT >= 1024 && PORT <= 65535 )) || die "Port invalide (1024 à 65535)."
# Refuse un port déjà occupé par un autre service (ex. Cockpit utilise 9090 sur Fedora Server).
if command -v ss >/dev/null 2>&1; then
  UNIT_PID="$(systemctl show -p MainPID --value nova.service 2>/dev/null || true)"
  PORT_BLOCKER=""
  while IFS= read -r line; do
    [[ -z "$line" ]] && continue
    if [[ "$UNIT_PID" =~ ^[0-9]+$ ]] && (( UNIT_PID > 0 )) && [[ "$line" == *"pid=$UNIT_PID,"* ]]; then
      continue
    fi
    PORT_BLOCKER="$line"
    break
  done < <(ss -tlnpH "sport = :$PORT" 2>/dev/null || true)
  if [[ -n "$PORT_BLOCKER" ]]; then
    PORT_PROC="$(grep -oE 'users:\(\\("[^"]+' <<<"$PORT_BLOCKER" | head -n1 | sed 's/.*"//' || true)"
    die "Le port $PORT est déjà utilisé par ${PORT_PROC:-un autre service} (sur Fedora Server, 9090 est réservé à Cockpit). Choisissez un autre port, par exemple : sudo ./scripts/install.sh --port 8443"
  fi
fi
[[ -f "$PROJECT_DIR/backend/requirements.txt" && -d "$PROJECT_DIR/backend/app" && -f "$PROJECT_DIR/rust/Cargo.toml" ]] || die "Dossier du projet incomplet : lancez le script depuis l'archive NOVA extraite."

if [[ -r /etc/os-release ]]; then
  # shellcheck disable=SC1091
  . /etc/os-release
  if [[ "${ID:-}" != "fedora" ]]; then
    warn "Distribution détectée : ${PRETTY_NAME:-inconnue}. Ce script cible Fedora Server (dnf, systemd, SELinux)."
  fi
fi

PYTHON_BIN="$(command -v python3 || true)"
[[ -n "$PYTHON_BIN" ]] || die "python3 est introuvable. Installez-le : sudo dnf install -y python3 python3-pip python3-virtualenv"
"$PYTHON_BIN" - <<'PY' || die "Python 3.11 ou supérieur est requis."
import sys
raise SystemExit(0 if sys.version_info >= (3, 11) else 1)
PY

for bin in openssl visudo systemctl; do
  command -v "$bin" >/dev/null 2>&1 || die "Commande requise introuvable : $bin"
done

# --------------------------------------------------------------------------- 1. Interface Web compilée
step "Vérification de l'interface Web"
# Reconstruit l'interface si elle est absente OU si les sources sont plus récentes que le build.
NEED_FRONTEND_BUILD=0
if [[ ! -f "$PROJECT_DIR/frontend/dist/index.html" ]]; then
  NEED_FRONTEND_BUILD=1
elif find "$PROJECT_DIR/frontend/src" "$PROJECT_DIR/frontend/package.json" "$PROJECT_DIR/frontend/package-lock.json" \
       -type f -newer "$PROJECT_DIR/frontend/dist/index.html" -print -quit 2>/dev/null | grep -q .; then
  NEED_FRONTEND_BUILD=1
fi
if [[ "$NEED_FRONTEND_BUILD" -eq 1 ]]; then
  if command -v npm >/dev/null 2>&1; then
    echo "Interface à construire ou à mettre à jour : construction avec npm (cela peut prendre une minute)…"
    (cd "$PROJECT_DIR/frontend" && npm ci --no-audit --no-fund && npm run build)
  else
    die "frontend/dist est absent. Installez Node.js (sudo dnf install -y nodejs npm), puis : cd frontend && npm ci && npm run build"
  fi
fi
[[ -f "$PROJECT_DIR/frontend/dist/index.html" ]] || die "La compilation de l'interface Web a échoué."

# --------------------------------------------------------------------------- 2. Utilisateur système
step "Compte système dédié"
if ! id -u "$SERVICE_USER" >/dev/null 2>&1; then
  useradd --system --create-home --home-dir "$DATA_DIR" --shell /bin/bash \
    --comment "NOVA Server Manager" "$SERVICE_USER"
  echo "Utilisateur système '$SERVICE_USER' créé (shell /bin/bash requis pour le terminal PTY)."
else
  echo "Utilisateur système '$SERVICE_USER' déjà présent."
fi
# Connexion par mot de passe désactivée (le service n'en a pas besoin).
usermod -L "$SERVICE_USER" >/dev/null 2>&1 || true
# Accès en lecture aux journaux systemd.
if getent group systemd-journal >/dev/null 2>&1; then
  usermod -aG systemd-journal "$SERVICE_USER"
fi

# --------------------------------------------------------------------------- 3. Arborescence
step "Arborescence des fichiers"
install -d -m 0755 -o root -g root "$INSTALL_DIR"
install -d -m 0750 -o root -g "$SERVICE_GROUP" "$CONFIG_DIR"
install -d -m 0750 -o root -g "$SERVICE_GROUP" "$CONFIG_DIR/tls"
install -d -m 0700 -o "$SERVICE_USER" -g "$SERVICE_GROUP" "$DATA_DIR"
install -d -m 0700 -o "$SERVICE_USER" -g "$SERVICE_GROUP" "$BACKUP_DIR" "$BACKUP_DIR/auto"
# Le dossier de dépôt temporaire du helper Discord doit permettre à "nova" de déplacer l'archive.
install -d -m 0750 -o "$SERVICE_USER" -g "$SERVICE_GROUP" "$BACKUP_STAGING_DIR"
chown -R "$SERVICE_USER:$SERVICE_GROUP" "$DATA_DIR"

step "Installation du backend et de l'interface Web"
rm -rf "$INSTALL_DIR/backend" "$INSTALL_DIR/frontend"
install -d -m 0755 -o root -g root "$INSTALL_DIR/backend"
cp -a "$PROJECT_DIR/backend/app" "$INSTALL_DIR/backend/app"
cp -a "$PROJECT_DIR/backend/requirements.txt" "$INSTALL_DIR/backend/requirements.txt"
install -d -m 0755 -o root -g root "$INSTALL_DIR/frontend"
cp -a "$PROJECT_DIR/frontend/dist" "$INSTALL_DIR/frontend/dist"
chown -R root:root "$INSTALL_DIR/backend" "$INSTALL_DIR/frontend"
find "$INSTALL_DIR/backend" "$INSTALL_DIR/frontend" -type d -exec chmod 0755 {} +
find "$INSTALL_DIR/backend" "$INSTALL_DIR/frontend" -type f -exec chmod 0644 {} +

step "Environnement Python"
if [[ ! -x "$INSTALL_DIR/venv/bin/python" ]]; then
  "$PYTHON_BIN" -m venv "$INSTALL_DIR/venv" || die "Impossible de créer le venv (paquet python3-virtualenv / python3-pip installé ?)."
fi
"$INSTALL_DIR/venv/bin/pip" install --quiet --disable-pip-version-check --upgrade pip >/dev/null 2>&1 || true
"$INSTALL_DIR/venv/bin/pip" install --quiet --disable-pip-version-check -r "$INSTALL_DIR/backend/requirements.txt"
chown -R root:root "$INSTALL_DIR/venv"
echo "Dépendances Python installées (backend de repli + outils IA)."

step "Backend Rust (nova-server)"
install -d -m 0755 -o root -g root "$INSTALL_DIR/bin"
RUST_READY=0
RUST_PREBUILT="$PROJECT_DIR/rust/bin/nova-server"
if [[ -x "$RUST_PREBUILT" ]] && "$RUST_PREBUILT" --version >/dev/null 2>&1; then
  install -o root -g root -m 0755 "$RUST_PREBUILT" "$INSTALL_DIR/bin/nova-server"
  RUST_READY=1
  echo "Binaire Rust précompilé installé : $($INSTALL_DIR/bin/nova-server --version)."
else
  if ! command -v cargo >/dev/null 2>&1; then
    echo "Binaire précompilé absent ou incompatible : installation de la chaîne Rust via dnf…"
    dnf install -y -q cargo rust gcc gcc-c++ >/dev/null 2>&1 || true
  fi
  if command -v cargo >/dev/null 2>&1; then
    echo "Compilation du backend Rust depuis les sources (quelques minutes)…"
    RUST_BUILD_OK=0
    if (cd "$PROJECT_DIR/rust" && cargo build --release --locked >/tmp/nova-cargo-build.log 2>&1); then
      RUST_BUILD_OK=1
    elif grep -q "needs to be updated" /tmp/nova-cargo-build.log; then
      # Dépendance ajoutée après la dernière mise à jour de Cargo.lock :
      # cargo signale que le verrou est obsolète. On le régénère, puis on compile.
      warn "Cargo.lock obsolète : mise à jour du verrou (réseau requis)."
      if (cd "$PROJECT_DIR/rust" && cargo build --release >>/tmp/nova-cargo-build.log 2>&1); then
        RUST_BUILD_OK=1
      fi
    fi
    if [[ "$RUST_BUILD_OK" -eq 1 ]]; then
      install -o root -g root -m 0755 "$PROJECT_DIR/rust/target/release/nova-server" "$INSTALL_DIR/bin/nova-server"
      RUST_READY=1
      echo "Backend Rust compilé et installé : $($INSTALL_DIR/bin/nova-server --version)."
    else
      warn "Compilation Rust impossible (journal : /tmp/nova-cargo-build.log)."
    fi
  fi
fi
if [[ "$RUST_READY" -eq 0 ]]; then
  warn "Backend Rust indisponible : le service utilisera le backend Python FastAPI de repli."
fi

step "Moteur musical (ffmpeg + nova-music)"
if ! command -v ffmpeg >/dev/null 2>&1 || ! command -v ffprobe >/dev/null 2>&1; then
  echo "ffmpeg/ffprobe absents : installation via dnf (ffmpeg-free, sinon ffmpeg RPM Fusion)…"
  dnf install -y -q ffmpeg-free >/dev/null 2>&1 || dnf install -y -q ffmpeg >/dev/null 2>&1 || true
fi
if command -v ffmpeg >/dev/null 2>&1 && command -v ffprobe >/dev/null 2>&1; then
  MUSIC_READY=1
  echo "ffmpeg détecté : $(command -v ffmpeg)"
else
  warn "ffmpeg/ffprobe introuvables. Installez-les : sudo dnf install ffmpeg-free (ou ffmpeg via RPM Fusion), puis sudo systemctl restart nova-music.service."
fi
if ! command -v yt-dlp >/dev/null 2>&1; then
  echo "yt-dlp absent : installation via dnf (sources en ligne YouTube, Spotify, SoundCloud…)…"
  dnf install -y -q yt-dlp >/dev/null 2>&1 || true
fi
if command -v yt-dlp >/dev/null 2>&1; then
  echo "yt-dlp détecté : $(command -v yt-dlp)"
else
  warn "yt-dlp introuvable : la lecture de sources en ligne est désactivée. Installez-le (sudo dnf install yt-dlp) puis sudo systemctl restart nova-music.service."
fi
install -d -m 0755 -o root -g root "$MUSIC_ENGINE_DIR"
if [[ -f "$PROJECT_DIR/music-engine/nova_music_engine.py" ]]; then
  install -o root -g root -m 0644 "$PROJECT_DIR/music-engine/nova_music_engine.py" "$MUSIC_ENGINE_DIR/nova_music_engine.py"
  echo "Moteur musical installé : $MUSIC_ENGINE_DIR/nova_music_engine.py"
else
  warn "music-engine/nova_music_engine.py absent de l'archive : moteur musical non installé."
fi
install -o root -g root -m 0644 "$PROJECT_DIR/scripts/nova-music.service" "$MUSIC_UNIT_PATH"
install -d -m 0700 -o "$SERVICE_USER" -g "$SERVICE_GROUP" "$MUSIC_DATA_DIR"
chown -R "$SERVICE_USER:$SERVICE_GROUP" "$MUSIC_DATA_DIR"

# --------------------------------------------------------------------------- 4. TLS / certificat
# Par défaut : HTTPS avec un certificat auto-signé (ou un certificat Tailscale/Let's Encrypt
# existant). L'application Windows accepte ce certificat automatiquement : l'utilisateur
# n'a aucun certificat à approuver ni à importer. --no-tls active le mode HTTP direct.
CERT_FILE="$CONFIG_DIR/tls/nova.crt"
KEY_FILE="$CONFIG_DIR/tls/nova.key"
if [[ "$USE_TLS" -ne 1 ]]; then
  step "Mode HTTP (sans certificat)"
  echo "TLS désactivé (--no-tls) : accès par http://<adresse>:${PORT}."
  echo "Pour activer HTTPS (recommandé) : sudo ./scripts/install.sh --tls."
else
step "Certificat TLS"
HOST_NAME="$(hostname -s 2>/dev/null || echo nova)"
FQDN="$(hostname -f 2>/dev/null || echo "$HOST_NAME")"
LOCAL_IPS="$(hostname -I 2>/dev/null || true)"

# NOVA-CERT-DEBUT
# Adresses IPv4 du serveur (réseau local, Tailscale...) : elles sont toutes mises
# dans le certificat pour que l'accès par adresse locale fonctionne.
local_ipv4_list() {
  local ip
  for ip in $LOCAL_IPS; do
    [[ "$ip" == *:* ]] && continue
    echo "$ip"
  done
}

build_san() {
  local san="DNS:$FQDN,DNS:$HOST_NAME,DNS:localhost,IP:127.0.0.1" ip
  while read -r ip; do
    [[ -z "$ip" ]] && continue
    [[ ",$san," == *",IP:$ip,"* ]] && continue
    san="$san,IP:$ip"
  done < <(local_ipv4_list)
  echo "$san"
}

generate_self_signed_cert() {
  local san
  san="$(build_san)"
  openssl req -x509 -newkey rsa:2048 -nodes -sha256 -days 825 \
    -subj "/CN=$FQDN/O=NOVA Server Manager" \
    -addext "subjectAltName=$san" \
    -keyout "$KEY_FILE" -out "$CERT_FILE" >/dev/null 2>&1
  chown root:"$SERVICE_GROUP" "$KEY_FILE" "$CERT_FILE"
  chmod 0640 "$KEY_FILE" "$CERT_FILE"
  echo "Certificat auto-signé généré pour $FQDN ($san)."
}

missing_ips_in_cert() {
  local san ip
  san="$(openssl x509 -in "$CERT_FILE" -noout -ext subjectAltName 2>/dev/null || true)"
  while read -r ip; do
    [[ -z "$ip" ]] && continue
    if ! grep -qE "IP Address:${ip//./\\.}([^0-9.]|$)" <<<"$san"; then
      echo "$ip"
    fi
  done < <(local_ipv4_list)
}
# NOVA-CERT-FIN

NEED_CERT=0
if [[ ! -s "$CERT_FILE" || ! -s "$KEY_FILE" ]]; then
  NEED_CERT=1
else
  CERT_ISSUER="$(openssl x509 -in "$CERT_FILE" -noout -issuer 2>/dev/null | sed 's/^issuer=//' || true)"
  CERT_SUBJECT="$(openssl x509 -in "$CERT_FILE" -noout -subject 2>/dev/null | sed 's/^subject=//' || true)"
  # Un certificat auto-signé est régénéré si une adresse locale n'y figure pas
  # (nouvelle adresse IP, ajout de Tailscale...). Un certificat de confiance
  # (Tailscale, Let's Encrypt) n'est jamais modifié.
  if [[ -n "$CERT_ISSUER" && "$CERT_ISSUER" == "$CERT_SUBJECT" ]]; then
    MISSING_IPS="$(missing_ips_in_cert | tr '\n' ' ')"
    if [[ -n "${MISSING_IPS// /}" ]]; then
      echo "Adresse(s) locale(s) absente(s) du certificat auto-signé : ${MISSING_IPS% }. Régénération du certificat."
      NEED_CERT=1
    fi
  fi
fi

if [[ "$NEED_CERT" -eq 1 ]]; then
  generate_self_signed_cert
  echo "  -> Accès par adresse locale : https://<ip-locale>:${PORT} (certificat accepté automatiquement par l'application Windows, rien à approuver)."
  echo "  -> Pour un accès distant de confiance, remplacez-le par un certificat Tailscale :"
  echo "     sudo tailscale cert --cert-file $CERT_FILE --key-file $KEY_FILE $FQDN"
  echo "     puis : sudo systemctl restart nova.service"
else
  echo "Certificat TLS existant conservé."
fi
fi

# --------------------------------------------------------------------------- 5. Configuration
step "Configuration (/etc/nova)"
ENV_FILE="$CONFIG_DIR/nova.env"
if [[ ! -f "$ENV_FILE" ]]; then
  SECRET_KEY="$(openssl rand -hex 48)"
  umask 027
  cat > "$ENV_FILE" <<EOF
# NOVA Server Manager - configuration de production (générée par install.sh)
NOVA_ENVIRONMENT=production
NOVA_HOST=0.0.0.0
NOVA_PORT=$PORT
NOVA_DATA_DIR=$DATA_DIR
NOVA_CONFIG_DIR=$CONFIG_DIR
NOVA_FRONTEND_DIST=$INSTALL_DIR/frontend/dist
NOVA_SSL_CERTFILE=$([[ "$USE_TLS" -eq 1 ]] && echo "$CERT_FILE" || true)
NOVA_SSL_KEYFILE=$([[ "$USE_TLS" -eq 1 ]] && echo "$KEY_FILE" || true)
NOVA_COOKIE_SECURE=$([[ "$USE_TLS" -eq 1 ]] && echo true || echo false)
NOVA_SECRET_KEY=$SECRET_KEY
NOVA_LOG_LEVEL=info

# Applications gérées (adapter si besoin)
NOVA_MANAGED_UNITS_RAW=$MANAGED_UNITS
NOVA_MINECRAFT_DIR=$MINECRAFT_DIR
NOVA_MINECRAFT_LABEL=Celestech
NOVA_DISCORD_DIR=$DISCORD_DIR
NOVA_TERMINAL_CWD=$TERMINAL_CWD
NOVA_FILE_ROOTS_RAW=$FILE_ROOTS

# RCON : mot de passe lu dans server.properties (rcon.password) du dossier Minecraft
NOVA_RCON_HOST=127.0.0.1
NOVA_RCON_PORT=25575

# NOVA AI Studio (projets dans $DATA_DIR/ai ; limites pour préserver Minecraft)
NOVA_AI_ENABLED=true
NOVA_AI_MAX_CONCURRENT_JOBS=2
NOVA_AI_MAX_MEMORY_MB=3072
NOVA_AI_JOB_CPU_SECONDS=1800
NOVA_AI_JOB_TIMEOUT_SECONDS=3600
NOVA_AI_MAX_THREADS=2
NOVA_AI_NICE=10

# Module Musique (moteur séparé nova-music.service sur 127.0.0.1:$MUSIC_PORT)
NOVA_MUSIC_ENABLED=true
NOVA_MUSIC_ROOT=$MUSIC_DIR
NOVA_MUSIC_ENGINE_URL=http://127.0.0.1:$MUSIC_PORT
NOVA_MUSIC_ENGINE_TOKEN=__MUSIC_TOKEN__
NOVA_MUSIC_UPLOAD_MAX_MB=256

# Helpers privilégiés (sudoers limité)
NOVA_USE_SUDO=true
NOVA_HELPER_DIR=/usr/local/sbin
EOF
  umask 022
  chown root:"$SERVICE_GROUP" "$ENV_FILE"
  chmod 0640 "$ENV_FILE"
  echo "Fichier $ENV_FILE créé."
else
  chown root:"$SERVICE_GROUP" "$ENV_FILE"
  chmod 0640 "$ENV_FILE"
  echo "Fichier $ENV_FILE existant conservé."
fi
# Assure NOVA_SOURCE_DIR (dépôt source pour la mise à jour depuis l'application) sans écraser une valeur existante.
if [[ -f "$ENV_FILE" ]] && ! grep -q '^NOVA_SOURCE_DIR=' "$ENV_FILE"; then
  printf 'NOVA_SOURCE_DIR=%s\n' "$PROJECT_DIR" >> "$ENV_FILE"
  chown root:"$SERVICE_GROUP" "$ENV_FILE"
  chmod 0640 "$ENV_FILE"
  echo "NOVA_SOURCE_DIR ajouté : $PROJECT_DIR"
fi

# Applique le mode choisi au fichier de configuration (y compris une installation existante).
if [[ "$USE_TLS" -eq 1 ]]; then
  set_env NOVA_SSL_CERTFILE "$CERT_FILE" "$ENV_FILE"
  set_env NOVA_SSL_KEYFILE "$KEY_FILE" "$ENV_FILE"
  set_env NOVA_COOKIE_SECURE true "$ENV_FILE"
  set_env NOVA_PORT "$PORT" "$ENV_FILE"
  echo "HTTPS activé dans $ENV_FILE (https://<adresse>:${PORT})."
else
  set_env NOVA_SSL_CERTFILE "" "$ENV_FILE"
  set_env NOVA_SSL_KEYFILE "" "$ENV_FILE"
  set_env NOVA_COOKIE_SECURE false "$ENV_FILE"
  set_env NOVA_PORT "$PORT" "$ENV_FILE"
  echo "HTTP sans certificat appliqué dans $ENV_FILE (http://<adresse>:${PORT})."
fi

# Dossier de stockage des projets IA (option --ai-dir).
if [[ -n "$AI_DIR" ]]; then
  install -d -m 0755 "$AI_DIR"
  set_env NOVA_AI_DIR "$AI_DIR" "$ENV_FILE"
  echo "Dossier IA configuré : $AI_DIR (NOVA_AI_DIR dans $ENV_FILE)."
fi

# --------------------------------------------------------------------------- Moteur musical (nova-music)
step "Configuration du moteur musical (/etc/nova/music.env)"
# Jeton partagé backend <-> moteur : généré une fois, conservé entre les mises à jour.
if [[ -f "$MUSIC_ENV_FILE" ]]; then
  MUSIC_TOKEN="$(grep -E '^NOVA_MUSIC_ENGINE_TOKEN=' "$MUSIC_ENV_FILE" 2>/dev/null | tail -n1 | cut -d= -f2- | tr -d '[:space:]' || true)"
fi
if [[ ! -f "$MUSIC_ENV_FILE" || -z "${MUSIC_TOKEN:-}" ]]; then
  MUSIC_TOKEN="$(openssl rand -hex 32)"
  umask 027
  cat > "$MUSIC_ENV_FILE" <<EOF
# NOVA Server Manager - moteur musical (généré par install.sh ; 0640 root:nova)
NOVA_MUSIC_HOST=127.0.0.1
NOVA_MUSIC_ENGINE_PORT=$MUSIC_PORT
NOVA_MUSIC_ROOT=$MUSIC_DIR
NOVA_MUSIC_DATA_DIR=$MUSIC_DATA_DIR
NOVA_MUSIC_ENGINE_TOKEN=$MUSIC_TOKEN
NOVA_MUSIC_OUTPUT=auto
NOVA_MUSIC_FFMPEG=$(command -v ffmpeg 2>/dev/null || echo /usr/bin/ffmpeg)
NOVA_MUSIC_FFPROBE=$(command -v ffprobe 2>/dev/null || echo /usr/bin/ffprobe)
NOVA_MUSIC_YTDLP=$(command -v yt-dlp 2>/dev/null || echo /usr/bin/yt-dlp)
EOF
  umask 022
  echo "Fichier $MUSIC_ENV_FILE créé."
else
  set_env NOVA_MUSIC_ROOT "$MUSIC_DIR" "$MUSIC_ENV_FILE"
  set_env NOVA_MUSIC_ENGINE_PORT "$MUSIC_PORT" "$MUSIC_ENV_FILE"
  set_env NOVA_MUSIC_DATA_DIR "$MUSIC_DATA_DIR" "$MUSIC_ENV_FILE"
  set_env NOVA_MUSIC_FFMPEG "$(command -v ffmpeg 2>/dev/null || echo /usr/bin/ffmpeg)" "$MUSIC_ENV_FILE"
  set_env NOVA_MUSIC_FFPROBE "$(command -v ffprobe 2>/dev/null || echo /usr/bin/ffprobe)" "$MUSIC_ENV_FILE"
  set_env NOVA_MUSIC_YTDLP "$(command -v yt-dlp 2>/dev/null || echo /usr/bin/yt-dlp)" "$MUSIC_ENV_FILE"
  echo "Fichier $MUSIC_ENV_FILE existant mis à jour (jeton conservé)."
fi
chown root:"$SERVICE_GROUP" "$MUSIC_ENV_FILE"
chmod 0640 "$MUSIC_ENV_FILE"
# Le premier démarrage a généré le fichier avec un marqueur ? Jamais : on remplit directement.
set_env NOVA_MUSIC_ENABLED true "$ENV_FILE"
set_env NOVA_MUSIC_ROOT "$MUSIC_DIR" "$ENV_FILE"
set_env NOVA_MUSIC_ENGINE_URL "http://127.0.0.1:$MUSIC_PORT" "$ENV_FILE"
set_env NOVA_MUSIC_ENGINE_TOKEN "$MUSIC_TOKEN" "$ENV_FILE"
set_env NOVA_MUSIC_UPLOAD_MAX_MB 256 "$ENV_FILE"
# Remplace le marqueur éventuel du heredoc initial par le vrai jeton.
if grep -q '^NOVA_MUSIC_ENGINE_TOKEN=__MUSIC_TOKEN__$' "$ENV_FILE" 2>/dev/null; then
  sed -i "s|^NOVA_MUSIC_ENGINE_TOKEN=__MUSIC_TOKEN__$|NOVA_MUSIC_ENGINE_TOKEN=${MUSIC_TOKEN}|" "$ENV_FILE"
fi
echo "Module Musique configuré (NOVA_MUSIC_ROOT=$MUSIC_DIR, moteur http://127.0.0.1:$MUSIC_PORT)."

# Option --terminal-runas : les shells proposés par l'interface sont le lanceur sous cet utilisateur.
if [[ -n "$TERMINAL_RUNAS_USER" ]]; then
  set_env NOVA_TERMINAL_RUNAS_USER "$TERMINAL_RUNAS_USER" "$ENV_FILE"
  set_env NOVA_TERMINAL_SHELLS_RAW "$TERMINAL_SHELL_WRAPPER,$TERMINAL_NOVA_WRAPPER" "$ENV_FILE"
  set_env NOVA_TERMINAL_DEFAULT_SHELL "$TERMINAL_SHELL_WRAPPER" "$ENV_FILE"
  set_env NOVA_TERMINAL_CWD "$TERMINAL_CWD" "$ENV_FILE"
  echo "Terminal configuré : choix '$TERMINAL_RUNAS_USER' ($TERMINAL_SHELL_WRAPPER) et 'nova' ($TERMINAL_NOVA_WRAPPER)."
fi

HELPERS_CONF="$CONFIG_DIR/helpers.conf"
if [[ ! -f "$HELPERS_CONF" ]]; then
  cat > "$HELPERS_CONF" <<EOF
# Configuration des helpers root NOVA (ne pas rendre accessible en écriture à "nova")
DISCORD_DIR=$DISCORD_DIR
BACKUP_STAGING_DIR=$BACKUP_STAGING_DIR
NOVA_GROUP=$SERVICE_GROUP
EOF
  chown root:root "$HELPERS_CONF"
  chmod 0644 "$HELPERS_CONF"
fi

UNITS_FILE="$CONFIG_DIR/managed-units"
if [[ ! -f "$UNITS_FILE" ]]; then
  : > "$UNITS_FILE"
  IFS=',' read -ra UNIT_LIST <<< "$MANAGED_UNITS"
  for unit in "${UNIT_LIST[@]}"; do
    unit="${unit// /}"
    [[ -n "$unit" ]] && echo "$unit" >> "$UNITS_FILE"
  done
  chown root:root "$UNITS_FILE"
  chmod 0644 "$UNITS_FILE"
  echo "Unités gérées : $(tr '\n' ' ' < "$UNITS_FILE")"
else
  echo "Liste des unités gérées existante conservée : $(tr '\n' ' ' < "$UNITS_FILE")"
fi

# --------------------------------------------------------------------------- 6. Helpers root + sudoers
step "Helpers privilégiés et sudoers limité"
for helper in nova-ctl nova-power nova-dnf nova-backup-discord nova-restore-discord nova-update; do
  [[ -f "$PROJECT_DIR/scripts/helpers/$helper" ]] || die "Helper manquant : scripts/helpers/$helper"
  install -o root -g root -m 0755 "$PROJECT_DIR/scripts/helpers/$helper" "/usr/local/sbin/$helper"
done

# Lanceur du terminal (option --terminal-runas) : ouvre un shell sous l'utilisateur Linux choisi.
if [[ -n "$TERMINAL_RUNAS_USER" ]]; then
  cat > "$TERMINAL_SHELL_WRAPPER" <<EOF
#!/usr/bin/env bash
# Lanceur du terminal NOVA : ouvre un shell de connexion interactif sous l'utilisateur Fedora prévu.
# -il charge /etc/profile et ~/.bash_profile de cet utilisateur : même invite, alias et PATH
# que dans un terminal ouvert sur la machine. Les options reçues sont ignorées (fixées ici).
set -euo pipefail
exec /usr/bin/sudo -n -H -u '$TERMINAL_RUNAS_USER' /bin/bash -il
EOF
  chown root:root "$TERMINAL_SHELL_WRAPPER"
  chmod 0755 "$TERMINAL_SHELL_WRAPPER"
  echo "Lanceur du terminal installé : $TERMINAL_SHELL_WRAPPER (utilisateur $TERMINAL_RUNAS_USER)."

  # Second lanceur : shell sous le compte du service "nova" (aucun sudo, aucun privilège en plus).
  cat > "$TERMINAL_NOVA_WRAPPER" <<'EOF'
#!/usr/bin/env bash
# Lanceur du terminal NOVA : shell de connexion interactif sous le compte du service (nova).
set -euo pipefail
exec /bin/bash -il
EOF
  chown root:root "$TERMINAL_NOVA_WRAPPER"
  chmod 0755 "$TERMINAL_NOVA_WRAPPER"
  echo "Lanceur du terminal installé : $TERMINAL_NOVA_WRAPPER (utilisateur $SERVICE_USER)."
fi

SUDOERS_TMP="$(mktemp)"
cat > "$SUDOERS_TMP" <<'EOF'
# NOVA Server Manager - permissions privilégiées strictement limitées.
# Aucun accès shell root. Chaque helper valide ses arguments et ses allowlists.
Defaults:nova !requiretty
Defaults:nova env_reset
# Aucune « leçon » sudo dans le terminal de l'application.
Defaults:nova lecture=never
Defaults:nova secure_path="/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"

nova ALL=(root) NOPASSWD: /usr/local/sbin/nova-ctl
nova ALL=(root) NOPASSWD: /usr/local/sbin/nova-power
nova ALL=(root) NOPASSWD: /usr/local/sbin/nova-dnf
nova ALL=(root) NOPASSWD: /usr/local/sbin/nova-backup-discord
nova ALL=(root) NOPASSWD: /usr/local/sbin/nova-restore-discord
nova ALL=(root) NOPASSWD: /usr/local/sbin/nova-update
nova ALL=(root) NOPASSWD: /usr/bin/ss -tulpn
nova ALL=(root) NOPASSWD: /usr/bin/firewall-cmd --state
nova ALL=(root) NOPASSWD: /usr/bin/firewall-cmd --list-all
nova ALL=(root) NOPASSWD: /usr/bin/tailscale status --json
nova ALL=(root) NOPASSWD: /usr/bin/tailscale status
EOF
# Option --terminal-runas : autorise le service à ouvrir un shell sous CET utilisateur
# uniquement (aucun shell root, commande fixée à /bin/bash -il).
if [[ -n "$TERMINAL_RUNAS_USER" ]]; then
  printf '%s\n' "$SERVICE_USER ALL=($TERMINAL_RUNAS_USER) NOPASSWD: /bin/bash -il" >> "$SUDOERS_TMP"
fi
if visudo -cf "$SUDOERS_TMP" >/dev/null 2>&1; then
  install -o root -g root -m 0440 "$SUDOERS_TMP" "$SUDOERS_FILE"
  echo "Règles sudo installées : $SUDOERS_FILE"
else
  rm -f "$SUDOERS_TMP"
  die "Le fichier sudoers généré est invalide (visudo -cf a échoué)."
fi
rm -f "$SUDOERS_TMP"

# --------------------------------------------------------------------------- 7. ACL dossiers de jeux
step "Accès aux dossiers de jeux"
if [[ -d "$MINECRAFT_DIR" ]]; then
  command -v setfacl >/dev/null 2>&1 || dnf install -y -q acl >/dev/null 2>&1 || true
  if command -v setfacl >/dev/null 2>&1; then
    # Traversée seule sur les parents (aucune lecture), droits complets sur le dossier Minecraft.
    PARENT="$MINECRAFT_DIR"
    while [[ "$PARENT" != "/" ]]; do
      PARENT="$(dirname "$PARENT")"
      setfacl -m "u:$SERVICE_USER:--x" "$PARENT" 2>/dev/null || true
    done
    setfacl -R -m "u:$SERVICE_USER:rwX" "$MINECRAFT_DIR" 2>/dev/null || true
    setfacl -R -d -m "u:$SERVICE_USER:rwX" "$MINECRAFT_DIR" 2>/dev/null || true
    echo "ACL accordées à '$SERVICE_USER' sur $MINECRAFT_DIR (et traversée des parents)."
  else
    warn "setfacl indisponible : accordez manuellement l'accès de '$SERVICE_USER' à $MINECRAFT_DIR (ou définissez NOVA_USE_SUDO / les bons chemins)."
  fi
else
  warn "Dossier Minecraft introuvable ($MINECRAFT_DIR) : ACL non appliquées. Modifiez NOVA_MINECRAFT_DIR dans $ENV_FILE puis relancez l'installation."
fi
if [[ -n "$AI_DIR" && -d "$AI_DIR" ]]; then
  command -v setfacl >/dev/null 2>&1 || dnf install -y -q acl >/dev/null 2>&1 || true
  if command -v setfacl >/dev/null 2>&1; then
    # Traversée seule sur les parents (ex. /home/nova-admin), droits complets sur le dossier IA.
    PARENT="$AI_DIR"
    while [[ "$PARENT" != "/" ]]; do
      PARENT="$(dirname "$PARENT")"
      setfacl -m "u:$SERVICE_USER:--x" "$PARENT" 2>/dev/null || true
    done
    setfacl -R -m "u:$SERVICE_USER:rwX" "$AI_DIR" 2>/dev/null || true
    setfacl -R -d -m "u:$SERVICE_USER:rwX" "$AI_DIR" 2>/dev/null || true
    echo "ACL accordées à '$SERVICE_USER' sur le dossier IA $AI_DIR (et traversée des parents)."
  else
    warn "setfacl indisponible : accordez manuellement l'accès de '$SERVICE_USER' à $AI_DIR."
  fi
fi
# Module Musique : dossier musical autorisé (créé s'il n'existe pas) + ACL pour le service.
if [[ ! -d "$MUSIC_DIR" ]]; then
  install -d -m 0750 -o "$SERVICE_USER" -g "$SERVICE_GROUP" "$MUSIC_DIR"
  echo "Dossier musical créé : $MUSIC_DIR (owner $SERVICE_USER)."
else
  echo "Dossier musical existant conservé : $MUSIC_DIR."
fi
command -v setfacl >/dev/null 2>&1 || dnf install -y -q acl >/dev/null 2>&1 || true
if command -v setfacl >/dev/null 2>&1; then
  PARENT="$MUSIC_DIR"
  while [[ "$PARENT" != "/" ]]; do
    PARENT="$(dirname "$PARENT")"
    setfacl -m "u:$SERVICE_USER:--x" "$PARENT" 2>/dev/null || true
  done
  setfacl -R -m "u:$SERVICE_USER:rwX" "$MUSIC_DIR" 2>/dev/null || true
  setfacl -R -d -m "u:$SERVICE_USER:rwX" "$MUSIC_DIR" 2>/dev/null || true
  echo "ACL accordées à '$SERVICE_USER' sur $MUSIC_DIR (lecture/écriture, traversée des parents)."
else
  warn "setfacl indisponible : accordez manuellement l'accès de '$SERVICE_USER' à $MUSIC_DIR."
fi
# Accès aux périphériques audio (facultatif : le moteur lit en mode « null » si aucun périphérique).
if getent group audio >/dev/null 2>&1; then
  usermod -aG audio "$SERVICE_USER" >/dev/null 2>&1 || true
fi
if [[ -d "$DISCORD_DIR" ]]; then
  echo "Dossier Discord : accès direct NON accordé à '$SERVICE_USER' (sauvegardes/restaurations via helpers root, .env jamais copié)."
else
  warn "Dossier Discord introuvable ($DISCORD_DIR). Modifiez DISCORD_DIR dans $HELPERS_CONF et NOVA_DISCORD_DIR dans $ENV_FILE."
fi

# Option --terminal-runas : traversée seule du home de l'utilisateur cible (aucune lecture).
if [[ -n "$TERMINAL_RUNAS_USER" && -n "$RUNAS_HOME" ]]; then
  command -v setfacl >/dev/null 2>&1 || dnf install -y -q acl >/dev/null 2>&1 || true
  if command -v setfacl >/dev/null 2>&1; then
    setfacl -m "u:$SERVICE_USER:--x" "$RUNAS_HOME" 2>/dev/null || true
    echo "Traversée accordée à '$SERVICE_USER' sur $RUNAS_HOME (terminal --terminal-runas=$TERMINAL_RUNAS_USER)."
  else
    warn "setfacl indisponible : accordez manuellement \"u:$SERVICE_USER:--x\" sur $RUNAS_HOME."
  fi

  # Contrôle réel : le compte du service ouvre bien /bin/bash -il sous l'utilisateur cible,
  # et le lanceur du compte "nova" répond aussi.
  step "Contrôle du terminal (--terminal-runas=$TERMINAL_RUNAS_USER)"
  if [[ ! -x "$TERMINAL_SHELL_WRAPPER" ]]; then
    warn "Lanceur du terminal absent ou non exécutable : $TERMINAL_SHELL_WRAPPER"
  elif [[ ! -x "$TERMINAL_NOVA_WRAPPER" ]]; then
    warn "Lanceur du terminal absent ou non exécutable : $TERMINAL_NOVA_WRAPPER"
  else
    TERM_MARKER="NOVA_TERMINAL_OK_$TERMINAL_RUNAS_USER"
    TERM_CHECK_OUT="$(printf 'echo %s\nexit\n' "$TERM_MARKER" | timeout 30 runuser -u "$SERVICE_USER" -- "$TERMINAL_SHELL_WRAPPER" 2>&1 || true)"
    if grep -qx "$TERM_MARKER" <<<"$TERM_CHECK_OUT"; then
      echo "Contrôle réussi : '$SERVICE_USER' ouvre /bin/bash -il sous '$TERMINAL_RUNAS_USER'."
    else
      warn "Contrôle du terminal en échec : '$SERVICE_USER' n'a pas pu ouvrir /bin/bash -il sous '$TERMINAL_RUNAS_USER'."
      echo "  Sortie obtenue : ${TERM_CHECK_OUT:-<vide>}" >&2
      echo "  Vérifiez la règle : sudo -l -U $SERVICE_USER  (attendu : $SERVICE_USER ALL=($TERMINAL_RUNAS_USER) NOPASSWD: /bin/bash -il)" >&2
      echo "  Vérifiez aussi : visudo -c et sudo -n -u $TERMINAL_RUNAS_USER /bin/bash -il" >&2
    fi
  fi
fi

# --------------------------------------------------------------------------- 7 bis. Broker root et PAM
# Le broker remplace progressivement sudo : un démon root écoute sur un socket Unix,
# vérifie l'UID et les groupes de l'appelant (SO_PEERCRED) et n'exécute que des
# actions présentes dans sa liste blanche. Aucun shell, aucune commande libre.
step "Broker root (nova-broker) et authentification PAM"

nova_ensure_group() { # nova_ensure_group NOM GID_PRÉFÉRÉ
  local name="$1" preferred="$2" candidate=""
  if getent group "$name" >/dev/null 2>&1; then
    echo "Groupe $name déjà présent (GID $(getent group "$name" | cut -d: -f3))."
    return 0
  fi
  candidate="$preferred"
  if getent group "$candidate" >/dev/null 2>&1; then
    candidate=""
    local gid
    for gid in $(seq 960 999); do
      if ! getent group "$gid" >/dev/null 2>&1; then candidate="$gid"; break; fi
    done
    [[ -n "$candidate" ]] || { warn "Aucun GID libre dans la plage 960-999 pour $name."; return 1; }
    echo "GID $preferred déjà utilisé : $name reçoit le GID $candidate."
  fi
  groupadd -g "$candidate" "$name" || return 1
  echo "Groupe $name créé (GID $candidate)."
}

BROKER_GROUPS_OK=1
nova_ensure_group nova-admin 970 || BROKER_GROUPS_OK=0
nova_ensure_group nova-operator 971 || BROKER_GROUPS_OK=0
nova_ensure_group nova-viewer 972 || BROKER_GROUPS_OK=0
# Le compte système "nova" garde son fonctionnement actuel (helpers sudo) et n'est
# volontairement membre d'aucun groupe du broker.
if id -nG "$SERVICE_USER" 2>/dev/null | tr ' ' '\n' | grep -qxE 'nova-(admin|operator|viewer)'; then
  warn "Le compte $SERVICE_USER appartient à un groupe du broker : retirez-le (gpasswd -d) s'il n'en a pas besoin."
fi

# Comptes humains autorisés (option --broker-users). Aucun par défaut.
if [[ -n "$BROKER_USERS" ]]; then
  for entry in "${BROKER_USER_ENTRIES[@]}"; do
    entry="${entry// /}"
    [[ -z "$entry" ]] && continue
    broker_name="${entry%%:*}"
    broker_role="operator"
    [[ "$entry" == *:* ]] && broker_role="${entry##*:}"
    if ! id -u "$broker_name" >/dev/null 2>&1; then
      warn "Compte $broker_name introuvable : non ajouté au groupe nova-$broker_role."
      continue
    fi
    if [[ -n "$(id -u "$broker_name" | awk '$1 < 1000')" ]]; then
      warn "Compte $broker_name (UID < 1000) refusé par le broker : non ajouté."
      continue
    fi
    usermod -aG "nova-$broker_role" "$broker_name"
    echo "Compte $broker_name ajouté au groupe nova-$broker_role."
  done
else
  echo "Aucun compte humain ajouté au broker (option --broker-users pour en ajouter)."
fi

# Configuration du broker : jamais écrasée si elle existe.
if [[ -f "$BROKER_CONFIG_FILE" ]]; then
  chown root:root "$BROKER_CONFIG_FILE"
  chmod 0640 "$BROKER_CONFIG_FILE"
  echo "Configuration existante conservée : $BROKER_CONFIG_FILE"
elif [[ -f "$PROJECT_DIR/broker/broker.toml.exemple" ]]; then
  install -o root -g root -m 0640 "$PROJECT_DIR/broker/broker.toml.exemple" "$BROKER_CONFIG_FILE"
  echo "Configuration créée : $BROKER_CONFIG_FILE"
else
  warn "Modèle broker/broker.toml.exemple absent : $BROKER_CONFIG_FILE non créé."
fi

# Démon et unité systemd.
BROKER_PRESENT=0
if [[ -f "$PROJECT_DIR/broker/nova_broker.py" ]]; then
  install -d -m 0755 -o root -g root "$BROKER_LIB_DIR"
  install -o root -g root -m 0755 "$PROJECT_DIR/broker/nova_broker.py" "$BROKER_BIN"
  BROKER_PRESENT=1
  echo "Démon installé : $BROKER_BIN"
else
  warn "broker/nova_broker.py absent : le broker n'est pas installé (étape ignorée)."
fi

if [[ "$BROKER_PRESENT" -eq 1 ]]; then
  # Dossier d'exécution : socket accessible en écriture aux seuls membres de nova-admin.
  install -d -m 0750 -o root -g nova-admin "$BROKER_RUN_DIR" 2>/dev/null || install -d -m 0755 -o root -g root "$BROKER_RUN_DIR"
  cat > "$TMPFILES_FILE" <<'EOF'
# NOVA Server Manager - dossier d'exécution du broker (recréé au démarrage).
d /run/nova 0750 root nova-admin -
EOF
  chown root:root "$TMPFILES_FILE"
  chmod 0644 "$TMPFILES_FILE"
  if command -v systemd-tmpfiles >/dev/null 2>&1; then
    systemd-tmpfiles --create "$TMPFILES_FILE" >/dev/null 2>&1 || true
  fi

  cat > "$BROKER_UNIT_PATH" <<'EOF'
[Unit]
Description=NOVA Server Manager - broker root (socket Unix, actions limitées)
Documentation=file:/etc/nova/broker.toml
After=local-fs.target
Before=nova.service

[Service]
Type=simple
User=root
Group=root
# Aucun privilège nouveau (setuid/setgid bloqués) : systemctl reste joignable via D-Bus.
NoNewPrivileges=yes
ExecStart=/usr/bin/python3 /usr/local/lib/nova/nova_broker.py --config /etc/nova/broker.toml
Restart=on-failure
RestartSec=2
TimeoutStopSec=10
ProtectSystem=strict
ProtectHome=read-only
PrivateTmp=yes
PrivateDevices=yes
ReadWritePaths=/run/nova
RestrictAddressFamilies=AF_UNIX
RestrictSUIDSGID=yes
LockPersonality=yes
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectControlGroups=yes
ProtectClock=yes
ProtectHostname=yes
SystemCallFilter=@system-service
SystemCallErrorNumber=EPERM
MemoryDenyWriteExecute=no
# Volontairement vide : le broker n'a pas besoin de capacités propres (root via UID 0).
CapabilityBoundingSet=

[Install]
WantedBy=multi-user.target
EOF
  chown root:root "$BROKER_UNIT_PATH"
  chmod 0644 "$BROKER_UNIT_PATH"
  BROKER_READY=1
  echo "Unité installée : $BROKER_UNIT_PATH"
fi

# Service PAM « nova » : mots de passe Linux uniquement, aucun nullok, aucun repli.
PAM_TMP="$(mktemp)"
cat > "$PAM_TMP" <<'EOF'
#%PAM-1.0
# NOVA Server Manager - authentification des comptes Linux pour le broker.
# Le broker (root) appelle ce service ; pam_unix lit /etc/shadow.
# Aucun nullok : un compte sans mot de passe ne peut pas s'authentifier.
auth      required  pam_unix.so
account   required  pam_unix.so
EOF
if [[ -f "$PAM_SERVICE_FILE" ]] && cmp -s "$PAM_TMP" "$PAM_SERVICE_FILE"; then
  echo "Service PAM déjà à jour : $PAM_SERVICE_FILE"
  rm -f "$PAM_TMP"
else
  if [[ -f "$PAM_SERVICE_FILE" ]]; then
    PAM_BACKUP="$PAM_SERVICE_FILE.bak.$(date +%Y%m%d-%H%M%S)"
    cp -a "$PAM_SERVICE_FILE" "$PAM_BACKUP"
    echo "Service PAM existant sauvegardé : $PAM_BACKUP"
  fi
  install -o root -g root -m 0644 "$PAM_TMP" "$PAM_SERVICE_FILE"
  rm -f "$PAM_TMP"
  echo "Service PAM installé : $PAM_SERVICE_FILE"
fi
# Ne teste jamais un mot de passe ici (aucun secret ne doit passer par la ligne de commande).
if command -v pamtester >/dev/null 2>&1; then
  echo "pamtester présent : test manuel possible (pamtester nova <utilisateur> authenticate)."
else
  echo "pamtester absent : syntaxe PAM non vérifiée (aucune installation automatique)."
fi

# SELinux : jamais de passage en permissive depuis ce script.
if command -v getenforce >/dev/null 2>&1; then
  SELINUX_MODE="$(getenforce 2>/dev/null || echo Inconnu)"
  case "$SELINUX_MODE" in
    Enforcing) echo "SELinux : Enforcing." ;;
    *) warn "SELinux est en mode $SELINUX_MODE : laissez-le en Enforcing (aucune modification appliquée par ce script)." ;;
  esac
  if [[ "$SELINUX_MODE" == "Enforcing" && "$BROKER_PRESENT" -eq 1 ]]; then
    if command -v semanage >/dev/null 2>&1; then
      echo "SELinux : contexte par défaut (bin_t pour le script, var_run_t pour le socket) suffisant ; aucune règle ajoutée."
    else
      echo "semanage absent : contexte SELinux non vérifié (surveillez ausearch -m avc après le premier démarrage)."
    fi
  fi
fi

# Le fichier sudoers existant est conservé : ce bloc n'ajoute aucune règle NOPASSWD.
if [[ -d /run/systemd/system && "$BROKER_READY" -eq 1 ]]; then
  systemctl daemon-reload
  systemctl enable nova-broker.service >/dev/null 2>&1 || true
  if systemctl restart nova-broker.service 2>/dev/null; then
    sleep 1
    if systemctl is-active --quiet nova-broker.service; then
      echo "nova-broker.service est actif."
    else
      warn "nova-broker.service n'est pas actif : journalctl -u nova-broker.service -n 50 --no-pager"
    fi
  else
    warn "Démarrage de nova-broker.service impossible : vérifiez la configuration puis : sudo systemctl start nova-broker"
  fi
elif [[ "$BROKER_READY" -eq 1 ]]; then
  warn "systemd n'est pas actif : unité du broker installée mais non démarrée."
fi

# --------------------------------------------------------------------------- 7 ter. Moteur IA local (Ollama, optionnel)
step "Moteur IA local (Ollama)"
OLLAMA_UNIT="ollama.service"
OLLAMA_DROPIN_DIR="/etc/systemd/system/ollama.service.d"
OLLAMA_DROPIN="$OLLAMA_DROPIN_DIR/nova-resources.conf"
OLLAMA_TEMPLATE="$PROJECT_DIR/scripts/ollama-resources.conf"
OLLAMA_SCRIPT_URL="https://ollama.com/install.sh"
# Empreinte du script officiel constatée le 22/12/2026 (Ollama 0.40.21, GitHub).
# Elle change à chaque version : l'empreinte réelle est toujours affichée avant exécution.
OLLAMA_SCRIPT_SHA256_REFERENCE="17659c2456c9e65a3b11056b76da51774911cb822f47bf44f7f3ecc0c40528a8"

# MemoryMax du drop-in : 55 % de la RAM réelle, plancher à 512 Mo.
ollama_memory_max() {
  local total_kb total_mb max_mb
  total_kb="$(awk '/^MemTotal:/ {print $2}' /proc/meminfo 2>/dev/null || true)"
  [[ "$total_kb" =~ ^[0-9]+$ ]] || { printf ''; return 0; }
  total_mb=$(( total_kb / 1024 ))
  (( total_mb >= 1024 )) || { printf ''; return 0; }
  max_mb=$(( total_mb * 55 / 100 ))
  (( max_mb >= 512 )) || max_mb=512
  printf '%sM' "$max_mb"
}

# Contrôle : Ollama doit écouter uniquement sur 127.0.0.1:11434. Aucun service n'est arrêté.
ollama_listen_report() {
  local out bad addr
  if ! command -v ss >/dev/null 2>&1; then
    warn "ss absent : écoute de 127.0.0.1:11434 non vérifiée."
    return 0
  fi
  out="$(ss -tlnH 2>/dev/null | awk '$4 ~ /:11434$/ {print $4}' || true)"
  if [[ -z "$out" ]]; then
    warn "Ollama n'écoute pas encore sur le port 11434 (démarrage en cours ou échec)."
    return 0
  fi
  bad=0
  while IFS= read -r addr; do
    case "$addr" in
      127.0.0.1:11434|'[::1]:11434') ;;
      *) bad=1 ;;
    esac
  done <<<"$out"
  if [[ "$bad" -eq 1 ]]; then
    warn "Ollama écoute sur une adresse non locale : $out"
    warn "Ajoutez Environment=\"OLLAMA_HOST=127.0.0.1:11434\" dans /etc/systemd/system/ollama.service.d/ puis :"
    warn "  sudo systemctl daemon-reload && sudo systemctl restart ollama"
  else
    echo "Ollama écoute uniquement sur 127.0.0.1:11434."
  fi
}

write_ollama_dropin() {
  local memmax
  if [[ ! -f "$OLLAMA_TEMPLATE" ]]; then
    warn "Modèle absent : $OLLAMA_TEMPLATE (drop-in de ressources non écrit)."
    return 0
  fi
  memmax="$(ollama_memory_max)"
  if [[ -z "$memmax" ]]; then
    warn "RAM totale inconnue : drop-in non écrit, Ollama garde ses réglages par défaut."
    return 0
  fi
  install -d -m 0755 "$OLLAMA_DROPIN_DIR"
  sed "s|@MEMORY_MAX@|$memmax|" "$OLLAMA_TEMPLATE" > "$OLLAMA_DROPIN"
  chmod 0644 "$OLLAMA_DROPIN"
  echo "Garde-fou ressources : MemoryMax=$memmax (55 % de la RAM, calculé à l'installation)."
}

# Télécharge le script officiel, affiche son empreinte, demande confirmation, puis l'exécute.
install_ollama_official() {
  local tmp sha answer
  command -v curl >/dev/null 2>&1 || { warn "curl absent : installation automatique impossible."; return 1; }
  tmp="$(mktemp /tmp/nova-ollama-install.XXXXXX)" || return 1
  if ! curl -fsSL --proto '=https' --tlsv1.2 --max-time 60 -o "$tmp" "$OLLAMA_SCRIPT_URL"; then
    rm -f "$tmp"
    warn "Téléchargement du script officiel impossible : $OLLAMA_SCRIPT_URL"
    return 1
  fi
  sha="$(sha256sum "$tmp" | awk '{print $1}')"
  echo "Script officiel   : $OLLAMA_SCRIPT_URL"
  echo "Empreinte SHA-256 : $sha"
  if [[ "$sha" != "$OLLAMA_SCRIPT_SHA256_REFERENCE" ]]; then
    warn "Cette empreinte diffère de celle notée le 22/12/2026 : version plus récente probable du script."
    warn "Comparez-la sur https://github.com/ollama/ollama/releases avant d'accepter."
  fi
  if ! command -v zstd >/dev/null 2>&1; then
    warn "Le script officiel décompresse une archive .tar.zst : installez d'abord zstd (sudo dnf install zstd)."
  fi
  if [[ "${NOVA_AI_CONFIRM:-0}" != "1" ]]; then
    if [[ ! -t 0 ]]; then
      warn "Confirmation impossible (entrée non interactive). Deux solutions :"
      warn "  1. relancer avec NOVA_AI_CONFIRM=1"
      warn "  2. installer à la main : curl -fsSL $OLLAMA_SCRIPT_URL | sh"
      rm -f "$tmp"
      return 1
    fi
    printf 'Installer Ollama avec ce script (o/n) ? '
    read -r answer || answer="n"
    case "$answer" in
      o|O|oui|OUI|y|Y|yes) ;;
      *) echo "Installation annulée par l'utilisateur."; rm -f "$tmp"; return 1 ;;
    esac
  fi
  if sh "$tmp"; then
    rm -f "$tmp"
    return 0
  fi
  rm -f "$tmp"
  warn "Le script officiel a échoué. Procédure manuelle : docs/AI-LOCAL.md."
  return 1
}

if [[ "$WITH_AI" -eq 0 ]]; then
  echo "Moteur IA local non demandé (option --with-ai). Rien n'a été installé."
elif command -v ollama >/dev/null 2>&1; then
  echo "Ollama est déjà installé : aucune réinstallation."
  write_ollama_dropin
  if [[ -d /run/systemd/system ]]; then
    systemctl daemon-reload || warn "daemon-reload impossible."
    systemctl enable "$OLLAMA_UNIT" >/dev/null 2>&1 || warn "Activation de $OLLAMA_UNIT impossible."
    systemctl restart "$OLLAMA_UNIT" || warn "Redémarrage de $OLLAMA_UNIT impossible : journalctl -u $OLLAMA_UNIT -n 50"
    sleep 2
    if systemctl is-active --quiet "$OLLAMA_UNIT"; then AI_READY=1; else warn "$OLLAMA_UNIT n'est pas actif."; fi
  else
    AI_READY=1
  fi
  ollama_listen_report
else
  echo "Ollama n'est pas installé."
  if install_ollama_official; then
    write_ollama_dropin
    if [[ -d /run/systemd/system ]]; then
      systemctl daemon-reload || warn "daemon-reload impossible."
      systemctl enable --now "$OLLAMA_UNIT" || warn "Démarrage de $OLLAMA_UNIT impossible : journalctl -u $OLLAMA_UNIT -n 50"
      sleep 2
      if systemctl is-active --quiet "$OLLAMA_UNIT"; then AI_READY=1; else warn "$OLLAMA_UNIT n'est pas actif."; fi
    elif command -v ollama >/dev/null 2>&1; then
      AI_READY=1
    fi
    ollama_listen_report
  else
    echo "Moteur IA local non installé. La page NOVA AI expliquera comment l'installer."
  fi
fi

# --------------------------------------------------------------------------- 8. Service systemd
step "Service systemd nova.service"
if [[ "$RUST_READY" -eq 1 ]]; then
  install -o root -g root -m 0644 "$PROJECT_DIR/scripts/nova.service" "$UNIT_PATH"
else
  # Repli : même unité durcie, mais exécutant le backend Python.
  sed -e 's|^ExecStart=.*|ExecStart=/opt/nova/venv/bin/python -m app.server|' \
      -e 's|^WorkingDirectory=.*|WorkingDirectory=/opt/nova/backend|' \
      "$PROJECT_DIR/scripts/nova.service" > "$UNIT_PATH"
  chown root:root "$UNIT_PATH"
  chmod 0644 "$UNIT_PATH"
fi
if [[ -d /run/systemd/system ]]; then
  systemctl daemon-reload
  systemctl enable nova.service >/dev/null 2>&1 || true
  if [[ -f "$MUSIC_ENGINE_DIR/nova_music_engine.py" ]]; then
    systemctl enable nova-music.service >/dev/null 2>&1 || true
  fi
else
  warn "systemd n'est pas actif dans cet environnement : service installé mais non démarré."
fi

# --------------------------------------------------------------------------- 9. Compte administrateur
step "Compte administrateur"
NEED_ADMIN=0
if [[ ! -f "$DATA_DIR/nova.db" || "$FORCE_ADMIN_PASSWORD" -eq 1 ]]; then
  NEED_ADMIN=1
fi
ADMIN_PASSWORD="${NOVA_ADMIN_PASSWORD:-}"
if [[ "$NEED_ADMIN" -eq 1 ]]; then
  if [[ -z "$ADMIN_PASSWORD" ]]; then
    if [[ ! -t 0 ]]; then
      die "Définissez NOVA_ADMIN_PASSWORD (10 caractères minimum, 3 types de caractères) ou relancez dans un terminal interactif."
    fi
    read -r -s -p "Mot de passe du compte administrateur « $ADMIN_USER » : " ADMIN_PASSWORD; echo
    read -r -s -p "Confirmez le mot de passe : " ADMIN_CONFIRM; echo
    [[ "$ADMIN_PASSWORD" == "$ADMIN_CONFIRM" ]] || die "Les mots de passe ne correspondent pas."
    unset ADMIN_CONFIRM
  fi
  [[ ${#ADMIN_PASSWORD} -ge 10 ]] || die "Le mot de passe doit contenir au moins 10 caractères (3 types de caractères : minuscules, majuscules, chiffres, symboles)."
  (
    cd "$INSTALL_DIR/backend"
    set -a
    # shellcheck disable=SC1090
    . "$ENV_FILE"
    set +a
    if [[ "$RUST_READY" -eq 1 ]]; then
      NOVA_ADMIN_PASSWORD="$ADMIN_PASSWORD" runuser -u "$SERVICE_USER" --preserve-environment -- \
        "$INSTALL_DIR/bin/nova-server" create-admin --username "$ADMIN_USER" --update
    else
      NOVA_ADMIN_PASSWORD="$ADMIN_PASSWORD" runuser -u "$SERVICE_USER" --preserve-environment -- \
        "$INSTALL_DIR/venv/bin/python" -m app.cli create-admin --username "$ADMIN_USER" --update
    fi
  )
  unset ADMIN_PASSWORD
  echo "Compte administrateur '$ADMIN_USER' prêt."
else
  echo "Base existante conservée. Pour redéfinir le mot de passe admin :"
  echo "  sudo ./scripts/install.sh --reset-admin-password"
fi

# --------------------------------------------------------------------------- 10. Démarrage
step "Démarrage du service"
if [[ -d /run/systemd/system ]]; then
  if [[ -f "$MUSIC_ENGINE_DIR/nova_music_engine.py" ]]; then
    systemctl restart nova-music.service || warn "Démarrage de nova-music.service impossible : journalctl -u nova-music.service -n 50 --no-pager"
    sleep 1
    if systemctl is-active --quiet nova-music.service; then
      echo "nova-music.service est actif."
    else
      warn "nova-music.service n'est pas actif. Consultez : journalctl -u nova-music.service -n 80 --no-pager"
    fi
  else
    warn "Moteur musical non installé : nova-music.service non démarré."
  fi
  systemctl restart nova.service
  sleep 2
  if systemctl is-active --quiet nova.service; then
    echo "nova.service est actif."
  else
    warn "nova.service n'est pas actif. Consultez : journalctl -u nova.service -n 80 --no-pager"
  fi
else
  if [[ "$RUST_READY" -eq 1 ]]; then
    echo "Démarrage manuel (sans systemd) : sudo -u nova env \$(grep -v '^#' $ENV_FILE | xargs) $INSTALL_DIR/bin/nova-server"
  else
    echo "Démarrage manuel (sans systemd) : sudo -u nova env \$(grep -v '^#' $ENV_FILE | xargs) $INSTALL_DIR/venv/bin/python -m app.server"
  fi
fi

# --------------------------------------------------------------------------- 11. Pare-feu (accès réseau local et Internet)
step "Pare-feu (firewalld)"
if command -v firewall-cmd >/dev/null 2>&1 && firewall-cmd --state >/dev/null 2>&1; then
  FW_ZONE="$(firewall-cmd --get-default-zone 2>/dev/null || echo public)"
  FW_CHANGED=0
  # Retire les règles « réseau local uniquement » d'une version précédente de NOVA.
  while IFS= read -r rule; do
    if firewall-cmd --permanent --zone="$FW_ZONE" --query-rich-rule="$rule" >/dev/null 2>&1; then
      if firewall-cmd --permanent --zone="$FW_ZONE" --remove-rich-rule="$rule" >/dev/null 2>&1; then
        FW_CHANGED=1
      fi
    fi
  done <<EOF
rule priority="-10" family="ipv4" source address="192.168.0.0/16" port port="${PORT}" protocol="tcp" accept
rule priority="-10" family="ipv4" source address="10.0.0.0/8" port port="${PORT}" protocol="tcp" accept
rule priority="-10" family="ipv4" source address="172.16.0.0/12" port port="${PORT}" protocol="tcp" accept
rule priority="-10" family="ipv6" source address="fc00::/7" port port="${PORT}" protocol="tcp" accept
rule priority="-10" family="ipv6" source address="fe80::/10" port port="${PORT}" protocol="tcp" accept
rule priority="10" family="ipv4" port port="${PORT}" protocol="tcp" drop
rule priority="10" family="ipv6" port port="${PORT}" protocol="tcp" drop
EOF
  if ! firewall-cmd --permanent --zone="$FW_ZONE" --query-port="${PORT}/tcp" >/dev/null 2>&1; then
    if firewall-cmd --permanent --zone="$FW_ZONE" --add-port="${PORT}/tcp" >/dev/null 2>&1; then
      FW_CHANGED=1
    fi
  fi
  if ! firewall-cmd --permanent --zone="$FW_ZONE" --query-port="${PORT}/tcp" >/dev/null 2>&1; then
    warn "Impossible d'ouvrir le port ${PORT}/tcp dans firewalld. Ajoutez-le manuellement :"
    warn "  sudo firewall-cmd --permanent --add-port=${PORT}/tcp && sudo firewall-cmd --reload"
  elif [[ "$FW_CHANGED" -eq 1 ]] && ! firewall-cmd --reload >/dev/null 2>&1; then
    warn "Modifications firewalld enregistrées mais rechargement impossible : sudo firewall-cmd --reload"
  else
    echo "Port ${PORT}/tcp ouvert dans firewalld (accès réseau local et Internet / Tailscale)."
  fi
else
  echo "firewalld inactif ou absent : aucun port à ouvrir."
fi

# --------------------------------------------------------------------------- Résumé
LAN_IP="$(hostname -I 2>/dev/null | tr ' ' '\n' | grep -E '^(10\.|192\.168\.|172\.(1[6-9]|2[0-9]|3[01])\.)' | head -n1 || true)"
HOST_IP="${LAN_IP:-$(hostname -I 2>/dev/null | awk '{print $1}')}"
if [[ "$USE_TLS" -eq 1 ]]; then
  SCHEME="https"
  ACCESS_NOTE="Application Windows   : indiquez cette adresse ; le certificat du serveur est accepté
                         automatiquement (aucun certificat à approuver)"
  STEP_TLS="1. Accès distant : installez Tailscale et remplacez le certificat auto-signé
     par « tailscale cert » (voir docs/INSTALL_FEDORA.md)."
else
  SCHEME="http"
  ACCESS_NOTE="Application Windows   : indiquez cette adresse (aucun certificat à approuver)"
  STEP_TLS="1. Accès distant : installez Tailscale (le trafic est chiffré par Tailscale, même en HTTP).
     Pour revenir en HTTPS (recommandé) : relancez sans --no-tls."
fi
# Fichier récapitulatif : tout ce qu'il faut renseigner pour que NOVA fonctionne.
# Écrit à chaque installation, puis affiché à la fin du script (et rouvert au besoin
# avec : sudo less /etc/nova/nova-installation.txt).
INSTALL_FILE="$CONFIG_DIR/nova-installation.txt"
ALL_IPS="$(hostname -I 2>/dev/null | tr ' ' '\n' | grep -E '^[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+$' | tr '\n' ' ' || true)"
INSTALL_DATE="$(date '+%Y-%m-%d %H:%M')"
umask 022
cat > "$INSTALL_FILE" <<EOF
============================================================================
 NOVA Server Manager - récapitulatif d'installation ($INSTALL_DATE)
============================================================================
Ce fichier liste tout ce qui doit être renseigné pour que NOVA fonctionne.
Il ne contient aucun mot de passe.

--------------------------------------------------------------------------
1. ADRESSE D'ACCÈS
--------------------------------------------------------------------------
 Interface Web        : ${SCHEME}://${HOST_IP:-<ip-serveur>}:${PORT}
 Autres adresses IP   : ${ALL_IPS:-aucune détectée}
 Compte administrateur: ${ADMIN_USER}
 (mot de passe : saisi pendant l'installation, volontairement non écrit ici)
 Accès distant        : Tailscale recommandé, ne pas exposer le port ${PORT} sur Internet.

--------------------------------------------------------------------------
2. EMPLACEMENTS CONFIGURÉS (à vérifier)
--------------------------------------------------------------------------
 Serveur Minecraft    : ${MINECRAFT_DIR}
   -> NOVA_MINECRAFT_DIR dans ${ENV_FILE}
 Bot Discord          : ${DISCORD_DIR}
   -> NOVA_DISCORD_DIR dans ${ENV_FILE} et DISCORD_DIR dans $HELPERS_CONF
 Dossier musical      : ${MUSIC_DIR}
   -> NOVA_MUSIC_ROOT dans ${ENV_FILE} et ${MUSIC_ENV_FILE}
 Dossier IA           : ${AI_DIR:-$DATA_DIR/ai}
   -> NOVA_AI_DIR (facultatif)
 Terminal, départ     : ${TERMINAL_CWD}
   -> NOVA_TERMINAL_CWD
 Dossiers fichiers    : ${FILE_ROOTS}
   -> NOVA_FILE_ROOTS_RAW
 Unités gérables      : $(tr '\n' ' ' < "$UNITS_FILE" 2>/dev/null || echo "(aucune)")
   -> ${UNITS_FILE} et NOVA_MANAGED_UNITS_RAW
 Port HTTPS / HTTP    : ${PORT}
 Certificat TLS       : $([[ "$USE_TLS" -eq 1 ]] && echo "$CONFIG_DIR/tls/nova.crt" || echo "désactivé (--no-tls)")

--------------------------------------------------------------------------
3. CE QU'IL FAUT RENSEIGNER À LA MAIN
--------------------------------------------------------------------------
 [ ] rcon.password dans ${MINECRAFT_DIR}/server.properties
     (obligatoire pour la console Minecraft ; même valeur que dans le jeu).
 [ ] Vérifier que ${MINECRAFT_DIR} et ${DISCORD_DIR} existent sur CE serveur.
 [ ] Vérifier la liste des unités gérables : ${UNITS_FILE}
     (noms exacts donnés par : systemctl list-units --type=service).
 [ ] Adresse IP / nom du serveur dans l'application Windows ou le navigateur.
 [ ] Accès distant : installer Tailscale, puis remplacer le certificat auto-signé
     par « sudo tailscale cert --cert-file $CERT_FILE --key-file $KEY_FILE ${FQDN:-<nom-serveur>} ».
 [ ] Comptes autorisés sur le broker root (facultatif) :
     sudo ./scripts/install.sh --broker-users nom:admin
 [ ] Moteur IA local (facultatif) : sudo ./scripts/install.sh --with-ai

--------------------------------------------------------------------------
4. COMMANDES UTILES
--------------------------------------------------------------------------
 Vérifier l'état        : systemctl status nova.service nova-music.service
 Journaux NOVA          : journalctl -u nova.service -f
 Journaux musique       : journalctl -u nova-music.service -f
 Redémarrer             : sudo systemctl restart nova.service
 Mettre à jour le code  : sudo ./scripts/update.sh
 Contrôle complet       : sudo ./scripts/verify-fedora.sh

--------------------------------------------------------------------------
5. FICHIERS IMPORTANTS
--------------------------------------------------------------------------
 Configuration          : ${ENV_FILE}
 Configuration musique  : ${MUSIC_ENV_FILE}
 Helpers (helpers.conf) : $HELPERS_CONF
 Données + base SQLite  : ${DATA_DIR}/nova.db
 Sauvegardes            : ${BACKUP_DIR}
 Code installé          : ${INSTALL_DIR}
 Broker root            : ${BROKER_SOCKET} ($([[ "$BROKER_READY" -eq 1 ]] && echo "actif" || echo "non installé"))
============================================================================
EOF
chown root:root "$INSTALL_FILE" 2>/dev/null || true
chmod 0644 "$INSTALL_FILE" 2>/dev/null || true
umask 022
echo "Récapitulatif écrit : $INSTALL_FILE"

cat <<EOF

============================================================================
 NOVA Server Manager est installé.
============================================================================
 Interface Web (${SCHEME^^})  : ${SCHEME}://${HOST_IP:-<ip-serveur>}:${PORT}
$ACCESS_NOTE
 Compte administrateur : ${ADMIN_USER}
 Accès                 : réseau local et Internet (Tailscale recommandé à distance)
 Données               : ${DATA_DIR} (base SQLite nova.db, sauvegardes)
 Configuration         : ${ENV_FILE}
 Journaux              : journalctl -u nova.service -f

 Broker root           : $([[ "$BROKER_READY" -eq 1 ]] && echo "actif (socket $BROKER_SOCKET)" || echo "non installé")
 Groupes du broker     : nova-admin, nova-operator, nova-viewer (aucun membre par défaut)
 Authentification PAM  : $PAM_SERVICE_FILE (pam_unix, sans nullok)
 Vérification broker   : sudo ./scripts/verify-fedora.sh
 Journal du broker     : journalctl -u nova-broker.service -f

 Moteur IA local       : $([[ "$AI_READY" -eq 1 ]] && echo "Ollama actif sur 127.0.0.1:11434" || echo "non installé (relancez avec --with-ai)")
 Garde-fou ressources  : $([[ -f "$OLLAMA_DROPIN" ]] && echo "$OLLAMA_DROPIN" || echo "non installé")
 Documentation IA      : docs/AI-LOCAL.md

 Moteur musical        : $([[ "$MUSIC_READY" -eq 1 ]] && echo "nova-music.service (ffmpeg présent, 127.0.0.1:$MUSIC_PORT)" || echo "ffmpeg manquant : installez ffmpeg/ffprobe puis redémarrez nova-music.service")
 Dossier musical       : $MUSIC_DIR (formats mp3, wav, flac, ogg, opus, m4a, aac)
 Configuration musique : $MUSIC_ENV_FILE
 Journal musique       : journalctl -u nova-music.service -f
 Documentation musique : docs/MUSIQUE.md

 Étapes suivantes recommandées :
  $STEP_TLS
  2. Vérifiez /etc/nova/managed-units et NOVA_MANAGED_UNITS_RAW (services gérables).
  3. Renseignez rcon.password dans server.properties pour la console Minecraft.
  4. Ajoutez les comptes humains du broker si nécessaire :
     sudo ./scripts/install.sh --broker-users nova-admin:admin
     puis vérifiez : sudo ./scripts/verify-fedora.sh
  5. N'exposez jamais le port ${PORT} directement sur Internet (utilisez Tailscale).
     En HTTP (--no-tls), le mot de passe circule en clair sur le réseau local : réservez-le au réseau
     de confiance (maison / Tailscale) ou relancez sans --no-tls pour activer HTTPS.
============================================================================
 Récapitulatif complet : $INSTALL_FILE
 Pour le relire : sudo less $INSTALL_FILE
============================================================================
EOF

# Installation terminée : le récapitulatif s'ouvre automatiquement (dernier écran visible).
echo
echo "============================================================================"
echo " INSTALLATION TERMINÉE SUR FEDORA"
echo " Ouverture automatique du récapitulatif : $INSTALL_FILE"
echo "============================================================================"
echo
if [[ -s "$INSTALL_FILE" ]]; then
  # Terminal interactif : ouverture dans less (défilement). Sinon : affichage simple.
  if [[ -t 1 ]] && command -v less >/dev/null 2>&1; then
    less -R -F -X "$INSTALL_FILE" || cat "$INSTALL_FILE"
  else
    cat "$INSTALL_FILE"
  fi
else
  warn "Récapitulatif absent : relisez la configuration dans $ENV_FILE"
fi
