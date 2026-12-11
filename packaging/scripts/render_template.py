#!/usr/bin/env python3
"""Render @KEY@ templates with explicit KEY=VALUE arguments.

Deliberately tiny and stdlib-only so packaging works in a fresh local clone.
Unknown tokens are errors; silently leaving them in plists or desktop files
makes broken packages look successful.
"""

from __future__ import annotations

import pathlib
import re
import sys

TOKEN = re.compile(r"@([A-Z0-9_]+)@")


def main() -> int:
    if len(sys.argv) < 3:
        print("usage: render_template.py INPUT OUTPUT [KEY=VALUE ...]", file=sys.stderr)
        return 2

    source = pathlib.Path(sys.argv[1])
    destination = pathlib.Path(sys.argv[2])
    values: dict[str, str] = {}
    for item in sys.argv[3:]:
        key, separator, value = item.partition("=")
        if not separator or not key:
            print(f"invalid substitution {item!r}; expected KEY=VALUE", file=sys.stderr)
            return 2
        if not re.fullmatch(r"[A-Z0-9_]+", key):
            print(f"invalid substitution key {key!r}", file=sys.stderr)
            return 2
        values[key] = value

    text = source.read_text(encoding="utf-8")
    missing: set[str] = set()

    def replace(match: re.Match[str]) -> str:
        key = match.group(1)
        if key not in values:
            missing.add(key)
            return match.group(0)
        return values[key]

    rendered = TOKEN.sub(replace, text)
    if missing:
        names = ", ".join(sorted(missing))
        print(f"missing template substitutions: {names}", file=sys.stderr)
        return 1

    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.write_text(rendered, encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
