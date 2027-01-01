#!/bin/sh
# Developer helper: what a listener does, each step proved by the song's own clock and the queue. usage: EXE=... listen.sh
P="timeout 50 powershell -NoProfile -ExecutionPolicy Bypass -File tools/poke.ps1"; L=shots/listen.log; now() { grep -o 'clock .*' $L | tail -n ${1:-1} | cut -c7-110; }
export RT_LAB=1 # next to the owner's copy, with the same account: only while they are not listening
till() { i=0; while ! grep -q "$1" $L; do sleep 0.3; i=$((i + 1)); [ $i -gt 80 ] && { echo "no $1"; break; }; done; }
"$EXE" --mute --quiet --far > $L 2>&1 & app=$!; sleep 1; till 'player ready'
$P "click 400 33" "text nirvana" "key 0x0D" > /dev/null; till 'page Search'; $P "wait 700" "click 780 258" "wait 5000" > /dev/null; echo "search, first song:    $(now)"
$P "click 922 730" "wait 9000" > /dev/null; echo "jumped to its end:     $(now)   (has to be 2/)"
$P "click 756 696" "wait 15000" > /dev/null; echo "paused, rested:        $(now)"
$P "click 756 696" "wait 5000" > /dev/null; echo "goes on:               $(now)"
$P "click 806 696" "wait 3500" > /dev/null; echo "next:                  $(now)"
$P "click 705 696" "wait 3000" > /dev/null; echo "back:                  $(now)"
$P "click 660 696" "click 848 696" "wait 300" "shot l1" "face 0" "wait 4000" > /dev/null; echo "shuffle, repeat, tray: $(now)"
"$EXE" --far --mini; sleep 1; $P "shot l2" > /dev/null; grep -vE '^\[(state|clock|page)' $L | head -5; "$EXE" --far --quit; sleep 3; kill -0 $app 2>/dev/null && echo "STILL RUNNING" || echo "quit: gone"
