# Linux x86-64 AppImage candidates

**Linux releases of Marginal Advantage are unsupported** while development
continues. Mark the AppImage as unsupported in the
[release notes](../../docs/releasing.md#promote-the-same-bytes).

Run **Linux AppImage candidate** from reviewed main, or call it from a
release workflow. The Linux job must pass strict Clippy and the full
workspace and standalone movement tests before packaging starts. The
smoke tests then run the same AppImage on four distributions. Require
the entire workflow to pass before using the artifact. This workflow
has no publishing or signing permissions.

To reproduce the build, use a clean x86-64 Linux checkout with Docker,
Rust 1.99.0 via rustup, Bash, Python 3.11 or newer, curl, binutils and
GNU coreutils. Pass a new output directory outside the checkout.

```sh
bash contrib/appimage/build.sh "$HOME/eq-client-package"
```

The compiler runs against AlmaLinux 8 with the generic Rust x86-64 GNU
target. The build rejects glibc symbol versions above 2.28. The package
includes the client and notices, and expects the host's glibc, GCC
runtime, ALSA library, graphics drivers and X11 or XWayland session.
Game files stay external. After verifying a download, make it executable
with `chmod +x`. Without FUSE, pass `--appimage-extract-and-run` before
the client arguments.

The [AppImage tool](https://github.com/AppImage/appimagetool) and the
[embedded runtime](https://github.com/AppImage/type2-runtime) use
separate SHA-256 pins. When upstream rotates a continuous asset, review
its new release, source and notice and update the affected pins together.
Never accept a new digest automatically. Refresh the pinned distribution
images explicitly as well.

## Next release

Use only the `linux-x64-appimage` artifact of the successful workflow
for the reviewed source. The four container checks verify the same
package digest and exercise help and version as an unprivileged user
with networking disabled. Before promotion, also test normal mounted
startup, window input, rendering and audio on a Linux desktop. Include
the AppImage in the combined inventory, checksums, attestation and
draft verification. The launcher must verify the outer file before
execution and preserve its executable bit. No updater key is included.
