#!/bin/bash
# The robot (crates/qa/flows.sh) twice side by side, once drawn by the graphics card and once by the processor (4 minutes):
#   bash tools/bothflows.sh [the program, target/rel/ship's]
# then the pictures compared: python tools/twoways.py --folders target/rel/fl-card target/rel/fl-proc (what differs are clocks,
# PINs and QR codes). Build aca-qa and the example hidden first (crates/qa/flows.sh says how).
cd "$(dirname "$0")/.." || exit 2
mkdir -p target/rel/now; cp -f "${1:-target/rel/ship/arabic-church-assistant.exe}" target/rel/now/aca-now.exe || exit 2
export APP_EXE='target\rel\now\aca-now.exe'
( APP=5376 CTL=5377 DATA=target/rel/fl-card-data SHOTS=target/rel/fl-card SNAP=1 SLOW=1.5 bash crates/qa/flows.sh > target/rel/fl-card.txt 2>&1 ) &
( APP=5378 CTL=5379 DATA=target/rel/fl-proc-data SHOTS=target/rel/fl-proc SNAP=1 SLOW=1.5 ICED_BACKEND=tiny-skia bash crates/qa/flows.sh > target/rel/fl-proc.txt 2>&1 ) &
wait
grep -h "^FAIL" target/rel/fl-card/result.txt target/rel/fl-proc/result.txt
tail -n 1 target/rel/fl-card.txt; tail -n 1 target/rel/fl-proc.txt
