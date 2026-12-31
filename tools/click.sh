#!/bin/sh
# Developer helper: which process takes the CPU in the seconds around clicking a song. usage: [EXE=...] [AG_...] click.sh <label>
EXE="${EXE:-./target/debug/afterglow.exe}"; PS="timeout 70 powershell -NoProfile -ExecutionPolicy Bypass -File"; L=shots/click.log
taskkill //F //IM afterglow.exe > /dev/null 2>&1; i=0
while tasklist 2>/dev/null | grep -qi 'afterglow'; do sleep 0.3; i=$((i + 1)); [ $i -gt 20 ] && break; done; sleep 2
echo "##### $1"; "$EXE" --mute --quiet --far > $L 2>&1 &
sleep 10; $PS tools/poke.ps1 "click 400 33" "text daft punk one more time" "key 0x0D" "wait 9000" > /dev/null
($PS tools/watch.ps1 -Seconds 12 -Label "click") & sleep 1; $PS tools/poke.ps1 "click 900 211" > /dev/null; wait $!
sleep 2; echo "position: $(grep -o 'clock [0-9.-]*' $L | tail -n 3 | cut -c7- | tr '\n' ' ')"
