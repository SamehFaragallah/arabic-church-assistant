#!/bin/bash
# What drawing the windows costs (22 Dec 2026): the real program on a hidden desktop hears a test recording (silent) for
# half a minute, once drawn by the graphics card and once by the processor, and the processor time each used is compared
# (the listening is the same in both). tools/drawcost.sh [port of the first; two are used]
# Build first: tools/low.sh cargo build --profile fast -p aca-app --target-dir target/rel (and aca-shell's example hidden).
cd "$(dirname "$0")/.." || exit 2
B="${BUILD:-target/rel}"; BW="${B//\//\\}"; P="${1:-5310}"; RW="$(pwd -W)"; RW="${RW//\//\\}"
one() { # <name> <port> [VAR=value ...]
  local n=$1 p=$2; shift 2
  local d="$B/cost-$n"; mkdir -p "$d"
  cp tools/wincheck/settings.json "$d/settings.json"
  env "$@" "$B/fast/examples/hidden.exe" --seconds 100 --out "$d/said.txt" -- "$BW\\fast\\arabic-church-assistant.exe" --data "$BW\\cost-$n" --port $p --host 127.0.0.1 --offline --speech silent > "$d/helper.txt" 2>&1 &
  local h=$!
  for i in $(seq 1 60); do curl -s -m 2 "http://127.0.0.1:$p/api/speech" | grep -q '"state":"ready"' && break; sleep 1; done
  sleep 3
  local pid; pid=$(powershell -NoProfile -Command "(Get-CimInstance Win32_Process -Filter \"Name='arabic-church-assistant.exe'\" | Where-Object { \$_.CommandLine -like '*cost-$n*' } | Select-Object -First 1).ProcessId" | tr -d '\r')
  cpu() { powershell -NoProfile -Command "(Get-Process -Id $pid).TotalProcessorTime.TotalSeconds" | tr -d '\r'; }
  local a b c; a=$(cpu); sleep 10; b=$(cpu)
  python -c "import json,sys;print(json.dumps({'kind':'file','path':sys.argv[1],'play':False}))" "$RW\\crates\\speech\\tests\\data\\church_cut.wav" > "$d/file.json"
  curl -s -X POST -H "Content-Type: application/json" --data-binary "@$d/file.json" "http://127.0.0.1:$p/api/speech/input" >/dev/null
  curl -s -X POST -H "Content-Type: application/json" -d '{"on":true}' "http://127.0.0.1:$p/api/speech/listen" >/dev/null
  sleep 5; local b2; b2=$(cpu); sleep 25; c=$(cpu)
  echo "$n: idle $(python -c "print(f'{($b-$a)/10*100:.1f}')") % of one core; hearing the recording $(python -c "print(f'{($c-$b2)/25*100:.1f}')") % of one core; $(grep -c 'heard' "$d"/logs/*.log) sentences heard; $(grep -h 'Graphics:' "$d"/logs/*.log | tail -1 | cut -c15-110)"
  curl -s -X POST -H "x-aca-app: 1" "http://127.0.0.1:$p/api/app/quit" >/dev/null
  wait $h
}
one card "$P" ACA_TEST_SCALE=1.25/1.5 & one processor "$((P+1))" ICED_BACKEND=tiny-skia ACA_TEST_SCALE=1.25/1.5 & wait
