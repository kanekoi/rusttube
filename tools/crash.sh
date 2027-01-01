#!/bin/sh
# Developer helper: the music page crashes right after a song was started, before its list has come, and once more before its player is back.
# The song has to go on where it was, and its list has to come after all. usage: EXE=... crash.sh   (only while the owner is not listening)
L=shots/crash.log; export RT_LAB=1; now() { grep -o 'clock .*' $L | tail -n 1 | cut -c7-110; }
till() { i=0; while [ "$(grep -c "$1" $L)" -lt "$2" ]; do sleep 0.2; i=$((i + 1)); [ $i -gt 100 ] && { echo "no $1"; break; }; done; }
crash() { printf 'Page.crash {}' > shots/cdp.tmp; mv shots/cdp.tmp shots/cdp; }
"$EXE" --mute --quiet --far > $L 2>&1 & app=$!; till 'player ready' 1
node tools/send.mjs "$EXE" vabnZ9-ex7o 30 > /dev/null; till 'playing=true wait=false t=3[0-9]' 1; sleep 0.5; echo "started at 30 s:    $(now)"
crash; till 'page lost' 1; till 'page up' 2; echo "up again, and at once once more"; crash; till 'page lost' 2; till 'page up' 3
n=$(grep -c 'playing=true wait=false' $L); till 'playing=true wait=false' $((n + 1)); sleep 9; echo "goes on by itself:  $(now)   (past 30, and the queue longer than 1)"
"$EXE" --far --quit; sleep 2; kill -0 $app 2>/dev/null && echo "STILL RUNNING"; grep -vE '^\[(state|clock|js)' $L | tail -14 | cut -c1-160
