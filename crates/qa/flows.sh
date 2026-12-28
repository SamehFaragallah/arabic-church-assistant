#!/bin/bash
# The acceptance flows (21 Dec 2026), run again with:
#   export PATH="$PATH:/c/Users/sameh/.cargo/bin"; tools/low.sh cargo build --profile fast -p aca-qa -p aca-app --target-dir target/rel
#   tools/low.sh cargo build --profile fast -p aca-shell --example hidden --target-dir target/rel
#   bash crates/qa/flows.sh            (add --speech for flow 10: the speech model on the graphics card, about 2 minutes)
#   APP_EXE='target\rel\ship\arabic-church-assistant.exe' bash crates/qa/flows.sh   (another build of the program)
#   BUILD=target/rel bash crates/qa/flows.sh   (another build folder; since 22 Dec 2026 there is one, target/rel)
# from the workspace folder in Git Bash. It starts <build>\fast\arabic-church-assistant.exe on a hidden desktop
# (<build>\fast\examples\hidden.exe) under the robot (<build>\fast\qa.exe), with its own data folder
# <build>\qa-flow-data (made afresh) and ports 5386 (app) / 5387 (robot), drives the flows of docs/GAPS.md,
# checks each over HTTP, keeps the pictures in crates/qa/shots/flows, and quits. Coordinates are the console's own
# (maximized, 2560 x 1369 at 150 % on this PC's main screen); another screen size needs them measured again.
cd "$(dirname "$0")/../.." || exit 2
export PYTHONIOENCODING=utf-8
R="$(pwd -W 2>/dev/null || pwd)"; RW="${R//\//\\}"
B="${BUILD:-target/rel}"; BW="${B//\//\\}"
# (two runs at once: another APP, CTL, DATA and SHOTS for the second; SNAP=1: the pictures at their full size, to compare
# the two ways of drawing with tools/twoways.py --folders)
APP=${APP:-5386}; CTL=${CTL:-5387}; DATA=${DATA:-$B/qa-flow-data}; SHOTS=${SHOTS:-crates/qa/shots/flows}
if curl -s -m 1 "http://127.0.0.1:$CTL/windows" >/dev/null || curl -s -m 1 "http://127.0.0.1:$APP/api/state" >/dev/null; then echo "ports $APP / $CTL are in use: another run is going"; exit 3; fi
SPEECH=off; [ "$1" = "--speech" ] && SPEECH=on
rm -rf "$DATA"; mkdir -p "$DATA" "$SHOTS"
q=""
echo "{\"settingsVersion\":5,\"recordService\":false,\"sendReports\":false,\"autoUpdate\":false,\"remoteTunnel\":false,\"displayAutoOpen\":true,\"nanoAsked\":true,\"welcomeSeen\":true,\"uiLang\":\"en\",\"englishVersion\":\"kjv\",\"showEnglish\":true,\"remotePin\":\"1234\"$q}" > "$DATA/settings.json"
# (--speech: the real model with no sound devices, `--speech silent`: never the microphone; flow 10 reads a file)
extra="--speech off"; [ $SPEECH = on ] && extra="--speech silent"
"$B/fast/examples/hidden.exe" --seconds 900 --out "$RW\\$DATA\\hidden.out" -- "$RW\\$BW\\fast\\qa.exe" --ctl $CTL \
  --shots "$RW\\${SHOTS//\//\\}" --out "$RW\\$DATA\\app.out" -- "$RW\\${APP_EXE:-$BW\\fast\\arabic-church-assistant.exe}" \
  --root "$RW" --data "$RW\\${DATA//\//\\}" --port $APP --host 127.0.0.1 --offline $extra &
