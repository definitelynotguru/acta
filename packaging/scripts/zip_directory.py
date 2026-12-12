#!/usr/bin/env python3
"""Create a zip archive with portable forward-slash member names."""
from __future__ import annotations

import argparse
from pathlib import Path
import zipfile


def zip_directory(root: Path, member_root: str, output: Path) -> None:
    source = root / member_root
    if not source.is_dir():
        raise ValueError(f"zip source directory does not exist: {source}")
    with zipfile.ZipFile(output, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as archive:
        for path in sorted(source.rglob("*")):
            arcname = path.relative_to(root).as_posix()
            if path.is_dir():
                archive.writestr(arcname + "/", b"")
            elif path.is_file():
                archive.write(path, arcname)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("member_root")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    try:
        zip_directory(args.root, args.member_root, args.output)
    except (OSError, ValueError) as exc:
        parser.exit(1, f"zip directory error: {exc}\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
