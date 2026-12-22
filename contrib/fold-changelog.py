#!/usr/bin/env python3
"""Fold Reno notes from releasenotes/notes/ into CHANGELOG.md.

Add a YAML note in the same pull request as the change. This script places
the pending entries under Unreleased, newest first, and archives the files
without changing their Reno identifiers. Run on an up-to-date main branch
in a pull request of its own. Requires PyYAML (installed with Reno).

    python3 contrib/fold-changelog.py          # fold and stage
    python3 contrib/fold-changelog.py --check  # list fragments, change nothing
"""

import os
import re
import subprocess
import sys
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parent.parent
FRAGMENTS = ROOT / "releasenotes" / "notes"
ARCHIVE = FRAGMENTS / "archive"
CHANGELOG = ROOT / "CHANGELOG.md"
HEADING = re.compile(r"^## \[?Unreleased\]?[ \t]*$", re.MULTILINE)


def added_at(path: Path) -> int:
    """Commit time of the commit that added the fragment.

    An uncommitted fragment sorts as the newest; folding refuses it anyway.
    """
    out = subprocess.run(
        ["git", "log", "--diff-filter=A", "--format=%ct", "-1", "--", str(path)],
        cwd=ROOT, capture_output=True, text=True, check=True,
    ).stdout.strip()
    return int(out) if out else sys.maxsize


def fragments() -> list[Path]:
    if any(p.name != "README.md" for p in (ROOT / "changelog.d").glob("*.md")):
        sys.exit("Convert pending changelog.d Markdown to YAML. See releasenotes/README.md.")
    found = list(FRAGMENTS.glob("*.yaml"))
    # Newest first, matching the order entries were added to CHANGELOG.md.
    return sorted(found, key=lambda p: (added_at(p), p.name), reverse=True)


def check_archive(found: list[Path]) -> None:
    for directory in (FRAGMENTS, ARCHIVE):
        if os.path.lexists(directory) and (
            not directory.is_dir() or directory.resolve() != directory
        ):
            sys.exit(f"Expected a regular directory at {directory.relative_to(ROOT)}")
    seen = {p.stem[-16:] for p in ARCHIVE.glob("*.yaml")}
    for path in found:
        uid = path.stem[-16:]
        if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]*-[0-9a-f]{16}\.yaml", path.name):
            sys.exit(f"Expected a Reno filename with a 16-digit hex ID: {path.name}")
        if uid in seen or os.path.lexists(ARCHIVE / path.name):
            sys.exit(f"Duplicate Reno ID in {path.name}")
        seen.add(uid)
    # Unlike git rm, git mv accepts local edits. Never stage someone else's
    # work or fold bytes that differ from the committed fragment.
    files = [CHANGELOG, *found]
    if any(path.is_symlink() or not path.is_file() for path in files):
        sys.exit("Expected regular changelog files")
    changes = subprocess.run(
        ["git", "--literal-pathspecs", "status", "--porcelain", "--",
         *[p.relative_to(ROOT).as_posix() for p in files]],
        cwd=ROOT, capture_output=True, check=True,
    ).stdout
    if changes:
        sys.exit("Commit changelog changes before folding (nothing was changed)")


def bullets(path: Path) -> list[str]:
    try:
        note = yaml.safe_load(path.read_text(encoding="utf-8"))
    except yaml.YAMLError as error:
        sys.exit(f"Invalid YAML in {path.name}: {error}")
    if not isinstance(note, dict) or not note or note.keys() - {"features", "fixes", "other"}:
        sys.exit(f"Expected features, fixes or other in {path.name}")
    result = []
    for items in note.values():
        if not isinstance(items, list) or not items:
            sys.exit(f"Expected a list of entries in {path.name}")
        for item in items:
            if not isinstance(item, str) or not item.strip():
                sys.exit(f"Expected a nonempty Markdown string in {path.name}")
            result.append("- " + item.strip().replace("\n", "\n  "))
    return result


def main() -> int:
    found = fragments()
    if "--check" in sys.argv[1:]:
        for path in found:
            print(path.relative_to(ROOT))
        return 0
    if not found:
        print("No fragments to fold.")
        return 0
    untracked = [
        path.relative_to(ROOT)
        for path in found
        if subprocess.run(
            ["git", "ls-files", "--error-unmatch", "--", str(path)],
            cwd=ROOT, capture_output=True,
        ).returncode
        != 0
    ]
    if untracked:
        names = ", ".join(str(path) for path in untracked)
        sys.exit(f"Commit these fragments before folding (nothing was changed): {names}")
    check_archive(found)
    text = CHANGELOG.read_text(encoding="utf-8")
    heading = HEADING.search(text)
    if heading is None:
        sys.exit("CHANGELOG.md has no Unreleased heading")
    entries = [line for path in found for line in bullets(path)]
    insert_at = heading.end()
    rest = text[insert_at:].lstrip("\n")
    joined = "\n".join(entries) + "\n"
    if rest.startswith("#"):
        joined += "\n"  # keep a blank line before the next heading
    folded = text[:insert_at] + "\n\n" + joined + rest
    ARCHIVE.mkdir(exist_ok=True)
    subprocess.run(
        ["git", "mv", "--", *[p.relative_to(ROOT).as_posix() for p in found],
         ARCHIVE.relative_to(ROOT).as_posix()],
        cwd=ROOT, check=True,
    )
    CHANGELOG.write_text(folded, encoding="utf-8")
    subprocess.run(["git", "add", "--", str(CHANGELOG)], cwd=ROOT, check=True)
    print(f"Folded {len(found)} fragment(s) into CHANGELOG.md.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
