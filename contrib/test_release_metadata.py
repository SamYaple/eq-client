"""Tests for final package and installed binary metadata."""

import hashlib
import json
import os
import plistlib
import subprocess
import sys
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

    def platform_inputs(self):
        self.app = self.dist.parent / "linux"
        self.app.mkdir()
        (self.app / self.linux).write_bytes(b"portable")
        self.output = self.dist.parent / "verified"
        self.notices = ["LICENSE", "THIRD-PARTY-NOTICES.md"]
        for name in self.notices:
            text = (metadata.ROOT / name).read_bytes().replace(b"\r\n", b"\n")
            (self.dist / name).write_bytes(text.replace(b"\n", b"\r\n"))
        self.windows_files = [self.windows, *self.notices, "SOURCE_COMMIT"]
        self.refresh_windows_sums()
        self.argv = [
            "release_metadata.py",
            "stage",
            "--windows",
            str(self.dist),
            "--linux",
            str(self.app),
            "--tag",
            f"v{self.version}",
            "--source",
            self.commit,
            "--run-id",
            "123",
            "--windows-sha256",
            hashlib.sha256(b"exe").hexdigest().upper(),
            "--linux-sha256",
            hashlib.sha256(b"portable").hexdigest(),
            "--output",
            str(self.output),
        ]

    def refresh_windows_sums(self):
        lines = [
            f"{hashlib.sha256((self.dist / name).read_bytes()).hexdigest()}  {name}\n"
            for name in self.windows_files
        ]
        (self.dist / "SHA256SUMS").write_bytes("".join(lines).encode())

    def stage(self):
        with (
            patch("sys.argv", self.argv),
            patch.object(metadata, "identity", return_value=(self.version, self.commit)),
        ):
            metadata.main()

    def test_stage_binds_both_jobs_to_one_ordered_inventory_without_overwriting(self):
        self.platform_inputs()
        self.stage()
        names = [self.windows, self.linux, *self.notices, "SOURCE_COMMIT", "eq-client-release.json"]
        self.assertCountEqual([p.name for p in self.output.iterdir()], [*names, "SHA256SUMS"])
        for name in names[:-1]:
            folder = self.app if name == self.linux else self.dist
            self.assertEqual((self.output / name).read_bytes(), (folder / name).read_bytes())
        expected = self.collect(dist=self.output, targets=[WINDOWS, LINUX])
        self.assertEqual(
            (self.output / names[-1]).read_bytes(), (json.dumps(expected, indent=2) + "\n").encode()
        )
        lines = [
            f"{hashlib.sha256((self.output / name).read_bytes()).hexdigest()}  {name}\n"
            for name in names
        ]
        self.assertEqual((self.output / "SHA256SUMS").read_bytes(), "".join(lines).encode())
        with self.assertRaises(FileExistsError):
            self.stage()

    def mac_inputs(self):
        self.platform_inputs()
        self.mac_dir = self.dist.parent / "macos"
        self.mac_dir.mkdir()
        record = self.mac_record()
        (self.dist / self.mac).rename(self.mac_dir / self.mac)
        self.receipt = self.mac_dir / "mac-record.json"
        metadata.write_record(self.receipt, record)
        self.argv.extend(
            [
                "--macos", str(self.mac_dir),
                "--macos-sha256", hashlib.sha256(b"final DMG").hexdigest(),
                "--mac-record-sha256", hashlib.sha256(self.receipt.read_bytes()).hexdigest(),
            ]
        )
        return record

    def test_stage_binds_the_installed_app_to_the_dmg_without_shipping_the_receipt(self):
        record = self.mac_inputs()
        self.stage()
        manifest = "eq-client-release.json"
        names = [self.windows, self.linux, self.mac, *self.notices, "SOURCE_COMMIT", manifest]
        self.assertCountEqual([p.name for p in self.output.iterdir()], [*names, "SHA256SUMS"])
        self.assertEqual((self.output / self.mac).read_bytes(), b"final DMG")
        expected = self.collect(dist=self.output, targets=[WINDOWS, LINUX, MAC], record=record)
        self.assertEqual(json.loads((self.output / manifest).read_bytes()), expected)
        sums = "".join(
            f"{hashlib.sha256((self.output / name).read_bytes()).hexdigest()}  {name}\n"
            for name in names
        )
        self.assertEqual((self.output / "SHA256SUMS").read_bytes(), sums.encode())

    def test_stage_refuses_partial_or_substituted_mac_inputs(self):
        record = self.mac_inputs()
        full = self.argv.copy()
        for index in range(len(full) - 6, len(full), 2):
            self.argv = full.copy()
            del self.argv[index : index + 2]
            with self.subTest(missing=full[index]), self.assertRaises(ValueError):
                self.stage()
            self.assertFalse(self.output.exists())
        self.argv = full
        extra = self.mac_dir / "unexpected"
        extra.touch()
        with self.assertRaises(ValueError):
            self.stage()
        extra.unlink()
        record["executable"]["sha256"] = "b" * 64
        self.receipt.write_text(json.dumps(record), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "record differs"):
            self.stage()
        # Even a matching receipt for a different package cannot override the DMG job digest.
        (self.mac_dir / self.mac).write_bytes(b"another DMG")
        record["package"] = metadata.package(self.mac_dir, "v2.3.4", MAC)
        self.receipt.write_text(json.dumps(record), encoding="utf-8")
        self.argv[-1] = hashlib.sha256(self.receipt.read_bytes()).hexdigest()
        with self.assertRaisesRegex(ValueError, "package differs"):
            self.stage()
        self.assertFalse(self.output.exists())

    def test_stage_rejects_substitution_even_with_updated_artifact_checksums(self):
        self.platform_inputs()
        for path in (self.dist / self.windows, self.app / self.linux, self.dist / "LICENSE"):
            with self.subTest(path=path):
                original = path.read_bytes()
                path.write_bytes(b"substituted")
                self.refresh_windows_sums()
                with self.assertRaises(ValueError):
                    self.stage()
                self.assertFalse(self.output.exists())
                path.write_bytes(original)
                self.refresh_windows_sums()

    def test_stage_rejects_missing_extra_or_inconsistent_inputs(self):
        self.platform_inputs()
        for folder in (self.app, self.dist):
            extra = folder / "extra"
            extra.write_bytes(b"unexpected")
            with self.assertRaises(ValueError):
                self.stage()
            extra.unlink()
        (self.dist / "SHA256SUMS").write_bytes(b"wrong")
        with self.assertRaises(ValueError):
            self.stage()
        self.refresh_windows_sums()
        (self.app / self.linux).unlink()
        with self.assertRaises(ValueError):
            self.stage()
        self.assertFalse(self.output.exists())

    def test_rc_metadata_preserves_the_candidate_number_across_all_packages(self):
        original = self.dist / self.windows
        self.version = "2.3.4-rc.12"
        self.windows = "eq-client-v2.3.4-rc.12-x86_64-pc-windows-msvc.exe"
        self.linux = "eq-client-v2.3.4-rc.12-x86_64-unknown-linux-gnu.AppImage"
        self.mac = "eq-client-v2.3.4-rc.12-universal-apple-darwin.dmg"
        original.rename(self.dist / self.windows)
        self.mac_inputs()
        for wrong in ("v2.3.4", "v2.3.4-rc.1"):
            with self.subTest(tag=wrong), self.assertRaisesRegex(ValueError, "tag"):
                self.collect(version=self.version, tag=wrong)
        self.stage()
        doc = json.loads((self.output / "eq-client-release.json").read_bytes())
        self.assertEqual(doc["version"], "2.3.4-rc.12")
        self.assertEqual(doc["tag"], "v2.3.4-rc.12")
        self.assertEqual([a["name"] for a in doc["assets"]], [self.windows, self.linux, self.mac])

    def test_checkout_version_must_be_inherited_and_canonical(self):
        manifest = self.dist / "Cargo.toml"
        client = self.dist / "apps/eq-client/Cargo.toml"
        client.parent.mkdir(parents=True)
        manifest.write_text('[workspace.package]\nversion = "2.3.4"\n')
        client.write_text("[package]\nversion.workspace = true\n")
        with patch("subprocess.check_output", return_value=self.commit):
            self.assertEqual(metadata.identity(self.dist), (self.version, self.commit))
            for version in ("2.3.4-rc.1", "0.1.2-rc.10"):
                manifest.write_text(f'[workspace.package]\nversion = "{version}"\n')
                self.assertEqual(metadata.identity(self.dist), (version, self.commit))
            for version in ("02.3.4", "2.3.4-rc.01", "2.3.4-rc1", "2.3.4-rc.",
                            "2.3.4-RC.1", "2.3.4-beta.1", "2.3.4-rc.1+build"):
                manifest.write_text(f'[workspace.package]\nversion = "{version}"\n')
                with self.subTest(version=version), self.assertRaises(ValueError):
                    metadata.identity(self.dist)
            manifest.write_text('[workspace.package]\nversion = "2.3.4"\n')
            client.write_text('[package]\nversion = "2.3.4"\n')
            with self.assertRaises(ValueError):
                metadata.identity(self.dist)

    def test_mac_bundle_uses_numeric_fields_and_keeps_full_release_identity(self):
        app = self.dist / "apps/eq-client"
        app.mkdir(parents=True)
        (app / "Cargo.toml").write_text("[package]\nversion.workspace = true\n")
        env = dict(os.environ, PYTHONPATH=str(metadata.ROOT), MACOSX_DEPLOYMENT_TARGET="13.0")
        for version in ("2.3.4", "2.3.4-rc.12"):
            (self.dist / "Cargo.toml").write_text(f'[workspace.package]\nversion = "{version}"\n')
            result = subprocess.check_output(
                [sys.executable, "-B", "-m", "contrib.macos.info", "Info.plist"],
                cwd=self.dist, env=env, text=True,
            )
            self.assertEqual(result.strip(), version)
            info = plistlib.loads((self.dist / "Info.plist").read_bytes())
            self.assertEqual(info["CFBundleShortVersionString"], "2.3.4")
            self.assertEqual(info["CFBundleVersion"], "2.3.4")
            self.assertEqual(info["MAClientVersion"], version)
