#!/usr/bin/env bash
# ============================================================================
# NOVA Server Manager - installation directe depuis GitHub
#
# Télécharge la version publiée sur GitHub (release « latest », ou une branche /
# un tag précis), vérifie l'archive, puis lance scripts/install.sh qui installe
# NOVA sur le serveur. La configuration (/etc/nova) et les données
# (/var/lib/nova) existantes sont conservées.
#
# Usage :
#   sudo ./installer-nova-github.sh
#   sudo ./installer-nova-github.sh --admin-user nova-admin
#   sudo ./installer-nova-github.sh --check            # version disponible, rien n'est installé
#   sudo ./installer-nova-github.sh --ref v1.1.0       # tag ou branche précis
#   sudo ./installer-nova-github.sh --repo owner/depot --keep
#
# Toutes les options inconnues sont transmises à scripts/install.sh
# (--port, --no-tls, --with-ai, --minecraft-dir, etc.).
#
# Dépôt privé : exportez GITHUB_TOKEN (jeton en lecture seule, portée
# « Contents: read ») avant de lancer le programme.
# ============================================================================
set -euo pipefail

DEFAULT_REPO="benny232-232/Nova-ServeurManager"
REPO="${NOVA_INSTALL_REPO:-$DEFAULT_REPO}"
REF=""
TOKEN="${GITHUB_TOKEN:-${GH_TOKEN:-}}"
CHECK=0
KEEP=0
INSTALL_ARGS=()

step() { printf '\n\033[1;36m==> %s\033[0m\n' "$*"; }
ok()   { printf '\033[1;32m[ok]\033[0m %s\n' "$*"; }
warn() { printf '\033[1;33m[attention]\033[0m %s\n' "$*" >&2; }
die()  { printf '\033[1;31m[erreur] %s\033[0m\n' "$*" >&2; exit 1; }

