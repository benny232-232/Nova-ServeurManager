#!/bin/bash
# ============================================================================
# NOVA Server Manager - désinstallation sur Fedora Server
#
# Retire proprement une installation NOVA (ancienne ou NEON) :
#   - services systemd nova* (nova.service, nova-broker.service, drop-ins)
#   - lanceur/helpers /usr/local/sbin/nova-* et règles /etc/sudoers.d/nova*
#   - fichier PAM /etc/pam.d/nova et dossier de socket /run/nova
#   - ACL « u:nova » accordées sur les dossiers de jeux, le home et le dossier IA
#   - code /opt/nova
#   - données /etc/nova et /var/lib/nova (seulement avec --purge)
#   - utilisateur/groupe système nova et groupes nova-admin/operator/viewer
#     (seulement avec --purge)
#   - port NOVA dans firewalld
#
# Rien n'est touché hors de ces chemins connus. Les services celestech,
# discord-bot, playit, tailscaled et cpu-guard ne sont jamais arrêtés, ni
# SELinux modifié, ni le serveur redémarré.
#
# Usage : sudo ./scripts/uninstall.sh [options]
# ============================================================================
set -euo pipefail

INSTALL_DIR="/opt/nova"
CONFIG_DIR="/etc/nova"
DATA_DIR="/var/lib/nova"
RUN_DIR="/run/nova"
PAM_FILE="/etc/pam.d/nova"
SERVICE_USER="nova"
SERVICE_GROUP="nova"
SUDOERS_PREFIX="/etc/sudoers.d/nova"
HELPERS_DIR="/usr/local/sbin"
DEPLOY_DIR="${NOVA_DEPLOY_DIR:-/home/nova-admin/nova-deploy}"
DEFAULT_PORT="8443"

NOVA_GROUPS=("nova-admin" "nova-operator" "nova-viewer")
HELPERS=(
  nova-ctl nova-power nova-dnf nova-backup-discord nova-restore-discord
  nova-terminal-shell nova-terminal-shell-nova nova-broker
)
# Services du serveur qui ne doivent JAMAIS être arrêtés par ce script.
PROTECTED_UNITS=(
  celestech.service
  discord-bot.service
  playit.service
  tailscaled.service
  cpu-guard.service
)

DRY_RUN=0
ASSUME_YES=0
PURGE=0
REMOVE_DEPLOY=0
REMOVE_OLLAMA=0
BACKUP_DEST=""
FAILURES=0

usage() {
  cat <<'EOF'
Usage : sudo ./scripts/uninstall.sh [options]

Désinstalle NOVA du serveur Fedora. Sans option, le code et les services sont
retirés, mais /etc/nova et /var/lib/nova (base + sauvegardes) sont conservés.

Options :
  --dry-run          Afficher ce qui serait fait, sans rien modifier
  --yes, -y          Ne pas demander de confirmation
  --keep-data        Garder /etc/nova et /var/lib/nova (comportement par défaut)
  --purge            Supprimer aussi /etc/nova, /var/lib/nova, l'utilisateur et
                     le groupe "nova", et les groupes nova-admin/operator/viewer
                     s'ils sont vides
  --backup <dossier> Enregistrer /etc/nova et /var/lib/nova dans une archive
                     tar.gz (root, mode 600) avant suppression. L'archive
                     contient des secrets : ne la copiez pas ailleurs.
  --deploy-dir       Supprimer aussi le dossier de dépôt /home/nova-admin/nova-deploy
  --remove-ollama    Supprimer aussi Ollama (uniquement s'il a été installé pour
                     NEON). À n'utiliser que si aucun autre logiciel ne l'utilise.
  -h, --help         Afficher cette aide

Exemples :
  sudo ./scripts/uninstall.sh --dry-run
  sudo ./scripts/uninstall.sh --backup /root --purge --yes
  sudo ./scripts/uninstall.sh --remove-ollama --deploy-dir

Le script est idempotent : relancé après une désinstallation, il ne fait rien
et se termine sans erreur.
EOF
}

