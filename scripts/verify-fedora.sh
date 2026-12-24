#!/bin/bash
# ============================================================================
# NOVA Server Manager - vérification en lecture seule du broker root et de PAM
#
# Usage : sudo ./scripts/verify-fedora.sh [--ping]
#
# Le script ne modifie RIEN : il contrôle l'installation, affiche OK ou ÉCHEC
# pour chaque point et renvoie 0 si tout est conforme, 1 sinon.
#   --ping  envoie {"v":1,"action":"system.info"} sur le socket du broker
#           (nécessite socat ou nc -U, et l'appartenance au groupe nova-admin).
# ============================================================================
set -euo pipefail

BROKER_SOCKET="/run/nova/broker.sock"
BROKER_CONFIG="/etc/nova/broker.toml"
PAM_SERVICE_FILE="/etc/pam.d/nova"
EXPECTED_GROUP="nova-admin"
PING=0

for arg in "$@"; do
  case "$arg" in
    --ping) PING=1 ;;
    -h|--help) sed -n '2,12p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "Option inconnue : $arg" >&2; exit 2 ;;
  esac
done

FAILURES=0
ok()   { printf '  \033[1;32mOK\033[0m    %s\n' "$*"; }
fail() { printf '  \033[1;31mÉCHEC\033[0m %s\n' "$*"; FAILURES=$((FAILURES + 1)); }
skip() { printf '  \033[1;33mINFO\033[0m  %s\n' "$*"; }
section() { printf '\n\033[1;36m== %s\033[0m\n' "$*"; }

# --- 1. Groupes -------------------------------------------------------------
section "Groupes du broker"
for group in nova-admin nova-operator nova-viewer; do
  if getent group "$group" >/dev/null 2>&1; then
    ok "groupe $group présent (GID $(getent group "$group" | cut -d: -f3), membres : $(getent group "$group" | cut -d: -f4))"
  else
    fail "groupe $group absent (sudo ./scripts/install.sh)"
  fi
done
if id -nG nova 2>/dev/null | tr ' ' '\n' | grep -qxE 'nova-(admin|operator|viewer)'; then
  fail "le compte système nova appartient à un groupe du broker : il ne doit pas"
else
  ok "le compte système nova n'est membre d'aucun groupe du broker"
fi

# --- 2. Configuration -------------------------------------------------------
section "Configuration"
if [[ -f "$BROKER_CONFIG" ]]; then
  owner="$(stat -c '%U:%G' "$BROKER_CONFIG")"
  mode="$(stat -c '%a' "$BROKER_CONFIG")"
  [[ "$owner" == "root:root" ]] && ok "$BROKER_CONFIG appartient à root:root" || fail "$BROKER_CONFIG appartient à $owner (attendu root:root)"
  [[ "$mode" == "640" ]] && ok "$BROKER_CONFIG est en 0640" || fail "$BROKER_CONFIG est en $mode (attendu 640)"
else
  fail "$BROKER_CONFIG absent"
fi

# --- 3. Unité systemd -------------------------------------------------------
section "Unité systemd"
if systemctl list-unit-files nova-broker.service >/dev/null 2>&1 && systemctl cat nova-broker.service >/dev/null 2>&1; then
  if systemctl is-active --quiet nova-broker.service; then
    ok "nova-broker.service est active"
  else
    fail "nova-broker.service n'est pas active (journalctl -u nova-broker -n 50 --no-pager)"
  fi
  if systemctl is-enabled --quiet nova-broker.service; then
    ok "nova-broker.service est activée au démarrage"
  else
    fail "nova-broker.service n'est pas activée (systemctl enable nova-broker)"
  fi
else
  fail "unité nova-broker.service absente"
fi

# --- 4. Socket --------------------------------------------------------------
section "Socket du broker"
if [[ -S "$BROKER_SOCKET" ]]; then
  owner="$(stat -c '%U:%G' "$BROKER_SOCKET")"
  mode="$(stat -c '%a' "$BROKER_SOCKET")"
  [[ "$owner" == "root:$EXPECTED_GROUP" ]] && ok "$BROKER_SOCKET appartient à root:$EXPECTED_GROUP" || fail "$BROKER_SOCKET appartient à $owner (attendu root:$EXPECTED_GROUP)"
  [[ "$mode" == "660" ]] && ok "$BROKER_SOCKET est en 0660" || fail "$BROKER_SOCKET est en $mode (attendu 660)"
else
  fail "$BROKER_SOCKET absent (le broker n'écoute pas)"
fi
if command -v ss >/dev/null 2>&1; then
  if ss -xl 2>/dev/null | grep -q " $BROKER_SOCKET"; then
    ok "ss -xl liste $BROKER_SOCKET"
  else
    fail "ss -xl ne liste pas $BROKER_SOCKET"
  fi
