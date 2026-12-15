#!/bin/bash
# Pruebas de la integración con Omarchy: todo en un HOME temporal, con binarios falsos.
# No toca el HOME real ni nada bajo /usr.   Uso: bash linux/omarchy/test.sh
set -u

HERE=$(dirname "$(realpath "$0")")
CLI="$HERE/screensaver-fx-omarchy"
pass=0
failn=0
ok() { pass=$((pass + 1)); printf '  ok    %s\n' "$1"; }
bad() { failn=$((failn + 1)); printf '  FALLA %s\n' "$1"; }
expect() { # expect "descripción" <orden...>
  local d=$1
  shift
  if "$@" >/dev/null 2>&1; then ok "$d"; else bad "$d"; fi
}

T=$(mktemp -d "${TMPDIR:-/tmp}/ssfxtest.XXXXXX")
trap 'rm -rf "$T"' EXIT
export LOG="$T/log"
: >"$LOG"
BIN="$T/bin"
NATIVE="$T/native"
UP="$T/lib/omarchy-screensaver/omarchy-screensaver"
mkdir -p "$BIN" "$NATIVE" "$(dirname "$UP")" "$T/toggles"

# ---------- binarios falsos ----------
cat >"$BIN/screensaver-fx" <<'EOF'
#!/bin/bash
case " $* " in
  *" --version "*) echo "screensaver-fx 0.2.0-test" ;;
  *" --help "*) echo "  --wayland  --probe  --headless" ;;
  *" --probe "*) exit "${FAKE_PROBE_RC:-0}" ;;
  *" --headless "*) echo "frames=30 cells=100 non_space=10 effect=x source=x" ;;
  *" --list-omarchy "*) printf 'beams\nrain\n' ;;
  *" --list "*) printf 'plasma\nfire\n' ;;
  *" --get "*) exit 1 ;;
  *" --wayland "*) echo "RUN $*" >>"$LOG" ;;
esac
exit 0
EOF
cat >"$BIN/omarchy" <<'EOF'
#!/bin/bash
case $1 in
  version) echo 4.6.0 ;;
  hook)
    [[ $2 == install ]] || exit 1
    mkdir -p "$HOME/.config/omarchy/hooks/$3.d"
    cp -- "$4" "$HOME/.config/omarchy/hooks/$3.d/$(basename "$4")"
    chmod 755 "$HOME/.config/omarchy/hooks/$3.d/$(basename "$4")"
    ;;
esac
EOF
cat >"$BIN/omarchy-toggle-enabled" <<'EOF'
#!/bin/bash
[[ -e "$T/toggles/$1" ]]
EOF
cat >"$BIN/omarchy-shell" <<'EOF'
#!/bin/bash
[[ $1 == lock && $2 == isLocked ]] && echo "${FAKE_LOCKED:-false}"
exit 0
EOF
cat >"$BIN/omarchy-notification-send" <<'EOF'
#!/bin/bash
echo "NOTIFY $*" >>"$LOG"
EOF
cat >"$BIN/omarchy-system-lock" <<'EOF'
#!/bin/bash
screensaver='[/]lib/omarchy-screensaver/omarchy-screensaver'
EOF
cat >"$NATIVE/omarchy-launch-screensaver" <<EOF
#!/bin/bash

# omarchy:summary=Launch the Omarchy screensaver on every display.

