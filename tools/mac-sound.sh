#!/bin/bash
# On a Mac: the Sounds tab's window with a real YouTube video, pressed by a script: a part of its sound is kept.
#   bash tools/mac-sound.sh "<…/Arabic Church Assistant.app>" [<video id>] [<from> <to>]
# The program runs with data of its own (target/mac-sound); a sign-in to YouTube made in the app on this Mac counts.
set -euo pipefail
cd "$(dirname "$0")/.."
APP="$1"; ID="${2:-jNQXAC9IVRw}"; A="${3:-4}"; B="${4:-12.5}"; P=5073; O="$PWD/target/mac-sound"
rm -rf "$O"; mkdir -p "$O/data" "$O/Check.app/Contents/MacOS"
MACOSX_DEPLOYMENT_TARGET=11.0 cargo build -q --profile fast -p aca-video --example youtube --target aarch64-apple-darwin --target-dir target/mac
cp target/mac/aarch64-apple-darwin/fast/examples/youtube "$O/Check.app/Contents/MacOS/check"
sed -e 's|<string>Arabic Church Assistant</string>|<string>check</string>|' "$APP/Contents/Info.plist" > "$O/Check.app/Contents/Info.plist"
codesign --force --sign - "$O/Check.app" 2>/dev/null
echo '{"settingsVersion":5,"uiLang":"en","welcomeSeen":true,"sendReports":false,"autoUpdate":false,"recordService":false,"remoteTunnel":false,"displayAutoOpen":false,"inputKind":"loopback"}' > "$O/data/settings.json"
cat > "$O/press.js" <<JS
if (window.top === window) addEventListener('DOMContentLoaded', () => {
  const \$ = id => document.getElementById(id), T = performance.now(), log = window.log = [], note = s => log.push(Math.round(performance.now() - T) + ' ms ' + s);
  let last = '';
  setInterval(() => { const s = \$('over').hidden ? '' : \$('overSays').textContent; if (s !== last) { last = s; if (s) note(s); } }, 50);
  const k = setInterval(() => {
    if (\$('keepAll').disabled) return;
    clearInterval(k); note('the video is there: ' + \$('long').textContent + ', ' + \$('name').value);
    for (const [e, v] of [['a', '$A'], ['b', '$B']]) { \$(e).value = v; \$(e).onchange(); }
    note('a part of ' + \$('size').textContent); \$('name').value = 'Mac try'; \$('name').oninput(); \$('keep').click();
    const w = setInterval(() => { if (\$('said').textContent) { clearInterval(w); note(\$('said').textContent); } }, 50);
  }, 50);
});
JS
"$APP/Contents/MacOS/Arabic Church Assistant" --headless --data "$O/data" --port $P --host 127.0.0.1 > "$O/said.txt" 2>&1 &
S=$!; trap 'kill $S 2>/dev/null || true' EXIT
for i in $(seq 1 60); do curl -s -m 1 "http://127.0.0.1:$P/api/state" >/dev/null && break; sleep .3; done
"$O/Check.app/Contents/MacOS/check" --base "http://127.0.0.1:$P" --sound "$ID" --script "$O/press.js" --out "$O" --secs "${SECS:-25}"
echo "-- what came of it"; find "$O/data/sounds" -type f -exec ls -la {} \; 2>/dev/null
