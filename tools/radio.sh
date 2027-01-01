#!/bin/sh
# Developer helper: plays the start and the end of the first songs of a radio, muted, and says which were refused and why. Only while the owner is
# not listening. usage: radio.sh <exe> [songs] [what to search]
export RT_LAB=1; L=shots/radio.log; P="timeout 50 powershell -NoProfile -ExecutionPolicy Bypass -File tools/poke.ps1"
powershell -NoProfile -ExecutionPolicy Bypass -File tools/quiet.ps1 || exit 1
"$1" --mute --quiet --far > $L 2>&1 &
i=0; until grep -q 'player ready' $L; do sleep 0.3; i=$((i + 1)); [ $i -gt 60 ] && break; done
$P "click 400 33" "wait 300" "text ${3:-nirvana}" "wait 300" "key 0x0D" "wait 2600" "click 780 258" "wait 3500" > /dev/null
n=0; while [ $n -lt ${2:-4} ]; do $P "click 922 730" "wait 6500" > /dev/null; n=$((n + 1)); done
"$1" --far --quit; grep -E '^\[(refused|clock)' $L | cut -c1-260 | awk '/refused/ { print; next } { s = $0; sub(/^\[clock [0-9.-]+ playing=[a-z]+ /, "", s); if (s != last) print; last = s }'
