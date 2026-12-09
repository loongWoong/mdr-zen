#!/bin/sh
# Build a double-clickable macOS app bundle from the web backend.
# Usage: ./scripts/package-macos.sh
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
APP="$ROOT/dist/行间.app"
RES="$APP/Contents/Resources"
MACOS="$APP/Contents/MacOS"

echo "Building mdr $VERSION (web backend)…"
cargo build --release --no-default-features --features webview-backend

rm -rf "$APP"
mkdir -p "$RES" "$MACOS"
cp target/release/mdr "$RES/mdr"
cp assets/AppIcon.icns "$RES/AppIcon.icns"
cp -R demo "$RES/demo"

cat > "$MACOS/launcher" <<'LAUNCHER'
#!/bin/sh
set -eu
HERE=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
RES="$HERE/../Resources"
if [ "$#" -eq 0 ]; then
  exec "$RES/mdr" --backend web "$RES/demo/reading.md"
fi
exec "$RES/mdr" --backend web "$@"
LAUNCHER
chmod +x "$MACOS/launcher"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>zh_CN</string>
  <key>CFBundleDisplayName</key>
  <string>行间</string>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeExtensions</key>
      <array>
        <string>md</string>
        <string>markdown</string>
        <string>mdown</string>
        <string>txt</string>
      </array>
      <key>CFBundleTypeName</key>
      <string>Markdown Document</string>
      <key>CFBundleTypeRole</key>
      <string>Viewer</string>
      <key>LSHandlerRank</key>
      <string>Alternate</string>
      <key>LSItemContentTypes</key>
      <array>
        <string>net.daringfireball.markdown</string>
        <string>public.plain-text</string>
      </array>
    </dict>
  </array>
  <key>CFBundleExecutable</key>
  <string>launcher</string>
  <key>CFBundleIconFile</key>
  <string>AppIcon</string>
  <key>CFBundleIdentifier</key>
  <string>app.margin.reader</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>行间</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>$VERSION</string>
  <key>CFBundleVersion</key>
  <string>$VERSION</string>
  <key>LSMinimumSystemVersion</key>
  <string>12.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSHumanReadableCopyright</key>
  <string>行间 / MARGIN · based on mdr (MIT)</string>
  <key>NSRequiresAquaSystemAppearance</key>
  <false/>
</dict>
</plist>
PLIST

# Local builds are unsigned; an ad-hoc signature keeps macOS' validators quiet
# without claiming a developer identity.
codesign --force --deep --sign - "$APP" >/dev/null 2>&1 || true

ZIP="$ROOT/dist/行间-$VERSION-macos-arm64.zip"
rm -f "$ZIP"
ditto -c -k --sequesterRsrc --keepParent "$APP" "$ZIP"

echo "Built $APP"
echo "Built $ZIP"
