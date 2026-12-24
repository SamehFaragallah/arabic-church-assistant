#!/bin/bash
# The console and Settings moved between this PC's two screens (150 % and 100 %) while they are open, on a hidden desktop
# (22 Dec 2026): tools/screens-move.sh <port> [card|processor]. Pictures: <build>/move-<way>/shots. BUILD=<folder>.
cd "$(dirname "$0")/.." || exit 2
P=$1; by=${2:-card}; Q=$((P+1)); B="${BUILD:-target/rel}"; BW="${B//\//\\}"; A=http://127.0.0.1:$P; C=http://127.0.0.1:$Q; N="move-$by"; D="$B/$N"; mkdir -p "$D/shots" "$D/data"
sed -E '/"(uiLang|consoleDisplayId)"/d' tools/wincheck/settings.json | sed '0,/{/s//{"uiLang": "en", "consoleDisplayId": "2840008377",/' > "$D/data/settings.json"
[ "$by" = processor ] && export ICED_BACKEND=tiny-skia
"$B/fast/examples/hidden.exe" --seconds 100 --out "$D/hidden.txt" -- "$BW\\fast\\qa.exe" --ctl $Q --shots "$BW\\$N\\shots" --out "$BW\\$N\\app.txt" -- "$BW\\fast\\arabic-church-assistant.exe" --root . --data "$BW\\$N\\data" --port $P --host 127.0.0.1 --offline --speech off --no-display > "$D/helper.txt" 2>&1 &
h=$!
for i in $(seq 1 80); do curl -s -m 1 "$C/windows" 2>/dev/null | grep -q 'Assistant"' && break; sleep 0.5; done; sleep 5
say() { curl -s "$1" | python -c "
import sys,json; w=json.load(sys.stdin).get('window',{}); print('$2 |', w.get('rect'), 'inside', w.get('client'), 'scaling', w.get('scale'))"; }
snap() { sleep 1; curl -s "$C/snap?w=$1&name=$2&scale=${3:-1}" >/dev/null; }
snap console 1-second-max
say "$C/show?w=console&how=normal" "console, a window"; say "$C/place?w=console&x=300&y=200&width=2000&height=1300" "… on the 150 % screen"; snap console 2-main
say "$C/show?w=console&how=max" "… maximized there"; snap console 3-main-max 0.6
say "$C/show?w=console&how=normal" "… a window again"; say "$C/place?w=console&x=3900&y=560&width=1500&height=900" "… back on the 100 % screen"; snap console 4-second
curl -s "$C/click?w=console&x=$(curl -s "$C/windows" | python -c "import sys,json; print([w['client'][0]-28 for w in json.load(sys.stdin)['windows'] if w['title']=='Arabic Church Assistant'][0])")&y=23" >/dev/null; sleep 3
say "$C/place?w=settings&x=400&y=150&width=1900&height=1300" "Settings on the 150 % screen"; snap settings 5-settings-main
say "$C/place?w=settings&x=3950&y=560&width=1270&height=880" "… and on the 100 % screen"; snap settings 6-settings-second
curl -s -o /dev/null -X POST -H "x-aca-app: 1" "$A/api/app/quit"; wait $h; tail -n 2 "$D/helper.txt" | head -1
