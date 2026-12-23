# Publishing Marginal Advantage

Marginal Advantage releases for **macOS and Linux are unsupported** while
development continues. List only the downloads included in each version.
The tag workflow prepares the signed Windows executable and the
[Linux AppImage](../contrib/appimage/README.md). GitHub signs build
provenance for every file, including the AppImage. The AppImage has no
embedded signing key.

Mac builds are paused by default. Set the repository Actions variable
`ENABLE_MACOS` to `true` before dispatching a Mac rehearsal or pushing
a tag to include the signed, notarized
[universal Mac disk image](../contrib/macos/README.md). Leave the variable
unset to skip Mac jobs. Record the intended platforms before starting a run.

## Before enabling tag releases

Protect `v*` tags with a GitHub ruleset. Restrict creation to approved
release maintainers and prevent changes and deletion. A tag can otherwise
select a commit with a modified workflow. Review changes to shared workflow
and signing pins together, including Dependabot updates. Use the same full
commit SHA for all release jobs, including signing and draft notes. CI and
the read-only pull request preview follow the shared `v1` tag.

## Build a candidate

Review the intended commit on `main` and record its full revision. Confirm
that `apps/eq-client` inherits the workspace version and that `Cargo.lock`
is current. Use `X.Y.Z` for a stable build or `X.Y.Z-rc.N` for a release
candidate. Use decimal numbers without leading zeros. For example, set
the workspace version to `0.1.2-rc.1` before review, then, once authorized,
push the matching protected tag `v0.1.2-rc.1` on the reviewed commit.
A tag alone cannot change the version in the executable. The tag push
starts **Release candidate**. Record the run URL and confirm the tag and
run resolve to the reviewed commit.

The shared workflow assembles [release notes](../releasenotes/README.md)
with Reno. Each candidate lists changes since the previous candidate in
the series, or since the last stable release for the first candidate.
The stable release covers the whole series.
It includes both pending and archived entries, so the release can run before
or after a changelog fold. Review the draft's changes, platform information
and links to the source, build and full changelog before publishing.

Run the full suite for each platform being packaged. The Windows job
requires `contrib/check.ps1 -Test`, including formatting and documentation.
The Linux AppImage workflow runs the Linux checks before packaging.
When enabled, Apple Silicon runs the locked workspace tests and both Mac
architectures must pass the installed image checks. Any required platform
failure blocks the draft.
Windows and Linux run locked strict Clippy and the full workspace tests,
then check and test the movement crate independently. Record ignored
probes and their installation or display requirements separately.

The Windows build waits for the Windows checks. It verifies the file and
product versions on the staged executable before recording its digest.
The build carries Microsoft's shader compiler, which
`contrib/fetch-shader-compiler.ps1` fetches from NuGet by version and SHA-256.
An isolated runner signs that build. A fresh runner verifies the signature,
tests help and version output outside the checkout, and hashes the signed
bytes. Collection waits for this check, all four Linux smoke tests and,
when enabled, both Mac receipts. It checks each package digest against its
producing job and [stages the release metadata](../contrib/release-metadata.md)
without running the downloads. The `draft` job in
[release.yml](../.github/workflows/release.yml) lists the exact files and the
title. Only the shared workflow it calls can write a
release. It checks the artifact, attests every file and creates a draft
for review.
The workflow does not publish it.

## Windows symbols

The Windows build also uploads `windows-symbols`, holding `eq_client.pdb` and
`SOURCE_COMMIT`. A [crash report](crash-reports.md)'s minidump from the
released executable can only be read with that PDB. It is no part of the
draft, and GitHub deletes it after 90 days: download it when you publish the
release and keep it as long as anyone may run that version.

## Windows signing

