#!/bin/sh
# Developer helper: closes a running test copy, starts the app muted without taking the focus, saves a picture, closes it.
# usage: run-shot.sh <name> <seconds> [more arguments]
n=$1; s=$2; shift 2
taskkill //F //IM afterglow.exe > /dev/null 2>&1
i=0; while tasklist //FI "IMAGENAME eq afterglow.exe" 2>/dev/null | grep -q afterglow; do sleep 0.3; i=$((i + 1)); [ $i -gt 20 ] && break; done; sleep 1
"${EXE:-./target/debug/afterglow.exe}" --mute --quiet --far --shot "shots/$n.png" --after "$s" "$@" > "shots/$n.log" 2>&1 &
i=0; while [ $i -lt $((s * 2 + 24)) ]; do grep -q 'shot saved' "shots/$n.log" 2>/dev/null && break; sleep 0.5; i=$((i + 1)); done
cat "shots/$n.log"; [ -n "$KEEP" ] || taskkill //F //IM afterglow.exe > /dev/null 2>&1
