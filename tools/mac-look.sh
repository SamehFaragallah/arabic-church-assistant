#!/bin/bash
# On a Mac: the app from dist/release's zip started as a person would, with its own scratch data, and looked at: does it
# open, is its server there, does the speech model hear, pictures of the screen (target/mac-look). bash tools/mac-look.sh
set -uo pipefail
cd "$(dirname "$0")/.."
OUT="$PWD/target/mac-look"; rm -rf "$OUT"; mkdir -p "$OUT/data"
ditto -x -k dist/release/Arabic-Church-Assistant-*-Mac-AppleSilicon.zip "$OUT/app"
APP="$OUT/app/Arabic Church Assistant.app"; BIN="$APP/Contents/MacOS/Arabic Church Assistant"
codesign -dv "$APP" 2>&1 | head -4
echo '{"settingsVersion":5,"uiLang":"en","welcomeSeen":true,"sendReports":false,"autoUpdate":false,"recordService":false,"remoteTunnel":false,"showEnglish":true,"displayAutoOpen":true}' > "$OUT/data/settings.json"
"$BIN" --data "$OUT/data" --port 5050 --host 127.0.0.1 --offline --speech silent > "$OUT/said.txt" 2>&1 & P=$!
A=http://127.0.0.1:5050; ok=1
for i in $(seq 1 90); do curl -s -m 1 $A/api/state >/dev/null && break; kill -0 $P 2>/dev/null || break; sleep 1; done
if curl -s -m 2 $A/api/state >/dev/null; then echo "ok   its server answers"; else echo "NOT  its server does not answer"; ok=0; fi
for i in $(seq 1 90); do curl -s -m 1 $A/api/speech | grep -q '"state":"ready"' && break; sleep 1; done
curl -s $A/api/speech | grep -q '"state":"ready"' && echo "ok   the speech model is ready" || { echo "NOT  the speech model is not ready"; ok=0; }
curl -s -o /dev/null -X POST -H 'content-type: application/json' -d '{"ref":{"book":43,"chapter":3,"verse":16},"why":"search"}' $A/api/show; sleep 4
screencapture -x "$OUT/screen-1.png" && echo "a picture of the screen"
curl -s -o /dev/null -X POST -H "x-aca-app: 1" $A/api/app/quit; for i in $(seq 1 15); do kill -0 $P 2>/dev/null || break; sleep 1; done
kill -0 $P 2>/dev/null && { echo "NOT  it did not quit"; ok=0; kill -9 $P; } || echo "ok   it quits"
echo "--- its log"; cat "$OUT"/data/logs/*.log 2>/dev/null | cut -c1-220 | head -60; echo "--- what it said"; head -40 "$OUT/said.txt"
rm -rf "$OUT/app"; [ $ok = 1 ]
