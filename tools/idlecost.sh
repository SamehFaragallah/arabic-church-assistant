#!/bin/bash
# The processor time the real program uses while nothing happens (22 Dec 2026), on a hidden desktop, three ways at once:
# no speech engine; the engine ready and silent (its level meter moves ten times a second), drawn by the processor and by
# the card. tools/idlecost.sh [port]. BUILD=<folder>. Seven looks of 5 s each, from about 12 s after the start: the first ones hold work that is done once.
cd "$(dirname "$0")/.." || exit 2
B="${BUILD:-target/rel}"; BW="${B//\//\\}"; P="${1:-5320}"
one() { # <name> <port> <speech> [VAR=value ...]
  local n=$1 p=$2 s=$3; shift 3
  local d="$B/idle-$n"; mkdir -p "$d"; cp tools/wincheck/settings.json "$d/settings.json"
  env "$@" "$B/fast/examples/hidden.exe" --seconds 80 --out "$d/said.txt" -- "$BW\\fast\\arabic-church-assistant.exe" --root . --data "$BW\\idle-$n" --port $p --host 127.0.0.1 --offline --speech $s > "$d/helper.txt" 2>&1 &
  local h=$!
  for i in $(seq 1 60); do curl -s -m 1 "http://127.0.0.1:$p/api/speech" | grep -q '"state":"ready"' && break; sleep 0.5; done; sleep 9
  local pid; pid=$(powershell -NoProfile -Command "(Get-CimInstance Win32_Process -Filter \"Name='arabic-church-assistant.exe'\" | Where-Object { \$_.CommandLine -like '*idle-$n *' } | Select-Object -First 1).ProcessId" | tr -d '\r')
  powershell -NoProfile -Command "\$t=@(); for(\$i=0;\$i -lt 8;\$i++){ \$t += (Get-Process -Id $pid).TotalProcessorTime.TotalSeconds; if(\$i -lt 7){Start-Sleep 5} }; \$d = 1..7 | ForEach-Object { [math]::Round((\$t[\$_]-\$t[\$_-1])/5*100,1) }; '$n: ' + (\$d -join ', ') + ' % of one core'" | tr -d '\r'
  curl -s -X POST -H "x-aca-app: 1" "http://127.0.0.1:$p/api/app/quit" >/dev/null; wait $h
}
one off-processor "$P" off ICED_BACKEND=tiny-skia ACA_TEST_SCALE=1.25/1.5 & one silent-processor "$((P+2))" silent ICED_BACKEND=tiny-skia ACA_TEST_SCALE=1.25/1.5 & one silent-card "$((P+4))" silent ACA_TEST_SCALE=1.25/1.5 & wait