usage() {
  cat <<'EOF'
Usage : sudo ./installer-nova-github.sh [options] [options d'install.sh]

Options du programme :
  --repo <owner/depot>   dépôt GitHub (défaut : benny232-232/Nova-ServeurManager)
  --ref <tag|branche>    version précise au lieu de la dernière release
  --token <jeton>        jeton GitHub en lecture seule (ou variable GITHUB_TOKEN)
  --check                affiche la version disponible, n'installe rien
  --keep                 conserve l'archive et les sources téléchargées (/tmp)
  -h, --help             affiche cette aide

Toute autre option est transmise à scripts/install.sh, par exemple :
  --admin-user, --port, --no-tls, --with-ai, --minecraft-dir, --file-roots.
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --repo)  [[ $# -ge 2 ]] || die "--repo attend owner/depot."; REPO="$2"; shift 2 ;;
    --ref)   [[ $# -ge 2 ]] || die "--ref attend un tag ou une branche."; REF="$2"; shift 2 ;;
    --token) [[ $# -ge 2 ]] || die "--token attend un jeton GitHub."; TOKEN="$2"; shift 2 ;;
    --check) CHECK=1; shift ;;
    --keep)  KEEP=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *)
      # Option d'installation : on transmet le reste tel quel à install.sh.
      INSTALL_ARGS=("$@")
      break
      ;;
  esac
done

[[ "$REPO" =~ ^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$ ]] || die "Dépôt GitHub invalide : $REPO (format owner/depot)."
if [[ -n "$REF" ]]; then
  [[ "$REF" =~ ^[A-Za-z0-9._/-]{1,120}$ ]] || die "Référence invalide : $REF."
fi

# --- Outils -----------------------------------------------------------------
if [[ "$CHECK" -eq 0 && ${EUID} -ne 0 ]]; then
  die "Exécutez ce programme avec sudo (ou en root)."
fi
for bin in tar; do
  command -v "$bin" >/dev/null 2>&1 || die "Commande requise introuvable : $bin"
done
if ! command -v curl >/dev/null 2>&1 && ! command -v wget >/dev/null 2>&1; then
  die "curl ou wget est requis. Fedora : sudo dnf install -y curl"
fi
command -v python3 >/dev/null 2>&1 || warn "python3 absent : lecture du JSON par repli (moins fiable)."

fetch_download() { # fetch_download URL FICHIER
  local url="$1" out="$2"
  if command -v curl >/dev/null 2>&1; then
    local args=(-fsSL --proto '=https' --tlsv1.2 --retry 3 --max-time 300 -o "$out")
    [[ -n "$TOKEN" ]] && args+=(-H "Authorization: Bearer $TOKEN")
    curl "${args[@]}" "$url"
  else
    local args=(--quiet --timeout=300 --tries=2 -O "$out")
    [[ -n "$TOKEN" ]] && args+=(--header="Authorization: Bearer $TOKEN")
    wget "${args[@]}" "$url"
  fi
}

fetch_api() { # fetch_api URL FICHIER
  local url="$1" out="$2"
  if command -v curl >/dev/null 2>&1; then
    local args=(-fsSL --proto '=https' --tlsv1.2 --max-time 60 -o "$out"
      -H 'Accept: application/vnd.github+json' -H 'User-Agent: nova-install')
    [[ -n "$TOKEN" ]] && args+=(-H "Authorization: Bearer $TOKEN")
    curl "${args[@]}" "$url"
  else
    local args=(--quiet --timeout=60 -O "$out"
      --header='Accept: application/vnd.github+json' --header='User-Agent: nova-install')
    [[ -n "$TOKEN" ]] && args+=(--header="Authorization: Bearer $TOKEN")
    wget "${args[@]}" "$url"
  fi
}

json_field() { # json_field FICHIER CLE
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
  if [[ -z "$value" && -s "$1" ]]; then
    value="$(sed -n "s/.*\"$2\"[[:space:]]*:[[:space:]]*\"\([^\"]*\)\".*/\1/p" "$1" | head -n1)"
  fi
  printf '%s' "$value"
}

# --- Résolution de la source ------------------------------------------------
TAG=""
SOURCE_URL=""
SRC_LABEL=""

step "Recherche de la version sur GitHub ($REPO)"
META="$(mktemp)"
trap 'rm -f "$META"' EXIT

if [[ -n "$REF" ]]; then
  SRC_LABEL="$REF"
  TAG="$REF"
  SOURCE_URL="https://codeload.github.com/$REPO/tar.gz/refs/heads/$REF"
  if fetch_api "https://api.github.com/repos/$REPO/git/ref/tags/$REF" "$META" 2>/dev/null; then
    SOURCE_URL="https://codeload.github.com/$REPO/tar.gz/refs/tags/$REF"
  fi
else
  if fetch_api "https://api.github.com/repos/$REPO/releases/latest" "$META" 2>/dev/null; then
    TAG="$(json_field "$META" tag_name)"
    if [[ -n "$TAG" ]]; then
      SOURCE_URL="https://codeload.github.com/$REPO/tar.gz/refs/tags/$TAG"
      SRC_LABEL="release $TAG"
    fi
  fi
  if [[ -z "$SOURCE_URL" ]]; then
    TAG="main"
    SOURCE_URL="https://codeload.github.com/$REPO/tar.gz/refs/heads/main"
    SRC_LABEL="branche main"
    warn "Aucune release accessible : repli sur la branche main."
    if [[ -z "$TOKEN" ]]; then
      echo "  Si le dépôt est privé, exportez GITHUB_TOKEN avant de relancer." >&2
    fi
  fi
fi

echo "Dépôt   : $REPO"
echo "Source  : $SRC_LABEL"
echo "Version : $TAG"

if [[ "$CHECK" -eq 1 ]]; then
  echo
  ok "Source disponible : $SRC_LABEL. Rien n'a été installé (option --check)."
  echo "Installez avec : sudo $0$([[ -n "$REF" ]] && printf ' --ref %s' "$REF")"
  exit 0
fi

# --- Téléchargement ---------------------------------------------------------
WORK="$(mktemp -d /tmp/nova-install-XXXXXX)"
cleanup() {
  if [[ "$KEEP" -eq 1 ]]; then
    printf 'Fichiers conservés : %s\n' "$WORK"
  else
    rm -rf "$WORK"
  fi
  rm -f "$META"
}
trap cleanup EXIT

ARCHIVE="$WORK/nova.tar.gz"
step "Téléchargement de l'archive ($SRC_LABEL)"
fetch_download "$SOURCE_URL" "$ARCHIVE" || die "Téléchargement impossible depuis $SOURCE_URL.
Dépôt privé : exportez GITHUB_TOKEN (portée « Contents: read ») et relancez."
[[ -s "$ARCHIVE" ]] || die "Archive vide ou introuvable."

if command -v sha256sum >/dev/null 2>&1; then
  echo "SHA256 : $(sha256sum "$ARCHIVE" | awk '{print $1}')"
fi

step "Vérification de l'archive"
mkdir -p "$WORK/src"
tar -xzf "$ARCHIVE" -C "$WORK/src" --strip-components=1 || die "Archive illisible."
for required in scripts/install.sh backend/requirements.txt rust/Cargo.toml frontend/package.json; do
  [[ -e "$WORK/src/$required" ]] || die "Archive incomplète : $required manquant."
done
ok "Archive complète."

# --- Installation -----------------------------------------------------------
step "Installation de NOVA ($TAG)"
if [[ ${#INSTALL_ARGS[@]} -gt 0 ]]; then
  NOVA_INSTALL_SOURCE="$TAG" bash "$WORK/src/scripts/install.sh" "${INSTALL_ARGS[@]}"
else
  NOVA_INSTALL_SOURCE="$TAG" bash "$WORK/src/scripts/install.sh"
fi
INSTALL_STATUS=$?
[[ "$INSTALL_STATUS" -eq 0 ]] || die "scripts/install.sh a échoué (code $INSTALL_STATUS). Consultez les messages ci-dessus."

# Marque la version installée (lue par scripts/update-github.sh).
if [[ -d /opt/nova ]]; then
  printf '%s\n' "${TAG#v}" > /opt/nova/VERSION
  chmod 0644 /opt/nova/VERSION
  chown root:root /opt/nova/VERSION 2>/dev/null || true
fi

printf '\n'
ok "NOVA installé depuis GitHub ($TAG)."
echo "Vérification : sudo systemctl status nova --no-pager"
