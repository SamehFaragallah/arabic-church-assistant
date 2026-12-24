#!/bin/bash
# A YouTube video in the real program, hidden and muted, online (22 Dec 2026): put up, then what the log and the console
# say, and the banner's "Sign in to YouTube" pressed (only opened: nobody signs in). tools/yt-app.sh [video id]
# Build first: aca-app, aca-qa and aca-shell's example hidden into target/rel. Pictures: target/rel/yt-app<NAME>/shots.
# NAME (several at once), PORT (and the next one), SIGN_IN="x,y" (the button, in the window's own pixels / its scale),
# LAPTOP=1 (the user's old laptop's window: 1920 pixels wide at 125 %, on this PC's second screen), and the program's own
# switches (ICED_BACKEND=tiny-skia: drawn by the processor).
cd "$(dirname "$0")/.." || exit 2
B="${BUILD:-target/rel}"; BW="${B//\//\\}"; id="${1:-Wj-iXbEXs0o}"; P="${PORT:-5346}"; Q=$((P+1)); A=http://127.0.0.1:$P; C=http://127.0.0.1:$Q; N="yt-app$NAME"
D="$B/$N"; mkdir -p "$D/shots" "$D/data"; S='"uiLang": "en"'
if [ -n "$LAPTOP" ]; then S="$S, \"consoleDisplayId\": \"2840008377\""; export ACA_TEST_SCALE=1.25; fi
sed -E '/"(uiLang|consoleDisplayId)"/d' tools/wincheck/settings.json | sed "0,/{/s//{$S,/" > "$D/data/settings.json"
ACA_VIDEO_MUTED=1 "$B/fast/examples/hidden.exe" --seconds 90 --out "$D/hidden.txt" -- "$BW\\fast\\qa.exe" --ctl $Q --shots "$BW\\$N\\shots" --out "$BW\\$N\\app.txt" -- "$BW\\fast\\arabic-church-assistant.exe" --root . --data "$BW\\$N\\data" --port $P --host 127.0.0.1 --speech off > "$D/helper.txt" 2>&1 &
h=$!
for i in $(seq 1 60); do curl -s -m 1 "$A/api/state" >/dev/null && break; sleep 0.5; done
sleep 4
curl -s -o /dev/null -X POST -H "content-type: application/json" -H "x-aca-app: 1" -d "{\"action\":\"play\",\"id\":\"$id\",\"title\":\"Test video\"}" "$A/api/video"
sleep "${WAIT:-9}"
curl -s "$C/snap?w=console&name=1-console&scale=${SCALE:-0.5}" >/dev/null; curl -s "$C/snap?w=display&name=1-display&scale=0.5" >/dev/null
if [ -n "$SIGN_IN" ]; then
  curl -s "$C/click?w=console&x=${SIGN_IN%,*}&y=${SIGN_IN#*,}" >/dev/null; sleep 7
  echo "windows with the sign-in open: $(curl -s "$C/windows" | grep -o '"title":"[^"]\+"' | wc -l)"; curl -s "$C/snap?w=console&name=2-console&scale=${SCALE:-0.5}" >/dev/null
  curl -s -G "$C/snap" --data-urlencode "w=${TITLE:-Sign in to YouTube}" -d name=3-sign-in -d scale=0.6 >/dev/null
  # closed by hand: the video is asked for again
  curl -s -G "$C/close" --data-urlencode "w=${TITLE:-Sign in to YouTube}" >/dev/null; sleep 6
fi
grep -hE "  (video|screen) |YouTube|Graphics" "$D"/data/logs/*.log | tail -12 | cut -c1-200
curl -s -o /dev/null -X POST -H "x-aca-app: 1" "$A/api/app/quit"; wait $h; tail -2 "$D/helper.txt"
