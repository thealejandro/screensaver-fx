#!/bin/bash
# Quita Screensaver FX de Omarchy. El salvapantallas vuelve a ser el de Omarchy.
# Uso: ./linux/uninstall.sh [--purge]   (--purge borra también ~/.config/screensaver-fx)
set -euo pipefail

HERE=$(dirname "$(realpath "$0")")
bash "$HERE/omarchy/screensaver-fx-omarchy" disable "$@"

# El binario que dejó install.sh en ~/.local/bin (solo si es el nuestro).
if [[ -x ~/.local/bin/screensaver-fx ]] && ~/.local/bin/screensaver-fx --version 2>/dev/null | grep -q '^screensaver-fx '; then
  rm ~/.local/bin/screensaver-fx && echo "  ~/.local/bin/screensaver-fx"
fi
