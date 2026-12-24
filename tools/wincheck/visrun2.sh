#!/bin/bash
# tools/wincheck/visrun2.sh <name> <port> "<steps>" [VAR=value ...] : a run on the REAL screens, step by step (the
# coordinator's tool: workers never use it; say so to the user first; a picture only when the display covers its screen).
# The program: EXE=... (default target/rel/fast/arabic-church-assistant.exe); its data: target/vis/<name>.
# steps: verse video dd (double-click display) cd (click display) cc (click the console's title bar) ch (click our helper window) strip wait
name=$1; port=$2; steps=$3; shift 3
R="/c/Users/sameh/Downloads/Arabic Church Assistant - Rust"
S="$R/tools/wincheck"
cd "$R" || exit 1
d="target/vis/$name"; mkdir -p "$d"
[ -f "$d/settings.json" ] || cp tools/wincheck/settings.json "$d/settings.json"
H='x-aca-app: 1'; U="http://127.0.0.1:$port"
ps() { powershell -NoProfile -ExecutionPolicy Bypass -File "$@" | tr -d '\r'; }
echo "start $(date +%H:%M:%S) $*"
env ACA_VIDEO_MUTED=1 "$@" "${EXE:-target/rel/fast/arabic-church-assistant.exe}" --root "${ROOT:-C:\\Users\\sameh\\Downloads\\Arabic Church Assistant - Rust}" --data "target\\vis\\$name" --port $port --host 127.0.0.1 --speech off > "$d/out.txt" 2>&1 &
bp=$!
for i in $(seq 1 40); do curl -s -m 1 -H "$H" $U/api/state >/dev/null 2>&1 && break; sleep 0.5; done
wp=$(cat /proc/$bp/winpid 2>/dev/null)
sleep 4
pin=$(curl -s -H "$H" $U/api/remote/pin | sed -E 's/.*"pin":"?([0-9]+)"?.*/\1/')
st() { ps "$S/winrect.ps1" -X 4800 -Y 1075 -OurPid $wp; }
con() { ps "$S/ourwins.ps1" -OurPid $wp | awk '$1 < 3840 && $3*$4 > a { a = $3*$4; x = int($1 + 420); y = $2 + 26 } END { print x, y }'; }
hel() { ps "$S/ourwins.ps1" -OurPid $hp | awk 'NR == 1 { print int($1 + $3/2), int($2 + $4/2) }'; }
for s in $steps; do
  case $s in
    verse) curl -s -o /dev/null -X POST -H "content-type: application/json" -H "$H" -d "{\"pin\":\"$pin\",\"action\":\"show-ref\",\"book\":43,\"chapter\":3,\"verse\":16}" $U/api/remote; sleep 2; echo "verse: $(st)";;
    video) curl -s -o /dev/null -X POST -H "content-type: application/json" -H "$H" -d '{"action":"play","id":"M7lc1UVf-VE","title":"Test video"}' $U/api/video; sleep 7; echo "video: $(st)";;
    dd) r=$(ps "$S/dclick.ps1" -X 4800 -Y 1075 -OurPid $wp | cut -c1-11); sleep 1.5; echo "double-click display ($r): $(st)";;
    cd) r=$(ps "$S/dclick.ps1" -X 4800 -Y 1075 -OurPid $wp -Clicks 1 | cut -c1-11); sleep 1.5; echo "click display ($r): $(st)";;
    cc) set -- $(con); r=$(ps "$S/dclick.ps1" -X $1 -Y $2 -OurPid $wp -Clicks 1); who=$(echo "$r" | sed -nE 's/.*belongs to process ([0-9]+),.*/\1/p'); [ -n "$who" ] && r="NOT CLICKED: $(powershell -NoProfile -Command "(Get-Process -Id $who).ProcessName" | tr -d '\r') is there"; sleep 1.5; echo "click console title at $1,$2 ($(echo "$r" | cut -c1-44)): $(st)";;
    ch) set -- $(hel); r=$(ps "$S/dclick.ps1" -X $1 -Y $2 -OurPid $hp -Clicks 1 | cut -c1-11); sleep 1.5; echo "click helper at $1,$2 ($r): $(st)";;
    hs) powershell -NoProfile -ExecutionPolicy Bypass -File "$S/helperwin.ps1" & hb=$!; sleep 3; hp=$(cat /proc/$hb/winpid 2>/dev/null); echo "helper window opened: $(st)";;
    wait) sleep 3;;
    ev) powershell -NoProfile -Command "\$e = Get-WinEvent -FilterHashtable @{LogName='System'; ProviderName='Microsoft-Windows-Kernel-Power'; Id=566; StartTime=(Get-Date).AddHours(-1)} -ErrorAction SilentlyContinue | Sort-Object TimeCreated | Select-Object -Last 1; 'last screen event {0:HH:mm:ss} reason {1} type {2}->{3}' -f \$e.TimeCreated, \$e.Properties[1].Value, \$e.Properties[3].Value, \$e.Properties[10].Value" | tr -d '\r';;
    idle) echo "seconds since the last key or mouse input: $(ps "$S/idle.ps1")";;
    strip) case "$(st)" in ours\ at\ 3840,535\ 1920x108*) ps "$S/shot.ps1" -Out "$R/target/vis/$name-s.png" >/dev/null; python -c "
from PIL import Image
im=Image.open(r'target/vis/$name-s.png').convert('L'); w,h=im.size
b=list(im.crop((0,h-20,w,h)).tobytes()); a=list(im.crop((0,h-60,w,h-30)).tobytes())
t=list(im.crop((0,0,w,16)).tobytes()); m=sum(b)/len(b); print('   top strip %d, bottom strip %d (rows above %d): %s' % (sum(t)/len(t), m, sum(a)/len(a), 'TASKBAR OVER THE DISPLAY' if 40 < m < 90 and abs(m - sum(a)/len(a)) > 25 else 'no taskbar'))"; rm -f "$R/target/vis/$name-s.png";; *) echo "   (no picture: the display does not cover the screen)";; esac;;
  esac
done
echo "windows of ours, front to back: $(ps "$S/ourwins.ps1" -OurPid $wp | tr '\n' ';')"
curl -s -o /dev/null -X POST -H "$H" $U/api/app/quit
for i in $(seq 1 30); do kill -0 $bp 2>/dev/null || break; sleep 0.5; done
[ -n "$hp" ] && { kill $hb 2>/dev/null; powershell -NoProfile -Command "Stop-Process -Id $hp -Force -ErrorAction SilentlyContinue"; }
kill -0 $bp 2>/dev/null && echo "STILL RUNNING" || echo "ended $(date +%H:%M:%S)"
L=$(ls "$d"/logs/*.log 2>/dev/null | tail -1); echo "log: screens changed lines $(grep -c 'The screens changed' "$L")"
