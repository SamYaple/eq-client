"""Measure final release files without running them. Requires Python 3.11+."""

import argparse
import hashlib
import json
import re
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
WINDOWS = "x86_64-pc-windows-msvc"
LINUX = "x86_64-unknown-linux-gnu"
MAC = "universal-apple-darwin"
MAC_EXE = "Marginal Advantage.app/Contents/MacOS/eq-client"
SUFFIX = {WINDOWS: "exe", LINUX: "AppImage", MAC: "dmg"}


def identity(root):
    package = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
    client = tomllib.loads((root / "apps/eq-client/Cargo.toml").read_text(encoding="utf-8"))
    version = package["workspace"]["package"]["version"]
    if client["package"]["version"] != {"workspace": True} or not re.fullmatch(
        r"(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}", version
    ):
        raise ValueError("expected an inherited numeric client version")
    commit = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root, text=True).strip()
    if not re.fullmatch(r"[0-9a-f]{40}", commit):
        raise ValueError("expected a full source commit")
    return version, commit


def measure(path):
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"expected a regular file at {path}")
    digest = hashlib.sha256()
    size = 0
    with path.open("rb") as data:
        for chunk in iter(lambda: data.read(1024 * 1024), b""):
            digest.update(chunk)
            size += len(chunk)
    if not size:
        raise ValueError(f"empty file at {path}")
    return {"size": size, "sha256": digest.hexdigest()}


def package(dist, tag, target):
    name = f"eq-client-{tag}-{target}.{SUFFIX[target]}"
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    mac = commands.add_parser("mac-record", help="record the verified installed Mac binary")
    mac.add_argument("installed", type=Path)
    release = commands.add_parser("collect", help="generate eq-client-release.json")
    release.add_argument("--tag", required=True)
    release.add_argument("--source", required=True)
    release.add_argument("--run-id", required=True)
    release.add_argument("--target", action="append", choices=SUFFIX, required=True)
    release.add_argument("--mac-record", type=Path)
    for command in (mac, release):
        command.add_argument("--dist", type=Path, required=True)
        command.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    version, commit = identity(ROOT)
    if args.command == "mac-record":
        result = mac_record(args.dist, args.installed, version, commit)
    else:
        record = None
        if args.mac_record:
            record = json.loads(args.mac_record.read_text(encoding="utf-8"))
        result = collect(
            args.dist, version, commit, args.tag, args.source, args.run_id, args.target, record
        )
    with args.output.open("x", encoding="utf-8", newline="\n") as output:
        json.dump(result, output, indent=2)
        output.write("\n")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, TypeError, subprocess.CalledProcessError) as error:
        sys.exit(f"release metadata failed: {error}")
