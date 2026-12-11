#!/usr/bin/env python3
"""Generate a third-party Rust crate notice inventory from cargo metadata.

The output is an inventory of package names, versions and declared license
expressions. It is not a substitute for license-text aggregation in a signed
release, but it is deterministic, local, and much better than omitting Rust
dependency notices from development packages.
"""

from __future__ import annotations

import json
import pathlib
import subprocess
import sys


def main() -> int:
    if len(sys.argv) != 3:
        print("usage: generate_notices.py REPO_ROOT OUTPUT", file=sys.stderr)
        return 2
    root = pathlib.Path(sys.argv[1])
    output = pathlib.Path(sys.argv[2])
    def metadata_packages(cwd: pathlib.Path) -> list[dict]:
        result = subprocess.run(
            ["cargo", "metadata", "--format-version", "1", "--locked"],
            cwd=cwd,
            check=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        return json.loads(result.stdout).get("packages", [])

    packages_by_key = {}
    for package in metadata_packages(root):
        key = (package.get("name", ""), package.get("version", ""), package.get("license") or "")
        packages_by_key[key] = package
    awatcher_root = root / "vendor" / "awatcher"
    if (awatcher_root / "Cargo.toml").exists():
        # awatcher is a Linux-only nested workspace, so it is intentionally not
        # part of the cross-platform root metadata. Linux packages still ship it,
        # and their notice inventory must include its dependency closure too.
        for package in metadata_packages(awatcher_root):
            key = (package.get("name", ""), package.get("version", ""), package.get("license") or "")
            packages_by_key.setdefault(key, package)
    packages = sorted(
        packages_by_key.values(),
        key=lambda package: (package.get("name", ""), package.get("version", "")),
    )

    lines = [
        "Third-party notices inventory",
        "=============================",
        "",
        "Generated locally by packaging/scripts/generate_notices.py from cargo metadata.",
        "License values below are the license expressions declared by each crate.",
        "The ActivityWatch upstream/vendored portions and this port are MPL-2.0; see LICENSE.txt.",
        "packaging/assets/activitywatch.png is the MPL-2.0 awatcher logo copied from",
        "the upstream ActivityWatch awatcher submodule (128 px source).",
        "",
        "This inventory is a development-package notice. A release that requires full",
        "license-text reproduction should additionally run cargo-about (or an equivalent",
        "audited license aggregation tool) and distribute its generated license texts.",
        "",
    ]
    for package in packages:
        name = package.get("name", "<unknown>")
        version = package.get("version", "<unknown>")
        license_expression = package.get("license") or "NO LICENSE EXPRESSION DECLARED"
        repository = package.get("repository") or ""
        lines.append(f"- {name} {version}: {license_expression}")
        if repository:
            lines.append(f"  upstream: {repository}")
    lines.append("")
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text("\n".join(lines), encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
