#!/bin/sh
# Developer helper: plays through what a listener does and proves each step by the song's own clock. usage: scenario.sh <label>
EXE="${EXE:-./target/debug/afterglow.exe}"; PS="timeout 70 powershell -NoProfile -ExecutionPolicy Bypass -File"; L=shots/scenario.log
clock() { grep -o 'clock [0-9.-]*' $L | tail -n ${1:-4} | cut -c7- | tr '\n' ' '; }
w() { $PS tools/watch.ps1 -Seconds $1 -Label "$2" | grep -E 'TOTAL|each second' | sed 's/CPU % each second/   per second/'; }
taskkill //F //IM afterglow.exe > /dev/null 2>&1; i=0
while tasklist 2>/dev/null | grep -qi 'afterglow'; do sleep 0.3; i=$((i + 1)); [ $i -gt 20 ] && break; done; sleep 2
echo "##### $1"; "$EXE" --mute --quiet --far > $L 2>&1 &
sleep 1; w 14 "1 starting up"; $PS tools/poke.ps1 "click 400 33" "text daft punk one more time" "key 0x0D" "wait 16000" > /dev/null; w 5 "2 idle, at rest"
(w 12 "3 clicking a song") & sleep 1; $PS tools/poke.ps1 "click 900 211" > /dev/null; wait $!
w 10 "4 playing"; echo "   position: $(clock 5)"
$PS tools/poke.ps1 "click 922 730" "wait 9000" > /dev/null; echo "5 jumped to the last seconds, next song should start: $(clock 5)"
$PS tools/poke.ps1 "click 756 696" "wait 15000" > /dev/null; w 5 "6 paused and resting"
$PS tools/poke.ps1 "click 756 696" "wait 7000" > /dev/null; echo "   resumed: $(clock 4)"
$PS tools/poke.ps1 "click 400 33" "text nirvana" "key 0x0D" "wait 5000" > /dev/null; echo "7 search while playing: $(grep 'page' $L | tail -n 1), position $(clock 3)"
w 6 "8 playing after all that"
