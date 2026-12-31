#!/bin/sh
# Developer helper: measures one set-up of the hidden player: idle, while a song loads, and while it plays. Settings come as AG_* variables.
# usage: AG_PICTURES=1 AG_AWAKE=1 ... diet.sh <label>
EXE="${EXE:-./target/debug/afterglow.exe}"; PS="timeout 60 powershell -NoProfile -ExecutionPolicy Bypass -File"
taskkill //F //IM afterglow.exe > /dev/null 2>&1; i=0
while tasklist 2>/dev/null | grep -qiE 'afterglow'; do sleep 0.3; i=$((i + 1)); [ $i -gt 20 ] && break; done; sleep 2
"$EXE" --mute --quiet --far > shots/diet.log 2>&1 &
sleep 15; echo "##### $1"
$PS tools/watch.ps1 -Seconds 6 -Label idle | grep -E 'TOTAL'
($PS tools/watch.ps1 -Seconds 15 -Label "loading a song" | grep -E 'TOTAL|each second') &
sleep 1; $PS tools/poke.ps1 "click ${CLICK:-400 560}" > /dev/null; wait $!
$PS tools/watch.ps1 -Seconds 10 -Label playing | grep -vE '^\s*$|^----'
echo "song position every 3 s: $(grep -o "clock [0-9.-]*" shots/diet.log | tail -n 9 | cut -c7- | tr "\n" " ")"
# near the end of the song: does the next one start by itself while the page is in the background?
[ -n "$NEXT" ] && { $PS tools/poke.ps1 "click ${SEEK:-878 730}" "wait 14000" > /dev/null; echo "after jumping to the end: $(grep -o 'clock [0-9.-]*' shots/diet.log | tail -n 5 | cut -c7- | tr '\n' ' ')"; }
