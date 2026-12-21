#!/bin/bash
# Build Water.app and package it for distribution: dist/Water-<version>.dmg,
# dist/Water-<version>.zip and dist/SHA256SUMS.
#
# Unsigned by default (fine for your own Macs). To distribute to other people:
#   SIGN_IDENTITY="Developer ID Application: Your Name (TEAMID)" \
#   NOTARY_PROFILE=water-notary \
#   ./scripts/release-macos.sh
#
# NOTARY_PROFILE is a keychain profile created once with:
#   xcrun notarytool store-credentials water-notary --apple-id <id> --team-id <TEAMID>
set -euo pipefail
cd "$(dirname "$0")/.."

./scripts/build-app-macos.sh

APP="Water.app"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
DIST="dist"
mkdir -p "$DIST"

if [[ -n "${SIGN_IDENTITY:-}" ]]; then
  echo "Signing with: $SIGN_IDENTITY"
  codesign --force --deep --options runtime --timestamp \
    --entitlements scripts/Water-macos.entitlements \
    --sign "$SIGN_IDENTITY" "$APP"
  codesign --verify --deep --strict --verbose=2 "$APP"
else
  echo "No SIGN_IDENTITY: the app stays ad-hoc signed (other Macs will warn)."
fi

DMG="$DIST/Water-$VERSION.dmg"
rm -f "$DMG"

# A nicer disk image: background, big icons and an arrow, built without Finder
# scripting (dmgbuild works on CI too). Falls back to a plain image if it can't
# be installed.
make_pretty_dmg() {
  local venv=".build/dmg-venv" work
  if [[ ! -x "$venv/bin/dmgbuild" ]]; then
    python3 -m venv "$venv" && "$venv/bin/pip" install --quiet dmgbuild || return 1
  fi
  work="$(mktemp -d)"
  local unsigned=()
  [[ -z "${SIGN_IDENTITY:-}" ]] && unsigned=(--unsigned)
  target/release/water --write-dmg-background "$work/background.png" "${unsigned[@]}" || return 1
  "$venv/bin/dmgbuild" -s scripts/dmg-settings-macos.py \
    -D app="$APP" -D background="$work/background.png" \
    -D icon="$APP/Contents/Resources/Water.icns" \
    "Water" "$DMG"
}

if ! make_pretty_dmg; then
  echo "Could not build the styled disk image; making a plain one."
  rm -f "$DMG"
  STAGING="$(mktemp -d)"
  cp -R "$APP" "$STAGING/"
  ln -s /Applications "$STAGING/Applications"
  hdiutil create -volname "Water" -srcfolder "$STAGING" -ov -format UDZO "$DMG" >/dev/null
  rm -rf "$STAGING"
fi

if [[ -n "${SIGN_IDENTITY:-}" && -n "${NOTARY_PROFILE:-}" ]]; then
  echo "Notarizing (this can take a few minutes)..."
  xcrun notarytool submit "$DMG" --keychain-profile "$NOTARY_PROFILE" --wait
  xcrun stapler staple "$DMG"
fi

ZIP="$DIST/Water-$VERSION.zip"
rm -f "$ZIP"
ditto -c -k --keepParent "$APP" "$ZIP"

(cd "$DIST" && shasum -a 256 "Water-$VERSION.dmg" "Water-$VERSION.zip" > SHA256SUMS)
echo
echo "Ready:"
ls -lh "$DIST"
