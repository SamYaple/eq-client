# Writing release notes

Add a note in the same pull request as a change players will notice.
Internal changes can skip this step. Leave `CHANGELOG.md` to the fold command.

## Write for the person using the client

Start with what changed for the player. Use one or two short sentences per
bullet. For a new option, say where to find it and whether it starts on.
For a fix, name the symptom and when it happened. If someone must take
action after upgrading, lead with that step.

Use **bold** for labels people can find on screen, **→** for menu paths,
and backticks for commands, filenames and settings. Leave out issue numbers,
commit IDs and implementation details. Keep each bullet understandable on
its own. The release preview groups entries by section.

- **Good** — Press **Alt+Q** to open the **Quest Journal**. You can check
  your quest steps, time left and rewards.
- **Too vague** — Improved quest handling and updated the UI.

## Add a file

From the repository root, run `reno new quest-journal` with a short slug
for your change. Keep the generated suffix. Replace the template with just
the sections you need.

You can also create the file by hand without Reno or PyYAML. Use
`releasenotes/notes/<slug>-<16 lowercase hex digits>.yaml` with a fresh
suffix. For example, `python -c "import secrets; print(secrets.token_hex(8))"`
prints one using only the Python standard library.

Choose `features` for something you can now do, `fixes` for a problem that
went away, and `other` for upgrade instructions, removals and compatibility
changes. Each section holds a list of Markdown strings. The workflow adds
headings and bullets. Quote the whole string if it includes punctuation
that YAML could interpret, such as a colon followed by a space.

For example, `releasenotes/notes/quest-journal-0c8e2825b123d6a4.yaml` could contain just this entry.

```yaml
features:
  - "Press **Alt+Q** to open the **Quest Journal**. You can check your quest steps, time left and rewards."
```

A fix can be as short as this.

```yaml
fixes:
  - "The **Effects** window no longer covers chat when you start with the Velious skin at 800×600."
```

Check the **Release notes** preview on your pull request. Keep the file in
Git after release. Edit a pending note in place and leave archived notes
unchanged. For a later change, create a new file.

If a branch still has a pending Markdown entry in `changelog.d/`, move its
bullets into one new Reno file and remove the superseded Markdown file in
the same change. A nested bullet stays inside its parent’s string.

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
