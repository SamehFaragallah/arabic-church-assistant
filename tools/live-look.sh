#!/bin/bash
# The video live in the console's preview, looked at on the REAL second screen (Windows draws that picture itself, and only
# on the desktop that is seen; say so to whoever sits there before running it): tools/live-look.sh <port> <YouTube id>
# About 20 s, without sound, nothing kept but <build>/live-look/*.png. The console and the display share the screen, as on
# a laptop with no projector: the display first in front, then behind the console. TWO=1: the console on the main screen,
# the display full screen on the second, as in church. BACKEND=own: drawn as the program itself chooses (never force
# ICED_BACKEND=wgpu alone: that is Vulkan, and no web view shows over a Vulkan window; the program takes Direct3D 12). ROOT=<folder>: another root,
# e.g. one whose web/display.html is a page of your own with a moving picture (no YouTube then).
cd "$(dirname "$0")/.." || exit 2
con=2840008377; dis=2840008377; box=3840,535,5760,1615; [ -n "$TWO" ] && { con=3084952784; dis=; box=0,0,3840,2088; }
P=$1; V=$2; B="${BUILD:-target/rel}"; D="$B/live-look"; A=http://127.0.0.1:$P; rm -rf "$D/data"; mkdir -p "$D/data"
sed -E '/"(uiLang|consoleDisplayId|displayId|displayAutoOpen)"/d' tools/wincheck/settings.json | sed "0,/{/s//{\"uiLang\": \"en\", \"consoleDisplayId\": \"$con\", \"displayId\": \"$dis\", \"displayAutoOpen\": false,/" > "$D/data/settings.json"
export ACA_VIDEO_MUTED=1 ICED_BACKEND=${BACKEND:-tiny-skia}; [ "$BACKEND" = own ] && unset ICED_BACKEND
run() { "$B/fast/arabic-church-assistant.exe" --root "${ROOT:-.}" --data "$D/data" --port $P --host 127.0.0.1 --speech off; }
run > "$D/app.txt" 2>&1 &
app=$!
post() { curl -s -o /dev/null -X POST -H "content-type: application/json" -H "x-aca-app: 1" -d "$2" "$A$1"; }
look() { python -c "
from PIL import ImageGrab
ImageGrab.grab(bbox=($box), all_screens=True).save('$D/$1.png')
if '$TWO': ImageGrab.grab(bbox=(3840,535,5760,1615), all_screens=True).save('$D/$1-display.png')"; }
for i in $(seq 1 40); do curl -s -m 1 -o /dev/null "$A/api/status" && break; sleep 0.25; done; sleep 3
post /api/app/display '{"action":"open"}'; sleep 2
post /api/video "{\"action\":\"play\",\"id\":\"$V\",\"title\":\"A test video\"}"; sleep 7; look 1-in-front; sleep 1; look 2-a-second-later
[ -z "$TWO" ] && python - <<'PY'
import ctypes
from ctypes import wintypes as w
u=ctypes.windll.user32
def each(h,_):
    b=ctypes.create_unicode_buffer(200); u.GetWindowTextW(h,b,200)
    if u.IsWindowVisible(h) and b.value.startswith('Arabic Church Assistant') and b.value.endswith('Display'):
        u.SetWindowPos(w.HWND(h),w.HWND(1),0,0,0,0,0x13)   # to the back, not moved, not activated
    return True
u.EnumWindows(ctypes.WINFUNCTYPE(ctypes.c_bool,w.HWND,w.LPARAM)(each),0)
PY
sleep 1; look 3-behind; sleep 1.2; look 4-behind-later
post /api/clear '{}'; sleep 1; look 5-cleared
post /api/app/quit '{}'; wait $app; cat "$D"/data/logs/*.log | grep -i "video\|preview\|display" | cut -c1-160
