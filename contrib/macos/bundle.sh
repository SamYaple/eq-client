#!/bin/bash
# Build one ad-hoc signed development app. Never publish this as a trusted update.
set -euo pipefail
slices=$1
out=$2
mkdir "$out"
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
app="$stage/Marginal Advantage.app"
contents="$app/Contents"
bin="$contents/MacOS/eq-client"
mkdir -p "$contents/MacOS" "$contents/Resources"
lipo -create "$slices/slice-arm64/eq-client" "$slices/slice-x86_64/eq-client" -output "$bin"
chmod 755 "$bin"
cp LICENSE THIRD-PARTY-NOTICES.md "$contents/Resources/"
git rev-parse HEAD > "$contents/Resources/SOURCE_COMMIT"

version=$(python3 contrib/macos/info.py "$contents/Info.plist")
plutil -lint "$contents/Info.plist"
codesign --force --options runtime --sign - --timestamp=none "$app"
codesign --verify --deep --strict --verbose=2 "$app"
# Manual users can drag the app to the shortcut. A launcher copies only the app.
ln -s /Applications "$stage/Applications"
archive="eq-client-v$version-universal-apple-darwin.dmg"
hdiutil create -srcfolder "$stage" -volname "Marginal Advantage" \
    -fs HFS+ -format UDZO "$out/$archive"
cd "$out"
shasum -a 256 "$archive" > SHA256SUMS
cat SHA256SUMS
