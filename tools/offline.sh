#!/bin/sh
# What the app does without a connection: a copy with an empty profile of its own whose engine finds no server. Pictures: shots/off-*.png, and how
# much processor time the window takes while a song waits for the connection.
cd "$(dirname "$0")/.." || exit 1
D="$TEMP/rusttube-off"; mkdir -p "$D/Afterglow"
cat > "$D/Afterglow/last.json" <<'J'
{"index":0,"at":12.0,"own":2,"repeat":0,"items":[{"id":"vabnZ9-ex7o","title":"First song","by":[["Somebody",""]],"album":["",""],"secs":200,"art":"","list":"","entry":"","liked":null,"explicit":false},{"id":"5NV6Rdv1a3I","title":"Second song","by":[["Somebody",""]],"album":["",""],"secs":200,"art":"","list":"","entry":"","liked":null,"explicit":false}]}
J
export RT_LAB=1 LOCALAPPDATA="$(cygpath -w "$D")" AG_ARGS='--disable-gpu --host-resolver-rules="MAP * ~NOTFOUND"'
./bench/rusttube.exe --mute --quiet --far > shots/off.log 2>&1 &
poke() { powershell -NoProfile -ExecutionPolicy Bypass -File tools/poke.ps1 "$@"; }
busy() { powershell -NoProfile -Command "\$p = Get-Process rusttube | Where-Object Path -like '*bench*' | Select-Object -First 1; \$a = \$p.TotalProcessorTime.TotalMilliseconds; Start-Sleep 4; \$p.Refresh(); '$1: {0:n0} ms of processor time in 4 s' -f (\$p.TotalProcessorTime.TotalMilliseconds - \$a)"; }
sleep 9
poke "shot off-down"; busy "nothing on"
poke "key 0x20" "wait 600" "shot off-play"; busy "a song waits"
poke "click 756 528" "wait 120" "shot off-again" "wait 5000" "shot off-down2"
poke "face 4"; sleep 1; tail -n 5 shots/off.log | cut -c1-200
