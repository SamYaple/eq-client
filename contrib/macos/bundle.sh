#!/bin/bash
# Prepare one universal app for isolated signing or an ad-hoc development image.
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

version=$(python3 -B -m contrib.macos.info "$contents/Info.plist")
plutil -lint "$contents/Info.plist"
case ${3:-development} in
    release)
        test "v$version" = "$GITHUB_REF_NAME"
        tar -cf "$out/app.tar" -C "$stage" "Marginal Advantage.app"
        exit 0
        ;;
    development) ;;
    *) exit 2 ;;
esac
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
