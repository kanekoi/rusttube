#!/bin/sh
# Developer helper: stops a running test copy, then builds; prints errors only.
taskkill //F //IM afterglow.exe > /dev/null 2>&1; i=0
while tasklist //FI "IMAGENAME eq afterglow.exe" 2>/dev/null | grep -q afterglow; do sleep 0.3; i=$((i + 1)); [ $i -gt 20 ] && break; done
cargo +stable-x86_64-pc-windows-gnu build --bin afterglow 2>&1 | grep -E '^error|Finished' -A7 | head -${1:-50}
