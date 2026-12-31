#!/bin/sh
# Developer helper: what the page's scripts do in the 2.5 s after a click on a song. usage: [AG_...] profile.sh ; result in shots/tool.json
P="timeout 40 powershell -NoProfile -ExecutionPolicy Bypass -File tools/poke.ps1"; L=shots/profile.log
tasklist | grep -qi afterglow.exe && { echo "a copy is running, not touching it"; exit 1; }
cdp() { n=$(grep -c '^\[tool' $L); echo "$1" > shots/cdp.tmp; mv shots/cdp.tmp shots/cdp; i=0; while [ "$(grep -c '^\[tool' $L)" -le "$n" ] && [ $i -lt 40 ]; do sleep 0.1; i=$((i + 1)); done; }
./target/release/afterglow.exe --mute --quiet --far > $L 2>&1 & sleep 10
$P "click 400 33" "text daft punk one more time" "key 0x0D" "wait 5000" "click 900 211" "wait 9000" > /dev/null
cdp "Profiler.enable {}"; cdp 'Profiler.setSamplingInterval {"interval":250}'; cdp "Profiler.start {}"
$P "click 900 267" "wait 2500" > /dev/null; cdp "Profiler.stop {}"; ls -la shots/tool.json; taskkill //F //IM afterglow.exe > /dev/null 2>&1
node tools/profile.mjs
