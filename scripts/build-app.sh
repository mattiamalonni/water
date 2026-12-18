#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

# Oldest macOS we support (login item API: SMAppService).
export MACOSX_DEPLOYMENT_TARGET=13.0
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"

cargo build --release

APP="Water.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS"
cp target/release/water "$APP/Contents/MacOS/water"

# App icon: the same droplet as the UI, rendered by the binary itself.
mkdir -p "$APP/Contents/Resources"
ICONSET="$(mktemp -d)/Water.iconset"
mkdir -p "$ICONSET"
target/release/water --write-icon "$ICONSET/base.png"
for size in 16 32 128 256 512; do
  sips -z $size $size "$ICONSET/base.png" --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
  sips -z $((size * 2)) $((size * 2)) "$ICONSET/base.png" --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
done
rm "$ICONSET/base.png"
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/Water.icns"

cat > "$APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>it</string>
    <key>CFBundleIconFile</key>
    <string>Water</string>
    <key>CFBundleExecutable</key>
    <string>water</string>
    <key>CFBundleIdentifier</key>
    <string>com.mattiamalonni.water</string>
    <key>CFBundleName</key>
    <string>Water</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>${VERSION}</string>
    <key>CFBundleVersion</key>
    <string>${VERSION}</string>
    <key>LSMinimumSystemVersion</key>
    <string>13.0</string>
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.healthcare-fitness</string>
    <key>NSHumanReadableCopyright</key>
    <string>Copyright © 2026 mattiamalonni. MIT License.</string>
    <key>NSCalendarsFullAccessUsageDescription</key>
    <string>Water can skip reminders while you are in a meeting on your calendar.</string>
    <key>NSCalendarsUsageDescription</key>
    <string>Water can skip reminders while you are in a meeting on your calendar.</string>
    <key>LSUIElement</key>
    <true/>
</dict>
</plist>
EOF

# Ad-hoc signature: avoids spurious "app is damaged" warnings for local builds.
codesign --force --deep -s - "$APP" 2>/dev/null || true

echo "Creato $APP — trascinalo in /Applications o aprilo dal Finder."
