#!/usr/bin/env bash
# Layout-level tests for the packaging seam. These tests use fixture executables;
# they validate composition and metadata, not platform execution.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PACKAGING_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
TMP_ROOT="$(mktemp -d)"
trap 'rm -rf "$TMP_ROOT"' EXIT

fail() {
    echo "packaging test failed: $*" >&2
    exit 1
}

assert_file() {
    [[ -f "$1" ]] || fail "missing file: $1"
}

assert_executable() {
    [[ -x "$1" ]] || fail "missing executable: $1"
}

assert_contains() {
    local file="$1"
    local needle="$2"
    grep -qF "$needle" "$file" || fail "$file does not contain $needle"
}

# Template rendering is the smallest public seam shared by all platforms.
cat > "$TMP_ROOT/template.in" <<'EOF'
name=@APP_NAME@
version=@VERSION@
literal=%%
EOF
python3 "$PACKAGING_DIR/scripts/render_template.py" \
    "$TMP_ROOT/template.in" \
    "$TMP_ROOT/template.out" \
    APP_NAME=ActivityWatch \
    VERSION=1.2.3
assert_contains "$TMP_ROOT/template.out" "name=ActivityWatch"
assert_contains "$TMP_ROOT/template.out" "version=1.2.3"
assert_contains "$TMP_ROOT/template.out" "literal=%%"

# PE subsystem patching is a byte-exact packaging seam used when editbin is not
# available for MinGW cross-builds. Build a minimal in-memory PE32+ header and
# verify that exactly the documented subsystem field changes.
python3 - "$PACKAGING_DIR/scripts/pe_subsystem.py" "$TMP_ROOT/fixture.exe" <<'PY'
import pathlib
import struct
import subprocess
import sys

script = pathlib.Path(sys.argv[1])
target = pathlib.Path(sys.argv[2])
data = bytearray(512)
data[0:2] = b"MZ"
struct.pack_into("<I", data, 0x3C, 0x80)
data[0x80:0x84] = b"PE\0\0"
struct.pack_into("<H", data, 0x80 + 20, 240)
optional = 0x80 + 24
struct.pack_into("<H", data, optional, 0x20B)
struct.pack_into("<H", data, optional + 68, 3)
target.write_bytes(data)
subprocess.run([sys.executable, str(script), str(target), "windows"], check=True, stdout=subprocess.PIPE)
patched = target.read_bytes()
assert struct.unpack_from("<H", patched, optional + 68)[0] == 2
assert patched[:optional + 68] == data[:optional + 68]
assert patched[optional + 70:] == data[optional + 70:]
PY

# Scripts must rely on .cargo/config.toml for AW_WEBUI_DIR rather than overriding it.
if grep -R "AW_WEBUI_DIR=" "$PACKAGING_DIR/scripts" >/dev/null 2>&1; then
    fail "packaging scripts must not override AW_WEBUI_DIR"
fi

# Fixture release tree. The bytes are not Mach-O/PE; these tests exercise only
# the packaging composition contract and do not execute the fixtures.
FIXTURE_TARGET="$TMP_ROOT/target"
mkdir -p "$FIXTURE_TARGET/release"
for name in aw-app aw-server aw-sync aw-notify aw-watcher-afk aw-watcher-window aw-watcher-input awatcher; do
    printf '#!/bin/sh\nexit 0\n' > "$FIXTURE_TARGET/release/$name"
    chmod 755 "$FIXTURE_TARGET/release/$name"
    printf 'fixture PE\n' > "$FIXTURE_TARGET/release/$name.exe"
    chmod 755 "$FIXTURE_TARGET/release/$name.exe"
done

export AW_SKIP_BUILD=1
export AW_ALLOW_CROSS_LAYOUT=1
export AW_VERSION=9.9.9-test
export CARGO_TARGET_DIR="$FIXTURE_TARGET"
export AW_DIST_DIR="$TMP_ROOT/dist"
export AW_PACKAGE_ARCHIVE=0

"$PACKAGING_DIR/scripts/package-macos.sh" >/dev/null
APP="$AW_DIST_DIR/macos/ActivityWatch.app"
assert_executable "$APP/Contents/MacOS/aw-app"
assert_executable "$APP/Contents/MacOS/aw-server"
# ModuleManager only descends into directories whose names themselves start
# with aw- (crates/aw-app/src/lifecycle.rs). A generic modules/ directory would
# be invisible, so the bundle uses aw-modules/ deliberately.
assert_executable "$APP/Contents/MacOS/aw-modules/aw-sync"
assert_executable "$APP/Contents/MacOS/aw-modules/aw-notify"
assert_executable "$APP/Contents/MacOS/aw-modules/aw-watcher-afk"
assert_executable "$APP/Contents/MacOS/aw-modules/aw-watcher-window"
assert_executable "$APP/Contents/MacOS/aw-modules/aw-watcher-input"
assert_file "$APP/Contents/Resources/notices/LICENSE.txt"
assert_file "$APP/Contents/Resources/notices/THIRD_PARTY_NOTICES.txt"
assert_file "$APP/Contents/Resources/activitywatch.png"
assert_file "$APP/Contents/Info.plist"
assert_contains "$APP/Contents/Info.plist" "<string>aw-app</string>"
assert_contains "$APP/Contents/Info.plist" "<string>net.activitywatch.ActivityWatch</string>"
assert_contains "$APP/Contents/Info.plist" "<key>LSUIElement</key>"
assert_contains "$APP/Contents/Info.plist" "<key>NSAppleEventsUsageDescription</key>"
python3 - "$APP/Contents/Info.plist" <<'PY'
import plistlib
import sys
with open(sys.argv[1], "rb") as handle:
    plist = plistlib.load(handle)
