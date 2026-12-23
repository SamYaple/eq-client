"""Measure final release files without running them. Requires Python 3.11+."""

import argparse
import hashlib
import json
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
WINDOWS = "x86_64-pc-windows-msvc"
LINUX = "x86_64-unknown-linux-gnu"
MAC = "universal-apple-darwin"
MAC_EXE = "Marginal Advantage.app/Contents/MacOS/eq-client"
SUFFIX = {WINDOWS: "exe", LINUX: "AppImage", MAC: "dmg"}
NUMBER = r"(?:0|[1-9][0-9]*)"
VERSION = rf"{NUMBER}\.{NUMBER}\.{NUMBER}(?:-rc\.{NUMBER})?"


def client_version(root):
    package = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
    client = tomllib.loads((root / "apps/eq-client/Cargo.toml").read_text(encoding="utf-8"))
    version = package["workspace"]["package"]["version"]
    if client["package"]["version"] != {"workspace": True} or not re.fullmatch(VERSION, version):
        raise ValueError("expected an inherited X.Y.Z or X.Y.Z-rc.N client version")
    return version


def identity(root):
    version = client_version(root)
    commit = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root, text=True).strip()
    if not re.fullmatch(r"[0-9a-f]{40}", commit):
        raise ValueError("expected a full source commit")
    return version, commit


def require_file(path):
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"expected a regular file at {path}")


def measure(path):
    require_file(path)
    digest = hashlib.sha256()
    size = 0
    with path.open("rb") as data:
        for chunk in iter(lambda: data.read(1024 * 1024), b""):
            digest.update(chunk)
            size += len(chunk)
    if not size:
        raise ValueError(f"empty file at {path}")
    return {"size": size, "sha256": digest.hexdigest()}


def filename(tag, target):
    return f"eq-client-{tag}-{target}.{SUFFIX[target]}"


def package(dist, tag, target):
    name = filename(tag, target)
    triples = [target] if target != MAC else ["aarch64-apple-darwin", "x86_64-apple-darwin"]
    return {
        "target": target,
        "triples": triples,
        "format": SUFFIX[target].lower(),
        "name": name,
        **measure(dist / name),
    }


def mac_record(dist, installed, version, commit):
    # Called by the Mac verifier while its checked, post-eject copy still exists.
    return {
        "commit": commit,
        "package": package(dist, f"v{version}", MAC),
        "executable": {"path": MAC_EXE, **measure(installed / MAC_EXE)},
    }


def mac_executable(record, asset, commit):
    if record["commit"] != commit or record["package"] != asset:
        raise ValueError("Mac verification belongs to a different source or disk image")
    exe = record["executable"]
    if (
        exe["path"] != MAC_EXE
        or type(exe["size"]) is not int
        or exe["size"] < 1
        or not re.fullmatch(r"[0-9a-f]{64}", exe["sha256"])
    ):
        raise ValueError("invalid installed Mac executable record")
    return {"path": MAC_EXE, "size": exe["size"], "sha256": exe["sha256"]}


def collect(dist, version, commit, tag, source, run_id, targets, record=None):
    if tag != f"v{version}" or source != commit:
        raise ValueError("tag or source differs from the checkout")
    marker = dist / "SOURCE_COMMIT"
    if (
        marker.is_symlink()
        or not marker.is_file()
        or marker.read_bytes() != (commit + "\n").encode("ascii")
    ):
        raise ValueError("staged source differs from the checkout")
    if not re.fullmatch(r"[1-9][0-9]*", run_id):
        raise ValueError("expected a positive decimal run ID")
    if not targets or len(set(targets)) != len(targets) or not set(targets) <= SUFFIX.keys():
        raise ValueError("expected distinct supported release targets")
    if (MAC in targets) != (record is not None):
        raise ValueError("supply a Mac verification record exactly when releasing a DMG")
    assets = []
    for target in SUFFIX:
        if target not in targets:
            continue
        asset = package(dist, tag, target)
        if target == MAC:
            asset["executable"] = mac_executable(record, asset, commit)
        else:
            # The downloaded EXE or AppImage is itself the installed executable.
            asset["executable"] = {
                "path": asset["name"],
                "size": asset["size"],
                "sha256": asset["sha256"],
            }
        assets.append(asset)
    return {
        "schema": 1,
        "product": "eq-client",
        "version": version,
        "tag": tag,
        "commit": commit,
        "run_id": run_id,
        "assets": assets,
    }


def checksums(entries):
    return "".join(f"{digest}  {name}\n" for name, digest in entries).encode("ascii")