Restrict the `windows-signing` environment to protected release tags.
Configure its six [Azure signing variables](https://github.com/eq-p99-tools/release-workflows/tree/7ddbaf6f8aadb267da510fa65cca2803bafb9a9c/actions/sign-windows)
and bind a dedicated GitHub OIDC identity to this environment. Limit Azure
signing rights to the intended Public Trust profile.

The signing runner checks the unsigned build digest before requesting a
timestamped Authenticode signature. A missing or invalid signature blocks
the draft. Verify the published file hashes and GitHub attestations as well
as the executable's publisher and timestamp before running it.

## Mac signing

Restrict `macos-signing` to the protected release tags. Configure the
[Apple credentials](https://github.com/eq-p99-tools/release-workflows/tree/7ddbaf6f8aadb267da510fa65cca2803bafb9a9c/actions/sign-macos)
in that environment. Review the source and unsigned archive digest before
approval. A fresh runner verifies the archive, signs both the app and DMG
with Developer ID, notarizes the image and staples its ticket. Each native
runner verifies the image and copied app with Gatekeeper and checks the
expected team. Require identical installation receipts. Keep the receipts
and intermediate unsigned files out of the public draft.

## Verify the candidate

Download the `ma-release` artifact into an empty directory. Expect
exactly seven files, or eight with macOS enabled. Substitute the full tag, including any RC suffix, for `vX.Y.Z` below. The files are

- `eq-client-vX.Y.Z-x86_64-pc-windows-msvc.exe`
- `eq-client-vX.Y.Z-x86_64-unknown-linux-gnu.AppImage`
- `eq-client-vX.Y.Z-universal-apple-darwin.dmg` only with macOS enabled
- `LICENSE` and `THIRD-PARTY-NOTICES.md` from the source revision
- `SOURCE_COMMIT` containing the full commit ID and a final LF
- `eq-client-release.json` identifying the run, source, tag and every included package
- `SHA256SUMS` covering every preceding file

Compare the revision to the reviewed main commit and the run head.
Verify every checksum and compare each package record to the files,
source, tag and run. Check provenance for each file
using the expected tag, source revision and reviewed shared workflow SHA.
Set `tag` to the full tag including `v`, `revision` to the reviewed client
commit and `shared_sha` to the 40-character pin from that commit's
`.github/workflows/release.yml`. Set `include_macos` to `true` or `false`
according to the reviewed release plan.

```sh
set -eu
set -- "eq-client-${tag}-x86_64-pc-windows-msvc.exe" \
  "eq-client-${tag}-x86_64-unknown-linux-gnu.AppImage" \
  LICENSE \
  THIRD-PARTY-NOTICES.md SOURCE_COMMIT eq-client-release.json SHA256SUMS
case "$include_macos" in
  true) set -- "$@" "eq-client-${tag}-universal-apple-darwin.dmg" ;;
  false) ;;
  *) exit 1 ;;
esac
for file do
  gh attestation verify "$file" --repo eq-p99-tools/eq-client \
    --signer-workflow eq-p99-tools/release-workflows/.github/workflows/draft.yml \
    --signer-digest "$shared_sha" \
    --source-ref "refs/tags/$tag" --source-digest "$revision" \
    --deny-self-hosted-runners
done
```

Confirm the verified invocation matches the selected run. Check the
executable on Windows in a clean folder before promotion. Its
`--version` output must identify the release version, revision and clean
checkout. The player supplies game data separately.

## Promote the same bytes

Use the full tag in the title, such as `Marginal Advantage v0.1.2-rc.1`.
For an RC, verify **Set as a pre-release** stays checked. Share its pins
only with the opt-in Launcher preview index. A stable release requires
a new reviewed version and its own tag and build. Never relabel an RC.

Every draft ends with [the release footer](../.github/RELEASE_FOOTER.md),
which marks the Linux and Mac downloads **unsupported**. Update that file
when platform support changes.

1. Recheck tag resolution and main ancestry. Review the draft notes.
   Include the source, workflow and run links, target, size, digest and
   any validation limits.
2. Download the draft into a fresh directory and compare the complete
   file list, sizes and hashes to the run artifact. Stop on any difference.
3. After approval, publish the unchanged draft. Verify the remote tag and
   compare the public downloads again before sharing a launcher pin.
   Keep launcher update metadata and signing separate from this workflow.

Keep published versions stable. Use a new version for a replacement.
A checksum downloaded alongside a binary needs an independent trust
anchor, such as verified provenance or a digest pinned in a trusted
launcher release.
