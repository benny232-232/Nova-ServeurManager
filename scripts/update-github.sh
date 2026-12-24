#!/bin/bash
# ============================================================================
# NOVA Server Manager - mise à jour depuis GitHub (Fedora Server)
#
# Télécharge la dernière version publiée sur GitHub (release « latest »), ou une
# branche / un tag précis, vérifie l'archive, puis appelle scripts/update.sh qui
# met à jour le code, les dépendances, les helpers root et le service systemd.
# La configuration (/etc/nova) et les données (/var/lib/nova) sont conservées.
#
# Usage :
#   sudo ./scripts/update-github.sh                  # dernière release GitHub
#   sudo ./scripts/update-github.sh --check          # affiche seulement la version disponible
#   sudo ./scripts/update-github.sh --ref v1.1.0     # tag ou branche précis
#   sudo ./scripts/update-github.sh --repo owner/depot --yes
#
# Options :
#   --repo <owner/depot>   dépôt GitHub (défaut : NOVA_UPDATE_REPO ou benny232-232/Nova-ServeurManager)
#   --ref <tag|branche>    version précise au lieu de la dernière release
#   --check                n'installe rien : compare la version locale et celle de GitHub
#   --force                réinstalle même si la version est identique
#   --build-frontend       reconstruit l'interface Web (npm) pendant la mise à jour
#   --no-restart           ne redémarre pas le service
#   --yes                  ne pose aucune question
#   --keep                 conserve l'archive et le code téléchargés (dans /tmp)
#   -h, --help             affiche cette aide
#
# Dépôt privé (ce dépôt l'est par défaut) : exportez GITHUB_TOKEN (jeton en lecture
# seule, portée « Contents: read ») avant de lancer le script.
# ============================================================================
set -euo pipefail

DEFAULT_REPO="benny232-232/Nova-ServeurManager"
REPO="${NOVA_UPDATE_REPO:-$DEFAULT_REPO}"
REF=""
CHECK=0
FORCE=0
ASSUME_YES=0
RESTART=1
BUILD_FRONTEND=0
KEEP=0
INSTALL_DIR="/opt/nova"
VERSION_FILE="$INSTALL_DIR/VERSION"

step() { printf '\n\033[1;36m==> %s\033[0m\n' "$*"; }
ok()   { printf '\033[1;32m[ok]\033[0m %s\n' "$*"; }
warn() { printf '\033[1;33m[attention]\033[0m %s\n' "$*" >&2; }
die()  { printf '\033[1;31m[erreur] %s\033[0m\n' "$*" >&2; exit 1; }

while [[ $# -gt 0 ]]; do
  case "$1" in
    --repo) [[ $# -ge 2 ]] || die "--repo attend owner/depot."; REPO="$2"; shift 2 ;;
    --ref)  [[ $# -ge 2 ]] || die "--ref attend un tag ou une branche."; REF="$2"; shift 2 ;;
    --check) CHECK=1; shift ;;
    --force) FORCE=1; shift ;;
    --yes|-y) ASSUME_YES=1; shift ;;
    --no-restart) RESTART=0; shift ;;
    --build-frontend) BUILD_FRONTEND=1; shift ;;
    --keep) KEEP=1; shift ;;
    -h|--help) awk 'NR >= 3 { if ($0 ~ /^# =+$/) exit; print }' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) die "Option inconnue : $1 (voir --help)." ;;
  esac
done

[[ "$REPO" =~ ^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$ ]] || die "Dépôt GitHub invalide : $REPO (format owner/depot)."
if [[ -n "$REF" ]]; then
  [[ "$REF" =~ ^[A-Za-z0-9._/-]{1,120}$ ]] || die "Référence invalide : $REF."
fi

# --- Outils -----------------------------------------------------------------
command -v tar >/dev/null 2>&1 || die "tar est requis."
command -v python3 >/dev/null 2>&1 || warn "python3 absent : lecture de la réponse GitHub en mode simplifié."
if command -v curl >/dev/null 2>&1; then
  DOWNLOADER="curl"
elif command -v wget >/dev/null 2>&1; then
  DOWNLOADER="wget"
else
  die "curl ou wget est requis."
fi

AUTH_HEADER=()
if [[ -n "${GITHUB_TOKEN:-}" ]]; then
  AUTH_HEADER=(-H "Authorization: Bearer ${GITHUB_TOKEN}")
