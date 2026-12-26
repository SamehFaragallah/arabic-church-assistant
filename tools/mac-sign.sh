#!/bin/bash
# A Mac app signed, checked by Apple and zipped: bash tools/mac-sign.sh "<…/Arabic Church Assistant.app>" "<the zip>"
#   MAC_SIGN_ID          "Developer ID Application: Your Name (TEAMID)"; without it signed "ad hoc" (it works, but each Mac
#                        asks for it to be allowed once), under the same hardened runtime: what GitHub's Macs try is held
#                        to the same rules as what people get
#   MAC_NOTARY_PROFILE   the notary's profile in the Mac's keychain (ACA; made once: tools/mac-release.sh says how): then
#                        Apple checks the app, and every Mac opens it without a warning
set -euo pipefail
APP="$1"; ZIP="$2"; SIGN="${MAC_SIGN_ID:--}"
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
# our program, and beside it Cloudflare's (cloudflared), which keeps Cloudflare's own signature (a Developer ID, the hardened
# runtime, a timestamp: what Apple asks of every program inside). No libraries. The hardened runtime and one entitlement, the microphone (the old app's JIT and library
# entitlements were Electron's and Python's)
cat > "$T/entitlements.plist" <<'ENT'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>com.apple.security.device.audio-input</key><true/>
</dict>
</plist>
ENT
find "$APP" -name '.DS_Store' -delete
OPTS=(--options runtime --entitlements "$T/entitlements.plist")
if [ "$SIGN" != "-" ]; then OPTS+=(--timestamp); fi
codesign --force --sign "$SIGN" "${OPTS[@]}" "$APP"
codesign --verify --deep --strict "$APP"
echo "   signed by: $SIGN"
if [ "$SIGN" != "-" ] && [ -n "${MAC_NOTARY_PROFILE:-}" ]; then
  echo "   Apple is checking it (a few minutes)"
  ditto -c -k --keepParent "$APP" "$T/notarize.zip"
  out="$(xcrun notarytool submit "$T/notarize.zip" --keychain-profile "$MAC_NOTARY_PROFILE" --wait 2>&1 || true)"
  if ! echo "$out" | grep -q 'status: Accepted'; then
    echo "$out" | sed 's/^/   /'
    id="$(echo "$out" | awk '/^ *id:/ { print $2; exit }')"
    [ -n "$id" ] && xcrun notarytool log "$id" --keychain-profile "$MAC_NOTARY_PROFILE" || true
    echo "Apple did not accept it (above: why)." >&2; exit 1
  fi
  xcrun stapler staple -q "$APP"
  spctl --assess --type execute "$APP"
  echo "   accepted by Apple"
fi
mkdir -p "$(dirname "$ZIP")"; rm -f "$ZIP"
ditto -c -k --sequesterRsrc --keepParent "$APP" "$ZIP"
echo "   $(basename "$ZIP"): $(stat -f %z "$ZIP") bytes, sha256 $(shasum -a 256 "$ZIP" | cut -d' ' -f1)"
