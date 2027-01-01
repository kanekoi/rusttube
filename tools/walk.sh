#!/bin/sh
# Developer helper: a dry copy walks through the pages while its own memory is watched. usage: EXE=... [MAP=1] walk.sh
cd "$(dirname "$0")/.." || exit 1
L=shots/walk.log; export RT_DRY=1; rm -f $L; ("$EXE" --mute --quiet --far > $L 2>&1 &); i=0; until grep -q 'player ready' $L 2>/dev/null; do sleep 0.3; i=$((i + 1)); [ $i -gt 90 ] && break; done; sleep 1
powershell -NoProfile -ExecutionPolicy Bypass -File tools/ours.ps1 -Seconds 36 & w=$!
timeout 60 powershell -NoProfile -ExecutionPolicy Bypass -File tools/poke.ps1 "click 80 145" "wait 2600" "click 80 191" "wait 2200" "click 95 314" "wait 2600" "wheel 700 400 -6" "wait 900" "click 95 574" "wait 2800" "wheel 700 400 -9" "wait 1200" "click 400 33" "text nirvana" "key 0x0D" "wait 3200" "wheel 700 400 -6" "wait 1200" "click 80 99" "wait 1500"
[ -n "$MAP" ] && ./bench/map.exe map "$(powershell -NoProfile -Command "(Get-Process rusttube | Where-Object Path -like '*\\bench\\*' | Select-Object -First 1).Id" | tr -d '\r')"
wait $w; "$EXE" --far --quit; sleep 1; grep -c '^\[page' $L
