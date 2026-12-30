#!/usr/bin/env bash
# Runs Kororythm in an isolated Plasma session and takes pictures. Your desktop, your settings, your music and your
# speakers stay out of it.
#   test-session.sh STEPS OUT     STEPS is a bash file; it can use:
#     begin                start Kororythm
#     shot NAME            a picture of the whole screen, OUT/NAME.png
#     f ...                mouse and keys: m X Y, c (click), r (right click), p / u (press / release), k CODE, s MS
#     look SKIN VARIANT    what KoroUITalgias would announce
#     api PATH [JSON]      a request to Kororythm;   places   where its windows are
#   AERO=1: with the window frames of KoroUITalgias' Windows 7
#   PROTOCOLS: the folder with fake-input.xml of plasma-wayland-protocols, if that is not installed
# Needs: bubblewrap, spectacle, ffmpeg, gcc, and KoroUITalgias beside this repository for its input.c
set -uo pipefail
steps=$(realpath "${1:?steps}"); mkdir -p "${2:?folder}"; out=$(realpath "$2"); here=$(cd "$(dirname "$(readlink -f "$0")")" && pwd)
input=${INPUT_C:-$here/../../../KoroUITalgias/tools/dev/input.c}
t=$(mktemp -d "${TMPDIR:-/tmp}/kororythm.XXXXXX"); trap 'rm -rf "$t"' EXIT
H=$t/home; mkdir -p "$t/run" "$H"/{.config/Kororythm,.local/share/dbus-1/services,.local/state/korouitalgias,Music}; chmod 700 "$t/run"
x=${PROTOCOLS:-/usr/share/plasma-wayland-protocols}/fake-input.xml
wayland-scanner client-header "$x" "$t/fi.h"; wayland-scanner private-code "$x" "$t/fi.c"; gcc -w -I"$t" "$input" "$t/fi.c" -lwayland-client -o "$t/input" || exit 1
n=0; for a in "Blue Macaw|Canopy" "Blue Macaw|River Light" "Red Ibis|Tides" "Red Ibis|Low Sun" "Green Toucan|A Rather Long Title That Has To Scroll Along"; do n=$((n + 1))
  ( ffmpeg -v error -f lavfi -i "gradients=s=500x500:seed=$n:n=4:d=1" -frames:v 1 "$t/c$n.png"
  ffmpeg -v error -f lavfi -i "aevalsrc='0.4*sin(2*PI*$((110 * n))*t)*(0.5+0.5*sin(5*t))+0.15*random(0)*lt(mod(t,0.5),0.06)':s=44100:d=90" -i "$t/c$n.png" -map 0 -map 1 -disposition:v attached_pic -metadata artist="${a%|*}" -metadata title="${a#*|}" -metadata album="${a%|*} Sessions" -metadata date=2009 -metadata genre=Ambient "$H/Music/$n.flac" ) &
done; wait
printf '[Xwayland]\nScale=%s\n' "${SCALE:-1.65}" > "$H/.config/kwinrc"
seven=$here/../../../KoroUITalgias/skins/win7/dist
if [ -n "${AERO:-}" ]; then # the frame of KoroUITalgias' Windows 7
  cp -r "$seven/aurorae" "$H/.local/share/"; printf '[org.kde.kdecoration2]\nButtonsOnLeft=M\nButtonsOnRight=IAX\nBorderSize=Normal\nBorderSizeAuto=false\nlibrary=org.kde.kwin.aurorae.v2\ntheme=__aurorae__svg__KoroSeven\n' >> "$H/.config/kwinrc"
  printf '[KoroSeven]\nBorderSize=3\n' > "$H/.config/auroraerc"
