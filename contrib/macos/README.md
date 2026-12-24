# Universal macOS disk image

**macOS releases of Marginal Advantage are unsupported** while development
continues. Mark the disk image as unsupported in the
[release notes](../../docs/releasing.md#promote-the-same-bytes).

Set the repository Actions variable `ENABLE_MACOS` to `true` to enable
Mac builds. When unset, both tag builds and manual dispatch skip all Mac
jobs. With Mac builds enabled, protected tags call **Universal macOS app**. The
workflow runs the locked workspace tests on Apple Silicon and builds the
release executable once on each native architecture. It combines both
executables into one app. Require all jobs to pass before using the result.
Manual dispatch rehearses the same layout with ad hoc signing. It cannot
access signing credentials or create a release. Keep these development
images out of the update feed.

The `macos-signed` release artifact contains `SHA256SUMS` and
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

The launcher can set `EQ_CLIENT_DIR` instead. Without either, the app uses
an installation only in the folder it starts in or saved for the login preset. User settings live under
`~/Library/Application Support/eq-client`.

## Release verification

The [tag workflow](../../docs/releasing.md#mac-signing) signs and notarizes
the image on an isolated runner. Each native verifier checks the final
digest, ticket, publisher, signature and installed app, then measures the
installed executable after ejection. Only matching measurements can reach
the draft. Manual rehearsals produce `macos-development` instead.

Exercise rendering, audio, input and a real launcher install and rollback on
a Mac before claiming gameplay support.

See [Apple's packaging guide](https://developer.apple.com/documentation/xcode/packaging-mac-software-for-distribution)
and [notarization guide](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution).