fi

fetch() { # $1 = url, $2 = fichier de sortie
  local url="$1" out="$2"
  if [[ "$DOWNLOADER" == "curl" ]]; then
    curl -fsSL --proto '=https' --tlsv1.2 --max-time 180 --retry 2 \
      -H 'Accept: application/vnd.github+json' -H 'User-Agent: nova-update' \
      "${AUTH_HEADER[@]}" "$url" -o "$out"
  else
    local headers=(--header='Accept: application/vnd.github+json' --header='User-Agent: nova-update')
    if [[ -n "${GITHUB_TOKEN:-}" ]]; then
      headers+=(--header="Authorization: Bearer ${GITHUB_TOKEN}")
    fi
    wget -q --timeout=180 --tries=2 "${headers[@]}" -O "$out" "$url"
  fi
}

json_field() { # $1 = fichier json, $2 = clé
  local value=""
  if command -v python3 >/dev/null 2>&1; then
    value="$(python3 - "$1" "$2" 2>/dev/null <<'PY'
import json, sys
try:
    with open(sys.argv[1], encoding="utf-8") as fh:
        data = json.load(fh)
    value = data.get(sys.argv[2]) or ""
    print(value if isinstance(value, str) else "")
except Exception:
    print("")
PY
)" || value=""
  fi
  if [[ -z "$value" ]] && [[ -s "$1" ]]; then
    # Repli sans python : première valeur chaîne de la clé dans le JSON.
    value="$(sed -n "s/.*\"$2\"[[:space:]]*:[[:space:]]*\"\([^\"]*\)\".*/\1/p" "$1" | head -n1)"
  fi
  printf '%s' "$value"
}

# --- Version installée ------------------------------------------------------
installed_version() {
  if [[ -f "$VERSION_FILE" ]]; then
    head -n1 "$VERSION_FILE" | tr -d '[:space:]'
    return
  fi
  if [[ -x "$INSTALL_DIR/bin/nova-server" ]]; then
    local out
    out="$("$INSTALL_DIR/bin/nova-server" --version 2>/dev/null || true)"
    printf '%s' "${out##* }" | tr -d '[:space:]'
    return
  fi
  printf 'inconnue'
}

# --- Résolution de la source ------------------------------------------------
TAG=""
TARBALL_URL=""
SRC_LABEL=""
RELEASE_FOUND=0

step "Recherche de la version sur GitHub ($REPO)"
META="$(mktemp)"
trap 'rm -f "$META"' EXIT

if [[ -n "$REF" ]]; then
  SRC_LABEL="$REF"
  TAG="$REF"
  TARBALL_URL="https://codeload.github.com/$REPO/tar.gz/refs/heads/$REF"
  if fetch "https://api.github.com/repos/$REPO/git/ref/tags/$REF" "$META" 2>/dev/null; then
    TARBALL_URL="https://codeload.github.com/$REPO/tar.gz/refs/tags/$REF"
  fi
else
  if fetch "https://api.github.com/repos/$REPO/releases/latest" "$META"; then
    TAG="$(json_field "$META" tag_name)"
    TARBALL_URL="$(json_field "$META" tarball_url)"
    if [[ -n "$TAG" && -n "$TARBALL_URL" ]]; then
      RELEASE_FOUND=1
      SRC_LABEL="release $TAG"
    fi
  else
    warn "Aucune réponse utilisable de l'API GitHub (pas de release, réseau ou limite de débit)."
  fi
  if [[ -z "$TARBALL_URL" ]]; then
    TAG="main"
    TARBALL_URL="https://codeload.github.com/$REPO/tar.gz/refs/heads/main"
    SRC_LABEL="branche main"
    warn "Repli sur la branche main du dépôt."
  fi
fi

TARGET_VERSION="${TAG#v}"
CURRENT_VERSION="$(installed_version)"
[[ -n "$TARGET_VERSION" ]] || die "Version cible indéterminée."

echo "Version locale  : ${CURRENT_VERSION:-inconnue}"
echo "Version GitHub  : $TARGET_VERSION ($SRC_LABEL)"

