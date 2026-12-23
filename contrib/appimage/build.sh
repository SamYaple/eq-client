#!/usr/bin/env bash
# Assemble an offline client package from a clean checkout on a Linux x64 host.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
[[ "$(uname -m)" == x86_64 ]]
test -z "$(git status --porcelain)"
root=$PWD
source_sha=$(git rev-parse HEAD)
version=$(python3 -c 'import tomllib;print(tomllib.load(open("Cargo.toml","rb"))["workspace"]["package"]["version"])')
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
export ARCH=x86_64
name="eq-client-v$version-x86_64-unknown-linux-gnu.AppImage"
out=$(realpath -m "$1")
mkdir "$out"
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
# The compiler and Cargo run against the oldest supported userspace. Never
# enable target-cpu=native or use headers from the host.
base=almalinux:8@sha256:974135fa35c47f8406ae9f81e8479fe0c372bdd64244a48770848466ceb694ce
toolchain=$(rustc +1.99.0 --print sysroot)
mkdir "$work/build"
docker run --rm --volume "$PWD:/src:ro" --volume "$toolchain:/opt/rust:ro" \
    --volume "$work/build:/build" --workdir /src "$base" bash -euc '
    dnf -qy install git-core gcc gcc-c++ make pkgconf-pkg-config alsa-lib-devel
    git config --global --add safe.directory /src
    export PATH="/opt/rust/bin:$PATH" CARGO_TARGET_DIR=/tmp/target
    rustc -vV
    cargo build --release --locked --target x86_64-unknown-linux-gnu -p eq-client --bin eq-client
    install -m 755 /tmp/target/x86_64-unknown-linux-gnu/release/eq-client /build/eq-client
'
cd "$work"
exe=build/eq-client
readelf -d "$exe" | grep NEEDED
glibc=$(readelf --version-info "$exe" | grep -oE 'GLIBC_[0-9.]+' | sort -Vu | tail -1)
echo "Highest required glibc symbol version: $glibc"
[[ -n "$glibc" && "$(printf '%s\n' "$glibc" GLIBC_2.28 | sort -V | tail -1)" == GLIBC_2.28 ]]
# Pin exact release asset bytes, including the runtime embedded in the result.
fetch() {
    curl --proto '=https' --fail --location --silent --show-error --retry 3 "$1" -o "$2"
    echo "$3  $2" | sha256sum -c -
}
fetch https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage \
    appimagetool e8c1169c4af66c3184d7ee110713d4be04befe671fa358e2c1591ee840553b03
fetch https://github.com/AppImage/type2-runtime/releases/download/continuous/runtime-x86_64 \
    runtime 617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46
fetch https://raw.githubusercontent.com/AppImage/type2-runtime/fedfad51acc2860b2916a1eef32ba4a500ff31ef/LICENSE \
    runtime-license aa154fc9070614bbe7921f89db11efd1dba7a1f3a41685958110e2230f9c0ca1
chmod +x appimagetool
app=AppDir
mkdir -p "$app/usr/bin" "$app/usr/share/doc/eq-client"
install -m755 "$exe" "$app/usr/bin/eq-client"
ln -s usr/bin/eq-client "$app/AppRun"
cp "$root"/contrib/{appimage/eq-client.desktop,icon/eq-client.svg} "$app/"
ln -s eq-client.svg "$app/.DirIcon"
cp "$root"/{LICENSE,THIRD-PARTY-NOTICES.md} runtime-license "$app/usr/share/doc/eq-client/"
echo "$source_sha" > "$app/usr/share/doc/eq-client/SOURCE_COMMIT"
./appimagetool --appimage-extract-and-run --runtime-file "$work/runtime" "$app" "$out/$name"
cd "$out"
chmod +x "$name"
test "$(od -An -tx1 -j8 -N3 "$name" | tr -d ' ')" = 414902
test "$(./"$name" --appimage-extract-and-run --version)" = "eq-client $version (git $source_sha; tracked tree clean; checkout)"
sha256sum "$name"
