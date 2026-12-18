#!/bin/bash
# Build Water.app and package it for distribution: dist/Water-<version>.dmg,
# dist/Water-<version>.zip and dist/SHA256SUMS.
#
# Unsigned by default (fine for your own Macs). To distribute to other people:
#   SIGN_IDENTITY="Developer ID Application: Your Name (TEAMID)" \
#   NOTARY_PROFILE=water-notary \
#   ./scripts/release.sh
#
# NOTARY_PROFILE is a keychain profile created once with:
#   xcrun notarytool store-credentials water-notary --apple-id <id> --team-id <TEAMID>
set -euo pipefail
cd "$(dirname "$0")/.."

./scripts/build-app.sh

APP="Water.app"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
DIST="dist"
mkdir -p "$DIST"

if [[ -n "${SIGN_IDENTITY:-}" ]]; then
  echo "Signing with: $SIGN_IDENTITY"
  codesign --force --deep --options runtime --timestamp \
    --entitlements scripts/Water.entitlements \
    --sign "$SIGN_IDENTITY" "$APP"
  codesign --verify --deep --strict --verbose=2 "$APP"
else
  echo "No SIGN_IDENTITY: the app stays ad-hoc signed (other Macs will warn)."
fi

DMG="$DIST/Water-$VERSION.dmg"
STAGING="$(mktemp -d)"
cp -R "$APP" "$STAGING/"
ln -s /Applications "$STAGING/Applications"
rm -f "$DMG"
hdiutil create -volname "Water" -srcfolder "$STAGING" -ov -format UDZO "$DMG" >/dev/null
rm -rf "$STAGING"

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
