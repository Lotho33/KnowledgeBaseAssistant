#!/bin/sh
# Crea il pacchetto Flatpak dal bundle Linux già compilato.
#   scripts/build_flatpak.sh <versione> <file.flatpak>
# Richiede flatpak-builder e org.freedesktop.Sdk//25.08.
set -eu
VERSION=$1
OUT=$2
ROOT=$(cd "$(dirname "$0")/.." && pwd)
APP_ID=dev.lotho33.knowledge_base_assistant
WORK=${FLATPAK_WORK:-$ROOT/build/flatpak}
rm -rf "$WORK/app" "$WORK/repo"
mkdir -p "$WORK"
flatpak-builder --disable-rofiles-fuse --force-clean --default-branch=stable \
  --state-dir="$WORK/state" --repo="$WORK/repo" \
  --subject="Knowledge Base Assistant $VERSION" \
  "$WORK/app" "$ROOT/linux/flatpak/$APP_ID.yml"
flatpak build-bundle \
  --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo \
  "$WORK/repo" "$OUT" "$APP_ID" stable
echo "Creato $OUT"
