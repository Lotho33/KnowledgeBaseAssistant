#!/bin/sh
# Installa KnowledgeBaseAssistant per l'utente corrente (niente root):
#   app in ~/.local/opt/KnowledgeBaseAssistant, voce nel menu con icona.
# Dopo l'installazione l'app si aggiorna da sola. Per disinstallare:
#   ./install.sh --rimuovi   (i dati in ~/.local/share/dev.lotho33.knowledge_base_assistant restano)
set -eu

APP_ID=dev.lotho33.knowledge_base_assistant
DEST="$HOME/.local/opt/KnowledgeBaseAssistant"
APPS="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
ICONS="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/512x512/apps"
SRC=$(cd "$(dirname "$0")" && pwd)

if [ "${1:-}" = "--rimuovi" ]; then
  rm -rf "$DEST" "$DEST.precedente" "$APPS/$APP_ID.desktop" "$ICONS/$APP_ID.png"
  echo "Rimossa. I dati sono ancora in ${XDG_DATA_HOME:-$HOME/.local/share}/$APP_ID"
  exit 0
fi

[ -x "$SRC/kba" ] || { echo "Esegui install.sh dalla cartella estratta (bundle/)"; exit 1; }

if [ "$SRC" != "$DEST" ]; then
  mkdir -p "$(dirname "$DEST")"
  rm -rf "$DEST.nuova"
  cp -a "$SRC" "$DEST.nuova"
  rm -rf "$DEST.precedente"
  [ -d "$DEST" ] && mv "$DEST" "$DEST.precedente"
  mv "$DEST.nuova" "$DEST"
fi
touch "$DEST/.kba-installata"

mkdir -p "$APPS" "$ICONS"
cp "$DEST/data/flutter_assets/assets/app_icon.png" "$ICONS/$APP_ID.png"
cat > "$APPS/$APP_ID.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Knowledge Base Assistant
Comment=Risposte dai documenti della knowledge base
Exec="$DEST/kba"
Icon=$APP_ID
Terminal=false
Categories=Office;Utility;
StartupWMClass=$APP_ID
DESKTOP
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$APPS" 2>/dev/null || true
echo "Installata in $DEST: la trovi nel menu come «Knowledge Base Assistant»."