def stage(args, version, commit):
    """Combine verified jobs in a fresh directory without executing their files."""
    exe = filename(f"v{version}", WINDOWS)
    app = filename(f"v{version}", LINUX)
    notices = ["LICENSE", "THIRD-PARTY-NOTICES.md"]
    windows = [exe, *notices, "SOURCE_COMMIT"]
    inputs = [(args.windows, [*windows, "SHA256SUMS"]), (args.linux, [app])]
    packages = [
        (WINDOWS, args.windows, exe, args.windows_sha256),
        (LINUX, args.linux, app, args.linux_sha256),
    ]
    mac_inputs = (args.macos, args.macos_sha256, args.mac_record_sha256)
    if any(value is not None for value in mac_inputs):
        if not all(mac_inputs):
            raise ValueError("Mac staging requires the image and both verification digests")
        dmg = filename(f"v{version}", MAC)
        inputs.append((args.macos, [dmg, "mac-record.json"]))
        packages.append((MAC, args.macos, dmg, args.macos_sha256))
    for folder, names in inputs:
        if folder.is_symlink() or {p.name for p in folder.iterdir()} != set(names):
            raise ValueError(f"unexpected inventory in {folder}")
        for name in names:
            require_file(folder / name)

    record = None
    if args.macos:
        # The installed executable cannot be measured again on this Linux job.
        # Authenticate the exact bytes from the Mac verifier before parsing them.
        data = (args.macos / "mac-record.json").read_bytes()
        if hashlib.sha256(data).hexdigest() != args.mac_record_sha256.lower():
            raise ValueError("Mac record differs from the verified job output")
        record = json.loads(data)

    if args.output.exists() or args.output.is_symlink():
        raise FileExistsError(args.output)
    with tempfile.TemporaryDirectory(dir=args.output.parent) as work:
        dist = Path(work) / "files"
        dist.mkdir()
        for name in windows[1:]:
            shutil.copyfile(args.windows / name, dist / name)
        for _, folder, name, _ in packages:
            shutil.copyfile(folder / name, dist / name)
        targets = [target for target, *_ in packages]
        doc = collect(dist, version, commit, args.tag, args.source, args.run_id, targets, record)
        digests = {a["name"]: a["sha256"] for a in doc["assets"]}
        if any(digests[name] != digest.lower() for _, _, name, digest in packages):
            raise ValueError("package differs from the verified job output")

        for name in notices:
            # The two checkout hosts may use different line endings.
            staged = (dist / name).read_bytes().replace(b"\r\n", b"\n")
            if staged != (ROOT / name).read_bytes().replace(b"\r\n", b"\n"):
                raise ValueError(f"{name} differs from the release source")
        for name in windows[1:]:
            digests[name] = measure(dist / name)["sha256"]
        if (args.windows / "SHA256SUMS").read_bytes() != checksums(
            (name, digests[name]) for name in windows
        ):
            raise ValueError("Windows checksums disagree with the staged files")

        manifest = dist / "eq-client-release.json"
        write_record(manifest, doc)
        digests[manifest.name] = measure(manifest)["sha256"]
        (dist / "SHA256SUMS").write_bytes(checksums(digests.items()))
        dist.rename(args.output)


def write_record(path, result):
    with path.open("x", encoding="utf-8", newline="\n") as output:
        json.dump(result, output, indent=2)
        output.write("\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    mac = commands.add_parser("mac-record", help="record the verified installed Mac binary")
    mac.add_argument("installed", type=Path)
    release = commands.add_parser("collect", help="generate eq-client-release.json")
    combine = commands.add_parser("stage", help="stage Windows, Linux and optional macOS artifacts")
    combine.add_argument("--windows", type=Path, required=True)
    combine.add_argument("--linux", type=Path, required=True)
    combine.add_argument("--windows-sha256", required=True)
    combine.add_argument("--linux-sha256", required=True)
    combine.add_argument("--macos", type=Path)
    combine.add_argument("--macos-sha256")
    combine.add_argument("--mac-record-sha256")
    for command in (release, combine):
        command.add_argument("--tag", required=True)
        command.add_argument("--source", required=True)
        command.add_argument("--run-id", required=True)
    release.add_argument("--target", action="append", choices=SUFFIX, required=True)
    release.add_argument("--mac-record", type=Path)
    for command in (mac, release):
        command.add_argument("--dist", type=Path, required=True)
    for command in (mac, release, combine):
        command.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    version, commit = identity(ROOT)
    if args.command == "stage":
        stage(args, version, commit)
        return
    if args.command == "mac-record":
        result = mac_record(args.dist, args.installed, version, commit)
    else:
        record = None
        if args.mac_record:
            record = json.loads(args.mac_record.read_text(encoding="utf-8"))
        result = collect(
            args.dist, version, commit, args.tag, args.source, args.run_id, args.target, record
        )
    write_record(args.output, result)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, TypeError, subprocess.CalledProcessError) as error:
        sys.exit(f"release metadata failed: {error}")
