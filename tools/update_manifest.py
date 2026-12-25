#!/usr/bin/env python3
"""Writes the update manifest of a release from its signed packages.

    python3 tools/update_manifest.py <version> <directory>

The directory holds the files of the release, each package with its signature
beside it (`<name>.sig`). `latest.json` lands there as well. Every system has
to be complete: a manifest without one would offer it a version it cannot get.
"""

import base64
import json
import sys
from pathlib import Path

RELEASES = "https://github.com/Qulierm/Numlex/releases"
CONFIG = Path(__file__).parent.parent / "app/src-tauri/tauri.conf.json"

# The keys are those of `package_key` in `updates.rs`.
PACKAGES = {
    "windows-x86_64-nsis": "Numlex-{}-Windows-x64-setup.exe",
    "darwin-aarch64-app": "Numlex-{}-macOS-arm64.app.tar.gz",
    "darwin-x86_64-app": "Numlex-{}-macOS-x64.app.tar.gz",
    "linux-x86_64-appimage": "Numlex-{}-Linux-x86_64.AppImage",
    "linux-x86_64-deb": "Numlex-{}-Linux-amd64.deb",
}


def key_id(encoded: str) -> bytes:
    """The ID of the key in a public key or a signature, both minisign files in base64."""
    lines = base64.b64decode(encoded).decode().splitlines()
    return base64.b64decode(lines[1])[2:10]


def manifest(version: str, directory: Path, public_key: str) -> dict:
    platforms = {}
    for platform, pattern in PACKAGES.items():
        name = pattern.format(version)
        if not (directory / name).is_file():
            sys.exit(f"{name} is missing")
        signature = (directory / f"{name}.sig").read_text().strip()
        if key_id(signature) != key_id(public_key):
            sys.exit(f"{name} is signed with another key than the app expects")
        platforms[platform] = {"url": f"{RELEASES}/download/{version}/{name}", "signature": signature}
    # `url` is for copies that cannot replace themselves, and for 6.0.3 and older.
    return {"version": version, "url": f"{RELEASES}/tag/{version}", "platforms": platforms}


def main() -> None:
    version, directory = sys.argv[1], Path(sys.argv[2])
    public_key = json.loads(CONFIG.read_text())["plugins"]["updater"]["pubkey"]
    if not public_key:
        sys.exit("the app has no public key, so it could not install this update")
    text = json.dumps(manifest(version, directory, public_key), indent=2)
    (directory / "latest.json").write_text(text + "\n")


if __name__ == "__main__":
    main()
