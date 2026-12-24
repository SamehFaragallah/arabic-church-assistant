#!/bin/bash
# The real program's windows at one Windows scaling, on a hidden desktop (22 Dec 2026: "make sure this sizes well and
# works on all scaling options"): tools/scalings.sh <scaling, 2 for 200 %> <port> [card|processor] [en|ar]
# The console is on this PC's second screen (1920 x 1080 points: a 1080p laptop at that scaling), the display on the main
# one. It opens Settings and YouTube's sign-in too, and says of each window whether it lies inside its screen. Pictures:
# <build>/scale-<scaling>-<way>-<language>/shots. BUILD=<folder>: another build folder. WELCOME=1: the first start, the
# welcome's first two pages, instead.
cd "$(dirname "$0")/.." || exit 2
k=$1; P=$2; by=${3:-card}; L=${4:-en}; Q=$((P+1)); B="${BUILD:-target/rel}"; BW="${B//\//\\}"; A=http://127.0.0.1:$P; C=http://127.0.0.1:$Q
N="scale-$k-$by-$L"; D="$B/$N"; mkdir -p "$D/shots" "$D/data"
sed -E '/"(uiLang|consoleDisplayId)"/d' tools/wincheck/settings.json | sed "0,/{/s//{\"uiLang\": \"$L\", \"consoleDisplayId\": \"2840008377\",/" > "$D/data/settings.json"
[ -n "$WELCOME" ] && sed -i 's/"welcomeSeen": *true/"welcomeSeen": false/' "$D/data/settings.json"
export ACA_TEST_SCALE=$k; [ "$by" = processor ] && export ICED_BACKEND=tiny-skia
"$B/fast/examples/hidden.exe" --seconds 100 --out "$D/hidden.txt" -- "$BW\\fast\\qa.exe" --ctl $Q --shots "$BW\\$N\\shots" --out "$BW\\$N\\app.txt" -- "$BW\\fast\\arabic-church-assistant.exe" --root . --data "$BW\\$N\\data" --port $P --host 127.0.0.1 --offline --speech off > "$D/helper.txt" 2>&1 &
h=$!
post() { curl -s -o /dev/null -X POST -H "content-type: application/json" -H "x-aca-app: 1" -d "$2" "$A$1"; }
for i in $(seq 1 80); do curl -s -m 1 "$C/windows" 2>/dev/null | grep -q Display && break; sleep 0.5; done; sleep 4
if [ -n "$WELCOME" ]; then
  curl -s "$C/snap?w=console&name=5-welcome&scale=1" >/dev/null; curl -s "$C/key?w=console&k=enter" >/dev/null; sleep 1.5; curl -s "$C/snap?w=console&name=6-welcome-2&scale=1" >/dev/null
  post /api/app/quit '{}'; wait $h; tail -n 2 "$D/helper.txt" | head -1; exit
fi
post /api/show '{"ref":{"book":43,"chapter":3,"verse":16},"why":"search"}'
# the settings button: at the right end of the top bar (its middle is 30 px from the edge, 24 px down, drawn at the zoom)
at() { curl -s "$C/windows" | python -c "
import sys,json; k=float('$k')
for w in json.load(sys.stdin)['windows']:
    if w['title']=='Arabic Church Assistant' and w['client'][0]:
        cw,ch=w['client']; z=max(.6,min(1,cw/k/1180,ch/k/600)); print(round((cw/k/z-$1)*k*z,1), round($2*k*z,1))"; }
snap() { curl -s "$C/snap?w=$1&name=$2&scale=${3:-1}" >/dev/null; }
sleep 1; snap console 1-console; snap display 2-display 0.5
read -r x y <<< "$(at 28 23)"; curl -s "$C/click?w=console&x=$x&y=$y" >/dev/null; sleep 3.5; snap settings 3-settings
post /api/video '{"action":"play","id":"abcdefghijk","title":"Test"}'; sleep 1
post /api/video/status '{"id":"abcdefghijk","state":"error","signIn":true,"message":"YouTube asks this computer to sign in before it plays videos."}'; sleep 1; snap console 4-banner
curl -s "$C/windows" | K=$k N=$N python -c "
import sys,json,os
S={'main':(0,0,3840,2088),'second':(3840,535,1920,1032)}
for w in json.load(sys.stdin)['windows']:
    if not w['title']: continue
    x,y,cw,ch=w['rect']; m=x+cw/2; s=S['second' if m>=3840 else 'main']; b=8
    full=(cw,ch) in ((3840,2160),(1920,1080),(3840,2161),(1920,1081))
    inside=x>=s[0]-b and y>=s[1]-b and x+cw<=s[0]+s[2]+b and y+ch<=s[1]+s[3]+b
    print(os.environ['N'], '|', w['title'].replace('Arabic Church Assistant','ACA'), w['rect'], 'inside', w['client'], 'full screen' if full else ('in its screen' if inside else 'OUT OF ITS SCREEN'))"
post /api/app/quit '{}'; wait $h; tail -n 2 "$D/helper.txt" | head -1
