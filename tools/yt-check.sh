#!/bin/bash
# What YouTube answers in the app's own video view, hidden and muted: tools/yt-check.sh <name> <address> [more arguments of
# crates/video/examples/youtube.rs]. Build first: tools/low.sh cargo build --profile fast -p aca-video --example youtube
# --target-dir target/rel (and aca-shell's example hidden). Its answer and picture: target/rel/yt/<name>.
cd "$(dirname "$0")/.." || exit 2
name="${1:?a name}"; url="${2:?an address}"; shift 2
d="target/rel/yt/$name"; mkdir -p "$d"
target/rel/fast/examples/hidden.exe --seconds 50 --out "$d/said.txt" -- 'target\rel\fast\examples\youtube.exe' --url "$url" --out "$d" "$@" > "$d/helper.txt" 2>&1
echo "== $name (helper exit $?)"; tail -5 "$d/said.txt" | cut -c1-600
