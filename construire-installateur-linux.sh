#!/usr/bin/env bash
#
# Construit l'application de bureau NOVA Server Manager pour Linux
# (AppImage et paquet .deb, x64) dans desktop/release/.
#
# La construction Linux doit se faire SUR LINUX : electron-builder a besoin de
# l'outil AppImage (binaire ELF) et de dpkg/fakeroot, absents de Windows.
#
# Usage : ./construire-installateur-linux.sh
set -euo pipefail

cd "$(dirname "$0")"

if [[ "$(uname -s)" != "Linux" ]]; then
  echo "[erreur] Ce script doit tourner sur Linux (Fedora, Debian, Ubuntu)." >&2
  echo "         Sur Windows, seul l'installateur .exe est possible." >&2
  exit 1
fi

if ! command -v node >/dev/null 2>&1; then
  echo "[erreur] Node.js 20 ou plus est requis : sudo dnf install -y nodejs npm" >&2
  exit 1
fi

NODE_MAJOR="$(node -v | sed 's/^v//' | cut -d. -f1)"
if [[ "${NODE_MAJOR:-0}" -lt 20 ]]; then
  echo "[erreur] Node.js 20 ou plus est requis (version trouvee : $(node -v))." >&2
  exit 1
fi

echo "Node.js utilise : $(node -v)"

cd desktop
if [[ ! -d node_modules/electron-builder ]]; then
  echo "Installation des dependances, cela peut prendre quelques minutes..."
  npm install --no-audit --no-fund
fi

echo "Construction de l'AppImage et du paquet .deb..."
npm run dist:linux

echo
echo "Fichiers crees :"
ls -1 release/*.AppImage release/*.deb 2>/dev/null || true
echo "Dossier : $(pwd)/release"
