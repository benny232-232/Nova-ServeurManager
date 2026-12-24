#!/bin/bash
# ============================================================================
# NOVA Server Manager - mise à jour sur Fedora Server
#
# Met à jour le code (backend Rust, backend Python de repli + interface Web compilée),
# les dépendances, les helpers root et le service systemd SANS toucher à :
#   - /etc/nova/nova.env, /etc/nova/helpers.conf, /etc/nova/tls, /etc/nova/managed-units
#   - /var/lib/nova (base SQLite, sauvegardes)
#
# Usage : sudo ./scripts/update.sh [--build-frontend] [--no-restart]
# ============================================================================
set -euo pipefail

PROJECT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
INSTALL_DIR="/opt/nova"
SERVICE_USER="nova"
SERVICE_GROUP="nova"
BUILD_FRONTEND=0
RESTART=1

step() { printf '\n\033[1;36m==> %s\033[0m\n' "$*"; }
die()  { printf '\033[1;31m[erreur] %s\033[0m\n' "$*" >&2; exit 1; }

while [[ $# -gt 0 ]]; do
  case "$1" in
    --build-frontend) BUILD_FRONTEND=1; shift ;;
    --no-restart) RESTART=0; shift ;;
    -h|--help)
      echo "Usage : sudo ./scripts/update.sh [--build-frontend] [--no-restart]"
      exit 0 ;;
    *) die "Option inconnue : $1" ;;
  esac
done

[[ ${EUID} -eq 0 ]] || die "Exécutez ce script avec sudo (ou en root)."
[[ -f /etc/nova/nova.env ]] || die "NOVA n'est pas installé (/etc/nova/nova.env absent). Lancez d'abord scripts/install.sh."
[[ -f "$PROJECT_DIR/backend/requirements.txt" && -f "$PROJECT_DIR/rust/Cargo.toml" ]] || die "Lancez le script depuis l'archive NOVA extraite."

if [[ "$BUILD_FRONTEND" -eq 1 || ! -f "$PROJECT_DIR/frontend/dist/index.html" ]]; then
  step "Construction de l'interface Web"
  command -v npm >/dev/null 2>&1 || die "npm est requis pour construire l'interface."
  (cd "$PROJECT_DIR/frontend" && npm ci --no-audit --no-fund && npm run build)
fi

step "Sauvegarde préalable"
STAMP="$(date -u +%Y%m%d-%H%M%S)"
BACKUP_FILE="/var/lib/nova/backups/auto/pre-update-$STAMP.tar.gz"
install -d -m 0700 -o "$SERVICE_USER" -g "$SERVICE_GROUP" /var/lib/nova/backups/auto
if [[ -d /opt/nova/backend/app ]]; then
  tar -czf "$BACKUP_FILE" -C /opt/nova backend/app 2>/dev/null || true
  chown "$SERVICE_USER:$SERVICE_GROUP" "$BACKUP_FILE" 2>/dev/null || true
  chmod 0600 "$BACKUP_FILE" 2>/dev/null || true
  echo "Code précédent archivé : $BACKUP_FILE"
fi

step "Mise à jour du code"
rm -rf "$INSTALL_DIR/backend" "$INSTALL_DIR/frontend"
install -d -m 0755 -o root -g root "$INSTALL_DIR/backend" "$INSTALL_DIR/frontend"
cp -a "$PROJECT_DIR/backend/app" "$INSTALL_DIR/backend/app"
cp -a "$PROJECT_DIR/backend/requirements.txt" "$INSTALL_DIR/backend/requirements.txt"
cp -a "$PROJECT_DIR/frontend/dist" "$INSTALL_DIR/frontend/dist"
chown -R root:root "$INSTALL_DIR/backend" "$INSTALL_DIR/frontend"
find "$INSTALL_DIR/backend" "$INSTALL_DIR/frontend" -type d -exec chmod 0755 {} +
find "$INSTALL_DIR/backend" "$INSTALL_DIR/frontend" -type f -exec chmod 0644 {} +