step() { printf '\n\033[1;36m==> %s\033[0m\n' "$*"; }
info() { printf '    %s\n' "$*"; }
ok()   { printf '    \033[1;32mOK\033[0m %s\n' "$*"; }
ko()   { printf '    \033[1;31mÉCHEC\033[0m %s\n' "$*"; FAILURES=$((FAILURES + 1)); }
skip() { printf '    \033[1;33mignoré\033[0m %s\n' "$*"; }
warn() { printf '\033[1;33m[attention] %s\033[0m\n' "$*"; }
die()  { printf '\033[1;31m[erreur] %s\033[0m\n' "$*" >&2; exit 1; }

# Exécute une commande, ou l'affiche seulement en mode --dry-run.
act() {
  if [[ "$DRY_RUN" -eq 1 ]]; then
    if [[ "${1:-}" == "quiet" ]]; then shift; fi
    printf '    [dry-run] %s\n' "$*"
    return 0
  fi
  "$@"
}

# Commande silencieuse dont l'échec n'arrête pas le script.
quiet() { "$@" >/dev/null 2>&1 || true; }

# Supprime un chemin après vérification stricte : chemin absolu, connu, sans "..".
rm_path() {
  local path="$1"
  [[ -n "$path" ]] || die "Chemin vide refusé."
  [[ "$path" == /* ]] || die "Chemin relatif refusé : $path"
  [[ "$path" != *..* ]] || die "Chemin avec '..' refusé : $path"
  case "$path" in
    "$INSTALL_DIR"|"$CONFIG_DIR"|"$DATA_DIR"|"$RUN_DIR"|"$DEPLOY_DIR") ;;
    "$PAM_FILE"|/etc/logrotate.d/nova|/tmp/nova-cargo-build.log) ;;
    /etc/nova/music.env|/var/lib/nova/music) ;;
    /etc/systemd/system/nova*.service|/etc/systemd/system/nova*.service.d) ;;
    /usr/local/sbin/nova-*) ;;
    /etc/sudoers.d/nova*) ;;
    /var/log/nova) ;;
    /usr/local/bin/ollama|/usr/bin/ollama|/usr/share/ollama|/usr/lib/ollama|/var/lib/ollama) \
      [[ "$REMOVE_OLLAMA" -eq 1 ]] || die "Suppression d'Ollama non demandée : $path" ;;
    /etc/systemd/system/ollama.service|/etc/systemd/system/ollama.service.d) \
      [[ "$REMOVE_OLLAMA" -eq 1 ]] || die "Suppression d'Ollama non demandée : $path" ;;
    *) die "Chemin refusé par sécurité : $path" ;;
  esac
  if [[ ! -e "$path" && ! -L "$path" ]]; then
    skip "absent : $path"
    return 0
  fi
  info "suppression : $path"
  if [[ "$DRY_RUN" -eq 0 ]]; then
    rm -rf -- "$path"
  fi
}

have_systemd() { [[ -d /run/systemd/system ]] && command -v systemctl >/dev/null 2>&1; }

confirm() {
  [[ "$ASSUME_YES" -eq 1 ]] && return 0
  local answer=""
  read -r -p "Tapez « oui » pour continuer : " answer || true
  [[ "$answer" == "oui" || "$answer" == "o" ]] || { echo "Annulé."; exit 0; }
}

# --------------------------------------------------------------------------- Options
while [[ $# -gt 0 ]]; do
  case "$1" in
    --dry-run) DRY_RUN=1; shift ;;
    --yes|-y) ASSUME_YES=1; shift ;;
    --keep-data) PURGE=0; shift ;;
    --purge) PURGE=1; shift ;;
    --backup) BACKUP_DEST="${2:-}"; [[ -n "$BACKUP_DEST" ]] || die "--backup demande un dossier."; shift 2 ;;
    --deploy-dir) REMOVE_DEPLOY=1; shift ;;
    --remove-ollama) REMOVE_OLLAMA=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Option inconnue : $1" >&2; usage; exit 2 ;;
  esac
done

[[ ${EUID} -eq 0 ]] || die "Exécutez ce script avec sudo (ou en root)."

if [[ "$BACKUP_DEST" == "/" || -z "$BACKUP_DEST" ]]; then
  [[ -z "$BACKUP_DEST" ]] || die "Dossier de sauvegarde refusé : /"
fi
if [[ -n "$BACKUP_DEST" ]]; then
  [[ "$BACKUP_DEST" == /* ]] || die "Le dossier de sauvegarde doit être un chemin absolu."
  [[ "$BACKUP_DEST" != *..* ]] || die "Le dossier de sauvegarde ne doit pas contenir '..'."
  case "$BACKUP_DEST" in
    "$DATA_DIR"|"$DATA_DIR"/*|"$CONFIG_DIR"|"$CONFIG_DIR"/*) die "Le dossier de sauvegarde ne peut pas être dans $DATA_DIR ou $CONFIG_DIR." ;;
  esac
fi

# Lecture de la configuration AVANT toute suppression (port, dossiers ACL).
env_get() {
  local key="$1" file="$CONFIG_DIR/nova.env"
  [[ -r "$file" ]] || return 0
  grep -E "^${key}=" "$file" 2>/dev/null | tail -n1 | cut -d= -f2- \
    | sed -e 's/^"//' -e 's/"$//' -e "s/^'//" -e "s/'$//" || true
}

PORT="$(env_get NOVA_PORT)"
[[ "$PORT" =~ ^[0-9]{2,5}$ ]] || PORT="$DEFAULT_PORT"
MC_DIR="$(env_get NOVA_MINECRAFT_DIR)"
DISCORD_DIR="$(env_get NOVA_DISCORD_DIR)"
TERM_CWD="$(env_get NOVA_TERMINAL_CWD)"
AI_DIR="$(env_get NOVA_AI_DIR)"
MUSIC_DIR="$(env_get NOVA_MUSIC_ROOT)"
[[ -n "$MUSIC_DIR" ]] || MUSIC_DIR="/home/nova-admin/Musique"
FILE_ROOTS="$(env_get NOVA_FILE_ROOTS_RAW)"

# --------------------------------------------------------------------------- 1. Inventaire
step "Inventaire de l'installation NOVA"
FOUND=0
for p in "$INSTALL_DIR" "$CONFIG_DIR" "$DATA_DIR" "$RUN_DIR" "$PAM_FILE"; do
  if [[ -e "$p" ]]; then info "présent : $p"; FOUND=1; fi
done
UNITS=()
shopt -s nullglob
for unit_file in /etc/systemd/system/nova*.service; do
  UNITS+=("$unit_file")
  info "unité : $unit_file"
  FOUND=1
done
shopt -u nullglob
SUDOERS_FILES=()
shopt -s nullglob
for f in "$SUDOERS_PREFIX"*; do SUDOERS_FILES+=("$f"); info "sudoers : $f"; FOUND=1; done
shopt -u nullglob
for helper in "${HELPERS[@]}"; do
  if [[ -e "$HELPERS_DIR/$helper" ]]; then info "helper : $HELPERS_DIR/$helper"; FOUND=1; fi
done
if id -u "$SERVICE_USER" >/dev/null 2>&1; then info "utilisateur système : $SERVICE_USER"; FOUND=1; fi
for g in "${NOVA_GROUPS[@]}"; do
  if getent group "$g" >/dev/null 2>&1; then info "groupe : $g"; FOUND=1; fi
done
if [[ "$REMOVE_DEPLOY" -eq 1 && -e "$DEPLOY_DIR" ]]; then info "dossier de dépôt : $DEPLOY_DIR"; FOUND=1; fi
info "port NOVA : $PORT"

# ACL réellement posées (contrôle avant/après).
ACL_TARGETS=()
add_acl_target() {
  local d="${1:-}"
  [[ -n "$d" ]] || return 0
  [[ "$d" == /* ]] || return 0
  [[ -d "$d" ]] || return 0
  [[ "$d" != "/" ]] || return 0
  local existing
  for existing in "${ACL_TARGETS[@]:-}"; do
    [[ "$existing" == "$d" ]] && return 0
  done
  ACL_TARGETS+=("$d")
}
if command -v getfacl >/dev/null 2>&1; then
  add_acl_target "$MC_DIR"
  add_acl_target "/home/nova-admin/minecraft/celestech"
  add_acl_target "$AI_DIR"
  add_acl_target "$MUSIC_DIR"
  add_acl_target "/home/nova-admin/nova"
  add_acl_target "$DISCORD_DIR"
  add_acl_target "$TERM_CWD"
  add_acl_target "/home/nova-admin"
  if [[ -n "$FILE_ROOTS" ]]; then
    IFS=':' read -ra roots <<< "$FILE_ROOTS"
    for r in "${roots[@]}"; do add_acl_target "$r"; done
  fi
  # Ne garde que les dossiers qui portent vraiment une ACL pour "nova".
  KEPT=()
  for d in "${ACL_TARGETS[@]:-}"; do
    if getfacl -p "$d" 2>/dev/null | grep -qE "^user:${SERVICE_USER}:"; then KEPT+=("$d"); fi
  done
  if [[ ${#KEPT[@]} -eq 0 ]]; then
    ACL_TARGETS=()
  else
    ACL_TARGETS=("${KEPT[@]}")
  fi
  for d in "${ACL_TARGETS[@]:-}"; do
    [[ -n "$d" ]] && info "ACL u:$SERVICE_USER sur $d"
  done
fi
if [[ ${#ACL_TARGETS[@]} -gt 0 ]]; then FOUND=1; fi

# État des services protégés AVANT (pour comparer à la fin).
declare -A PROTECTED_BEFORE=()
if have_systemd; then
  for unit in "${PROTECTED_UNITS[@]}"; do
    if systemctl cat "$unit" >/dev/null 2>&1; then
      PROTECTED_BEFORE["$unit"]="$(systemctl is-active "$unit" 2>/dev/null || true)"
    fi
  done
fi

if [[ "$FOUND" -eq 0 ]]; then
  echo
  echo "Aucune installation NOVA détectée sur ce serveur. Rien à désinstaller."
  exit 0
fi

# --------------------------------------------------------------------------- 2. Plan + confirmation
step "Opérations prévues"
info "arrêt et suppression des unités nova* (aucune autre unité)"
info "suppression des helpers nova-* et des règles sudoers nova*"
info "suppression de $PAM_FILE et $RUN_DIR"
info "retrait des ACL u:$SERVICE_USER (${#ACL_TARGETS[@]} dossier(s))"
info "suppression du code $INSTALL_DIR"
if [[ "$PURGE" -eq 1 ]]; then
  info "PURGE : suppression de $CONFIG_DIR et $DATA_DIR (base + sauvegardes)"
  info "PURGE : suppression de l'utilisateur $SERVICE_USER et des groupes NOVA vides"
else
  info "conservation de $CONFIG_DIR et $DATA_DIR (option --purge pour tout supprimer)"
fi
info "fermeture du port $PORT/tcp dans firewalld (s'il est ouvert)"
[[ -n "$BACKUP_DEST" ]] && info "sauvegarde préalable dans $BACKUP_DEST"
[[ "$REMOVE_DEPLOY" -eq 1 ]] && info "suppression de $DEPLOY_DIR"
[[ "$REMOVE_OLLAMA" -eq 1 ]] && info "suppression d'Ollama (--remove-ollama)"
info "le serveur n'est pas redémarré ; Minecraft, Discord, Playit et Tailscale ne sont pas touchés"

if [[ "$DRY_RUN" -eq 1 ]]; then
  echo
  warn "Mode --dry-run : aucune modification ne sera faite."
else
  echo
  warn "Cette opération retire NOVA de ce serveur."
  confirm
fi

# --------------------------------------------------------------------------- 3. Sauvegarde
if [[ -n "$BACKUP_DEST" ]]; then
  step "Sauvegarde de la configuration et des données"
  # Le service est arrêté avant l'archive : la base SQLite est copiée à l'arrêt,
  # pas pendant une écriture. Il est arrêté et désactivé plus bas de toute façon.
  if have_systemd; then
    act quiet systemctl stop nova.service
    act quiet systemctl stop nova-broker.service
  fi
  [[ -d "$BACKUP_DEST" ]] || act mkdir -p -- "$BACKUP_DEST"
  if [[ "$DRY_RUN" -eq 0 ]]; then
    chmod 0700 "$BACKUP_DEST" 2>/dev/null || true
  fi
  STAMP="$(date -u +%Y%m%d-%H%M%S)"
  ARCHIVE="$BACKUP_DEST/nova-avant-desinstallation-$STAMP.tar.gz"
  TAR_ARGS=()
  [[ -d "$CONFIG_DIR" ]] && TAR_ARGS+=("etc/nova")
  [[ -d "$DATA_DIR" ]] && TAR_ARGS+=("var/lib/nova")
  if [[ ${#TAR_ARGS[@]} -eq 0 ]]; then
    skip "rien à sauvegarder (configuration et données absentes)"
  else
    info "archive : $ARCHIVE"
    if [[ "$DRY_RUN" -eq 0 ]]; then
      if tar -czf "$ARCHIVE" -C / "${TAR_ARGS[@]}" 2>/dev/null; then
        chown root:root "$ARCHIVE" 2>/dev/null || true
        chmod 0600 "$ARCHIVE" 2>/dev/null || true
        ok "sauvegarde créée ($(du -h "$ARCHIVE" | cut -f1))"
        warn "L'archive contient des secrets (/etc/nova/nova.env) : gardez-la en root."
      else
        die "Sauvegarde impossible : $ARCHIVE. Relancez avec un autre dossier ou sans --backup."
      fi
    else
      printf '    [dry-run] tar -czf %s -C / %s\n' "$ARCHIVE" "${TAR_ARGS[*]}"
    fi
  fi
fi

# --------------------------------------------------------------------------- 4. Services
step "Arrêt et suppression des services nova*"
if have_systemd; then
  shopt -s nullglob
  for unit_file in /etc/systemd/system/nova*.service; do
    unit="$(basename "$unit_file")"
    info "arrêt : $unit"
    act quiet systemctl disable --now "$unit"
    act quiet systemctl stop "$unit"
    act quiet systemctl reset-failed "$unit"
  done
  shopt -u nullglob
  # Processus restants (sessions de terminal, broker) : arrêt propre.
  if id -u "$SERVICE_USER" >/dev/null 2>&1; then
    if pgrep -u "$SERVICE_USER" >/dev/null 2>&1; then
      info "processus restants de l'utilisateur $SERVICE_USER : arrêt"
      act quiet pkill -TERM -u "$SERVICE_USER"
      if [[ "$DRY_RUN" -eq 0 ]]; then sleep 2; fi
      act quiet pkill -KILL -u "$SERVICE_USER"
    fi
  fi
fi
shopt -s nullglob
for unit_file in /etc/systemd/system/nova*.service; do
  rm_path "$unit_file"
done
for dropin in /etc/systemd/system/nova*.service.d; do
  rm_path "$dropin"
done
shopt -u nullglob
if have_systemd; then
  act quiet systemctl daemon-reload
  act quiet systemctl reset-failed 'nova*'
  ok "unités nova* retirées"
else
  skip "systemd inactif : rien à arrêter"
fi

# --------------------------------------------------------------------------- 5. Helpers, sudoers, PAM
step "Helpers privilégiés et règles sudo"
for helper in "${HELPERS[@]}"; do
  rm_path "$HELPERS_DIR/$helper"
done

step "Règles sudoers"
shopt -s nullglob
SUDOERS_FILES=("$SUDOERS_PREFIX"*)
shopt -u nullglob
if [[ ${#SUDOERS_FILES[@]} -eq 0 ]]; then
  skip "aucune règle /etc/sudoers.d/nova*"
else
  SUDO_BACKUP="$(mktemp -d)"
  chmod 0700 "$SUDO_BACKUP"
  for f in "${SUDOERS_FILES[@]}"; do
    cp -a "$f" "$SUDO_BACKUP/" 2>/dev/null || true
  done
  for f in "${SUDOERS_FILES[@]}"; do
    rm_path "$f"
  done
  if [[ "$DRY_RUN" -eq 0 ]]; then
    if command -v visudo >/dev/null 2>&1 && ! visudo -c >/dev/null 2>&1; then
      warn "visudo -c échoue après suppression : restauration des règles."
      for f in "${SUDOERS_FILES[@]}"; do
        cp -a "$SUDO_BACKUP/$(basename "$f")" "$f" 2>/dev/null || true
        chown root:root "$f" 2>/dev/null || true
        chmod 0440 "$f" 2>/dev/null || true
      done
      ko "règles sudoers restaurées (contrôle manuel nécessaire : visudo -c)"
    else
      ok "sudoers valide après suppression (visudo -c)"
    fi
  fi
  rm -rf -- "$SUDO_BACKUP"
fi

step "Fichier PAM et socket"
rm_path "$PAM_FILE"
rm_path "$RUN_DIR"

step "Configuration du moteur musical"
# La configuration du moteur est retirée ; les fichiers musicaux de l'utilisateur ne sont jamais supprimés.
if [[ "$PURGE" -eq 1 ]]; then
  rm_path /var/lib/nova/music
else
  skip "données du moteur conservées : /var/lib/nova/music (file d'attente, cache métadonnées)"
fi
rm_path /etc/nova/music.env
info "fichiers musicaux conservés : $MUSIC_DIR (jamais supprimés par ce script)"

# --------------------------------------------------------------------------- 6. ACL
step "Retrait des ACL u:$SERVICE_USER"
if [[ ${#ACL_TARGETS[@]} -eq 0 ]]; then
  skip "aucune ACL u:$SERVICE_USER détectée"
elif ! command -v setfacl >/dev/null 2>&1; then
  skip "setfacl absent : rien à retirer automatiquement"
else
  for d in "${ACL_TARGETS[@]:-}"; do
    [[ -n "$d" ]] || continue
    info "ACL : $d"
    # Récursif seulement sur les dossiers de jeu et le dossier IA (droits posés ainsi).
    RECURSIVE=0
    [[ -n "$MC_DIR" && "$d" == "$MC_DIR" ]] && RECURSIVE=1
    [[ -n "$AI_DIR" && "$d" == "$AI_DIR" ]] && RECURSIVE=1
    [[ -n "$MUSIC_DIR" && "$d" == "$MUSIC_DIR" ]] && RECURSIVE=1
    [[ "$d" == "/home/nova-admin/minecraft/celestech" ]] && RECURSIVE=1
    [[ -n "$DISCORD_DIR" && "$d" == "$DISCORD_DIR" ]] && RECURSIVE=1
    if [[ "$RECURSIVE" -eq 1 ]]; then
      act quiet setfacl -R -x "u:$SERVICE_USER" "$d"
      act quiet setfacl -R -x "d:u:$SERVICE_USER" "$d"
    else
      act quiet setfacl -x "u:$SERVICE_USER" "$d"
      act quiet setfacl -x "d:u:$SERVICE_USER" "$d"
    fi
    # Traversée seule accordée sur les parents : on la retire aussi.
    PARENT="$d"
    while [[ "$PARENT" != "/" && "$PARENT" != "." ]]; do
      PARENT="$(dirname "$PARENT")"
      [[ "$PARENT" == "/" ]] && break
      act quiet setfacl -x "u:$SERVICE_USER" "$PARENT"
    done
  done
  ok "ACL traitées"
fi

# --------------------------------------------------------------------------- 7. Code
step "Suppression du code"
rm_path "$INSTALL_DIR"
rm_path /tmp/nova-cargo-build.log

# --------------------------------------------------------------------------- 8. Données / utilisateur
if [[ "$PURGE" -eq 1 ]]; then
  step "Purge de la configuration, des données et du compte système"
  rm_path "$CONFIG_DIR"
  rm_path "$DATA_DIR"
  if [[ "$REMOVE_DEPLOY" -eq 1 ]]; then
    rm_path "$DEPLOY_DIR"
  fi
  if id -u "$SERVICE_USER" >/dev/null 2>&1; then
    info "suppression de l'utilisateur $SERVICE_USER"
    if [[ "$DRY_RUN" -eq 0 ]]; then
      crontab -u "$SERVICE_USER" -r >/dev/null 2>&1 || true
      if userdel "$SERVICE_USER" 2>/dev/null; then
        ok "utilisateur $SERVICE_USER supprimé"
      else
        ko "utilisateur $SERVICE_USER non supprimé (sessions ouvertes ?)"
      fi
      if getent group "$SERVICE_GROUP" >/dev/null 2>&1; then
        groupdel "$SERVICE_GROUP" >/dev/null 2>&1 || true
      fi
    else
      printf '    [dry-run] crontab -u %s -r ; userdel %s ; groupdel %s\n' "$SERVICE_USER" "$SERVICE_USER" "$SERVICE_GROUP"
    fi
  else
    skip "utilisateur $SERVICE_USER absent"
  fi
  for g in "${NOVA_GROUPS[@]}"; do
    if getent group "$g" >/dev/null 2>&1; then
      if [[ "$DRY_RUN" -eq 1 ]]; then
        printf '    [dry-run] groupdel %s (si vide)\n' "$g"
      elif [[ -z "$(getent group "$g" | cut -d: -f4)" ]]; then
        groupdel "$g" >/dev/null 2>&1 && ok "groupe $g supprimé" || ko "groupe $g non supprimé"
      else
        skip "groupe $g conservé (des membres y sont encore)"
      fi
    fi
  done
  rm_path /var/log/nova
else
  step "Conservation de la configuration et des données"
  [[ -d "$CONFIG_DIR" ]] && info "conservé : $CONFIG_DIR"
  [[ -d "$DATA_DIR" ]] && info "conservé : $DATA_DIR (base SQLite et sauvegardes)"
  if [[ "$REMOVE_DEPLOY" -eq 1 ]]; then
    step "Suppression du dossier de dépôt"
    rm_path "$DEPLOY_DIR"
  fi
  info "Pour tout supprimer plus tard :"
  info "  sudo $0 --purge"
fi

# --------------------------------------------------------------------------- 9. Ollama (optionnel)
if [[ "$REMOVE_OLLAMA" -eq 1 ]]; then
  step "Suppression d'Ollama (--remove-ollama)"
  warn "Ollama n'est retiré que si vous l'avez confirmé : modèles et utilisateur compris."
  confirm
  if have_systemd; then
    act quiet systemctl disable --now ollama.service
  fi
  rm_path /etc/systemd/system/ollama.service
  rm_path /etc/systemd/system/ollama.service.d
  rm_path /usr/local/bin/ollama
  rm_path /usr/bin/ollama
  rm_path /usr/share/ollama
  rm_path /usr/lib/ollama
  rm_path /var/lib/ollama
  if [[ "$DRY_RUN" -eq 0 ]]; then
    if id -u ollama >/dev/null 2>&1; then userdel ollama >/dev/null 2>&1 || true; fi
    if getent group ollama >/dev/null 2>&1; then groupdel ollama >/dev/null 2>&1 || true; fi
  fi
  if have_systemd; then act quiet systemctl daemon-reload; fi
fi

# --------------------------------------------------------------------------- 10. Pare-feu
step "Pare-feu (port $PORT/tcp)"
if command -v firewall-cmd >/dev/null 2>&1 && firewall-cmd --state >/dev/null 2>&1; then
  ZONE="$(firewall-cmd --get-default-zone 2>/dev/null || echo public)"
  if firewall-cmd --permanent --zone="$ZONE" --query-port="${PORT}/tcp" >/dev/null 2>&1; then
    info "retrait du port ${PORT}/tcp de la zone $ZONE"
    if [[ "$DRY_RUN" -eq 1 ]]; then
      printf '    [dry-run] firewall-cmd --permanent --zone=%s --remove-port=%s/tcp\n' "$ZONE" "$PORT"
    else
      if firewall-cmd --permanent --zone="$ZONE" --remove-port="${PORT}/tcp" >/dev/null 2>&1 \
         && firewall-cmd --reload >/dev/null 2>&1; then
        ok "port ${PORT}/tcp fermé"
      else
        ko "port ${PORT}/tcp non retiré (faites-le à la main)"
      fi
    fi
  else
    skip "port ${PORT}/tcp non ouvert dans firewalld"
  fi
else
  skip "firewalld inactif ou absent"
fi

# --------------------------------------------------------------------------- 11. Contrôles finaux
step "Contrôles finaux"
if have_systemd; then
  REMAINING="$(systemctl list-units --all 'nova*' --no-legend --no-pager 2>/dev/null | awk '{print $1}' | grep -v '^$' || true)"
  if [[ -z "$REMAINING" ]]; then
    ok "aucune unité nova* chargée"
  else
    ko "unités encore chargées : $(echo "$REMAINING" | tr '\n' ' ')"
  fi
  for unit in "${PROTECTED_UNITS[@]}"; do
    [[ -n "${PROTECTED_BEFORE[$unit]:-}" ]] || continue
    NOW_STATE="$(systemctl is-active "$unit" 2>/dev/null || true)"
    if [[ "${PROTECTED_BEFORE[$unit]}" == "active" && "$NOW_STATE" != "active" ]]; then
      ko "$unit n'est plus actif (il l'était avant)"
    else
      ok "$unit : ${NOW_STATE:-inconnu} (inchangé)"
    fi
  done
fi
if command -v ss >/dev/null 2>&1; then
  if [[ "$DRY_RUN" -eq 1 ]]; then
    skip "contrôle du port $PORT ignoré en --dry-run"
  elif [[ -z "$(ss -tlnH "sport = :$PORT" 2>/dev/null || true)" ]]; then
    ok "port $PORT libre"
  else
    ko "port $PORT encore en écoute"
  fi
fi
for p in "$INSTALL_DIR" "$RUN_DIR" "$PAM_FILE"; do
  if [[ "$DRY_RUN" -eq 0 && -e "$p" ]]; then ko "reste présent : $p"; fi
done
if [[ "$PURGE" -eq 1 && "$DRY_RUN" -eq 0 ]]; then
  [[ -e "$CONFIG_DIR" ]] && ko "reste présent : $CONFIG_DIR" || ok "$CONFIG_DIR supprimé"
  [[ -e "$DATA_DIR" ]] && ko "reste présent : $DATA_DIR" || ok "$DATA_DIR supprimé"
fi
if command -v getenforce >/dev/null 2>&1; then
  info "SELinux : $(getenforce 2>/dev/null || echo inconnu) (non modifié)"
fi

# --------------------------------------------------------------------------- Résumé
echo
if [[ "$DRY_RUN" -eq 1 ]]; then
  echo "Mode --dry-run : rien n'a été modifié."
  exit 0
fi
if [[ "$FAILURES" -eq 0 ]]; then
  echo "Désinstallation terminée sans erreur."
  if [[ "$PURGE" -ne 1 ]]; then
    echo "Configuration et données conservées. Pour tout supprimer : sudo $0 --purge"
  fi
  exit 0
else
  echo "Désinstallation terminée avec $FAILURES contrôle(s) en échec (voir les lignes ÉCHEC)."
  exit 1
fi
