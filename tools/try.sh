#!/bin/sh
# A turn with the app for anyone who tests it: starts a silent copy outside the screen in which songs only pretend to play and nothing is
# changed in the account, does the steps, and ends it. One copy at a time: others wait here for their turn.
#   sh tools/try.sh <your name> "click 400 33" "text nirvana" "key 0x0D" "wait 2500" "shot found"
# Steps: click x y | right x y | move x y | drag x1 y1 x2 y2 [hold ms] | wheel x y notches | text ... | key 0x1B | wait ms | shot name | face n (0 tray only,
# 1 window, 2 small player) | size w h. x and y count from the window's top left corner in units of 1/96 inch: a picture's pixels divided by 1.25.
# Pictures: shots/<your name>-<shot name>.png. Extra start arguments in RT_ARGS, for example RT_ARGS=--mini. At most 60 seconds of steps.
cd "$(dirname "$0")/.." || exit 1
me=$1; shift; lock=shots/.turn; n=0
until mkdir $lock 2>/dev/null; do
  [ -n "$(find $lock -maxdepth 0 -mmin +3 2>/dev/null)" ] && rmdir $lock 2>/dev/null
  n=$((n + 1)); [ $n -gt 240 ] && { echo "no turn within 20 minutes"; exit 1; }; sleep 5
done
trap 'RT_DRY=1 ./bench/rusttube.exe --far --quit; sleep 1; rmdir $lock 2>/dev/null' EXIT INT TERM
export RT_DRY=1; L=shots/$me.log
nice -n 19 ./bench/rusttube.exe --mute --quiet --far $RT_ARGS > "$L" 2>&1 &
i=0; until grep -q 'player ready' "$L"; do sleep 0.5; i=$((i + 1)); [ $i -gt 80 ] && { echo "the page did not come up"; break; }; done; sleep 1
for s in "$@"; do case "$s" in shot\ *) set -- "$@" "shot $me-${s#shot }";; *) set -- "$@" "$s";; esac; shift; done
timeout 75 powershell -NoProfile -ExecutionPolicy Bypass -File tools/poke.ps1 "$@"
echo "--- log"; grep -v '^shot saved' "$L" | awk '!/^\[clock/ || (++c % 2)' | tail -n 30 | cut -c1-200
