#!/bin/sh
# Developer helper: songs sent from the browser with "play right away" switched off, in a dry copy: while one plays, while its list is still on its
# way, and while it is paused. usage: EXE=... sent.sh
cd "$(dirname "$0")/.." || exit 1
L=shots/sent.log; export RT_DRY=1; rm -f $L; P="powershell -NoProfile -ExecutionPolicy Bypass -File tools/poke.ps1"
("$EXE" --mute --quiet --far > $L 2>&1 &); i=0; until grep -q 'player ready' $L 2>/dev/null; do sleep 0.4; i=$((i + 1)); [ $i -gt 60 ] && break; done; sleep 1
send() { node tools/send.mjs "$EXE" "$1" 5 "$2" > /dev/null; }; now() { sleep 3.4; grep -o 'clock .*' $L | tail -n 1 | cut -c7-110; }
$P "click 1114 33" "wait 400" "click 1090 217" "wait 300" "shot sent-set" > /dev/null
send vabnZ9-ex7o "Song A"; echo "nothing was on, so it waits:       $(now)"
$P "key 0x20" > /dev/null; send 5NV6Rdv1a3I "Song B"; echo "A plays, B sent at once:           $(now)"
$P "click 806 696" > /dev/null; echo "next (has to be B, 2/):            $(now)"
$P "key 0x20" > /dev/null; send hTWKbfoikeg "Song C"; echo "B paused, C sent (C waits, 2/):    $(now)"
$P "key 0x20" > /dev/null; echo "play (C, 2/):                      $(now)"
$P "click 806 696" > /dev/null; echo "next (B after all, 3/):            $(now)"
"$EXE" --far --quit; sleep 1
