# Publishing a Windows client release

## Before enabling tag releases

Protect `v*` tags with a GitHub ruleset. Restrict creation to approved
release maintainers and prevent changes and deletion. A tag can otherwise
select a commit with a modified workflow. Review changes to both reusable
workflow pins together, including Dependabot updates. Use the same full
commit SHA for both calls.

## Build a candidate

Review the intended commit on `main` and record its full revision. Confirm
that `apps/eq-client` inherits the workspace version. Push a new stable
`vX.Y.Z` tag on that commit matching the workspace version. The tag push
starts **Release candidate**. Record the run URL and confirm the tag and
run resolve to the reviewed commit.

Every release requires both platforms in the on-demand CI suite, even
when the download targets Windows alone. Windows runs
`contrib/check.ps1 -Test`, including formatting and documentation.
Windows and Linux each run locked strict Clippy and the full workspace
tests, then check and test the movement crate independently. Record any
ignored probes separately, including their installation or display
requirements and whether they ran.

Only after both platforms pass can a separate Windows runner build the
locked release executable and test its help and version output outside
the checkout. Only the shared draft job can write a release. It checks
the artifact, attests all five files and creates a draft for review.
The workflow does not publish it.

## Verify the candidate

Download the `windows-x64` artifact into an empty directory. Expect
exactly five files. For tag `vX.Y.Z` these are

- `eq-client-vX.Y.Z-x86_64-pc-windows-msvc.exe`
- `LICENSE` and `THIRD-PARTY-NOTICES.md` from the source revision
- `SOURCE_COMMIT` containing the full commit ID and a final LF
- `SHA256SUMS` covering the preceding four files

Compare the revision to the reviewed main commit and the run head.
Verify all four checksums. Check provenance for each of the five files
using the expected tag, source revision and reviewed shared workflow SHA.
Set `tag` to the full tag including `v`, `revision` to the reviewed client
commit and `shared_sha` to the 40-character pin from that commit's
`.github/workflows/release.yml`.

```sh
set -eu
for file in "eq-client-${tag}-x86_64-pc-windows-msvc.exe" LICENSE \
  THIRD-PARTY-NOTICES.md SOURCE_COMMIT SHA256SUMS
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