HID=$!
C=http://127.0.0.1:$CTL; A=http://127.0.0.1:$APP
enc() { python -c "import urllib.parse,sys;print(urllib.parse.quote(sys.argv[1]))" "$1"; }
# a robot command, then a pause (SLOW=3: three times as long, for a program drawn on the processor: ICED_BACKEND=tiny-skia)
r() { curl -s "$C/$1" >/dev/null; sleep "$(awk "BEGIN{print ${2:-0.6} * ${SLOW:-1}}")"; }
click() { r "click?w=${3:-console}&x=$1&y=$2${4:+&mods=$4}" "${5:-0.9}"; }
typ() { r "type?w=console&t=$(enc "$1")" 0.3; }
key() { r "key?w=console&k=$(enc "$1")${2:+&mods=$2}" 1.0; }
snap() { r "snap?w=$1&name=$2&scale=${SNAP:-${3:-0.4}}" 0.1; }
state() { curl -s "$A/api/state" | python -c "import sys,json
j=json.load(sys.stdin); s=j.get('song') or {}
print(j.get('type'), j.get('labelEn') or s.get('title','') and '%s %s/%s'%(s.get('title'),s.get('slide',0)+1,s.get('total')) or (j.get('image') or {}).get('name') or j.get('title') or '', 'by=%s'%j.get('by'))" 2>/dev/null; }
PASS=0; FAIL=0; LOG="$SHOTS/result.txt"; : > "$LOG"
check() { local got; got=$(state); if [[ "$got" == $2 ]]; then PASS=$((PASS+1)); echo "pass  $1: $got" | tee -a "$LOG"; else FAIL=$((FAIL+1)); echo "FAIL  $1: got '$got', wanted '$2'" | tee -a "$LOG"; fi; }
blank() { curl -s "$C/snap?w=$1&name=$2&crop=$3&scale=0.5" | python -c "import sys,json; print(json.load(sys.stdin)['blank'])"; }
rgb() { curl -s "$C/pixel?w=$1&x=$2&y=$3" | python -c "import sys,json; print(sum(json.load(sys.stdin)['rgb']))"; }
ok() { if eval "$2"; then PASS=$((PASS+1)); echo "pass  $1" | tee -a "$LOG"; else FAIL=$((FAIL+1)); echo "FAIL  $1" | tee -a "$LOG"; fi; }
for i in $(seq 1 60); do curl -s "$C/windows" 2>/dev/null | grep -q Display && break; sleep 1; done
# (with the model on: the flows begin once it is loaded, so the clicks are not slowed by its loading)
if [ $SPEECH = on ]; then for i in $(seq 1 90); do curl -s "$A/api/speech" | grep -q '"state":"ready"' && break; sleep 2; done; fi
sleep 3; snap console 00-console; snap display 00-display 0.5

# 1. the verse box; Next / Prev / keys / Back / Clear
click 1633 128; typ "John 3:16"; key enter; check "1 John 3:16 typed" "show John 3:16 by=search"; snap display 01-john316 0.5
click 2305 343; check "1 Next" "show John 3:17 by=arrows"; click 2213 343; check "1 Prev" "show John 3:16 by=arrows"
click 500 1000; key right; check "1 key →" "show John 3:17 by=arrows"; key left; check "1 key ←" "show John 3:16 by=arrows"
click 2398 343; check "1 Back" "show John 3:17 by=arrows"; click 2490 343; check "1 Clear" "clear * by=operator"
key backspace; check "1 Backspace" "show John 3:17 by=arrows"; key esc; check "1 Esc" "clear * by=operator"
click 1633 128; typ "رومية ٨: ٢٨"; key enter; check "1 Arabic reference" "show Romans 8:28 by=search"; snap display 01-romans828 0.5

# 2. the Bible tab
click 33 142 "" "" 1.5; click 409 323 "" "" 1.5; click 1269 225 "" "" 1.5; click 2000 252 "" "" 1.2; check "2 Psalm 23:1 from the Bible tab" "show Psalms 23:1 by=picker"
click 33 142; click 140 127 "" "" 0.8                                  # (the crumb: back to the books)
click 537 478 "" "" 1.5; click 221 225 "" "" 1.5; click 1913 998 "" "" 1.2; click 1913 1098 console shift 1.2; check "2 Shift+click: John 3:16-18" "show John 3:16-18 by=picker"; snap display 02-passage 0.5

# 3. a song by name and by words
click 33 200 "" "" 1; ok "3 Lyrics: the hint with no song chosen (gap 14)" "[ \"\$(blank console 03-hint 920,130,1200,300)\" = False ]"
click 500 132; typ "زي العشار"; sleep 1; click 767 197; click 2065 87 "" "" 1; check "3 song from the start" "lyrics زي العشار 1/7 by=operator"
click 2443 343; check "3 Next slide" "lyrics زي العشار 2/7 by=arrows"; click 2260 343; check "3 Previous slide" "lyrics زي العشار 1/7 by=arrows"
key right; check "3 key →" "lyrics زي العشار 2/7 by=arrows"; snap display 03-slide2 0.5
click 500 132; key a ctrl; typ "وصرخ بايمان وبصوته ينادي"; sleep 1.2; snap console 03-bywords; click 767 197 "" "" 0.8; click 2065 87 "" "" 1; check "3 found by words" "lyrics زي العشار 1/7 by=operator"
click 33 1000; key esc

# 4. a typed sentence quoting a verse; then with Clear quotes on
Q() { python -c "import json,re,sys;b=json.load(open('data/ar_vandyke.json',encoding='utf-8'));print(re.sub('[\u064B-\u065F\u0670\u0640]','',b[$1-1]['chapters'][$2-1][$3-1]).replace('\u0671','\u0627'))"; }
click 33 83; click 575 1332; typ "$(Q 19 23 1)"; key enter; check "4 quote, Clear quotes off: a card only" "clear * by=operator"
click 563 23; click 662 189; key esc; ok "4 Clear quotes on (settings)" "curl -s $A/api/settings | grep -q '\"autoShowQuotes\":true'"
# (a verse not shown before: John 3 was read in flow 2, and a quote of the chapter being read stays a card, as before)
click 575 1332; typ "$(Q 50 4 13)"; key enter; sleep 1; check "4 quote with Clear quotes on" "show Philippians 4:13 by=auto-quote"; snap console 04-cards

# 5. message, Hold, top search
click 2267 656; click 2350 698; typ "Announcements"; click 2350 755; typ "Prayer for the sick"; key enter; typ "صلاة لأجل المرضى"; click 2226 819 "" "" 1
check "5 message" "message Announcements by=operator"; snap display 05-message 0.5
click 708 23 "" "" 1; snap console 05-hold-on 0.3; click 575 1340; typ "افتحوا معايا انجيل يوحنا الاصحاح الحادي عشر والعدد خمسة وعشرين"; key enter
check "5 Hold on: a reference said stays a card" "message * by=operator"; click 33 1000; key h; click 575 1332; typ "نقرا من رسالة رومية الاصحاح الثاني عشر العدد الاول"; key enter; sleep 1
check "5 Hold off (H): a reference said goes up" "show Romans 12:1 by=auto-reference"
click 1550 23; typ "John 11:25"; sleep 1; key enter; check "5 top search: reference" "show John 11:25 by=search"
key k ctrl; key a ctrl; typ "زي العشار"; sleep 1.5; snap console 05-topsearch; key enter; check "5 Ctrl+K, a song" "lyrics زي العشار 1/7 by=search"; key esc

# 6. plan and history
click 33 494; click 613 173; typ "يوحنا ٣: ١٦"; key enter; typ "Romans 8:28-30"; click 138 241 "" "" 1
ok "6 plan has 2 verses" "curl -s $A/api/plan | grep -q 'Romans 8:28-30'"
click 233 241 "" "" 1; check "6 Next in plan (1)" "show John 3:16 by=plan"; click 33 1000; key n; check "6 N (2)" "show Romans 8:28-30 by=plan"
python -c "import json;print(json.dumps({'action':'play','id':'qaLongTitle1','title':'ترنيمة طويلة الاسم جداً للتجربة | طبقة 2 | توزيع وكلمات ولحن من قائمة طويلة'},ensure_ascii=False))" > "$DATA/video.json"
curl -s -X POST -H "Content-Type: application/json" --data-binary "@$DATA/video.json" "$A/api/video" >/dev/null; sleep 1.5
ok "6 a video's preview shows its title, not black (gap 2)" "[ \"\$(blank console 06-video-preview 2180,120,340,180)\" = False ]"; snap console 06-video-onscreen
# (offline, the display's player says "YouTube could not be reached" in a banner over the console while the video is up:
# stopped, the banner goes and the layout is as measured again)
curl -s -X POST -H "Content-Type: application/json" -d '{"action":"stop"}' "$A/api/video" >/dev/null; sleep 2
check "6 the video stopped" "clear * by=*"
click 33 552 "" "" 1.5; snap console 06-history; click 227 281 "" "" 1; check "6 a History row (the second: the newest is the video) back on the screen" "show * by=history"

# 7. a picture (added through the server's call, as the console's Upload sends it), shown, zoomed
python -c "
import zlib,struct
w,h=640,360;rows=b''.join(b'\0'+b''.join(bytes((200,60,40) if (x//80+y//60)%2 else (30,90,200)) for x in range(w)) for y in range(h))
c=lambda t,d:struct.pack('>I',len(d))+t+d+struct.pack('>I',zlib.crc32(t+d)&0xffffffff)
open('$DATA/qa-picture.png','wb').write(b'\x89PNG\r\n\x1a\n'+c(b'IHDR',struct.pack('>IIBBBBB',w,h,8,2,0,0,0))+c(b'IDAT',zlib.compress(rows))+c(b'IEND',b''))"
curl -s -X POST -H "X-File-Name: qa-picture.png" --data-binary "@$DATA/qa-picture.png" "$A/api/images" >/dev/null
click 33 318 "" "" 2; ok "7 the picture added by the server's call has its picture in the tile (gap 12)" "[ \$(rgb console 340 361) -gt 150 ]"
click 345 361 "" "" 1.2; check "7 picture on the screen" "image qa-picture.png by=operator"; snap display 07-picture 0.4; snap console 07-images
click 33 1000; key +; ok "7 + zooms it" "curl -s $A/api/state | grep -q '\"zoom\":1.25'"; key 0
# one picture of each kind the console and the display decode (iced has no codecs of its own since 21 Dec: the crates'
# `image` does it): each a colour of its own, added as the console's Upload sends it; each tile, then the display, checked
python -c "
from PIL import Image
for e,c in [('png',(220,40,40)),('jpg',(40,200,60)),('gif',(40,80,220)),('webp',(230,210,40)),('bmp',(200,40,200))]:
    Image.new('RGB',(640,360),c).save('$DATA/qa-kind.'+e)"
for e in png jpg gif webp bmp; do curl -s -X POST -H "X-File-Name: qa-kind.$e" --data-binary "@$DATA/qa-kind.$e" "$A/api/images" >/dev/null; done
sleep 3
near() { curl -s "$C/pixel?w=$1&x=$2&y=$3" | python -c "import sys,json; p=json.load(sys.stdin)['rgb']; w=[int(x) for x in sys.argv[1].split(',')]; print('yes' if all(abs(a-b)<=60 for a,b in zip(p,w)) else 'no %s'%p)" "$4"; }
for kc in png:220,40,40 jpg:40,200,60 gif:40,80,220 webp:230,210,40 bmp:200,40,200; do
  e=${kc%%:*}; col=${kc#*:}
  # (its tile: the QR code's first, then the server's list; six tiles a row at this width, 168 px apart, rows 226 apart)
  i=$(curl -s "$A/api/images" | python -c "import sys,json; n=[x['name'] for x in json.load(sys.stdin)['images']]; print(1+n.index('qa-kind.$e') if 'qa-kind.$e' in n else -1)")
  x=$((172 + 168 * (i % 6))); y=$((361 + 226 * (i / 6)))
  got=$(near console $x $y $col); ok "7 the $e picture's tile shows it ($got)" "[ '$got' = yes ]"
  click $x $y "" "" 1.5; got=$(near display 960 540 $col); ok "7 the $e picture on the display ($got)" "[ '$got' = yes ]"
done
snap console 07-kinds; snap display 07-kinds-display 0.3

# 7a. a phone's photograph (24 Dec 2026): it lies as the sensor had it, with the note that it was held upright: red, green over
# blue, white; Rotate; and a part of it moved with the button still held down: the display is there before it is let go
python -c "
from PIL import Image
u=Image.new('RGB',(450,800),(40,60,220)); u.paste((220,40,40),(0,0,225,400)); u.paste((40,200,60),(225,0,450,400)); u.paste((240,240,240),(225,400,450,800))
r=u.rotate(90,expand=True); e=r.getexif(); e[274]=6; r.save('$DATA/qa-phone.jpg',quality=95,exif=e)"
curl -s -X POST -H "X-File-Name: qa-phone.jpg" --data-binary "@$DATA/qa-phone.jpg" "$A/api/pictures/add" >/dev/null; sleep 1.5
four() { echo "$(near display $1 $2 220,40,40)$(near display $3 $4 40,200,60)$(near display $5 $6 40,60,220)$(near display $7 $8 240,240,240)"; }
click 345 361 "" "" 1.5; got=$(four 800 270 1120 270 800 810 1120 810); ok "7a a phone's photograph stands upright on the display ($got)" "[ '$got' = yesyesyesyes ]"; snap console 07a-phone; snap display 07a-phone-display 0.3
click 1870 1328 "" "" 1.2; got=$(four 1440 270 1440 810 480 270 480 810); ok "7a Rotate: a quarter to the right ($got)" "[ '$got' = yesyesyesyes ] && curl -s $A/api/state | grep -q '\"turn\":1'"
for i in 1 2 3 4 5 6 7 8 9 10 11 12; do r "wheel?w=console&x=1631&y=702&d=-1" 0.05; done; sleep 0.8; got=$(near display 480 270 40,60,220)
r "down?w=console&x=1631&y=702" 0.1; for i in 1 2 3 4 5 6; do r "move?w=console&x=$((1631+i*40))&y=$((702+i*24))" 0.03; done; sleep 0.2
got="$got$(near display 480 270 40,200,60)"; ok "7a the display follows before the mouse lets go ($got)" "[ '$got' = yesyes ]"; snap console 07a-moving; r "up?w=console&x=1871&y=846" 0.6
# (a verse that comes up by itself while it is moved stays up: the picture's next frame came over it)
r "down?w=console&x=1871&y=846" 0.1; for i in 1 2 3; do r "move?w=console&x=$((1871-i*20))&y=$((846-i*12))" 0.03; done
curl -s -X POST -H "Content-Type: application/json" -d '{"ref":{"book":43,"chapter":3,"verse":16},"label":"j","labelEn":"John 3:16","verses":[{"n":16,"text":"t"}]}' "$A/api/show" >/dev/null
for i in 4 5 6 7 8 9; do r "move?w=console&x=$((1871-i*20))&y=$((846-i*12))" 0.04; done; r "up?w=console&x=1691&y=738" 0.6
ok "7a a verse that came up while the picture was moved stays" "curl -s $A/api/state | grep -q '\"labelEn\":\"John 3:16\"'"; snap display 07a-verse 0.3

# (25 Dec 2026: what people see on the page that adds pictures, chosen under its code)
click 830 270 "" "" 0.6; click 830 359 "" "" 0.8; for i in 1 2 3 4 5 6 7 8; do grep -q '"picturesSeen": *"all"' $DATA/settings.json && break; sleep 0.5; done # (written a moment later: seconds, on a busy disk)
ok "7a what people see of the pictures: all" "grep -q '\"picturesSeen\": *\"all\"' $DATA/settings.json && [ \$(curl -s $A/api/pictures/list | grep -o '\",1[0-9.]*,' | wc -l) -ge 6 ]"

# 7b. a sound (23 Dec 2026; added as the console's Add files does; nothing is heard: without the speech model's devices the
# mixer runs into nowhere): its tile plays it and stops it, its key plays it, Stop stops all
python -c "
import math,struct,wave
w=wave.open('$DATA/qa-tone.wav','wb'); w.setparams((1,2,48000,0,'NONE',''))
w.writeframes(b''.join(struct.pack('<h',int(9000*math.sin(i*0.0576))) for i in range(48000*12)))"
python -c "import json,sys;print(json.dumps({'paths':[sys.argv[1]]}))" "$RW\\${DATA//\//\\}\\qa-tone.wav" > "$DATA/sound.json"
curl -s -X POST -H "Content-Type: application/json" --data-binary "@$DATA/sound.json" "$A/api/sounds/add" >/dev/null
plays() { curl -s "$A/api/sounds" | python -c "import sys,json; print(len([p for p in json.load(sys.stdin)['playing'] if not p['going']]))"; }
click 33 435 "" "" 1.5; ok "7b the sound added is in the list" "curl -s $A/api/sounds | grep -q '\"name\":\"qa-tone\"'"; snap console 07b-sounds
click 170 214; ok "7b a press on its tile plays it" "[ \$(plays) = 1 ]"; snap console 07b-playing
click 170 214; ok "7b another press stops it" "[ \$(plays) = 0 ]"
key 1; ok "7b its key plays it" "[ \$(plays) = 1 ]"; click 33 83 "" "" 1; ok "7b it goes on under another tab" "[ \$(plays) = 1 ]"
curl -s -X POST -H "Content-Type: application/json" -d '{"over":0}' "$A/api/sounds/stop" >/dev/null
# (28 Dec 2026: its options; "Play from here", then a press half way along its wave of 12 s: heard there; "Stop" beside it)
at() { curl -s "$A/api/sounds" | python -c "import sys,json; p=json.load(sys.stdin)['playing']; print(int(p[0]['at']) if p else -1)"; }
click 33 435 "" "" 1; click 292 205 "" "" 1; click 2085 247; click 1630 170 "" "" 0.6; ok "7b its wave pressed while it plays: heard there" "[ \$(plays) = 1 ] && [ \$(at) -ge 6 ] && [ \$(at) -le 8 ]"; snap console 07b-wave
click 2085 247 "" "" 0.8; ok "7b Stop beside the wave" "[ \$(plays) = 0 ]"; click 317 205  # (the tiles are wider beside the options)

# 7c. a presentation (26 Dec 2026; made here: red, green, a blue slide left out of the show, white): a slide on the screen, the
# arrow, "See all the slides" (the PowerPoint tab), a slide pressed there
python -c "
import zipfile
P='http://schemas.openxmlformats.org/'; R=P+'officeDocument/2006/relationships'; N='xmlns:a=\"%sdrawingml/2006/main\" xmlns:r=\"%s\" xmlns:p=\"%spresentationml/2006/main\"'%(P,R,P)
rels=lambda l:'<Relationships xmlns=\"%spackage/2006/relationships\">'%P+''.join('<Relationship Id=\"r%d\" Type=\"%s/%s\" Target=\"%s\"/>'%(i,R,k,t) for i,k,t in l)+'</Relationships>'
z=zipfile.ZipFile('$DATA/qa deck.pptx','w'); C=['DC2828','28C83C','2850DC','F0F0F0']
z.writestr('_rels/.rels',rels([(1,'officeDocument','ppt/presentation.xml')]))
z.writestr('ppt/presentation.xml','<p:presentation %s><p:sldIdLst>%s</p:sldIdLst><p:sldSz cx=\"12192000\" cy=\"6858000\"/></p:presentation>'%(N,''.join('<p:sldId id=\"%d\" r:id=\"r%d\"/>'%(256+i,i+1) for i in range(4))))
z.writestr('ppt/_rels/presentation.xml.rels',rels([(i+1,'slide','slides/slide%d.xml'%(i+1)) for i in range(4)]))
for i,c in enumerate(C): z.writestr('ppt/slides/slide%d.xml'%(i+1),'<p:sld %s%s><p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val=\"%s\"/></a:solidFill></p:bgPr></p:bg><p:spTree><p:nvGrpSpPr/><p:grpSpPr/></p:spTree></p:cSld></p:sld>'%(N,' show=\"0\"' if i==2 else '',c))
z.close()"
python -c "import json,sys;print(json.dumps({'path':sys.argv[1],'i':0}))" "$RW\\${DATA//\//\\}\\qa deck.pptx" > "$DATA/deck.json"
curl -s -X POST -H "Content-Type: application/json" --data-binary "@$DATA/deck.json" "$A/api/decks/show" >/dev/null; sleep 1.2
got=$(near display 960 540 220,40,40); ok "7c a slide of a presentation on the display ($got)" "[ '$got' = yes ]"
key right; got=$(near display 960 540 40,200,60); ok "7c the arrow: the next slide ($got)" "[ '$got' = yes ]"
click 2352 399 "" "" 2; snap console 07c-powerpoint; key right; got=$(near display 960 540 240,240,240); ok "7c the slide that is left out is passed over ($got)" "[ '$got' = yes ]"
click 1271 322 "" "" 1.2; got=$(near display 960 540 40,200,60); ok "7c a slide pressed in the PowerPoint tab ($got)" "[ '$got' = yes ]"; snap console 07c-pressed
# (28 Dec 2026: the phone as its clicker, as web/remote.html asks: on to the white slide, no further, back, over a message)
phone() { curl -s -X POST -H "Content-Type: application/json" -d "{\"pin\":\"1234\",$1}" "$A/api/remote"; }
K=$(phone '"action":"state"' | python -c "import sys,json; print(json.load(sys.stdin)['screen']['deck']['id'])"); clicker() { phone "\"action\":\"deck-step\",\"id\":\"$K\",\"by\":$1" >/dev/null; sleep 0.8; }
clicker 1; got=$(near display 960 540 240,240,240); ok "7c the phone's clicker: the next slide ($got)" "[ '$got' = yes ]"; clicker 1; got=$(near display 960 540 240,240,240); ok "7c ... stays at the last one ($got)" "[ '$got' = yes ]"
phone '"action":"message","text":"a verse"' >/dev/null; sleep 0.8; clicker -1; got=$(near display 960 540 240,240,240); ok "7c ... Back: the slide that was covered ($got)" "[ '$got' = yes ]"; clicker -1; got=$(near display 960 540 40,200,60); ok "7c ... Back again: the one before it ($got)" "[ '$got' = yes ]"
rm -f "$DATA/qa deck.pptx" # (or it is the newest presentation in this computer's own list)

# 8. Settings: font, background, interface language
click 2527 23 "" "" 2.5; snap settings 08-settings 0.5; click 75 279 settings "" 1.2; click 373 396 settings; for i in 1 2 3; do r "wheel?w=settings&x=500&y=600&d=3" 0.8; done; click 432 697 settings "" 1.5
ok "8 settings.json: Cairo, light" "grep -q '\"font\": *\"cairo\"' $DATA/settings.json && grep -q '\"background\": *\"light\"' $DATA/settings.json"
click 33 83; click 1633 128; typ "John 3:16"; key enter; snap display 08-cairo-light 0.5
click 80 88 settings "" 1.2; click 767 193 settings "" 2; ok "8 settings.json: Arabic" "grep -q '\"uiLang\": *\"ar\"' $DATA/settings.json"; snap console 08-console-arabic
r "close?w=settings" 1

# 9. the console's close button: Cancel, then Quit
r "close?w=console" 1.5; snap console 09-quit-question; click 1405 713 "" "" 1; ok "9 Cancel keeps it" "curl -s $C/windows | grep -q Display"
if [ $SPEECH = on ]; then
  # 10. the speech model reads church_cut.wav, play off
  for i in $(seq 1 60); do curl -s "$A/api/speech" | grep -q '"state":"ready"' && break; sleep 2; done
  python -c "import json,sys;print(json.dumps({'kind':'file','path':sys.argv[1],'play':False}))" "$RW\\crates\\speech\\tests\\data\\church_cut.wav" > "$DATA/file.json"
  curl -s -X POST -H "Content-Type: application/json" --data-binary "@$DATA/file.json" "$A/api/speech/input" >/dev/null
  sleep 95; snap console 10-transcript; snap display 10-display 0.5; sleep 12
  ok "10 the test bar is gone after the recording (gap 17)" "[ \$(rgb console 1000 67) -lt 300 ]"; snap console 10-after
  ok "10 Isaiah 9:6 went up by itself" "curl -s '$A/api/history/day?d=$(date +%F)' | grep -q '\"labelEn\":\"Isaiah 9:6\"'"
fi
r "close?w=console" 1.5; click 1462 713 "" "" 0.3; curl -s "$C/quit" >/dev/null
wait $HID; sleep 2
# (its own processes, by its ports: another run may be going beside it)
LEFT=$(powershell -NoProfile -Command "@(Get-CimInstance Win32_Process | Where-Object { \$_.Name -in @('qa.exe','arabic-church-assistant.exe') -and (\$_.CommandLine -like '*--ctl $CTL *' -or \$_.CommandLine -like '*--port $APP *') }).Count" | tr -d '\r')
ok "9 Quit: nothing of it left" "[ \"$LEFT\" = 0 ]"
echo "passed $PASS, failed $FAIL (pictures and result.txt in $SHOTS)" | tee -a "$LOG"
[ $FAIL = 0 ]
