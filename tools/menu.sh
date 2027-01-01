#!/bin/sh
# Developer helper: whether the music side goes on while a menu of the window is open. A dry copy; the menu shows on the screen for four seconds.
# usage: EXE=... menu.sh
cd "$(dirname "$0")/.." || exit 1
L=shots/menu.log; export RT_DRY=1; P="powershell -NoProfile -ExecutionPolicy Bypass -File tools/poke.ps1"; rm -f $L; n() { grep -c '^\[state' $L; }
("$EXE" --mute --quiet --far > $L 2>&1 &); i=0; until grep -q 'player ready' $L 2>/dev/null; do sleep 0.3; i=$((i + 1)); [ $i -gt 90 ] && break; done
node tools/send.mjs "$EXE" vabnZ9-ex7o 5 Test > /dev/null; sleep 2; a=$(n); sleep 4; echo "no menu:       $(($(n) - a)) reports in 4 s"
$P "post 787 0 6553700" > /dev/null; sleep 0.3; a=$(n); sleep 4; echo "menu open:     $(($(n) - a)) reports in 4 s"
$P "post 31 0 0" > /dev/null; sleep 0.3; a=$(n); sleep 4; echo "closed again:  $(($(n) - a)) reports in 4 s"
"$EXE" --far --quit; sleep 1
