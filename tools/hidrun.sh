#!/bin/bash
# one self-check of the real program on a hidden desktop: tools/hidrun.sh <name> <port> [VAR=value ...]
# It needs the program and the hidden-desktop helper built into the build folder (target/rel; BUILD=<folder> for another):
#   tools/low.sh cargo build --profile fast -p aca-app --target-dir target/rel
#   tools/low.sh cargo build --profile fast -p aca-shell --example hidden --target-dir target/rel
# What it saw: python tools/hidread.py <name>
# (21 Dec 2026, shell worker: the display's ways and quitting; modules looked at while it runs)
cd "/c/Users/sameh/Downloads/Arabic Church Assistant - Rust"
name=$1; port=$2; shift 2
B="${BUILD:-target/rel}"; BW="${B//\//\\}"
out=$B/hid-$name
env "$@" $B/fast/examples/hidden.exe --seconds 110 --out $out.out --snap "6:$out/outside" -- "$BW\\fast\\arabic-church-assistant.exe" --data "$BW\\win-data-$name" --port $port --host 127.0.0.1 --offline --speech off --window-test "$BW\\hid-$name" > $out.helper 2>&1 &
hp=$!
sleep 6
pid=$(powershell -NoProfile -Command "Get-CimInstance Win32_Process -Filter \"Name='arabic-church-assistant.exe'\" | Where-Object { \$_.CommandLine -like '*win-data-$name*' } | Select-Object -ExpandProperty ProcessId" | tr -d '\r')
echo "pid $pid"
mods=$(tasklist //m //fi "PID eq $pid" //fo list 2>/dev/null | tr ',' '\n' | tr -d ' ' )
for m in d3d12.dll d3d12core.dll dxgi.dll vulkan-1.dll opengl32.dll nvoglv64.dll; do
  if echo "$mods" | grep -qix "$m\|Modules:$m"; then echo "  loaded: $m"; else echo "  not loaded: $m"; fi
done
wv() { powershell -NoProfile -Command "@(Get-CimInstance Win32_Process -Filter \"Name='msedgewebview2.exe'\" | Where-Object { \$_.CommandLine -like '*win-data-$name*' }).Count" | tr -d '\r'; }
most=0; while kill -0 $hp 2>/dev/null; do n=$(wv); [ "${n:-0}" -gt "$most" ] && most=$n; sleep 1; done
echo "  msedgewebview2 of this run, most at once while it ran: $most"
wait $hp
echo "helper exit $?"
sleep 2
echo "  msedgewebview2 of this run after the end: $(wv)"
cat $out.helper | tail -5
