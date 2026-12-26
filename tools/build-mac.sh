#!/bin/bash
# Builds the Mac download of Arabic Church Assistant (the Rust program): "Arabic Church Assistant.app" with the speech
# model, the voice and singing detectors, the Bibles, the fonts and the pages for phones, zipped into dist/. Run it on a
# Mac, in Terminal, from this workspace's folder (Rust from https://rustup.rs; Xcode's command line tools):
#
#   bash tools/build-mac.sh arm64     Macs with an Apple chip (M1 and newer)
#   bash tools/build-mac.sh x64       Macs with an Intel processor
#
# Signed with your Apple Developer ID and checked by Apple (opens on any Mac without warnings): tools/mac-sign.sh
#   MAC_SIGN_ID="Developer ID Application: Your Name (TEAMID)" MAC_NOTARY_PROFILE=ACA bash tools/build-mac.sh arm64
# Without MAC_SIGN_ID it is signed "ad hoc": it works, but each Mac asks for it to be allowed once. The releases are built
# by GitHub's Mac (.github/workflows/mac.yml) and signed on the developer's (tools/mac-release.sh).
#
# The layout (crates/app/src/folders.rs finds it): the program is Contents/MacOS/Arabic Church Assistant; the app's files
# are in Contents/Resources/app (web/, engine/, assets/fonts/, data/, bible-keys.json), read only. What the church keeps
# (settings.json, history, logs, recordings, the video database it adds to, ...) is made on each Mac in
# ~/Library/Application Support/Arabic Church Assistant, seeded at the first start from the app's data/ (the Bibles,
# fonts and video list; songs.db and songs-given.json are read where they are, in the app). Nothing personal goes in.
set -euo pipefail
ARCH="${1:-arm64}"
SRC="$(cd "$(dirname "$0")/.." && pwd)"
NAME="Arabic Church Assistant"
VERSION="$(sed -n 's/^version *= *"\([^"]*\)".*/\1/p' "$SRC/crates/app/Cargo.toml" | head -1)"
SIGN="${MAC_SIGN_ID:--}"
# cargo's profile: ship (the trimmed release) when the workspace has it, else release
if grep -q '^\[profile\.ship\]' "$SRC/Cargo.toml"; then PROFILE="${PROFILE:-ship}"; else PROFILE="${PROFILE:-release}"; fi
if [ "$ARCH" = arm64 ]; then
  LABEL=AppleSilicon; TARGET=aarch64-apple-darwin; MIN_MACOS=11.0
elif [ "$ARCH" = x64 ]; then
  LABEL=Intel; TARGET=x86_64-apple-darwin; MIN_MACOS=10.15
else
  echo "arm64 or x64, not $ARCH" >&2; exit 2
fi
[ -n "$VERSION" ] || { echo "The version was not found in crates/app/Cargo.toml." >&2; exit 1; }
# the speech model (too large for the repository): the zip engine/church-model.json names, checked against its SHA-256
json() { sed -n "s/.*\"$1\": *\"\{0,1\}\([^\",]*\).*/\1/p" "$SRC/engine/church-model.json" | head -1; }
if [ ! -f "$SRC/engine/models/$(json name)/$(json file)" ]; then
  echo "-- the speech model ($(( $(json size) / 1000000 )) MB) from the app's release"
  M="$(mktemp -d)"
  curl -fL --retry 5 -o "$M/model.zip" "$(json url)"
  [ "$(shasum -a 256 "$M/model.zip" | cut -d' ' -f1)" = "$(json sha256)" ] || { echo "The model did not arrive whole: run this again." >&2; exit 1; }
  unzip -q -o "$M/model.zip" 'models/*' -d "$SRC/engine"
  rm -rf "$M"
fi
# cloudflared (the phones' way in from any network), the version tools/cloudflared.json names, for this kind of Mac: from this
# Mac's release kit, or fetched there once from Cloudflare's releases; checked against the SHA-256 they list
if [ "$ARCH" = arm64 ]; then CF=darwin-arm64; else CF=darwin-amd64; fi
cf() { sed -n "s/.*\"$CF\":.*\"$1\": *\"\([^\"]*\)\".*/\1/p" "$SRC/tools/cloudflared.json"; }
top() { sed -n "s/^ *\"$1\": *\"\([^\"]*\)\".*/\1/p" "$SRC/tools/cloudflared.json"; }
KIT="${ACA_KIT:-$HOME/Library/Application Support/ArabicChurchAssistant-ReleaseKit}/cloudflared/$(top version)/$CF"
if [ ! -f "$KIT/cloudflared" ]; then
  echo "-- cloudflared $(top version) from Cloudflare (once, about 20 MB)"
  mkdir -p "$KIT"
  curl -fL --retry 5 -o "$KIT/part.tgz" "$(top from)$(top version)/$(cf file)"
  tar -xzf "$KIT/part.tgz" -C "$KIT" cloudflared; rm -f "$KIT/part.tgz"
fi
[ "$(shasum -a 256 "$KIT/cloudflared" | cut -d' ' -f1)" = "$(cf sha256)" ] || { rm -f "$KIT/cloudflared"; echo "cloudflared is not as Cloudflare released it: run this again." >&2; exit 1; }
# (read whole before it is looked through: with pipefail, a grep that has seen enough ends codesign, and the check with it)
SIGNED="$(codesign -dv --verbose=2 "$KIT/cloudflared" 2>&1 || true)"
codesign --verify --strict "$KIT/cloudflared" && [[ "$SIGNED" == *'Authority=Developer ID Application: Cloudflare Inc.'* ]] ||
  { echo "cloudflared's signature is not Cloudflare's." >&2; exit 1; }
for f in web/remote.html engine/church-model.json data/en_kjv.json assets/fonts assets/icon-mac.png; do
  [ -e "$SRC/$f" ] || { echo "Missing from the workspace: $f" >&2; exit 1; }
done

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
APP="$WORK/$NAME.app"
echo "== Arabic Church Assistant $VERSION for Mac ($LABEL, $TARGET, macOS $MIN_MACOS or newer), profile $PROFILE, signed by: $SIGN"

# ---- the program
rustup target add "$TARGET" >/dev/null
(cd "$SRC" && MACOSX_DEPLOYMENT_TARGET="$MIN_MACOS" cargo build --profile "$PROFILE" -p aca-app --bin arabic-church-assistant --target "$TARGET" --target-dir target/mac)
BIN="$SRC/target/mac/$TARGET/$PROFILE/arabic-church-assistant"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/$NAME"
# (beside the program: tools/mac-sign.sh keeps Cloudflare's own signature on it)
cp "$KIT/cloudflared" "$APP/Contents/MacOS/cloudflared"
chmod 755 "$APP/Contents/MacOS/cloudflared"

# ---- Info.plist (the microphone line: macOS asks the person once, with these words, before the app hears anything)
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleExecutable</key><string>$NAME</string>
  <key>CFBundleName</key><string>$NAME</string>
  <key>CFBundleDisplayName</key><string>$NAME</string>
  <key>CFBundleIdentifier</key><string>io.github.samehfaragallah.arabicchurchassistant</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>CFBundleIconFile</key><string>icon.icns</string>
  <key>LSMinimumSystemVersion</key><string>$MIN_MACOS</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
  <key>NSAppSleepDisabled</key><true/>
  <key>CFBundleAllowMixedLocalizations</key><true/>
  <key>NSHumanReadableCopyright</key><string>Sameh Welson Faragallah</string>
  <key>NSMicrophoneUsageDescription</key><string>Arabic Church Assistant listens to the pastor's microphone to find the Bible verses and hymns he mentions.</string>
  <key>NSLocalNetworkUsageDescription</key><string>Arabic Church Assistant shows its display to other screens and phones on the church's network.</string>
  <!-- the display's videos are on a page of the app's own, on this Mac (http://localhost) -->
  <key>NSAppTransportSecurity</key>
  <dict>
    <key>NSAllowsLocalNetworking</key><true/>
    <key>NSAllowsArbitraryLoadsInWebContent</key><true/>
  </dict>
</dict>
</plist>
PLIST
plutil -lint "$APP/Contents/Info.plist" >/dev/null

# ---- the icon (assets/icon-mac.png: assets/icon.png in the shape of a Mac's icons)
ICONSET="$WORK/icon.iconset"
mkdir "$ICONSET"
for s in 16 32 128 256 512; do
  sips -z "$s" "$s" "$SRC/assets/icon-mac.png" --out "$ICONSET/icon_${s}x${s}.png" >/dev/null
  sips -z $((s * 2)) $((s * 2)) "$SRC/assets/icon-mac.png" --out "$ICONSET/icon_${s}x${s}@2x.png" >/dev/null
done
# (the small ones as tools/logo.py draws them, every edge on a whole pixel)
cp "$SRC/assets/icon-mac-16.png" "$ICONSET/icon_16x16.png"
cp "$SRC/assets/icon-mac-32.png" "$ICONSET/icon_16x16@2x.png"
cp "$SRC/assets/icon-mac-32.png" "$ICONSET/icon_32x32.png"
cp "$SRC/assets/icon-mac-64.png" "$ICONSET/icon_32x32@2x.png"
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/icon.icns"

# ---- the app's files (as in the Windows package: never web-dev/, nothing the church keeps)
R="$APP/Contents/Resources/app"
mkdir -p "$R/data" "$R/assets"
cp -R "$SRC/web" "$SRC/engine" "$R/"
cp -R "$SRC/assets/fonts" "$R/assets/"
mkdir -p "$R/engine/cloudflared"
cp "$SRC/assets/licenses/cloudflared.txt" "$R/engine/cloudflared/LICENSE.txt"
for f in songs.db songs-given.json songs.json apibible-bibles.json README.txt; do
  cp "$SRC/data/$f" "$R/data/"
done
# the six Bibles packed, as on Windows (the server reads data/<name>.json.gz; gzip -9 -n: no name or time in it)
for f in ar_svd.json ar_vandyke.json en_asv.json en_bsb.json en_kjv.json en_web.json; do
  gzip -9 -n -c "$SRC/data/$f" > "$R/data/$f.gz"
  [ "$(gunzip -c "$R/data/$f.gz" | shasum -a 256 | cut -d' ' -f1)" = "$(shasum -a 256 < "$SRC/data/$f" | cut -d' ' -f1)" ] ||
    { echo "$f.gz does not unpack to the same bytes" >&2; exit 1; }
done
cp -R "$SRC/data/fonts" "$R/data/"
# (not Amiri: the program has none; a saved "amiri" draws in Noto Naskh)
rm -f "$R/data/fonts/amiri.css" "$R/data/fonts/files/"s_amiri_*
# the Bible services' keys that come with the app: from the old app's folder beside this one when it is there
KEYS="${BIBLE_KEYS:-$SRC/bible-keys.json}"
# (version 3 on a Mac reads a new app's version here before it puts it in its own place)
echo "{\"name\":\"arabic-church-assistant\",\"version\":\"$VERSION\"}" > "$R/package.json"
if [ -f "$KEYS" ]; then cp "$KEYS" "$R/bible-keys.json"; else echo "   note: no bible-keys.json (English under verses then uses the KJV on this Mac)"; fi

# ---- signed and zipped: one app inside (the updater looks for *-macOS-AppleSilicon.zip / *-macOS-Intel.zip on a release
# tagged v<version>-mac; nothing is uploaded here)
ZIP="$SRC/dist/release/Arabic-Church-Assistant-$VERSION-macOS-$LABEL.zip"
bash "$SRC/tools/mac-sign.sh" "$APP" "$ZIP"
echo "== done"
echo "app: $(du -sh "$APP" | cut -f1)"
echo "$ZIP"
