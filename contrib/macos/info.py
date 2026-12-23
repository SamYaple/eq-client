"""Write the app's Info.plist using the version inherited by the client."""

import os
import plistlib
import sys
from pathlib import Path

from contrib.release_metadata import client_version

version = client_version(Path.cwd())
numeric = version.partition("-")[0]

info = {
    "CFBundleDisplayName": "Marginal Advantage",
    "CFBundleExecutable": "eq-client",
    "CFBundleIdentifier": "io.github.eq-p99-tools.eq-client",
    "CFBundleInfoDictionaryVersion": "6.0",
    "CFBundleName": "Marginal Advantage",
    "CFBundlePackageType": "APPL",
    "CFBundleShortVersionString": numeric,
    "CFBundleVersion": numeric,
    "MAClientVersion": version,
    "LSMinimumSystemVersion": os.environ["MACOSX_DEPLOYMENT_TARGET"],
    "NSHighResolutionCapable": True,
}
Path(sys.argv[1]).write_bytes(plistlib.dumps(info))
print(version)
