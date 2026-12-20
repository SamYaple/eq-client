# Publishing a Windows client release

Use **Actions → Release candidate → Run workflow** on reviewed `main`.
Enter the proposed tag, for example `v0.2.0`. The version must match
the workspace package version. The workflow rejects existing tags.
Record the run URL and its full source revision. A release uses one
successful run for both validation and packaging.

Every release requires both platforms in the on-demand CI suite, even
when the download targets Windows alone. Windows runs
`contrib/check.ps1 -Test`, including formatting and documentation.
Windows and Linux each run locked strict Clippy and the full workspace
tests, then check and test the movement crate independently. Record any
ignored probes separately, including their installation or display
requirements and whether they ran.

Only after both platforms pass can a separate Windows runner build the
locked release executable and test its help and version output outside
the checkout. Attestation requires all three jobs to pass. The workflow
has no release publishing permission.

## Verify the candidate

Download the `windows-x64` artifact into an empty directory. Expect
exactly five files. For tag `vX.Y.Z` these are

- `eq-client-vX.Y.Z-x86_64-pc-windows-msvc.exe`
- `LICENSE` and `THIRD-PARTY-NOTICES.md` from the source revision
- `SOURCE_COMMIT` containing the full commit ID and a final LF
- `SHA256SUMS` covering the preceding four files

Compare the revision to the reviewed main commit and the run head.
Verify all four checksums. For the executable, `SHA256SUMS` and
`SOURCE_COMMIT`, verify GitHub provenance with the expected revision
from the run. The example uses shell variables `file` and `revision`.

```sh
gh attestation verify "$file" --repo eq-p99-tools/eq-client \
  --signer-workflow eq-p99-tools/eq-client/.github/workflows/release.yml \
  --source-ref refs/heads/main --source-digest "$revision" \
  --deny-self-hosted-runners
```

A branch can change its own workflow guard, so require the exact
`--source-ref`, `--source-digest` and `--signer-workflow` above and never
promote a candidate that fails verification.

Confirm the verified invocation matches the selected run. Check the
executable on Windows in a clean folder before promotion. Its
`--version` output must identify the release version, revision and clean
checkout. The player supplies game data separately.

## Promote the same bytes

1. Recheck tag availability and ancestry on main. Create a GitHub release
   draft targeting the full revision. Include the source, workflow and run
   links, target, size, digest and any validation limits in the notes.
2. Upload only the five verified files. Download the draft into a fresh
   directory and compare the complete file list, byte sizes and hashes to
   the run artifact. Stop on any difference.
3. After approval, publish the unchanged draft. Verify the remote tag
   resolves to the expected revision and repeat the comparisons on the
   public downloads before sharing a launcher pin.

Keep published versions stable. Use a new version for a replacement.
A checksum downloaded alongside a binary needs an independent trust
anchor, such as verified provenance or a digest pinned in a trusted
launcher release.