else
  skip "ss absent : écoute du socket non vérifiée"
fi

# --- 5. PAM -----------------------------------------------------------------
section "Authentification PAM"
if [[ -f "$PAM_SERVICE_FILE" ]]; then
  mode="$(stat -c '%a' "$PAM_SERVICE_FILE")"
  [[ "$mode" == "644" ]] && ok "$PAM_SERVICE_FILE est en 0644" || fail "$PAM_SERVICE_FILE est en $mode (attendu 644)"
  if grep -q 'nullok' "$PAM_SERVICE_FILE"; then
    fail "$PAM_SERVICE_FILE contient nullok (mots de passe vides acceptés)"
  else
    ok "$PAM_SERVICE_FILE ne contient pas nullok"
  fi
  if grep -qE '^\s*auth\s+required\s+pam_unix\.so' "$PAM_SERVICE_FILE"; then
    ok "$PAM_SERVICE_FILE utilise pam_unix pour auth"
  else
    fail "$PAM_SERVICE_FILE n'a pas de ligne « auth required pam_unix.so »"
  fi
  if grep -qE '^\s*account\s+required\s+pam_unix\.so' "$PAM_SERVICE_FILE"; then
    ok "$PAM_SERVICE_FILE utilise pam_unix pour account"
  else
    fail "$PAM_SERVICE_FILE n'a pas de ligne « account required pam_unix.so »"
  fi
else
  fail "$PAM_SERVICE_FILE absent"
fi

