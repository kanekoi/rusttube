#!/bin/sh
# Developer helper: what a switch of the page's engine changes while songs start, on ordinary YouTube and signed out. usage: flags.sh "<js flags>" ["<other switches>"]
echo "=== js: $1   other: $2"
nice -n 10 timeout 50 ./bench/page.exe "--disable-gpu --enable-low-end-device-mode --js-flags=\"--max-semi-space-size=1 $1\" $2" < shots/lab/e7 | grep -vE 'js: null'