fi
export HOME=$H XDG_RUNTIME_DIR=$t/run XDG_CONFIG_HOME=$H/.config XDG_CONFIG_DIRS=$H/.config/kdedefaults:/etc/xdg XDG_DATA_HOME=$H/.local/share XDG_CACHE_HOME=$H/.cache XDG_STATE_HOME=$H/.local/state KORORYTHM_SILENT=1
export XDG_CURRENT_DESKTOP=KDE XDG_SESSION_TYPE=wayland KDE_FULL_SESSION=true KDE_SESSION_VERSION=6 KDE_DEBUG=1 QT_NO_XDG_DESKTOP_PORTAL=1 GTK_USE_PORTAL=0 KWIN_SCREENSHOT_NO_PERMISSION_CHECKS=1 KWIN_WAYLAND_NO_PERMISSION_CHECKS=1
unset DISPLAY WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS QT_QPA_PLATFORM QT_SCALE_FACTOR; ulimit -c 0
for s in org.freedesktop.portal.Desktop org.freedesktop.impl.portal.desktop.kde org.freedesktop.impl.portal.desktop.gtk org.freedesktop.impl.portal.desktop.kwallet; do printf '[D-BUS Service]\nName=%s\nExec=/bin/false\n' $s > "$XDG_DATA_HOME/dbus-1/services/$s.service"; done
magick -size 1600x900 plasma:'#2a6fa8-#d98a4a' -blur 0x3 "$t/wall.png"
# The core, with its address where the steps can read it
printf '#!/bin/bash\n"%s" "$@" | tee >(sed -un "s/.*\\(http[^\\"]*\\).*/\\1/p" > "%s/url")\n' "${CORE_BIN:-$here/../bin/kororythm-core}" "$t" > "$t/core"; chmod +x "$t/core"; export KORORYTHM_CORE=$t/core
cat > "$t/in.sh" <<I
export QT_QPA_PLATFORM=wayland; dbus-update-activation-environment WAYLAND_DISPLAY DISPLAY QT_QPA_PLATFORM 2>/dev/null
f() { # the protocol counts in the screen's own pixels
  local a=(); while [ \$# -gt 0 ]; do if [ "\$1" = m ]; then a+=(m \$(python3 -c "print(round(\$2*${SCALE:-1.65}), round(\$3*${SCALE:-1.65}))")); shift 3; else a+=("\$1"); shift; fi; done; "$t/input" "\${a[@]}"
}
shot() { timeout 9 spectacle -b -n -f -o "$out/\$1.png" >/dev/null 2>&1; }
look() { printf '{"skin":"%s","variant":"%s","name":"%s"}' "\$1" "\${2:-}" "\$1" > "$XDG_STATE_HOME/korouitalgias/look.new"; mv "$XDG_STATE_HOME/korouitalgias/look.new" "$XDG_STATE_HOME/korouitalgias/look.json"; }
api() { local a=(-s -m 5 -b "key=\$KEY"); [ -z "\${2:-}" ] || a+=(-H 'Content-Type: application/json' -d "\$2"); curl "\${a[@]}" "\$URL/api/\$1"; echo; }
places() { api win/bounds | python3 -c 'import json,sys; [print("  %-9s %5d %5d %5d %5d%s" % (n, w["X"], w["Y"], w["W"], w["H"], "  open" if w["Open"] else "")) for n, w in sorted(json.load(sys.stdin).items())]'; }
begin() {
  rm -f "$t/url"; RUST_BACKTRACE=1 "${SHELL_BIN:-$here/target/release/kororythm}" >> "$out/log" 2>&1 & APP=\$!
  for i in \$(seq 40); do [ ! -s "$t/url" ] || break; sleep .25; done
  URL=\$(cut -d/ -f1-3 "$t/url"); KEY=\$(sed 's/.*key=//' "$t/url"); sleep 3
}
echo "Xft.dpi: $(python3 -c "print(round(96*${SCALE:-1.65}))")" | xrdb -merge
qml6 --apptype widget "$t/wall.qml" >/dev/null 2>&1 & WALL=\$!; sleep 1.5
. "$steps"
kill \$APP \$WALL 2>/dev/null; sleep 1
I
printf 'import QtQuick\nimport QtQuick.Window\nWindow { visible: true; width: Screen.width; height: Screen.height; flags: Qt.WindowStaysOnBottomHint | Qt.WindowDoesNotAcceptFocus | Qt.FramelessWindowHint; Image { anchors.fill: parent; source: "file://%s/wall.png" } }\n' "$t" > "$t/wall.qml"
: > "$out/log"
DBUS_SYSTEM_BUS_ADDRESS=unix:path=/nonexistent timeout -k 3 "${LIMIT:-55}" bwrap --dev-bind / / --unshare-pid --proc /proc --die-with-parent --perms 1777 --tmpfs /tmp/.X11-unix dbus-run-session -- \
  kwin_wayland --virtual --xwayland --width "${W:-1600}" --height "${HE:-1000}" --scale "${SCALE:-1.65}" --no-lockscreen --exit-with-session "bash $t/in.sh" > "$out/session" 2>&1
exit 0