if [[ "$CHECK" -eq 1 ]]; then
  if [[ "$RELEASE_FOUND" -eq 0 && -z "$REF" ]]; then
    warn "Aucune release GitHub accessible pour $REPO."
    echo "Vérifiez le nom du dépôt, publiez une release (tag vX.Y.Z),"
    echo "ou comparez un tag précis : sudo $0 --check --ref v1.1.0"
    echo "Dépôt privé : exportez GITHUB_TOKEN avant de relancer."
    exit 0
  fi
  if [[ "$CURRENT_VERSION" == "$TARGET_VERSION" ]]; then
    ok "NOVA est déjà à jour ($CURRENT_VERSION)."
  else
    printf '\033[1;33mMise à jour disponible : %s -> %s\033[0m\n' "${CURRENT_VERSION:-inconnue}" "$TARGET_VERSION"
    printf 'Installez-la avec : sudo %s\n' "$0"
  fi
  exit 0
fi

[[ ${EUID} -eq 0 ]] || die "Exécutez ce script avec sudo (ou en root)."
[[ -f /etc/nova/nova.env ]] || die "NOVA n'est pas installé (/etc/nova/nova.env absent). Lancez d'abord scripts/install.sh."

if [[ "$CURRENT_VERSION" == "$TARGET_VERSION" && "$FORCE" -eq 0 ]]; then
  ok "NOVA est déjà à jour ($CURRENT_VERSION). Utilisez --force pour réinstaller."
  exit 0
fi

if [[ "$ASSUME_YES" -eq 0 ]]; then
  printf '\nMettre à jour NOVA %s -> %s ? [o/N] ' "${CURRENT_VERSION:-inconnue}" "$TARGET_VERSION"
  read -r answer
  [[ "$answer" =~ ^[oOyY]$ ]] || die "Mise à jour annulée."
fi

# --- Téléchargement ---------------------------------------------------------
WORK="$(mktemp -d /tmp/nova-update-XXXXXX)"
cleanup() {
  if [[ "$KEEP" -eq 1 ]]; then
    printf 'Fichiers conservés : %s\n' "$WORK"
  else
    rm -rf "$WORK"
  fi
  rm -f "$META"
}
trap cleanup EXIT

ARCHIVE="$WORK/nova-$TARGET_VERSION.tar.gz"
step "Téléchargement de l'archive ($SRC_LABEL)"
fetch "$TARBALL_URL" "$ARCHIVE" || die "Téléchargement impossible depuis $TARBALL_URL."
[[ -s "$ARCHIVE" ]] || die "Archive vide ou introuvable."

if command -v sha256sum >/dev/null 2>&1; then
  echo "SHA256 : $(sha256sum "$ARCHIVE" | awk '{print $1}')"
fi

step "Vérification de l'archive"
mkdir -p "$WORK/src"
tar -xzf "$ARCHIVE" -C "$WORK/src" --strip-components=1 || die "Archive illisible."
for required in backend/requirements.txt rust/Cargo.toml scripts/update.sh scripts/install.sh; do
  [[ -e "$WORK/src/$required" ]] || die "Archive incomplète : $required manquant."
done
ok "Archive complète."

# --- Mise à jour ------------------------------------------------------------
UPD_ARGS=()
[[ "$RESTART" -eq 0 ]] && UPD_ARGS+=(--no-restart)
[[ "$BUILD_FRONTEND" -eq 1 ]] && UPD_ARGS+=(--build-frontend)

step "Application de la mise à jour ($TARGET_VERSION)"
if [[ ${#UPD_ARGS[@]} -gt 0 ]]; then
  bash "$WORK/src/scripts/update.sh" "${UPD_ARGS[@]}"
else
  bash "$WORK/src/scripts/update.sh"
fi
[[ $? -eq 0 ]] || die "scripts/update.sh a échoué. Consultez les messages ci-dessus."

# --- Version installée ------------------------------------------------------
if [[ -d "$INSTALL_DIR" ]]; then
  printf '%s\n' "$TARGET_VERSION" > "$VERSION_FILE"
  chmod 0644 "$VERSION_FILE"
  chown root:root "$VERSION_FILE" 2>/dev/null || true
fi

printf '\n'
ok "NOVA mis à jour : ${CURRENT_VERSION:-inconnue} -> $TARGET_VERSION."
echo "Configuration et données conservées (/etc/nova, /var/lib/nova)."
echo "Vérification : sudo systemctl status nova --no-pager"