# --- 6. sudoers -------------------------------------------------------------
section "Sudoers"
SUDO_FILES=()
[[ -f /etc/sudoers ]] && SUDO_FILES+=(/etc/sudoers)
if [[ -d /etc/sudoers.d ]]; then
  for f in /etc/sudoers.d/*; do
    [[ -f "$f" && "$f" != *~ ]] && SUDO_FILES+=("$f")
  done
fi
BROAD="$(grep -lE 'NOPASSWD:[[:space:]]*ALL' "${SUDO_FILES[@]}" 2>/dev/null || true)"
if [[ -n "$BROAD" ]]; then
  fail "règle NOPASSWD: ALL trouvée dans : $BROAD"
else
  ok "aucune règle NOPASSWD: ALL dans ${#SUDO_FILES[@]} fichier(s) sudoers"
fi

# --- 7. SELinux -------------------------------------------------------------
section "SELinux"
if command -v getenforce >/dev/null 2>&1; then
  MODE="$(getenforce 2>/dev/null || echo Inconnu)"
  if [[ "$MODE" == "Enforcing" ]]; then
    ok "SELinux est Enforcing"
  else
    fail "SELinux est en mode $MODE (attendu Enforcing ; ne jamais passer en permissive)"
  fi
  if command -v ausearch >/dev/null 2>&1; then
    if ausearch -m avc -ts recent 2>/dev/null | grep -q 'nova_broker'; then
      skip "des refus AVC récents concernent nova_broker : ausearch -m avc -ts recent | grep nova_broker"
    else
      ok "aucun refus AVC récent pour nova_broker"
    fi
  else
    skip "ausearch absent : refus AVC non vérifiés"
  fi
else
  skip "getenforce absent : SELinux non vérifié"
fi

# --- 8. Journal -------------------------------------------------------------
section "Journalisation"
if command -v journalctl >/dev/null 2>&1; then
  if journalctl -u nova-broker.service -n 1 --no-pager >/dev/null 2>&1; then
    ok "journalctl -u nova-broker.service accessible"
    if journalctl -u nova-broker.service -n 200 --no-pager 2>/dev/null | grep -qiE 'traceback|exception'; then
      fail "le journal du broker contient une trace d'erreur Python"
    else
      ok "aucune trace d'erreur Python dans les 200 dernières lignes"
    fi
  else
    fail "journalctl -u nova-broker.service inaccessible"
  fi
else
  skip "journalctl absent"
fi

# --- 9. Test réel (option --ping) -------------------------------------------
section "Test du socket (--ping)"
if [[ "$PING" -eq 1 ]]; then
  REQUEST='{"v":1,"action":"system.info"}'
  if command -v socat >/dev/null 2>&1; then
    RESPONSE="$(printf '%s\n' "$REQUEST" | socat -t 3 - UNIX-CONNECT:"$BROKER_SOCKET" 2>/dev/null || true)"
  elif command -v nc >/dev/null 2>&1; then
    RESPONSE="$(printf '%s\n' "$REQUEST" | nc -U -w 3 "$BROKER_SOCKET" 2>/dev/null || true)"
  else
    RESPONSE=""
    skip "ni socat ni nc -U présents : test non lancé"
  fi
  if [[ -n "$RESPONSE" ]]; then
    if grep -q '"ok"' <<<"$RESPONSE"; then
      ok "réponse du broker : $RESPONSE"
    else
      fail "réponse inattendue du broker : $RESPONSE"
    fi
  elif command -v socat >/dev/null 2>&1 || command -v nc >/dev/null 2>&1; then
    fail "aucune réponse du broker (êtes-vous membre du groupe nova-admin ?)"
  fi
else
  skip "test réel non demandé (ajoutez --ping)"
fi

# --- 10. Moteur IA local (Ollama, optionnel) --------------------------------
section "Moteur IA local (Ollama)"
OLLAMA_DROPIN="/etc/systemd/system/ollama.service.d/nova-resources.conf"
if ! command -v ollama >/dev/null 2>&1 && ! systemctl list-unit-files ollama.service >/dev/null 2>&1; then
  skip "Ollama non installé (état normal sans --with-ai)"
else
  if systemctl is-active --quiet ollama.service; then
    ok "ollama.service actif"
  else
    fail "ollama.service n'est pas actif (sudo systemctl start ollama)"
  fi
  if systemctl is-enabled --quiet ollama.service >/dev/null 2>&1; then
    ok "ollama.service activé au démarrage"
  else
    fail "ollama.service non activé (sudo systemctl enable ollama)"
  fi
  if command -v ss >/dev/null 2>&1; then
    OLLAMA_LISTEN="$(ss -tlnH 2>/dev/null | awk '$4 ~ /:11434$/ {print $4}' || true)"
    if [[ -z "$OLLAMA_LISTEN" ]]; then
      fail "Ollama n'écoute pas sur le port 11434"
    else
      OLLAMA_BAD=0
      while IFS= read -r addr; do
        case "$addr" in
          127.0.0.1:11434|'[::1]:11434') ;;
          *) OLLAMA_BAD=1 ;;
        esac
      done <<<"$OLLAMA_LISTEN"
      if [[ "$OLLAMA_BAD" -eq 0 ]]; then
        ok "Ollama écoute uniquement sur la boucle locale ($OLLAMA_LISTEN)"
      else
        fail "Ollama écoute hors 127.0.0.1 : $OLLAMA_LISTEN (Environment OLLAMA_HOST à corriger)"
      fi
    fi
  else
    skip "ss absent : écoute non vérifiée"
  fi
  if [[ -f "$OLLAMA_DROPIN" ]]; then
    ok "drop-in de ressources présent ($OLLAMA_DROPIN)"
    if grep -q '^MemoryMax=' "$OLLAMA_DROPIN"; then
      ok "plafond mémoire : $(grep '^MemoryMax=' "$OLLAMA_DROPIN" | cut -d= -f2)"
    else
      fail "MemoryMax absent du drop-in"
    fi
    if grep -q 'OLLAMA_HOST=127.0.0.1:11434' "$OLLAMA_DROPIN"; then
      ok "OLLAMA_HOST limité à 127.0.0.1 dans le drop-in"
    else
      fail "OLLAMA_HOST non limité à 127.0.0.1 dans le drop-in"
    fi
  else
    fail "drop-in absent (sudo ./scripts/install.sh --with-ai)"
  fi
  if command -v ollama >/dev/null 2>&1; then
    if ollama list >/dev/null 2>&1; then
      MODELS_COUNT="$(ollama list 2>/dev/null | tail -n +2 | grep -c . || true)"
      ok "ollama répond ($MODELS_COUNT modèle(s) installé(s))"
    else
      fail "ollama ne répond pas (journalctl -u ollama.service -n 50)"
    fi
    OLLAMA_MODELS_DIR="$(getent passwd ollama 2>/dev/null | cut -d: -f6 || true)"
    OLLAMA_MODELS_DIR="${OLLAMA_MODELS_DIR:-/usr/share/ollama}/.ollama/models"
    if [[ -d "$OLLAMA_MODELS_DIR" ]]; then
      OLLAMA_FREE_MB="$(df -Pm "$OLLAMA_MODELS_DIR" | awk 'NR==2 {print $4}')"
      if [[ "${OLLAMA_FREE_MB:-0}" -ge 10240 ]]; then
        ok "espace pour les modèles : ${OLLAMA_FREE_MB} Mo libres"
      else
        fail "espace faible pour les modèles : ${OLLAMA_FREE_MB} Mo libres (10 Go conseillés)"
      fi
    else
      skip "dossier des modèles non encore créé ($OLLAMA_MODELS_DIR)"
    fi
  fi
fi

# --- Résumé -----------------------------------------------------------------
printf '\n'
if [[ "$FAILURES" -eq 0 ]]; then
  printf '\033[1;32mTous les contrôles sont OK.\033[0m\n'
  exit 0
fi
printf '\033[1;31m%d contrôle(s) en échec.\033[0m\n' "$FAILURES"
exit 1
