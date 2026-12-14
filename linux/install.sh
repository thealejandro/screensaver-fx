#!/bin/bash
# Instala Screensaver FX en Omarchy: consigue el binario (lo compila con cargo o baja el de la
# última versión) y deja el resto a `screensaver-fx-omarchy enable`.
# Uso (desde una copia del repo):  ./linux/install.sh [--fix-path|--no-fix-path]
# Para actualizar: `git pull` y volver a ejecutarlo.
set -euo pipefail

HERE=$(dirname "$(realpath "$0")")
REPO=$(dirname "$HERE")
RELEASES=https://github.com/thealejandro/screensaver-fx/releases/latest/download

msg() { # msg "texto en español" "text in English"
  local l=
  read -r l _ 2>/dev/null <"${XDG_CONFIG_HOME:-$HOME/.config}/omarchy/language" || true
  l=${l:-${LC_ALL:-${LC_TIME:-${LANG:-}}}}
  l=${l,,}
  if [[ ${l:0:2} == es ]]; then printf '%s' "$1"; else printf '%s' "$2"; fi
}

command -v omarchy >/dev/null || { echo "$(msg "Falta 'omarchy': esto es para Omarchy." "Missing 'omarchy': this is for Omarchy.")" >&2; exit 1; }

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
if command -v cargo >/dev/null && [[ -f $REPO/linux/Cargo.toml ]]; then
  echo "$(msg "Compilando screensaver-fx…" "Building screensaver-fx…")"
  (cd "$REPO" && cargo build --release -p ssfx-term --quiet)
  cp "$REPO/target/release/screensaver-fx" "$tmp/screensaver-fx"
else
  asset="screensaver-fx-linux-$(uname -m)"
  echo "$(msg "Descargando $asset…" "Downloading $asset…")"
  curl -fsSL "$RELEASES/$asset" -o "$tmp/screensaver-fx" ||
    { echo "$(msg "No se pudo descargar $asset. Instala Rust (rustup) y vuelve a ejecutar esto para compilarlo." "Could not download $asset. Install Rust (rustup) and run this again to build it.")" >&2; exit 1; }
fi
chmod +x "$tmp/screensaver-fx"
"$tmp/screensaver-fx" --list >/dev/null || { echo "$(msg "El binario no arranca en este equipo." "The binary does not start on this machine.")" >&2; exit 1; }

mkdir -p ~/.local/bin
install -m 755 "$tmp/screensaver-fx" ~/.local/bin/screensaver-fx
echo "  ~/.local/bin/screensaver-fx"

exec bash "$HERE/omarchy/screensaver-fx-omarchy" enable "$@"
