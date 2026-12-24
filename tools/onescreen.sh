#!/bin/bash
# The program on a computer with one screen (a laptop with no projector: 23 Dec 2026, the user's), on a hidden desktop:
# tools/onescreen.sh <port> [scaling, 1.25] [processor|card] [en|ar]
# The console and the display share this PC's second screen (1920 x 1080 points). The display is opened by hand, made full
# screen in every way there is and brought back; Settings is scrolled to its end and back; Arabic is typed in the search
# box. It says what is as it should be; the pictures are in <build>/one-<scaling>-<way>-<language>/shots: look at them.
# BUILD=<folder>: another build folder. APP=<exe> ROOT=<folder>: another program (an older one, to compare).
cd "$(dirname "$0")/.." || exit 2
P=$1; k=${2:-1.25}; by=${3:-processor}; L=${4:-en}; Q=$((P+1)); B="${BUILD:-target/rel}"; BW="${B//\//\\}"; A=http://127.0.0.1:$P; C=http://127.0.0.1:$Q
N="one-$k-$by-$L${NAME:+-$NAME}"; D="$B/$N"; rm -rf "$D/data"; mkdir -p "$D/shots" "$D/data"
sed -E '/"(uiLang|consoleDisplayId|displayId|displayAutoOpen)"/d' tools/wincheck/settings.json | sed "0,/{/s//{\"uiLang\": \"$L\", \"consoleDisplayId\": \"2840008377\", \"displayId\": \"2840008377\", \"displayAutoOpen\": false,/" > "$D/data/settings.json"
export ACA_TEST_SCALE=$k; [ "$by" = processor ] && export ICED_BACKEND=tiny-skia
E="${APP:-$BW\\fast\\arabic-church-assistant.exe}"
"$B/fast/examples/hidden.exe" --seconds 100 --out "$D/hidden.txt" -- "$BW\\fast\\qa.exe" --ctl $Q --shots "$BW\\$N\\shots" --out "$BW\\$N\\app.txt" -- "$E" --root "${ROOT:-.}" --data "$BW\\$N\\data" --port $P --host 127.0.0.1 --offline --speech off > "$D/helper.txt" 2>&1 &
h=$!
get() { curl -s -m 20 "$C$1"; }
post() { curl -s -o /dev/null -X POST -H "content-type: application/json" -H "x-aca-app: 1" -d "$2" "$A$1"; }
snap() { get "/snap?w=$1&name=$2&scale=${3:-1}" >/dev/null; }
# the display's window: "x y width height full?" (full: its inside is the whole window: no title bar) and its place from the front
disp() { get /windows | python -c "
import sys,json; ws=[w for w in json.load(sys.stdin)['windows'] if w['title']]
for i,w in enumerate(ws):
    if 'Display' in w['title']: print(*w['rect'], 'bare' if w['client']==w['rect'][2:] else 'framed', i)"; }
say() { if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "NOT  $1: $2 (wanted $3)"; fi; }
for i in $(seq 1 80); do get /windows 2>/dev/null | grep -q '"title"' && break; sleep 0.5; done; sleep 4
# the console's px per point of its screen (the robot counts in the second screen's own px: 100 %)
X=1920
post /api/show '{"ref":{"book":43,"chapter":3,"verse":16},"why":"search"}'
post /api/app/display '{"action":"open"}'; sleep 2.5
W=$(disp); say "the display opens in a window with a title bar" "$(echo $W | cut -d' ' -f5)" framed
say "it is seen: in front of the console" "$(echo $W | cut -d' ' -f6)" 0
was=$(echo $W | cut -d' ' -f1-4)
full="3840 535 1920 1081 bare"
f() { disp | cut -d' ' -f1-5; }
get "/maximize?w=display" >/dev/null; sleep 1.2; say "its maximize button: all of the screen, no title bar" "$(f)" "$full"
get "/move?w=display&x=600&y=500" >/dev/null; sleep 0.3; get "/move?w=display&x=640&y=520" >/dev/null; sleep 0.5; snap display 1-full-button 0.6; get "/key?w=display&k=esc" >/dev/null; sleep 1.2
say "Esc: the window where it was" "$(disp | cut -d' ' -f1-5)" "$was framed"
get "/key?w=display&k=f11" >/dev/null; sleep 1.2; say "F11: full screen" "$(f)" "$full"; get "/key?w=display&k=f11" >/dev/null; sleep 1.2; say "F11 again: the window" "$(f)" "$was framed"
get "/dbl?w=display&x=300&y=300" >/dev/null; sleep 1.2; say "a double-click: full screen" "$(f)" "$full"; get "/dbl?w=display&x=300&y=300" >/dev/null; sleep 1.2; say "and back" "$(f)" "$was framed"
get "/show?w=display&how=max" >/dev/null; sleep 1.6; say "maximized by Windows (dragged to the top): full screen" "$(f)" "$full"; get "/key?w=display&k=esc" >/dev/null; sleep 1.2; say "Esc: the window where it was" "$(f)" "$was framed"
# its own button, at the lower right of its inside
read -r cw ch <<< "$(get /windows | python -c "
import sys,json
for w in json.load(sys.stdin)['windows']:
    if 'Display' in w['title']: print(*w['client'])")"
bx=$(python -c "print($cw-20*$k-55*$k)"); by_=$(python -c "print($ch-20*$k-20*$k)")
get "/move?w=display&x=$bx&y=$((ch/2))" >/dev/null; sleep 0.4; get "/move?w=display&x=$bx&y=$by_" >/dev/null; sleep 0.4; snap display 2-window-button
get "/click?w=display&x=$bx&y=$by_" >/dev/null; sleep 1.2; say "its own button: full screen" "$(f)" "$full"; get "/key?w=display&k=esc" >/dev/null; sleep 1
post /api/app/display '{"action":"close"}'; sleep 0.8
# the search box, in Arabic
get "/focus?w=console" >/dev/null; sleep 0.3; get "/key?w=console&k=/" >/dev/null; sleep 0.5; get "/type?w=console&t=$(python -c "import urllib.parse;print(urllib.parse.quote('اقو'))")" >/dev/null; sleep 0.7; snap console 3-search; get "/key?w=console&k=esc" >/dev/null
# Settings: to its end and back
read -r x y <<< "$(get /windows | python -c "
import sys,json; k=float('$k')
for w in json.load(sys.stdin)['windows']:
    if w['title']=='Arabic Church Assistant' and w['client'][0]:
        cw,ch=w['client']; z=max(.6,min(1,cw/k/1180,ch/k/600)); print(round((cw/k/z-28)*k*z,1), round(23*k*z,1))")"
get "/click?w=console&x=$x&y=$y" >/dev/null; sleep 3.5; snap settings 4-settings
read -r sw sh <<< "$(get /windows | python -c "
import sys,json
for w in json.load(sys.stdin)['windows']:
    if 'Settings' in w['title']: print(*w['client'])")"
for i in $(seq 1 60); do get "/wheel?w=settings&x=$((sw*45/100))&y=$((sh*60/100))&d=1" >/dev/null; [ $((i%10)) = 0 ] && { sleep 0.25; snap settings "5-down-$i"; }; done
for i in $(seq 1 70); do get "/wheel?w=settings&x=$((sw*45/100))&y=$((sh*60/100))&d=-1" >/dev/null; done; sleep 3; snap settings 6-back
python - "$D/shots/4-settings.png" "$D/shots/6-back.png" <<'PY'
import sys, numpy as np
from PIL import Image
a,b=(np.asarray(Image.open(p).convert('RGB')).astype(int) for p in sys.argv[1:3])
d=np.abs(a-b).max(2)>24
ys,xs=np.where(d)
print('ok   Settings after scrolling is as it was before' if len(ys)<40 else f'NOT  {len(ys)} points of Settings differ after scrolling, within {xs.min()},{ys.min()}..{xs.max()},{ys.max()}')
PY
post /api/app/quit '{}'; wait $h; grep -h "display\|Display\|panick" "$D"/data/logs/*.log 2>/dev/null | cut -c1-150 | tail -n 16
