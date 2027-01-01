#!/bin/sh
# Developer helper: a song is started and another one put behind it before the list of the first has come. Both have to be there afterwards.
# usage: EXE=... race.sh   (only while the owner is not listening; the menu line is chosen with the keyboard: "Like" is in the same menu)
cd "$(dirname "$0")/.." || exit 1
L=shots/race.log; export RT_LAB=1; P="powershell -NoProfile -ExecutionPolicy Bypass -File tools/poke.ps1"; rm -f $L
("$EXE" --mute --quiet --far > $L 2>&1 &); i=0; until grep -q 'player ready' $L 2>/dev/null; do sleep 0.3; i=$((i + 1)); [ $i -gt 90 ] && break; done; sleep 2
now() { grep -o 'clock .*' $L | tail -n 1 | cut -c7-130; }
$P "click 400 595" "right 720 595" "wait 150" "key 0x28" "wait 80" "key 0x0D" "wait 250" "shot race1" > /dev/null; echo "added before the list came:  $(now)"
sleep 9; echo "the list is here:            $(now)"
$P "click 806 696" > /dev/null; sleep 5; echo "next (the added one, 2/):    $(now)"
$P "click 1078 704" "wait 1200" "shot race2" > /dev/null
"$EXE" --far --quit; sleep 2; grep -vE '^\[(state|clock|page)' $L | tail -5 | cut -c1-160