assert plist["CFBundleExecutable"] == "aw-app"
assert plist["CFBundleIdentifier"] == "net.activitywatch.ActivityWatch"
assert plist["LSUIElement"] is True
assert "NSAppleEventsUsageDescription" in plist
PY

"$PACKAGING_DIR/scripts/package-linux.sh" >/dev/null
LINUX="$AW_DIST_DIR/linux/activitywatch"
assert_executable "$LINUX/aw-app"
assert_executable "$LINUX/aw-server"
assert_executable "$LINUX/aw-sync"
assert_executable "$LINUX/aw-notify"
assert_executable "$LINUX/aw-watcher-afk"
assert_executable "$LINUX/aw-watcher-window"
assert_executable "$LINUX/aw-watcher-input"
assert_executable "$LINUX/aw-awatcher"
assert_executable "$LINUX/AppRun"
sh -n "$LINUX/AppRun"
assert_file "$LINUX/activitywatch.desktop"
assert_file "$LINUX/icons/hicolor/128x128/apps/activitywatch.png"
assert_file "$LINUX/licenses/LICENSE.txt"
assert_file "$LINUX/systemd/activitywatch.service"
assert_file "$LINUX/systemd/aw-watcher-afk.service"
assert_file "$LINUX/systemd/aw-watcher-window.service"
assert_contains "$LINUX/activitywatch.desktop" "Exec=aw-app"
assert_contains "$LINUX/systemd/activitywatch.service" "WantedBy=graphical-session.target"

"$PACKAGING_DIR/scripts/package-windows.sh" >/dev/null
WIN="$AW_DIST_DIR/windows/activitywatch"
assert_executable "$WIN/aw-app.exe"
assert_executable "$WIN/aw-server.exe"
assert_executable "$WIN/aw-sync.exe"
assert_executable "$WIN/aw-notify.exe"
assert_executable "$WIN/aw-watcher-afk.exe"
assert_executable "$WIN/aw-watcher-window.exe"
assert_executable "$WIN/aw-watcher-input.exe"
assert_file "$WIN/assets/activitywatch.png"
assert_file "$WIN/assets/activitywatch.ico"
assert_file "$WIN/licenses/LICENSE.txt"
assert_file "$AW_DIST_DIR/windows/activitywatch-setup.iss"
assert_contains "$AW_DIST_DIR/windows/activitywatch-setup.iss" "aw-app.exe"

# Updater manifest generation mirrors the upstream Tauri feed shape without
# signing, uploading, or publishing anything. Fixture .sig contents are opaque
# validation strings, not real signatures.
UPDATER_FIXTURES="$TMP_ROOT/updater-fixtures"
mkdir -p "$UPDATER_FIXTURES"
for artifact in \
    activitywatch-rune-0.14.0b5-darwin-aarch64.app.tar.gz \
    activitywatch-rune-0.14.0b5-windows-x86_64.msi.zip \
    activitywatch-rune-0.14.0b5-windows-x86_64.nsis.zip \
    activitywatch-rune-research-0.14.0b5-linux-x86_64.AppImage; do
    printf 'fixture artifact\n' > "$UPDATER_FIXTURES/$artifact"
    printf 'fixture-signature\n' > "$UPDATER_FIXTURES/$artifact.sig"
done
python3 "$PACKAGING_DIR/scripts/generate_update_manifest.py" \
    --version v0.14.0b5 \
    --notes "fixture notes" \
    --repo example/activitywatch-rune \
    --tag v0.14.0b5 \
    --dist "$UPDATER_FIXTURES" \
    --output "$TMP_ROOT/latest.json" >/dev/null
python3 - "$TMP_ROOT/latest.json" <<'PY'
import json
import sys
with open(sys.argv[1], encoding="utf-8") as handle:
    manifest = json.load(handle)
assert manifest["version"] == "0.14.0-beta.5"
assert manifest["notes"] == "fixture notes"
platforms = manifest["platforms"]
assert set(platforms) == {"darwin-aarch64", "windows-x86_64"}
assert platforms["darwin-aarch64"]["signature"] == "fixture-signature"
assert platforms["windows-x86_64"]["url"].endswith(
    "/v0.14.0b5/activitywatch-rune-0.14.0b5-windows-x86_64.nsis.zip"
)
PY
python3 "$PACKAGING_DIR/scripts/generate_update_manifest.py" \
    --version v0.14.0b5 \
    --notes "research fixture notes" \
    --repo example/activitywatch-rune \
    --tag v0.14.0b5-research \
    --dist "$UPDATER_FIXTURES" \
    --output "$TMP_ROOT/latest-research.json" >/dev/null
python3 - "$TMP_ROOT/latest-research.json" <<'PY'
import json
import sys
with open(sys.argv[1], encoding="utf-8") as handle:
    manifest = json.load(handle)
assert manifest["version"] == "0.14.0-beta.5"
assert set(manifest["platforms"]) == {"linux-x86_64"}
assert manifest["platforms"]["linux-x86_64"]["url"].endswith(
    "/v0.14.0b5-research/activitywatch-rune-research-0.14.0b5-linux-x86_64.AppImage"
)
PY

echo "packaging layout tests passed"
