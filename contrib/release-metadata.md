# Measuring final client downloads

The metadata tool is ready for packaging rehearsals. The tag workflow still uses its existing file list. Publishing `eq-client-release.json` requires adding it to the reviewed release inventory, checksums and attestations together. Leave existing releases unchanged.

Use Python 3.11 or later in a clean checkout of the verified release commit. First run each platform's build and smoke checks, including signing and notarization where applicable. Stage the final files with their original versioned names and the same `SOURCE_COMMIT` as the Windows job.

When shipping a Mac disk image, give the Mac verifier a third argument pointing to a fresh file outside the upload folder. The verifier measures the universal executable in the installed copy after detaching the image. Use the same final, stapled image during collection. Pass this intermediate record only between trusted jobs in the same run.

```bash
bash contrib/macos/verify.sh "$mac_dist" "$(uname -m)" "$work/mac-record.json"
```

Collect the targets required by the reviewed release plan. This example includes all three platforms. Omit a target only when the plan excludes it. Omit the Mac record when there is no DMG.

```bash
python3 -B contrib/release_metadata.py collect \
    --dist "$dist" --tag "$TAG" --source "$SOURCE" --run-id "$GITHUB_RUN_ID" \
    --target x86_64-pc-windows-msvc --target x86_64-unknown-linux-gnu \
    --target universal-apple-darwin --mac-record "$work/mac-record.json" \
    --output "$dist/eq-client-release.json"
```

Schema 1 identifies the product, Cargo version, tag, full commit and decimal run ID. Each asset records its target, Rust triples, format, filename, byte count and lowercase SHA-256. The nested executable path is relative to the portable installation root. Windows and Linux keep the versioned download name. The AppImage is itself the executable. Both Mac architectures share the same app and executable digest. Linux and macOS builds are unsupported during development.

Collection checks source and package identity against the requested inputs. The release workflow must verify the complete inventory, tag protection, signatures and provenance separately. Treat metadata from an unauthenticated download as untrusted. Launchers should use independently authenticated pins for detection without executing files.

Run the portable tests with `python3 -B -m unittest discover -s contrib -p test_release_metadata.py`.

## Staging Windows and Linux together

Use the `stage` command to reproduce the two-platform release artifact after the Windows signature and smoke checks and the entire Linux AppImage workflow succeed. Download `windows-x64` and `linux-x64-appimage` from that run into separate fresh directories. Take the Windows digest from the signing job's `signed-sha256` output and the Linux digest from the reusable workflow's `digest` output. Require both jobs to succeed even if an output is already available.

```bash
python3 -B contrib/release_metadata.py stage \
    --windows "$windows" --linux "$linux" --output "$work/combined" \
    --windows-sha256 "$SIGNED_SHA256" --linux-sha256 "$APPIMAGE_SHA256" \
    --tag "$TAG" --source "$SOURCE" --run-id "$GITHUB_RUN_ID"
```

The output directory must be new. Staging checks the exact input filenames, both executable digests, Windows checksums, notices and source. It preserves both packages byte for byte and writes `eq-client-release.json`. The combined `SHA256SUMS` covers the EXE, AppImage, LICENSE, THIRD-PARTY-NOTICES.md, SOURCE_COMMIT and JSON in that order. The release workflow passes all seven files to shared verification and attestation as one `ma-release` artifact. The command does not publish or authenticate the inputs.
