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


INSTALLER_SUFFIXES = ("app", "appimage", "deb", "rpm", "nsis", "msi")
ARCH_TOKEN = re.compile(r"[a-z0-9][a-z0-9_]*")


def split_platform_key(platform: str):
    """Return (os, arch, installer) for Tauri updater keys, or raise ValueError."""
    parts = platform.split("-")
    if len(parts) not in (2, 3):
        raise ValueError(f"unsupported updater platform key: {platform!r}")
    os_name, arch = parts[0], parts[1]
    installer = parts[2] if len(parts) == 3 else None
    if (
        os_name not in ("darwin", "linux", "windows")
        or not ARCH_TOKEN.fullmatch(arch)
        or arch in INSTALLER_SUFFIXES
    ):
        raise ValueError(f"unsupported updater platform key: {platform!r}")
    if installer is not None and installer not in INSTALLER_SUFFIXES:
        raise ValueError(f"unsupported updater installer suffix in {platform!r}")
    return os_name, arch, installer


def validate_artifact_family(platform: str, ext: str) -> None:
    """Reject artifacts whose filename family cannot satisfy the platform key.

    Tauri uses the unsuffixed key for macOS app tarballs, AppImages, and the
    Windows bundle selected for a release; deb/rpm use installer-suffixed
    keys. Installer-suffixed variants are accepted when their extension is
    unambiguous so dynamic/custom target matrices remain representable.
    """
    os_name, _, installer = split_platform_key(platform)
    lower_ext = ext.lower()
    if os_name == "darwin":
        if installer not in (None, "app") or lower_ext != "app.tar.gz":
            raise ValueError(
                f"macOS updater platform {platform!r} requires a .app.tar.gz artifact, not .{ext}"
            )
    elif os_name == "linux":
        if installer in (None, "appimage"):
            if lower_ext not in ("appimage", "appimage.tar.gz"):
                raise ValueError(
                    f"Linux AppImage updater platform {platform!r} requires .AppImage or .AppImage.tar.gz, not .{ext}"
                )
        elif installer == "deb":
            if lower_ext != "deb":
                raise ValueError(
                    f"Linux deb updater platform {platform!r} requires a .deb artifact, not .{ext}"
                )
        elif installer == "rpm":
            if lower_ext != "rpm":
                raise ValueError(
                    f"Linux rpm updater platform {platform!r} requires a .rpm artifact, not .{ext}"
                )
        else:
            raise ValueError(f"unsupported Linux updater installer suffix in {platform!r}")
    elif os_name == "windows":
        if installer is None:
            if lower_ext not in ("nsis.zip", "exe", "msi.zip", "msi"):
                raise ValueError(
                    f"Windows updater platform {platform!r} requires .nsis.zip, .exe, .msi.zip, or .msi, not .{ext}"
                )
        elif installer == "nsis":
            if lower_ext not in ("nsis.zip", "exe"):
                raise ValueError(
                    f"Windows NSIS updater platform {platform!r} requires .nsis.zip or .exe, not .{ext}"
                )
        elif installer == "msi":
            if lower_ext not in ("msi.zip", "msi"):
                raise ValueError(
                    f"Windows MSI updater platform {platform!r} requires .msi.zip or .msi, not .{ext}"
                )
        else:
            raise ValueError(f"unsupported Windows updater installer suffix in {platform!r}")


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
    for root, dirs, files in os.walk(dist):
        dirs.sort()
        for name in sorted(files):
            if not name.endswith(".sig"):
                continue
            asset_name = name[: -len(".sig")]
            match = pattern.match(asset_name)
            if not match:
                continue
            platform = match.group("platform")
            ext = match.group("ext")
            validate_artifact_family(platform, ext)
            artifact_path = os.path.join(root, asset_name)
            if not os.path.isfile(artifact_path):
                raise ValueError(f"updater signature has no artifact beside it: {name}")
            if os.path.getsize(artifact_path) == 0:
                raise ValueError(f"updater artifact is empty: {asset_name}")
            previous_ext = chosen_ext.get(platform)
            if previous_ext is not None and bundle_rank(ext) <= bundle_rank(previous_ext):
                continue
            with open(os.path.join(root, name), encoding="utf-8") as handle:
                signature = handle.read().strip()
            if not signature:
                raise ValueError(f"updater signature is empty: {name}")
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
    try:
        platforms = collect_platforms(
            args.dist, version, args.repo, args.tag, edition, asset_prefix
        )
    except ValueError as exc:
        raise SystemExit(f"invalid updater artifact set: {exc}") from exc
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
