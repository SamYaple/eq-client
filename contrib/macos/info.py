"""Write the app's Info.plist using the version inherited by the client."""

import os
import plistlib
import re
import sys
import tomllib
from pathlib import Path

version = tomllib.loads(Path("Cargo.toml").read_text())["workspace"]["package"]["version"]
if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
    raise SystemExit("Expected a three-part numeric version")

info = {
    "CFBundleDisplayName": "Marginal Advantage",
    "CFBundleExecutable": "eq-client",
    "CFBundleIdentifier": "io.github.eq-p99-tools.eq-client",
    "CFBundleInfoDictionaryVersion": "6.0",
    "CFBundleName": "Marginal Advantage",
    "CFBundlePackageType": "APPL",
    "CFBundleShortVersionString": version,
    "CFBundleVersion": version,
    "LSMinimumSystemVersion": os.environ["MACOSX_DEPLOYMENT_TARGET"],
    "NSHighResolutionCapable": True,
}
Path(sys.argv[1]).write_bytes(plistlib.dumps(info))
print(version)