exec $UP "\$@"
EOF
cat >"$UP" <<'EOF'
#!/bin/bash
echo "NATIVE $*" >>"$LOG"
EOF
chmod +x "$BIN"/* "$NATIVE"/* "$UP"
QMLF="$T/Service.qml"
printf '  command: ["pkill", "-f", "[/]lib/omarchy-screensaver/omarchy-screensaver"]\n' >"$QMLF"

export T SSFX_QML="$QMLF" SSFX_LOCK="$BIN/omarchy-system-lock"
export FAKE_PROBE_RC=0 FAKE_LOCKED=false
unset WAYLAND_DISPLAY XDG_RUNTIME_DIR SCREENSAVER_FX_LANG XDG_CONFIG_HOME XDG_DATA_HOME XDG_STATE_HOME

new_home() { # new_home <idioma>
  rm -rf "${T:?}/home"
  export HOME="$T/home"
  mkdir -p "$HOME/.config/omarchy/extensions" "$HOME/.local/bin" "$HOME/.local/share" "$HOME/.local/state"
  printf '%s\n' "$1" >"$HOME/.config/omarchy/language"
  cat >"$HOME/.config/omarchy/extensions/omarchy-menu.jsonc" <<'EOF'
{
  // Extend the Quickshell Omarchy menu with JSONC.
  // "personal": {"icon":"","label":"Personal"},
}
EOF
  : >"$LOG"
}
export PATH="$BIN:$NATIVE:/usr/bin:/bin"
snap() { # snap <dir>: árbol y contenido, sin el registro de comprobaciones
  (cd "$1" && find . -not -name check.log \( -type d -printf 'd %p\n' -o -type l -printf 'l %p -> %l\n' -o -type f -exec sha256sum {} + \) | sort)
}
strip_jsonc() { sed -E '/^[[:space:]]*\/\//d' | sed -E ':a;N;$!ba;s/,([[:space:]]*[]}])/\1/g'; }
SHIM_SRC="$HERE/shim/omarchy-launch-screensaver"
fx_runs() { grep -c '^RUN' "$LOG"; }
native_runs() { grep -c '^NATIVE' "$LOG"; }

echo "== Sintaxis"
for f in "$CLI" "$SHIM_SRC" "$HERE/hooks/post-update" "$HERE/hooks/theme-set" "$HERE/../install.sh" "$HERE/../uninstall.sh"; do
  expect "bash -n $(basename "$f")" bash -n "$f"
done

echo "== enable: enlace en ~/.local/bin, dos veces igual, menú válido"
new_home es
export SSFX_LOGIN_PATH="$HOME/.local/bin:$NATIVE:/usr/bin"
before=$(snap "$HOME")
expect "enable" bash "$CLI" enable --quiet
expect "el enlace apunta al lanzador propio" test "$(readlink "$HOME/.local/bin/omarchy-launch-screensaver")" = "$HOME/.local/share/screensaver-fx/shim/omarchy-launch-screensaver"
expect "hook post-update instalado" test -x "$HOME/.config/omarchy/hooks/post-update.d/screensaver-fx"
expect "hook theme-set instalado" test -x "$HOME/.config/omarchy/hooks/theme-set.d/screensaver-fx"
expect "sello escrito" test -s "$HOME/.local/state/screensaver-fx/stamp"
expect "sin env.d (el PATH ya iba bien)" test ! -e "$HOME/.config/uwsm/env.d/60-screensaver-fx"
expect "copia de seguridad del menú" test -f "$HOME/.config/omarchy/extensions/omarchy-menu.jsonc.bak-screensaver-fx"
first=$(snap "$HOME")
expect "enable otra vez" bash "$CLI" enable --quiet
second=$(snap "$HOME")
expect "enable dos veces deja el mismo árbol" test "$first" = "$second"
[[ $first != "$second" ]] && diff <(echo "$first") <(echo "$second") | head -10
M="$HOME/.config/omarchy/extensions/omarchy-menu.jsonc"
expect "un solo bloque en el menú" test "$(grep -c '>>> screensaver-fx >>>' "$M")" = 1
parsed=$(strip_jsonc <"$M")
expect "el menú pasa stripJsonc + jq" jq -e . <<<"$parsed"
expect "seis entradas Screensaver FX" test "$(jq 'keys | map(select(startswith("appearance.branding.screensaver.fx"))) | length' <<<"$parsed")" = 6
expect "etiqueta en español" test "$(jq -r '.["appearance.branding.screensaver.fx.try"].label' <<<"$parsed")" = "Probar ahora"
expect "las acciones son texto (when/action)" jq -e '[.[] | select(.action != null) | .action | type == "string"] | all' <<<"$parsed"

echo "== menú con una última entrada sin coma"
printf '{\n  "a.b": {"label":"x"}\n}\n' >"$M"
rm -f "$M.bak-screensaver-fx"
bash "$CLI" enable --quiet >/dev/null 2>&1
parsed=$(strip_jsonc <"$M")
expect "sigue siendo JSON válido" jq -e '.["a.b"].label == "x" and (.["appearance.branding.screensaver.fx.about"] | type == "object")' <<<"$parsed"

echo "== idioma: el hook post-update regenera las etiquetas"
printf 'en_US\n' >"$HOME/.config/omarchy/language"
bash "$HOME/.config/omarchy/hooks/post-update.d/screensaver-fx" >/dev/null 2>&1
expect "etiquetas en inglés" test "$(strip_jsonc <"$M" | jq -r '.["appearance.branding.screensaver.fx.try"].label')" = "Try now"

echo "== disable deja el HOME como estaba"
new_home es
before=$(snap "$HOME")
bash "$CLI" enable --quiet >/dev/null 2>&1
expect "disable" bash "$CLI" disable --quiet
after=$(snap "$HOME")
expect "HOME igual que antes de enable" test "$before" = "$after"
[[ $before != "$after" ]] && diff <(echo "$before") <(echo "$after") | head -10

echo "== PATH: --fix-path escribe una línea validada; --no-fix-path no escribe nada"
new_home es
export SSFX_LOGIN_PATH="$NATIVE:$HOME/.local/bin:/usr/bin"
before=$(snap "$HOME")
bash "$CLI" enable --no-fix-path --quiet >/dev/null 2>&1
expect "--no-fix-path no crea env.d" test ! -e "$HOME/.config/uwsm/env.d/60-screensaver-fx"
expect "--no-fix-path no crea enlace" test ! -e "$HOME/.local/bin/omarchy-launch-screensaver"
bash "$CLI" enable --fix-path --quiet >/dev/null 2>&1
E="$HOME/.config/uwsm/env.d/60-screensaver-fx"
expect "--fix-path crea env.d" test -f "$E"
expect "una sola línea" test "$(wc -l <"$E")" = 1
expect "la línea pasa sh -n" sh -n "$E"
expect "la línea pone el lanzador propio delante" grep -qF 'screensaver-fx/shim:$PATH' "$E"
bash "$CLI" disable --quiet >/dev/null 2>&1
expect "disable quita env.d y su carpeta" test ! -e "$HOME/.config/uwsm"
expect "HOME igual que antes" test "$before" = "$(snap "$HOME")"

echo "== envoltorios viejos: solo se quitan los que llevan nuestra marca"
new_home es
export SSFX_LOGIN_PATH="$HOME/.local/bin:$NATIVE:/usr/bin"
printf '#!/bin/bash\n# https://github.com/thealejandro/screensaver-fx\n' >"$HOME/.local/bin/ttfx"
printf '#!/bin/bash\n# de otra persona\n' >"$HOME/.local/bin/omarchy-screensaver"
mkdir -p "$HOME/.config/omarchy/hooks/post-update.d"
printf '#!/bin/bash\n# screensaver-fx-check\n' >"$HOME/.config/omarchy/hooks/post-update.d/screensaver-fx-check"
bash "$CLI" enable --quiet >/dev/null 2>&1
expect "quita el ttfx con marca" test ! -e "$HOME/.local/bin/ttfx"
expect "deja el ajeno" test -e "$HOME/.local/bin/omarchy-screensaver"
expect "quita el hook viejo" test ! -e "$HOME/.config/omarchy/hooks/post-update.d/screensaver-fx-check"

echo "== lanzador: los seis pasos"
bash "$CLI" disable --quiet >/dev/null 2>&1
new_home es
export SSFX_LOGIN_PATH="$HOME/.local/bin:$NATIVE:/usr/bin"
bash "$CLI" enable --quiet >/dev/null 2>&1
LINKP="$HOME/.local/bin/omarchy-launch-screensaver"
expect "enable deja la orden screensaver-fx-omarchy en ~/.local/bin" test -x "$HOME/.local/bin/screensaver-fx-omarchy"
export PATH="$HOME/.local/bin:$BIN:$NATIVE:/usr/bin:/bin"
S="$HOME/.local/state/screensaver-fx"

: >"$LOG"
"$LINKP" force
expect "1+6: con todo en orden lanza screensaver-fx con --stop-tag" grep -qxF "RUN --wayland --stop-tag $UP" "$LOG"
expect "1: no se llama a sí mismo ni cede" test "$(native_runs)" = 0
: >"$LOG"
"$LINKP" --force
expect "force y --force valen" test "$(fx_runs)" = 1

: >"$LOG"
"$LINKP" otra-cosa
expect "2: argumentos raros ceden al nativo con los mismos argumentos" grep -qxF "NATIVE otra-cosa" "$LOG"
: >"$LOG"
"$LINKP" force extra
expect "2: demasiados argumentos ceden" test "$(native_runs)" = 1
mkdir -p "$S"
: >"$S/disabled"
: >"$LOG"
"$LINKP" force
expect "2: con 'disabled' sale el nativo" test "$(native_runs)$(fx_runs)" = 10
rm -f "$S/disabled"
: >"$LOG"
PATH="$NATIVE:/usr/bin:/bin" "$LINKP" force
expect "2: sin binario sale el nativo" test "$(native_runs)$(fx_runs)" = 10

: >"$LOG"
sleep 1.1
touch "$QMLF"
"$LINKP" force
expect "3: sello distinto, comprobación buena, lanza" test "$(fx_runs)" = 1
expect "3: el sello se renueva" test "$(cat "$S/stamp")" = "$(bash -c 'for f in "$@"; do stat -c "%Y %s" -- "$f"; done' _ "$NATIVE/omarchy-launch-screensaver" "$QMLF" "$BIN/omarchy-system-lock")"
printf '  command: ["pkill", "-f", "otra-cosa-distinta"]\n' >"$QMLF"
: >"$LOG"
"$LINKP" force
expect "3: comprobación que falla cede al nativo" test "$(native_runs)$(fx_runs)" = 10
"$LINKP" force
expect "3: avisa una sola vez por sello" test "$(grep -c '^NOTIFY' "$LOG")" = 1
printf '  command: ["pkill", "-f", "[/]lib/omarchy-screensaver/omarchy-screensaver"]\n' >"$QMLF"

: >"$LOG"
sleep 1.1
touch "$QMLF"
"$LINKP" force >/dev/null
: >"$T/toggles/screensaver-off"
: >"$LOG"
"$LINKP"
rc=$?
expect "4: sin force y con el interruptor apagado sale 1 sin lanzar" test "$rc$(fx_runs)$(native_runs)" = 100
rm -f "$T/toggles/screensaver-off"
: >"$LOG"
FAKE_LOCKED=true "$LINKP"
rc=$?
expect "4: sin force y con la pantalla bloqueada sale 0 sin lanzar" test "$rc$(fx_runs)$(native_runs)" = 000
: >"$LOG"
FAKE_LOCKED=true "$LINKP" force
expect "4: con force no mira el bloqueo" test "$(fx_runs)" = 1
: >"$LOG"
"$LINKP"
expect "4: sin force y todo libre lanza" test "$(fx_runs)" = 1

: >"$LOG"
FAKE_PROBE_RC=3 "$LINKP" force
expect "5: si --probe falla cede al nativo" test "$(native_runs)$(fx_runs)" = 10

: >"$LOG"
chmod -x "$UP"
sleep 1.1
touch "$NATIVE/omarchy-launch-screensaver"
"$LINKP" force 2>/dev/null
expect "6: sin binario de Omarchy ejecutable cede (la comprobación falla)" test "$(fx_runs)" = 0
chmod +x "$UP"
touch "$NATIVE/omarchy-launch-screensaver"

echo "== status y check (solo lectura)"
expect "status" bash "$CLI" status
expect "status dice por dónde resuelve el PATH" bash -c "bash '$CLI' status | grep -q '$HOME/.local/bin/omarchy-launch-screensaver'"
expect "check" bash "$CLI" check --quiet
bash "$CLI" disable --quiet >/dev/null 2>&1

echo
echo "Resultado: $pass bien, $failn mal"
((failn == 0))
