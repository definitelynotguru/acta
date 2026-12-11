#!/usr/bin/env python3
"""Write a single-image ICO whose payload is an existing PNG.

Windows Vista and newer accept PNG-compressed ICO entries. This avoids a
Pillow/ImageMagick dependency for local scaffolding while preserving the exact
source pixels. The input should be 256x256 or smaller.
"""

from __future__ import annotations

import pathlib
import struct
import sys

PNG_MAGIC = b"\x89PNG\r\n\x1a\n"


def main() -> int:
    if len(sys.argv) != 3:
        print("usage: png_to_ico.py INPUT.png OUTPUT.ico", file=sys.stderr)
        return 2
    source = pathlib.Path(sys.argv[1])
    destination = pathlib.Path(sys.argv[2])
    payload = source.read_bytes()
    if not payload.startswith(PNG_MAGIC):
        print(f"{source} is not a PNG", file=sys.stderr)
        return 1
    if len(payload) >= 2**32:
        print("PNG is too large for ICO", file=sys.stderr)
        return 1
    if len(payload) < 33 or payload[12:16] != b"IHDR":
        print(f"{source} has no readable PNG IHDR", file=sys.stderr)
        return 1

    width_px, height_px = struct.unpack_from(">II", payload, 16)
    if width_px == 0 or height_px == 0 or width_px > 256 or height_px > 256:
        print(
            f"{source} is {width_px}x{height_px}; PNG-in-ICO requires each dimension in 1..256",
            file=sys.stderr,
        )
        return 1

    # Width/height are stored as one byte; zero means 256.
    width = 0 if width_px == 256 else width_px
    height = 0 if height_px == 256 else height_px
    header = struct.pack("<HHH", 0, 1, 1)
    entry = struct.pack(
        "<BBBBHHII",
        width,
        height,
        0,  # no palette
        0,  # reserved
        1,  # color planes
        32,  # bits per pixel
        len(payload),
        6 + 16,
    )
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.write_bytes(header + entry + payload)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
