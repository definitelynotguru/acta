#!/usr/bin/env python3
"""Assemble an upstream-compatible Tauri-style updater manifest.

This is a local packaging utility only: it does not sign artifacts, upload
signatures, publish a feed, or install updates. It ports the upstream
scripts/package/generate_latest_json.py contract so release tooling can
validate fixture artifacts before a signing pipeline exists.
"""
import argparse
import json
import os
import re
from datetime import datetime, timezone

EDITIONS = ("standard", "research")


def normalize_version(version: str) -> str:
    """Strip a leading 'v' and a trailing '-research' edition suffix."""
    if version.startswith("v"):
        version = version[1:]
    if version.endswith("-research"):
        version = version[: -len("-research")]
    return version


def tauri_version(version: str) -> str:
    """Convert AW release/dev labels to SemVer, matching upstream exactly."""
    version = normalize_version(version)
    number = r"(?:0|[1-9][0-9]*)"
    match = re.fullmatch(
        rf"(?P<base>{number}\.{number}\.{number})"
        rf"(?:(?P<pre>a|b|rc)(?P<serial>{number}))?"
        r"(?:\.dev-(?P<dev>[0-9a-f]+|unknown))?",
        version,
    )
    if not match:
        raise ValueError(f"Unsupported ActivityWatch version: {version!r}")
    suffix = []
    if match["pre"]:
        suffix.extend(
            ({"a": "alpha", "b": "beta", "rc": "rc"}[match["pre"]], match["serial"])
        )
    if match["dev"]:
        suffix.extend(("dev", "g" + match["dev"]))
    return match["base"] + ("-" + ".".join(suffix) if suffix else "")


def infer_edition(tag: str, edition=None) -> str:
    if edition:
        if edition not in EDITIONS:
            raise ValueError(f"unknown edition {edition!r}")
        return edition
    return "research" if tag.endswith("-research") else "standard"


def default_asset_prefix(edition: str) -> str:
    if edition == "research":
        return "activitywatch-rune-research"
    return "activitywatch-rune"


def manifest_filename(edition: str) -> str:
    return "latest-research.json" if edition == "research" else "latest.json"


# Upstream prefers NSIS for Windows updater bundles when both NSIS and MSI
# signatures exist for the same platform key.
WINDOWS_BUNDLE_RANK = {
    "nsis.zip": 2,
    "exe": 1,
    "msi.zip": 0,
    "msi": 0,
}


def bundle_rank(ext: str) -> int:
    return WINDOWS_BUNDLE_RANK.get(ext, 0)


def collect_platforms(
    dist: str,
    version: str,
    repo: str,
    tag: str,
    edition: str,
    asset_prefix: str,
) -> dict:
    pattern = re.compile(
        rf"^{re.escape(asset_prefix)}-{re.escape(version)}-(?P<platform>.+?)\.(?P<ext>.+)$"
    )
    platforms = {}
    chosen_ext = {}
    for root, _, files in os.walk(dist):
        for name in files:
            if not name.endswith(".sig"):
                continue
            asset_name = name[: -len(".sig")]
            match = pattern.match(asset_name)
            if not match:
                continue
            platform = match.group("platform")
            ext = match.group("ext")
            previous_ext = chosen_ext.get(platform)
            if previous_ext is not None and bundle_rank(ext) <= bundle_rank(previous_ext):
                continue
            with open(os.path.join(root, name), encoding="utf-8") as handle:
                signature = handle.read().strip()
            chosen_ext[platform] = ext
            platforms[platform] = {
                "signature": signature,
                "url": (
                    f"https://github.com/{repo}/releases/download/"
                    f"{tag}/{asset_name}"
                ),
            }
    return platforms


def build_manifest(version: str, notes: str, platforms: dict, pub_date=None) -> dict:
    if pub_date is None:
        pub_date = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    return {
        "version": version,
        "notes": notes,
        "pub_date": pub_date,
        "platforms": platforms,
    }


def main(argv=None) -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--version", required=True)
    parser.add_argument("--notes", required=True)
    parser.add_argument("--repo", required=True, help="e.g. ActivityWatch/activitywatch")
    parser.add_argument("--tag", required=True, help="e.g. v0.13.3 or v0.13.3-research")
    parser.add_argument("--edition", choices=EDITIONS, default=None)
    parser.add_argument(
        "--asset-prefix",
        default=None,
        help="updater artifact prefix; defaults to the edition's activitywatch-rune prefix",
    )
    parser.add_argument("--dist", required=True, help="directory to search for *.sig files")
    parser.add_argument("--output", required=True)
    args = parser.parse_args(argv)

    version = normalize_version(args.version)
    edition = infer_edition(args.tag, args.edition)
    asset_prefix = args.asset_prefix or default_asset_prefix(edition)
    platforms = collect_platforms(
        args.dist, version, args.repo, args.tag, edition, asset_prefix
    )
    if not platforms:
        raise SystemExit(
            f"No {edition} updater artifacts found - refusing to write an empty "
            f"{os.path.basename(args.output)}"
        )

    manifest = build_manifest(tauri_version(version), args.notes, platforms)
    with open(args.output, "w", encoding="utf-8") as handle:
        json.dump(manifest, handle, indent=2)
        handle.write("\n")
    print(f"Wrote {args.output} ({edition}) with platforms: {', '.join(sorted(platforms))}")


if __name__ == "__main__":
    main()
