#!/bin/sh
set -eu
version=${ILMEK_VERSION:-$(awk -F '"' '/^version = / {print $2; exit}' Cargo.toml)}
app="dist/Ilmek.app"
mkdir -p "$app/Contents/MacOS"
mkdir -p "$app/Contents/Resources"
cp LICENSE VIEWER-NOTICES.md vendor/eframe/LICENSE-APACHE vendor/eframe/LOCAL-CHANGES.md "$app/Contents/Resources/"
cp assets/ilmek.icns "$app/Contents/Resources/ilmek.icns"
cp "${1:-target/release/ilmek}" "$app/Contents/MacOS/ilmek"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIconFile</key><string>ilmek.icns</string>
<key>CFBundleExecutable</key><string>ilmek</string>
<key>CFBundleIdentifier</key><string>io.github.guraysenova.ilmek</string>
<key>CFBundleName</key><string>Ilmek</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
codesign --force --sign - "$app"
ditto -c -k --keepParent "$app" dist/Ilmek-macOS.zip
