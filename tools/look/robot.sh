#!/bin/bash
# the whole program on a hidden desktop under the robot, to drive by hand: bash tools/look/robot.sh start [en|ar] | stop
cd "$(dirname "$0")/../.." || exit 2
R="$(pwd -W)"; RW="${R//\//\\}"; APP=5364; CTL=5365; D=target/look/robot-data
case "$1" in
start)
  mkdir -p $D target/look/robot
  [ -f $D/settings.json ] || echo "{\"settingsVersion\":5,\"recordService\":false,\"sendReports\":false,\"autoUpdate\":false,\"remoteTunnel\":false,\"displayAutoOpen\":true,\"nanoAsked\":true,\"welcomeSeen\":true,\"uiLang\":\"${2:-en}\",\"englishVersion\":\"kjv\",\"showEnglish\":true}" > $D/settings.json
  target/look/fast/examples/hidden.exe --seconds 1800 --out "$RW\\target\\look\\robot-data\\hidden.out" -- "$RW\\target\\look\\fast\\qa.exe" --ctl $CTL --shots "$RW\\target\\look\\robot" --out "$RW\\target\\look\\robot-data\\app.out" -- "$RW\\target\\look\\fast\\arabic-church-assistant.exe" --root "$RW" --data "$RW\\target\\look\\robot-data" --port $APP --host 127.0.0.1 --offline --speech off > target/look/robot.log 2>&1 &
  for i in $(seq 1 60); do curl -s "http://127.0.0.1:$CTL/windows" 2>/dev/null | grep -q Display && break; sleep 1; done; sleep 2; curl -s "http://127.0.0.1:$CTL/windows";;
stop) curl -s -X POST -H "x-aca-app: 1" "http://127.0.0.1:$APP/api/app/quit" >/dev/null; sleep 1; curl -s "http://127.0.0.1:$CTL/quit" >/dev/null; sleep 2; tail -2 target/look/robot.log;;
esac
