#!/usr/bin/env python3
"""Inspect or patch the Subsystem field in a PE32/PE32+ executable.

This is a local equivalent of `editbin /SUBSYSTEM:WINDOWS` for MinGW cross-built
Rust binaries. It performs strict header validation and rewrites exactly two
bytes. It does not attempt to update the PE checksum or preserve Authenticode;
packages produced this way are unsigned local artifacts.
"""

from __future__ import annotations

import pathlib
import struct
import sys

SUBSYSTEM_NAMES = {
    1: "NATIVE",
    2: "WINDOWS_GUI",
    3: "WINDOWS_CUI",
    5: "OS2_CUI",
    7: "POSIX_CUI",
    9: "WINDOWS_CE_GUI",
    10: "EFI_APPLICATION",
    11: "EFI_BOOT_SERVICE_DRIVER",
    12: "EFI_RUNTIME_DRIVER",
    13: "EFI_ROM",
    14: "XBOX",
    16: "WINDOWS_BOOT_APPLICATION",
}
SUBSYSTEM_VALUES = {
    "windows": 2,
    "gui": 2,
    "console": 3,
    "cui": 3,
}


def inspect(data: bytes) -> tuple[int, int]:
    if len(data) < 0x40 or data[:2] != b"MZ":
        raise ValueError("missing MZ header")
    pe_offset = struct.unpack_from("<I", data, 0x3C)[0]
    if pe_offset < 0x40 or pe_offset + 24 > len(data):
        raise ValueError("invalid PE header offset")
    if data[pe_offset : pe_offset + 4] != b"PE\0\0":
        raise ValueError("missing PE signature")
    optional_size = struct.unpack_from("<H", data, pe_offset + 20)[0]
    optional_offset = pe_offset + 24
    if optional_size < 70 or optional_offset + optional_size > len(data):
        raise ValueError("truncated optional header")
    magic = struct.unpack_from("<H", data, optional_offset)[0]
    if magic not in (0x10B, 0x20B):
        raise ValueError(f"unsupported optional-header magic 0x{magic:x}")
    subsystem_offset = optional_offset + 68
    subsystem = struct.unpack_from("<H", data, subsystem_offset)[0]
    return subsystem, subsystem_offset


def main() -> int:
    if len(sys.argv) not in (2, 3):
        print("usage: pe_subsystem.py FILE.exe [windows|console]", file=sys.stderr)
        return 2
    path = pathlib.Path(sys.argv[1])
    data = path.read_bytes()
    try:
        current, offset = inspect(data)
    except ValueError as error:
        print(f"{path}: {error}", file=sys.stderr)
        return 1

    if len(sys.argv) == 2:
        name = SUBSYSTEM_NAMES.get(current, f"UNKNOWN_{current}")
        print(f"{path}: subsystem={name} ({current})")
        return 0

    wanted_key = sys.argv[2].lower()
    if wanted_key not in SUBSYSTEM_VALUES:
        print(f"unsupported subsystem {sys.argv[2]!r}", file=sys.stderr)
        return 2
    wanted = SUBSYSTEM_VALUES[wanted_key]
    patched = bytearray(data)
    struct.pack_into("<H", patched, offset, wanted)
    path.write_bytes(patched)
    name = SUBSYSTEM_NAMES.get(wanted, str(wanted))
    print(f"{path}: subsystem set to {name} ({wanted})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
