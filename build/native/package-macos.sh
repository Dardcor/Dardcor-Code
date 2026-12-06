#!/usr/bin/env bash
set -euo pipefail
version=$1
arch=$2
work=$(mktemp -d)
app="$work/Dardcor Code.app"
prefix="release_assets/Dardcor-Code_${version}_$arch"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" release_assets
install -m755 target/release/dardcor-code "$app/Contents/MacOS/"
install -m644 crates/dardcor-editor/assets/dardcor-code.icns LICENSE.txt ThirdPartyNotices.txt "$app/Contents/Resources/"
cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleIdentifier</key><string>com.dardcor.code</string>
<key>CFBundleExecutable</key><string>dardcor-code</string>
<key>CFBundleIconFile</key><string>dardcor-code.icns</string>
<key>CFBundleName</key><string>Dardcor Code</string>
<key>CFBundleVersion</key><string>$version</string>
<key>CFBundleShortVersionString</key><string>$version</string>
</dict></plist>
EOF
plutil -lint "$app/Contents/Info.plist"
codesign --force --deep --sign - "$app"
ditto -c -k --sequesterRsrc --keepParent "$app" "$prefix.zip"
hdiutil create -volname "Dardcor Code" -srcfolder "$work" -format UDZO "$prefix.dmg"
hdiutil verify "$prefix.dmg"
