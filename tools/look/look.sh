#!/bin/bash
# starts the drawing program on the server: bash tools/look/look.sh start [server port] [ctl] [extra…] | stop [ctl]
cd "$(dirname "$0")/../.." || exit 2
case "$1" in
start) P=${2:-5362}; C=${3:-5361}; shift 3 2>/dev/null
  (target/rel/fast/examples/look.exe --server http://127.0.0.1:$P --ctl $C --shots target/look/pics --images target/look/data2/images "$@" > target/look/look.log 2>&1 &)
  for i in $(seq 1 40); do curl -s "http://127.0.0.1:$C/wait?ms=100" >/dev/null && { echo ready; exit 0; }; sleep 0.25; done; echo "not ready"; tail -5 target/look/look.log; exit 1;;
stop) curl -s "http://127.0.0.1:${2:-5361}/quit"; echo;;
esac
