#!/bin/bash
# builds the drawing program (examples/look.rs) and the console from the shared source into target/look
cd "$(dirname "$0")/../.." || exit 2
bash tools/look/look.sh stop >/dev/null 2>&1; sleep 0.6
export PATH="$PATH:/c/Users/sameh/.cargo/bin"
tools/low.sh cargo build --profile fast -p aca-console --example look --target-dir target/look > target/look/build.log 2>&1
c=$?; grep -E "^(error|warning)" -A 14 target/look/build.log | head -${1:-90}; grep -c "^error" target/look/build.log; echo "exit $c"
