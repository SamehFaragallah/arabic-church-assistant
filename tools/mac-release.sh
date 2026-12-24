#!/bin/bash
# The Mac downloads of a release, on the developer's own Mac: the two apps GitHub's Mac built (.github/workflows/mac.yml),
# signed with the Developer ID in this Mac's keychain, checked by Apple, and put into the draft release v<version>-mac.
# Nothing is published. Needs gh (signed in) and Xcode's command line tools; no Rust.
#   bash tools/mac-release.sh
# or, with no copy of the repository on the Mac:
#   D=$(mktemp -d) && git clone -q --depth 1 https://github.com/SamehFaragallah/arabic-church-assistant "$D/a" && bash "$D/a/tools/mac-release.sh"
# Once, before the first time (it asks for the app-specific password and keeps it in the keychain, under the name ACA):
#   xcrun notarytool store-credentials ACA
set -euo pipefail
cd "$(dirname "$0")/.."
REPO=SamehFaragallah/arabic-church-assistant
VERSION="$(sed -n 's/^version *= *"\([^"]*\)".*/\1/p' crates/app/Cargo.toml | head -1)"; TAG="v$VERSION-mac"
export MAC_NOTARY_PROFILE="${MAC_NOTARY_PROFILE:-ACA}"
# (by its fingerprint: two certificates may have the same name)
FOUND="$(security find-identity -v -p codesigning | grep "Developer ID Application" | head -1 || true)"
export MAC_SIGN_ID="${MAC_SIGN_ID:-$(echo "$FOUND" | awk '{ print $2 }')}"
[ -n "$MAC_SIGN_ID" ] || { echo "No Developer ID Application certificate is in this Mac's keychain." >&2; exit 1; }
xcrun notarytool history --keychain-profile "$MAC_NOTARY_PROFILE" >/dev/null 2>&1 ||
  { echo "Apple's notary does not know the profile $MAC_NOTARY_PROFILE on this Mac. Run this, then start again:  xcrun notarytool store-credentials $MAC_NOTARY_PROFILE" >&2; exit 1; }
gh release view "$TAG" --repo "$REPO" --json tagName >/dev/null || { echo "There is no release $TAG yet." >&2; exit 1; }
W="$(mktemp -d)"; trap 'rm -rf "$W"' EXIT
# (the newest release build there: look first that its jobs "… on macos-…" are green)
RUN="${1:-$(gh api "repos/$REPO/actions/artifacts?name=mac-app-Intel&per_page=1" --jq '.artifacts[0].workflow_run.id // empty')}"
[ -n "$RUN" ] || { echo "GitHub has no Mac apps yet: Actions, Mac, Run workflow, on GitHub." >&2; exit 1; }
echo "== Arabic Church Assistant $VERSION for the Mac, built by GitHub (run $RUN), signed by: $(echo "$FOUND" | sed 's/.*"\(.*\)".*/\1/')"
gh run download "$RUN" --repo "$REPO" --name mac-app-AppleSilicon --name mac-app-Intel --dir "$W/built"
for LABEL in AppleSilicon Intel; do
  echo "-- $LABEL"
  Z="$(find "$W/built" -name "Arabic-Church-Assistant-$VERSION-macOS-$LABEL.zip" | head -1)"
  [ -n "$Z" ] || { echo "GitHub's run has no app of version $VERSION for $LABEL." >&2; exit 1; }
  mkdir "$W/$LABEL"; ditto -x -k "$Z" "$W/$LABEL"
  bash tools/mac-sign.sh "$W/$LABEL/Arabic Church Assistant.app" "dist/release/$(basename "$Z")"
done
echo "-- into the draft release"
gh release upload "$TAG" --repo "$REPO" --clobber "dist/release/Arabic-Church-Assistant-$VERSION-macOS-AppleSilicon.zip" "dist/release/Arabic-Church-Assistant-$VERSION-macOS-Intel.zip"
# (this Mac's own, to try before anybody gets it)
MINE="$([ "$(sysctl -n hw.optional.arm64 2>/dev/null)" = 1 ] && echo AppleSilicon || echo Intel)"
cp "dist/release/Arabic-Church-Assistant-$VERSION-macOS-$MINE.zip" "$HOME/Downloads/"
echo "== done: both are in the draft $TAG. Nothing is published yet."
echo "   To try it on this Mac: Downloads, Arabic-Church-Assistant-$VERSION-macOS-$MINE.zip"
