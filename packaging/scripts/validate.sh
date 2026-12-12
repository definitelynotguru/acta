#!/usr/bin/env bash
# Validate packaging templates and scripts without uploading, signing, or
# mutating repository state. Optional validators are used when installed.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PACKAGING_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
# shellcheck source=common.sh
source "$SCRIPT_DIR/common.sh"

fail() {
    echo "packaging validation failed: $*" >&2
    exit 1
}

required=(
    "macos/Info.plist.in"
    "macos/app-entitlements.plist"
    "macos/helper-entitlements.plist"
    "linux/activitywatch.desktop.in"
    "linux/systemd/activitywatch.service"
    "windows/activitywatch-setup.iss"
    "assets/activitywatch.png"
    "notices/THIRD_PARTY_NOTICES.txt"
    "scripts/render_template.py"
    "scripts/zip_directory.py"
    "scripts/png_to_ico.py"
    "scripts/pe_subsystem.py"
    "scripts/generate_notices.py"
    "scripts/generate_update_manifest.py"
    "scripts/publish_research_feed.py"
    "scripts/build_linux_packages.py"
    "scripts/validate_updater_artifact.py"
    "scripts/updater_signing.py"
    "scripts/build-release.sh"
    "scripts/generate-updater-keypair.sh"
    "scripts/package-updater-artifacts.sh"
    "scripts/package-macos.sh"
    "scripts/package-linux.sh"
    "scripts/package-windows.sh"
    "tests/test-packaging.sh"
)
for path in "${required[@]}"; do
    [[ -f "$PACKAGING_DIR/$path" ]] || fail "missing $path"
done

while IFS= read -r -d '' script; do
    bash -n "$script"
done < <(find "$PACKAGING_DIR/scripts" "$PACKAGING_DIR/tests" -type f -name '*.sh' -print0)

python_exec - "$PACKAGING_DIR/scripts" <<'PY'
import pathlib
import sys
for path in sorted(pathlib.Path(sys.argv[1]).glob("*.py")):
    compile(path.read_bytes(), str(path), "exec")
PY

if command -v plutil >/dev/null 2>&1; then
    plutil -lint "$PACKAGING_DIR/macos/Info.plist.in" >/dev/null
    plutil -lint "$PACKAGING_DIR/macos/app-entitlements.plist" >/dev/null
    plutil -lint "$PACKAGING_DIR/macos/helper-entitlements.plist" >/dev/null
else
    python_exec - "$PACKAGING_DIR" <<'PY'
import plistlib
import pathlib
import sys
root = pathlib.Path(sys.argv[1])
for name in ("Info.plist.in", "app-entitlements.plist", "helper-entitlements.plist"):
    with open(root / "macos" / name, "rb") as handle:
        plistlib.load(handle)
PY
fi

if command -v shellcheck >/dev/null 2>&1; then
    while IFS= read -r -d '' script; do
        shellcheck -x -P SCRIPTDIR "$script"
    done < <(find "$PACKAGING_DIR/scripts" "$PACKAGING_DIR/tests" -type f -name '*.sh' -print0)
else
    echo "note: shellcheck not installed; bash -n and manual inspection were used" >&2
fi

if command -v actionlint >/dev/null 2>&1; then
    (cd "$PACKAGING_DIR/.." && actionlint .github/workflows/release.yml)
else
    echo "note: actionlint not installed; release workflow was not semantically linted" >&2
fi

if command -v desktop-file-validate >/dev/null 2>&1; then
    desktop_tmp="$(mktemp -d)"
    cp "$PACKAGING_DIR/linux/activitywatch.desktop.in" "$desktop_tmp/activitywatch.desktop"
    desktop-file-validate "$desktop_tmp/activitywatch.desktop"
    rm -rf "$desktop_tmp"
fi

"$PACKAGING_DIR/tests/test-packaging.sh"

echo "packaging validation passed"
