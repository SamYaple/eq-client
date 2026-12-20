# Publishing Marginal Advantage

Marginal Advantage releases for **macOS and Linux are unsupported** while
development continues. List only the downloads included in each version.
The tag workflow prepares the signed Windows executable and the
[Linux AppImage](../contrib/appimage/README.md). The
[macOS disk image](../contrib/macos/README.md) remains a separate rehearsal.

## Before enabling tag releases

Protect `v*` tags with a GitHub ruleset. Restrict creation to approved
release maintainers and prevent changes and deletion. A tag can otherwise
select a commit with a modified workflow. Review changes to shared workflow
and signing pins together, including Dependabot updates. Use the same full
commit SHA for all three calls.

## Build a candidate

Review the intended commit on `main` and record its full revision. Confirm
that `apps/eq-client` inherits the workspace version. Push a new stable
`vX.Y.Z` tag on that commit matching the workspace version. The tag push
starts **Release candidate**. Record the run URL and confirm the tag and
run resolve to the reviewed commit.

Run the full suite for each platform being packaged. The Windows job
requires `contrib/check.ps1 -Test`, including formatting and documentation.
The Linux AppImage workflow runs the Linux checks before packaging.
The two packages ship together. A failure on either platform, including
any Linux smoke test, blocks the entire draft.
Both platforms run locked strict Clippy and the full workspace tests,
then check and test the movement crate independently. Record ignored
probes and their installation or display requirements separately.

The Windows build waits for the Windows checks. It verifies the file and
product versions on the staged executable before recording its digest.
An isolated runner signs that build. A fresh runner verifies the signature,
tests help and version output outside the checkout, and hashes the signed
bytes. Collection waits for this check and all four Linux smoke tests.
It checks the package digests against the Windows signing and Linux
packaging jobs and [stages the release metadata](../contrib/release-metadata.md)
without running the downloads. Only the shared draft job can write a
release. It checks the artifact, attests all seven files and creates a
draft for review.
The workflow does not publish it.

## Windows signing

Restrict the `windows-signing` environment to protected release tags.
Configure its six [Azure signing variables](https://github.com/eq-p99-tools/release-workflows/tree/553e06509f8358f06b87410b7ebf260cc5bbc2e3/actions/sign-windows)
and bind a dedicated GitHub OIDC identity to this environment. Limit Azure
signing rights to the intended Public Trust profile.

The signing runner checks the unsigned build digest before requesting a
timestamped Authenticode signature. A missing or invalid signature blocks
the draft. Verify the published file hashes and GitHub attestations as well
as the executable's publisher and timestamp before running it.

## Verify the candidate

Download the `ma-release` artifact into an empty directory. Expect
exactly seven files. For tag `vX.Y.Z` these are

- `eq-client-vX.Y.Z-x86_64-pc-windows-msvc.exe`
- `eq-client-vX.Y.Z-x86_64-unknown-linux-gnu.AppImage`
- `LICENSE` and `THIRD-PARTY-NOTICES.md` from the source revision
- `SOURCE_COMMIT` containing the full commit ID and a final LF
- `eq-client-release.json` identifying the run, source, tag and both binaries
- `SHA256SUMS` covering the preceding six files

Compare the revision to the reviewed main commit and the run head.
Verify all six checksums and compare both package records to the files,
source, tag and run. Check provenance for each of the seven files
using the expected tag, source revision and reviewed shared workflow SHA.
Set `tag` to the full tag including `v`, `revision` to the reviewed client
commit and `shared_sha` to the 40-character pin from that commit's
`.github/workflows/release.yml`.

```sh
set -eu
for file in "eq-client-${tag}-x86_64-pc-windows-msvc.exe" \
  "eq-client-${tag}-x86_64-unknown-linux-gnu.AppImage" LICENSE \
  THIRD-PARTY-NOTICES.md SOURCE_COMMIT eq-client-release.json SHA256SUMS
do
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

Use `Marginal Advantage vX.Y.Z` for the release title. When a release includes
either platform, mark each affected download **unsupported** and include
this notice in the release notes.

> macOS and Linux builds are unsupported while development continues.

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
