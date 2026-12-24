#!/bin/bash
# starts (or quits) this worker's own copy of the program with no windows: bash tools/look/server.sh start|stop [data] [port]
cd "$(dirname "$0")/../.." || exit 2
P=${3:-5360}; D=${2:-data}
R="$(pwd -W)"; RW="${R//\//\\}"
case "$1" in
start) (target/look/fast/server-of-look.exe --headless --root "$RW" --data "target\\look\\$D" --port $P --host 127.0.0.1 --offline --speech off > "target/look/$D-server.log" 2>&1 &) ;
  for i in $(seq 1 40); do curl -s -o /dev/null "http://127.0.0.1:$P/api/settings" && { echo up; exit 0; }; sleep 0.5; done; echo "not up"; exit 1;;
stop) curl -s -X POST -H "x-aca-app: 1" "http://127.0.0.1:$P/api/app/quit"; echo;;
esac
