#!/usr/bin/env python3
"""Validate updater artifact bytes match their declared package family.

This is release-composition validation, not a substitute for cryptographic
minisign verification or runtime OS validation.
"""
from __future__ import annotations

import argparse
from pathlib import Path
import sys
import tarfile
import zipfile

RPM_MAGIC = b"\xed\xab\xee\xdb"
MSI_MAGIC = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1"


def fail(message: str) -> None:
    raise ValueError(message)


def validate_zip_installer(path: Path, extension: str) -> None:
    try:
        with zipfile.ZipFile(path) as archive:
            names = [info.filename for info in archive.infolist() if not info.is_dir()]
            if len(names) != 1:
                fail(f"{path} contains {len(names)} files, expected exactly one installer")
            name = names[0]
            if not name.lower().endswith(extension):
                fail(f"{path} contains {name!r}, expected a {extension} installer")
            with archive.open(name) as installer:
                data = installer.read(16)
    except zipfile.BadZipFile as exc:
        fail(f"{path} is not a valid zip archive: {exc}")
    if extension == ".exe" and not data.startswith(b"MZ"):
        fail(f"{name} in {path} lacks the MZ executable magic")
    if extension == ".msi" and not data.startswith(MSI_MAGIC):
        fail(f"{name} in {path} lacks the MSI compound-file magic")


def validate_artifact(path: Path, family: str) -> None:
    with path.open("rb") as artifact:
        data = artifact.read(16)
    if not data:
        fail(f"{path} is empty")
    if family == "macos-app":
        if not data.startswith(b"\x1f\x8b"):
            fail(f"{path} is not gzip-compressed tar data")
        try:
            with tarfile.open(path, mode="r:gz") as archive:
                names = archive.getnames()
        except tarfile.TarError as exc:
            fail(f"{path} is not a readable tar.gz: {exc}")
        normalized = [name[2:] if name.startswith("./") else name for name in names]
        top_level = {name.split("/", 1)[0] for name in normalized if name and name != "."}
        if len(top_level) != 1 or not next(iter(top_level)).endswith(".app"):
            fail(f"{path} does not contain exactly one top-level .app bundle")
    elif family == "appimage":
        if not data.startswith(b"\x7fELF"):
            fail(f"{path} lacks ELF magic required for an AppImage")
    elif family == "deb":
        if not data.startswith(b"!<arch>\n"):
            fail(f"{path} lacks the deb ar-archive magic")
    elif family == "rpm":
        if not data.startswith(RPM_MAGIC):
            fail(f"{path} lacks the RPM lead magic")
    elif family == "nsis-zip":
        validate_zip_installer(path, ".exe")
    elif family == "msi-zip":
        validate_zip_installer(path, ".msi")
    elif family == "nsis-exe":
        if not data.startswith(b"MZ"):
            fail(f"{path} lacks the MZ executable magic")
    elif family == "msi":
        if not data.startswith(MSI_MAGIC):
            fail(f"{path} lacks the MSI compound-file magic")
    else:
        fail(f"unknown updater artifact family: {family}")


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("artifact", type=Path)
    parser.add_argument(
        "family",
        choices=(
            "macos-app",
            "appimage",
            "deb",
            "rpm",
            "nsis-zip",
            "msi-zip",
            "nsis-exe",
            "msi",
        ),
    )
    args = parser.parse_args(argv)
    try:
        validate_artifact(args.artifact, args.family)
    except (OSError, ValueError) as exc:
        print(f"updater artifact validation error: {exc}", file=sys.stderr)
        return 1
    print(f"valid {args.family} updater artifact shape: {args.artifact}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
