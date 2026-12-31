#!/bin/sh
# Developer helper: runs a script inside the page of a running test copy and prints what it returns. usage: js.sh <log> <script>
n=$(grep -c '^\[js' "$1"); printf '%s' "$2" > shots/js.tmp; mv shots/js.tmp shots/js
i=0; while [ "$(grep -c '^\[js' "$1")" -le "$n" ] && [ $i -lt 80 ]; do sleep 0.25; i=$((i + 1)); done; grep '^\[js' "$1" | tail -n 1 | cut -c1-1500
