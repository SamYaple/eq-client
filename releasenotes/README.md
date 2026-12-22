# Release notes

For a user-facing change, add a Reno file in `releasenotes/notes/` in the
same pull request. The Release notes check previews the wording. Keep the
file in Git and leave `CHANGELOG.md` to the fold command.

## Adding an entry

Run `reno new 6.650-ship-deck-collision` from the repository root, using a
short slug of your own. Keep the generated 16-digit hexadecimal suffix.
Replace the template with only the sections you need. Use `features`,
`fixes` or `other` with a list of Markdown strings. The workflow adds the
outer bullet for each string.

```yaml
features:
  - |-
    You can now stand on a ship's deck during the crossing.
    - Ride ashore when the boat docks.
fixes:
  - "Boarding a boat no longer pushes you under the deck."
```

If a branch still has a pending Markdown entry in `changelog.d/`, move its
bullets into one new Reno file, then remove the superseded Markdown file in
the same change. A nested bullet stays inside its parent's string. Edit
a pending note in place and leave archived notes unchanged.

## Folding

Install Reno in your Python environment with `python3 -m pip install reno`.
This also supplies PyYAML for the fold command. In a separate pull request
with clean, committed notes, run these commands from the repository root.

```console
python3 contrib/fold-changelog.py --check
python3 contrib/fold-changelog.py
```

Review and commit the staged changes. The script adds pending entries under
Unreleased, then moves their files into `releasenotes/notes/archive/` with
their original names. The next fold skips them. Reno tracks the IDs across
these moves, so both pending and folded notes appear once in the release.