step "Dépendances Python"
"$INSTALL_DIR/venv/bin/pip" install --quiet --disable-pip-version-check -r "$INSTALL_DIR/backend/requirements.txt"

step "Backend Rust (nova-server)"
install -d -m 0755 -o root -g root "$INSTALL_DIR/bin"
RUST_UPDATED=0
if [[ -x "$PROJECT_DIR/rust/bin/nova-server" ]] && "$PROJECT_DIR/rust/bin/nova-server" --version >/dev/null 2>&1; then
  install -o root -g root -m 0755 "$PROJECT_DIR/rust/bin/nova-server" "$INSTALL_DIR/bin/nova-server"
  RUST_UPDATED=1
  echo "Binaire Rust précompilé installé : $($INSTALL_DIR/bin/nova-server --version)."
elif command -v cargo >/dev/null 2>&1; then
  echo "Compilation du backend Rust (quelques minutes)…"
  if (cd "$PROJECT_DIR/rust" && cargo build --release --locked >/tmp/nova-cargo-build.log 2>&1); then
    install -o root -g root -m 0755 "$PROJECT_DIR/rust/target/release/nova-server" "$INSTALL_DIR/bin/nova-server"
    RUST_UPDATED=1
    echo "Backend Rust compilé et installé : $($INSTALL_DIR/bin/nova-server --version)."
  else
    warn_build() { :; }
    echo "Avertissement : compilation Rust impossible (voir /tmp/nova-cargo-build.log)." >&2
  fi
fi
if [[ "$RUST_UPDATED" -eq 0 && ! -x "$INSTALL_DIR/bin/nova-server" ]]; then
  echo "Avertissement : backend Rust indisponible ; le service Python existant est conservé." >&2
fi

step "Helpers privilégiés"
for helper in nova-ctl nova-power nova-dnf nova-backup-discord nova-restore-discord; do
  if [[ -f "$PROJECT_DIR/scripts/helpers/$helper" ]]; then
    install -o root -g root -m 0755 "$PROJECT_DIR/scripts/helpers/$helper" "/usr/local/sbin/$helper"
  fi
done

step "Service systemd"
if [[ -f "$PROJECT_DIR/scripts/nova.service" && -x "$INSTALL_DIR/bin/nova-server" ]]; then
  install -o root -g root -m 0644 "$PROJECT_DIR/scripts/nova.service" /etc/systemd/system/nova.service
else
  echo "Unité systemd existante conservée (binaire Rust absent ou archive incomplète)."
fi
if [[ -d /run/systemd/system ]]; then
  systemctl daemon-reload
  if [[ "$RESTART" -eq 1 ]]; then
    systemctl restart nova.service
    sleep 2
    if systemctl is-active --quiet nova.service; then
      echo "nova.service redémarré et actif."
    else
      echo "ERREUR : nova.service n'est pas actif. Consultez : journalctl -u nova.service -n 80 --no-pager" >&2
      exit 1
    fi
  else
    echo "Redémarrage ignoré (--no-restart)."
  fi
else
  echo "systemd inactif : redémarrage manuel requis."
fi

step "Vérification de santé"
PORT="$(grep -E '^NOVA_PORT=' /etc/nova/nova.env | tail -n1 | cut -d= -f2 || true)"
PORT="${PORT:-8443}"
if command -v curl >/dev/null 2>&1 && [[ "$RESTART" -eq 1 ]]; then
  if curl -fsSk --max-time 8 "https://127.0.0.1:${PORT}/api/health" >/dev/null 2>&1 || \
     curl -fsS --max-time 8 "http://127.0.0.1:${PORT}/api/health" >/dev/null 2>&1; then
    echo "API NOVA joignable sur le port ${PORT}."
  else
    echo "Avertissement : /api/health ne répond pas encore (démarrage en cours ?)." >&2
  fi
fi

echo
echo "Mise à jour terminée. Configuration et données conservées."
