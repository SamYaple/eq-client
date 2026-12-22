"""Exercise the fold and its staging behavior in a disposable Git repository."""

import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


class FoldChangelog(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.pending = self.root / "releasenotes" / "notes"
        self.pending.mkdir(parents=True)
        self.archive = self.pending / "archive"
        self.log = self.root / "CHANGELOG.md"
        self.log.write_text("# News\n\n## Unreleased\n\n## Prior\n", encoding="utf-8")
        self.note = self.pending / "6.650-ship-0123456789abcdef.yaml"
        self.note.write_text(
            "features:\n  - |-\n    Stand on the ship’s deck.\n    - Ride ashore.\n"
            "fixes:\n  - 'Keep your balance: boats now rock.'\n", encoding="utf-8"
        )
        (self.pending.parent / "README.md").write_text("Instructions\n", encoding="utf-8")
        (self.root / "contrib").mkdir()
        self.script = self.root / "contrib" / "fold-changelog.py"
        shutil.copyfile(Path(__file__).with_name(self.script.name), self.script)
        self.git("init", "-q")
        self.git("config", "core.hooksPath", "no-hooks")
        self.git("config", "core.autocrlf", "false")
        self.git("add", ".")
        self.git("-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                 "commit", "-qm", "Fixture", "--no-gpg-sign")

    def git(self, *args):
        return subprocess.check_output(["git", *args], cwd=self.root)

    def fold(self, *args, success=True):
        result = subprocess.run(
            [sys.executable, str(self.script), *args], cwd=self.root, capture_output=True
        )
        self.assertEqual(result.returncode == 0, success, result.stderr)
        return result.stdout

    def test_archives_once_and_preserves_existing_entries(self):
        self.archive.mkdir()
        prior = self.archive / "old-0e444479e3dabe72.yaml"
        prior.write_bytes(b"- Old entry.\n")
        original = self.note.read_bytes()
        self.assertIn(self.note.name.encode(), self.fold("--check"))
        self.assertTrue(self.note.exists())
        self.fold()
        self.assertFalse(self.note.exists())
        self.assertEqual((self.archive / self.note.name).read_bytes(), original)
        self.assertTrue((self.pending.parent / "README.md").exists())
        self.assertEqual(self.git("show", ":releasenotes/notes/archive/" + self.note.name), original)
        folded = self.git("show", ":CHANGELOG.md")
        self.assertEqual(
            folded.decode().splitlines(),
            ["# News", "", "## Unreleased", "", "- Stand on the ship’s deck.", "  - Ride ashore.",
             "- Keep your balance: boats now rock.", "", "## Prior"],
        )
        self.assertEqual(self.fold("--check"), b"")
        self.fold()
        self.assertEqual(self.git("show", ":CHANGELOG.md"), folded)
        self.assertEqual(prior.read_bytes(), b"- Old entry.\n")

    def test_legacy_markdown_is_not_silently_skipped(self):
        old = self.root / "changelog.d"
        old.mkdir()
        (old / "late.md").write_text("- Late addition.\n", encoding="utf-8")
        self.fold(success=False)
        self.assertTrue(self.note.exists())

    def test_invalid_note_or_reused_uid_does_not_move_files(self):
        for name, data in (("different-0123456789abcdef.yaml", b"other: [duplicate]"),
                           ("broken-1a23456789abcdef.yaml", b"features: missing list")):
            extra = self.pending / name
            extra.write_bytes(data)
            self.git("add", ".")
            self.git("-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                     "commit", "-qm", "Extra", "--no-gpg-sign")
            self.fold(success=False)
            self.assertTrue(self.note.exists())
            self.assertFalse(self.archive.exists())
            extra.unlink()

    def test_collision_or_uncommitted_changes_stop_before_writing(self):
        original = self.log.read_bytes()
        self.archive.mkdir()
        prior = self.archive / self.note.name
        prior.write_bytes(b"Keep me")
        self.fold(success=False)
        self.assertEqual(prior.read_bytes(), b"Keep me")
        prior.unlink()
        extra = self.pending / "other-7337535752372743.yaml"
        extra.write_bytes(b"- Another entry.\n")
        self.fold(success=False)
        extra.unlink()
        self.note.write_bytes(b"- Uncommitted edit.\n")
        self.fold(success=False)
        self.git("add", ".")
        self.fold(success=False)
        self.assertEqual(self.note.read_bytes(), b"- Uncommitted edit.\n")
        self.assertEqual(self.log.read_bytes(), original)
        self.assertFalse(prior.exists())


if __name__ == "__main__":
    unittest.main()
