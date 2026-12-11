#!/usr/bin/env python3
"""Static localization consistency checks for the Acta port.

The embedded catalogs are generated from upstream aw-webui. This checker does
not try to prove that every visible string is localized; it validates the two
machine-checkable seams agents most often break:

* literal keys passed to crate::i18n::tr exist in the English fallback catalog;
* interpolate(...) fields exactly match the `{name}` placeholders in that key.
"""
from __future__ import annotations

import json
import os
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SRC = ROOT / "crates" / "aw-app" / "src"
I18N = ROOT / "crates" / "aw-app" / "assets" / "i18n"

TR_KEY = re.compile(r'\btr\s*\([^,]+,\s*"([A-Za-z0-9_.-]+)"')
# Some pages bind `let tr = |key| i18n::tr(locale, key)` inside view(); those
# one-argument calls are still literal catalog lookups.
TR_LOCAL_KEY = re.compile(r'(?<!:)\btr\s*\(\s*"([A-Za-z0-9_.-]+)"\s*\)')
INTERPOLATE = re.compile(
    r'interpolate\(\s*(?:(?:crate::i18n::)?tr\([^,]+,\s*"([A-Za-z0-9_.-]+)"\s*\)'
    r'|tr\(\s*"([A-Za-z0-9_.-]+)"\s*\))'
    r'\s*,\s*&\[(.*?)\]\s*,?\s*\)',
    re.S,
)
PLACEHOLDER = re.compile(r"\{([A-Za-z0-9_]+)\}")
TUPLE_NAME = re.compile(r'\(\s*"([A-Za-z0-9_]+)"\s*,')


def rust_sources() -> list[tuple[Path, str]]:
    out = []
    for directory, _, files in os.walk(SRC):
        for name in files:
            if name.endswith(".rs"):
                path = Path(directory) / name
                out.append((path, path.read_text(encoding="utf-8")))
    return out


def line_number(source: str, offset: int) -> int:
    return source.count("\n", 0, offset) + 1


def main() -> int:
    english = json.loads((I18N / "en.json").read_text(encoding="utf-8"))
    errors: list[str] = []
    direct_keys: set[str] = set()
    interpolations = 0

    for path, source in rust_sources():
        rel = path.relative_to(ROOT)
        key_matches = list(TR_KEY.finditer(source)) + list(TR_LOCAL_KEY.finditer(source))
        for match in key_matches:
            key = match.group(1)
            direct_keys.add(key)
            if key not in english:
                errors.append(f"{rel}:{line_number(source, match.start())}: unknown i18n key {key}")
        for match in INTERPOLATE.finditer(source):
            interpolations += 1
            key = match.group(1) or match.group(2)
            if key not in english:
                # The direct-key check reports this once at the tr call site.
                continue
            expected = set(PLACEHOLDER.findall(english[key]))
            actual = set(TUPLE_NAME.findall(match.group(3)))
            if expected != actual:
                errors.append(
                    f"{rel}:{line_number(source, match.start())}: {key} placeholders "
                    f"{sorted(expected)} do not match interpolation fields {sorted(actual)}"
                )

    catalogs = sorted(I18N.glob("*.json"))
    key_counts = {}
    for catalog in catalogs:
        data = json.loads(catalog.read_text(encoding="utf-8"))
        key_counts[catalog.name] = len(data)

    if errors:
        for error in errors:
            print(error)
        return 1
    print(
        "i18n ok: "
        f"{len(direct_keys)} direct keys, {interpolations} interpolations, "
        f"{len(catalogs)} catalogs (key counts: "
        + ", ".join(f"{name}={count}" for name, count in sorted(key_counts.items()))
        + ")"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
