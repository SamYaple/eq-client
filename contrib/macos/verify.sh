#!/bin/bash
# Smoke the installed app, including the executable bit and both slices.
set -euo pipefail
dist=$(cd "$1" && pwd)
receipt=${3:-}
test "$(uname -m)" = "$2"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
version=$(python3 -B -m contrib.macos.info "$work/expected.plist")
archive="eq-client-v$version-universal-apple-darwin.dmg"
(cd "$dist" && shasum -a 256 -c SHA256SUMS)
if [[ -n "$receipt" ]]; then
    [[ $EXPECTED_TEAM =~ ^[A-Z0-9]{10}$ ]]
    requirement="anchor apple generic and certificate leaf[field.1.2.840.113635.100.6.1.13] exists and certificate leaf[subject.OU] = \"$EXPECTED_TEAM\""
    codesign --verify --strict -R="$requirement" "$dist/$archive"
    xcrun stapler validate "$dist/$archive"
    spctl --assess --type open --context context:primary-signature "$dist/$archive"
fi
hdiutil verify "$dist/$archive"

# Mount outside the disposable install tree. Never recursively clean a mount.
(
    mount_dir=$(mktemp -d /tmp/eq-client.XXXXXXXX)
    trap 'rmdir "$mount_dir" 2>/dev/null || true' EXIT
    hdiutil attach -readonly -nobrowse -noautoopen -mountpoint "$mount_dir" "$dist/$archive"
    trap 'hdiutil detach "$mount_dir"' EXIT
    test "$(readlink "$mount_dir/Applications")" = /Applications
    src="$mount_dir/Marginal Advantage.app"
    test -d "$src"
    test ! -L "$src"
    mkdir "$work/Installed apps"
    ditto "$src" "$work/Installed apps/Marginal Advantage.app"
    hdiutil detach "$mount_dir"
    trap - EXIT
    # macOS can remove the mount point during detach.
    if test -d "$mount_dir"; then rmdir "$mount_dir"; fi
)
app="$work/Installed apps/Marginal Advantage.app"
contents="$app/Contents"
bin="$contents/MacOS/eq-client"
test -x "$bin"
codesign --verify --deep --strict --verbose=2 "$app"
if [[ -n "$receipt" ]]; then
    codesign --verify --strict --all-architectures -R="$requirement" "$app"
    spctl --assess --type execute "$app"
fi
cmp "$work/expected.plist" "$contents/Info.plist"
cmp LICENSE "$contents/Resources/LICENSE"
cmp THIRD-PARTY-NOTICES.md "$contents/Resources/THIRD-PARTY-NOTICES.md"
source=$(git rev-parse HEAD)
test "$(cat "$contents/Resources/SOURCE_COMMIT")" = "$source"
lipo "$bin" -verify_arch arm64 x86_64
shasum -a 256 "$bin"
stat -f 'Executable size: %z' "$bin"
for arch in arm64 x86_64; do
    otool -arch "$arch" -L "$bin" | awk '
        NR > 1 && $1 !~ /^\/(usr\/lib|System\/Library)\// {print "Unexpected dependency", $0; exit 1}
        END {if (NR < 2) exit 1}'
done
checkout=$PWD
cd "$work"
actual=$("$bin" --version)
echo "$actual"
test "$actual" = "eq-client $version (git $source; tracked tree clean; checkout)"
"$bin" --help >/dev/null
if [[ -n "$receipt" ]]; then
    cd "$checkout"
    python3 -B contrib/release_metadata.py mac-record "$work/Installed apps" \
        --dist "$dist" --output "$receipt"
fi
