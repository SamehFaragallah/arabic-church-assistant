#!/bin/bash
# Runs a build at below-normal priority, so the PC stays quick for whoever is using it (21 Dec 2026: the user tries
# the program while the rest is being built).  Use:  tools/low.sh cargo test --profile fast -p aca-shell ...
# The command's own exit code comes back.
"$@" &
pid=$!
( for i in 1 2 3 4 5 6; do
    powershell -NoProfile -Command "Get-Process cargo,rustc,link,rust-lld -ErrorAction SilentlyContinue | ForEach-Object { try { \$_.PriorityClass = 'BelowNormal' } catch {} }" >/dev/null 2>&1
    sleep 10
  done ) &
low=$!
wait $pid
code=$?
kill $low 2>/dev/null
exit $code
