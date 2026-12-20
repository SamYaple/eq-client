"""Tests for final package and installed binary metadata."""

import hashlib
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import release_metadata as metadata
from release_metadata import LINUX, MAC, MAC_EXE, WINDOWS


class ReleaseMetadata(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.dist = Path(folder.name) / "final files"
        self.dist.mkdir()
        self.version = "2.3.4"
        self.commit = "a" * 40
        (self.dist / "SOURCE_COMMIT").write_bytes((self.commit + "\n").encode())
        self.windows = "eq-client-v2.3.4-x86_64-pc-windows-msvc.exe"
        self.linux = "eq-client-v2.3.4-x86_64-unknown-linux-gnu.AppImage"
        self.mac = "eq-client-v2.3.4-universal-apple-darwin.dmg"
        self.installed = Path(folder.name) / "Installed apps"
        self.params = dict(
            dist=self.dist,
            version=self.version,
            commit=self.commit,
            tag="v2.3.4",
            source=self.commit,
            run_id="123",
            targets=[WINDOWS],
        )
        (self.dist / self.windows).write_bytes(b"exe")

    def collect(self, **changes):
        return metadata.collect(**(self.params | changes))

    def mac_record(self):
        (self.dist / self.mac).write_bytes(b"final DMG")
        binary = self.installed / MAC_EXE
        binary.parent.mkdir(parents=True)
        binary.write_bytes(b"signed universal")
        return metadata.mac_record(self.dist, self.installed, self.version, self.commit)

    def test_universal_app_has_one_binary_hash_and_portable_downloads_keep_their_bytes(self):
        record = self.mac_record()
        (self.dist / self.linux).write_bytes(b"portable")
        result = self.collect(targets=[MAC, LINUX, WINDOWS], record=record)
        windows, linux, mac = result["assets"]
        for asset, name, data in (
            (windows, self.windows, b"exe"),
            (linux, self.linux, b"portable"),
        ):
            self.assertEqual(asset["name"], name)
            self.assertEqual(asset["triples"], [asset["target"]])
            self.assertEqual(
                asset["executable"],
                {"path": name, "size": len(data), "sha256": hashlib.sha256(data).hexdigest()},
            )
        self.assertEqual(mac["triples"], ["aarch64-apple-darwin", "x86_64-apple-darwin"])
        self.assertEqual(mac["name"], self.mac)
        self.assertEqual(mac["size"], 9)
        self.assertEqual(mac["sha256"], hashlib.sha256(b"final DMG").hexdigest())
        self.assertEqual(
            mac["executable"],
            {
                "path": MAC_EXE,
                "size": 16,
                "sha256": hashlib.sha256(b"signed universal").hexdigest(),
            },
        )

    def test_rejects_missing_mismatched_or_invalid_mac_evidence(self):
        record = self.mac_record()
        with self.assertRaises(ValueError):
            self.collect(record=record)
        invalid_records = [None, record | {"commit": "b" * 40}]
        for key, value in (("path", "../other"), ("sha256", "weak"), ("size", True)):
            invalid_records.append(record | {"executable": record["executable"] | {key: value}})
        for invalid in invalid_records:
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                self.collect(targets=[MAC], record=invalid)
        (self.dist / self.mac).write_bytes(b"other DMG")
        with self.assertRaisesRegex(ValueError, "disk image"):
            self.collect(targets=[MAC], record=record)

    def test_rejects_bad_identity_incomplete_inputs_and_ambiguous_targets(self):
        for change in (
            dict(tag="v2.3.5"),
            dict(source="b" * 40),
            dict(run_id="0"),
            dict(targets=[]),
            dict(targets=[WINDOWS, WINDOWS]),
            dict(targets=["../outside"]),
            dict(targets=[WINDOWS, LINUX]),
        ):
            with self.subTest(change=change), self.assertRaises(ValueError):
                self.collect(**change)
        (self.dist / self.windows).write_bytes(b"")
        with self.assertRaisesRegex(ValueError, "empty file"):
            self.collect()
        (self.dist / "SOURCE_COMMIT").write_bytes(b"another source\n")
        with self.assertRaisesRegex(ValueError, "staged source"):
            self.collect()

    def test_command_emits_only_requested_assets_and_never_replaces_an_output(self):
        output = self.dist / "eq-client-release.json"
        argv = [
            "release_metadata.py",
            "collect",
            "--dist",
            str(self.dist),
            "--output",
            str(output),
            "--target",
            WINDOWS,
            "--tag",
            "v2.3.4",
            "--source",
            self.commit,
            "--run-id",
            "123",
        ]
        with (
            patch("sys.argv", argv),
            patch.object(metadata, "identity", return_value=(self.version, self.commit)),
        ):
            metadata.main()
            first = output.read_bytes()
            with self.assertRaises(FileExistsError):
                metadata.main()
        self.assertEqual(first, output.read_bytes())
        self.assertNotIn(b"\r", first)
        doc = json.loads(first)
        self.assertEqual([a["target"] for a in doc.pop("assets")], [WINDOWS])
        self.assertEqual(
            doc,
            {
                "schema": 1,
                "product": "eq-client",
                "version": "2.3.4",
                "tag": "v2.3.4",
                "commit": self.commit,
                "run_id": "123",
            },
        )

    def test_checkout_version_must_be_inherited_and_numeric(self):
        manifest = self.dist / "Cargo.toml"
        client = self.dist / "apps/eq-client/Cargo.toml"
        client.parent.mkdir(parents=True)
        manifest.write_text('[workspace.package]\nversion = "2.3.4"\n')
        client.write_text("[package]\nversion.workspace = true\n")
        with patch("subprocess.check_output", return_value=self.commit):
            self.assertEqual(metadata.identity(self.dist), (self.version, self.commit))
            manifest.write_text('[workspace.package]\nversion = "2.3.4-rc.1"\n')
            with self.assertRaises(ValueError):
                metadata.identity(self.dist)
            manifest.write_text('[workspace.package]\nversion = "2.3.4"\n')
            client.write_text('[package]\nversion = "2.3.4"\n')
            with self.assertRaises(ValueError):
                metadata.identity(self.dist)
