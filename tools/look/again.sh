#!/bin/bash
# builds the console and starts the drawing program again: bash tools/look/again.sh
cd "$(dirname "$0")/../.." || exit 2
bash tools/look/look.sh stop >/dev/null 2>&1; sleep 0.6
bash tools/look/build.sh ${1:-60} | tee target/look/again.log | tail -${1:-60}
grep -q "^exit 0" target/look/again.log || exit 1
bash tools/look/look.sh start
