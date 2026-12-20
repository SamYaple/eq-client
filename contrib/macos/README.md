# macOS app rehearsal

**macOS releases of Marginal Advantage are unsupported** while development
continues. Mark the disk image as unsupported in the
[release notes](../../docs/releasing.md#promote-the-same-bytes).

Run **macOS app rehearsal** from GitHub Actions on a reviewed revision. The
workflow runs the locked workspace tests on Apple Silicon and builds the
release executable once on each native architecture. It combines both
executables into one app. Require all jobs to pass before using the result.
The development artifact can exist while other checks are still running.

The `macos-development` artifact contains `SHA256SUMS` and
`eq-client-vX.Y.Z-universal-apple-darwin.dmg`. The deployment target is
macOS 13.0. The hosted checks run on macOS 15 and do not establish
compatibility with older systems.

## Directory install

The image contains `Marginal Advantage.app` and an Applications shortcut.
A player can drag the app into Applications or another writable directory
and eject the image. The game files remain in a separate installation.

A launcher can mount the authenticated image read-only without opening
Finder. Copy just the app to a new version directory, preserving permissions
and signatures. Eject the image, verify the installed copy, then switch the
active version. Never patch files inside a signed bundle. The smoke test in
`verify.sh` performs this copy and checks startup after ejection on both
Apple Silicon and Intel. It handles a locally produced image. An updater
also needs to authenticate the download and verify the expected publisher.

From the directory containing the app, an explicit launch looks like this

```sh
"./Marginal Advantage.app/Contents/MacOS/eq-client" --eq-dir "/path/to/EverQuest"
```

The launcher can set `EQ_CLIENT_DIR` instead. The app does not discover an
installation on macOS by default. User settings live under
`~/Library/Application Support/eq-client`.

## Before public distribution

The workflow signs the app with an ad hoc identity for testing. It has no
Apple credentials or release permissions. The checksum detects file damage.
It does not authenticate the publisher. Keep development images out of the
update feed.

For public distribution, confirm the bundle identifier and sign the app
with a Developer ID Application certificate, hardened runtime and a secure
timestamp. Sign the finished disk image and submit it to Apple's notary
service. Staple and validate the ticket on the image. Test the final image
and copied app with Gatekeeper on both architectures before publishing the
image and its authenticated digest. Keep the full release test gates.
Exercise rendering, audio, input and a real launcher install and rollback on
a Mac before claiming gameplay support.

See [Apple's packaging guide](https://developer.apple.com/documentation/xcode/packaging-mac-software-for-distribution)
and [notarization guide](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution).
