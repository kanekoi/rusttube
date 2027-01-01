#!/bin/sh
# Developer helper: a song is paused for longer than the engine lets a page in the background do anything (five minutes), then played on.
# usage: EXE=... longrest.sh [seconds]   (only while the owner is not listening)
cd "$(dirname "$0")/.." || exit 1
L=shots/longrest.log; export RT_LAB=1; P="powershell -NoProfile -ExecutionPolicy Bypass -File tools/poke.ps1"; rm -f $L
("$EXE" --mute --quiet --far > $L 2>&1 &); i=0; until grep -q 'player ready' $L 2>/dev/null; do sleep 0.3; i=$((i + 1)); [ $i -gt 90 ] && break; done
now() { grep -o 'clock .*' $L | tail -n 1 | cut -c7-130; }
node tools/send.mjs "$EXE" vabnZ9-ex7o 20 > /dev/null; sleep 9; echo "playing:              $(now)"
$P "key 0x20" "face 0" > /dev/null; sleep 4; echo "paused, in the tray:  $(now)"; sleep "${1:-330}"
$P "key 0x20" > /dev/null; sleep 6.5; echo "played on, 6 s later: $(now)   (has to have moved)"; sleep 3.2; echo "and 3 s after that:   $(now)"
"$EXE" --far --quit; sleep 2; grep -vE '^\[(state|clock|page)' $L | tail -5 | cut -c1-160
