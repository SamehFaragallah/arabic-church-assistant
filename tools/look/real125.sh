#!/bin/bash
# the real program in a 1920-pixel wide window at 1.25 (its console on this PC's second screen, on the hidden desktop): every tab and menu
cd "$(dirname "$0")/../.." || exit 2
L=$1; C=http://127.0.0.1:5365; A=http://127.0.0.1:5364
c() { curl -s "$C/click?w=console&x=$1&y=$2" >/dev/null; sleep "${3:-1}"; }
s() { curl -s "$C/move?w=console&x=700&y=850" >/dev/null; sleep 0.3; curl -s "$C/snap?w=console&name=r-$L-$1&scale=1" >/dev/null; }
curl -s -X POST -H "Content-Type: application/json" -d "{\"uiLang\":\"$L\"}" "$A/api/settings" >/dev/null; sleep 1
curl -s "$C/key?w=console&k=esc" >/dev/null; sleep 0.5
c 42 105; s live
if [ "$L" = en ]; then c 542 29; s menu-input; c 542 29 0.5; c 710 29; s menu-auto; c 710 29 0.5; c 1762 29 1.4; s menu-display; c 1762 29 0.5
else c 505 29; s menu-input; c 505 29 0.5; c 670 29; s menu-auto; c 670 29 0.5; c 1780 29 1.4; s menu-display; c 1780 29 0.5; fi
c 42 178; s bible; c 42 250 1.5; s lyrics; c 42 323 1.5; s videos; c 42 395 2; s images; c 42 468; s plan; c 42 540 1.5; s history
# YouTube's refusal, as the display reports it
c 42 105
python -c "import json;print(json.dumps({'action':'play','id':'qaLongTitle1','title':'ترنيمة'},ensure_ascii=False))" > target/look/robot-data/v.json
curl -s -X POST -H "Content-Type: application/json" --data-binary @target/look/robot-data/v.json "$A/api/video" >/dev/null; sleep 1.5
curl -s -X POST -H "Content-Type: application/json" -d '{"id":"qaLongTitle1","state":"error","signIn":true,"message":"YouTube asks this computer to sign in before it plays videos."}' "$A/api/video/status" ; sleep 1; s signin
sleep 8; s signin-later
curl -s -X POST -H "Content-Type: application/json" -d '{"action":"stop"}' "$A/api/video" >/dev/null; sleep 1; s signin-stopped
