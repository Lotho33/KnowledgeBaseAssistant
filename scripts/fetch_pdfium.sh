#!/usr/bin/env bash
# Scarica PDFium precompilato (https://github.com/bblanchon/pdfium-binaries)
# in third_party/pdfium/<piattaforma>/, da dove le build lo includono nell'app.
#
#   scripts/fetch_pdfium.sh            # Linux x64
#   scripts/fetch_pdfium.sh windows    # Windows x64
set -euo pipefail

TAG="${PDFIUM_TAG:-chromium/8193}"
case "${1:-linux}" in
  linux)   NAME=linux-x64 ;;
  windows) NAME=win-x64 ;;
  *) echo "piattaforma sconosciuta: $1" >&2; exit 1 ;;
esac

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DEST="$ROOT/third_party/pdfium/$NAME"
rm -rf "$DEST" && mkdir -p "$DEST"
curl -fsSL "https://github.com/bblanchon/pdfium-binaries/releases/download/${TAG}/pdfium-${NAME}.tgz" \
  | tar -xz -C "$DEST"
echo "PDFium ($TAG) in $DEST"
