#!/usr/bin/env bash
# Layout-level tests for the packaging seam. These tests use fixture executables;
# they validate composition and metadata, not platform execution.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PACKAGING_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
# shellcheck source=../scripts/common.sh
source "$PACKAGING_DIR/scripts/common.sh"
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

assert_not_contains() {
    local file="$1"
    local needle="$2"
    ! grep -qF "$needle" "$file" || fail "$file unexpectedly contains $needle"
}

# Template rendering is the smallest public seam shared by all platforms.
cat > "$TMP_ROOT/template.in" <<'EOF'
name=@APP_NAME@
version=@VERSION@
literal=%%
EOF
python_exec "$PACKAGING_DIR/scripts/render_template.py" \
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
python_exec - "$PACKAGING_DIR/scripts/pe_subsystem.py" "$TMP_ROOT/fixture.exe" <<'PY'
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
rm "$FIXTURE_TARGET/release/awatcher"
mkdir -p "$FIXTURE_TARGET/awatcher/release"
printf '#!/bin/sh\nexit 0\n' > "$FIXTURE_TARGET/awatcher/release/awatcher"
chmod 755 "$FIXTURE_TARGET/awatcher/release/awatcher"

export AW_SKIP_BUILD=1
export AW_ALLOW_CROSS_LAYOUT=1
export AW_VERSION=9.9.9-test
export CARGO_TARGET_DIR="$FIXTURE_TARGET"
export AW_DIST_DIR="$TMP_ROOT/dist"
export AW_PACKAGE_ARCHIVE=0

"$PACKAGING_DIR/scripts/package-macos.sh" >/dev/null
APP="$AW_DIST_DIR/macos/Acta.app"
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
python_exec - "$APP/Contents/Info.plist" <<'PY'
import plistlib
import sys
with open(sys.argv[1], "rb") as handle:
    plist = plistlib.load(handle)
assert plist["CFBundleExecutable"] == "aw-app"
assert plist["CFBundleIdentifier"] == "net.activitywatch.ActivityWatch"
assert plist["LSUIElement"] is True
assert "NSAppleEventsUsageDescription" in plist
PY

AW_PACKAGE_ARCH=x86_64 AW_BUILD_LINUX_PACKAGES=1 \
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

# Host-neutral deb/rpm packaging uses no dpkg/rpm/cpio installation. Validate
# the public container seams and installed-file layout with fixture bytes.
DEB_PACKAGE="$AW_DIST_DIR/linux/activitywatch-rune-9.9.9-test-linux-x86_64-deb.deb"
RPM_PACKAGE="$AW_DIST_DIR/linux/activitywatch-rune-9.9.9-test-linux-x86_64-rpm.rpm"
assert_file "$DEB_PACKAGE"
assert_file "$RPM_PACKAGE"
python_exec - "$DEB_PACKAGE" "$RPM_PACKAGE" <<'PY'
import gzip
import io
import struct
import sys
import tarfile

deb_path, rpm_path = sys.argv[1:]
deb = open(deb_path, "rb").read()
assert deb.startswith(b"!<arch>\n")
pos = 8
members = {}
while pos < len(deb):
    header = deb[pos:pos + 60]
    name = header[:16].decode("ascii").strip()
    size = int(header[48:58].decode("ascii"))
    members[name] = deb[pos + 60:pos + 60 + size]
    pos += 60 + size + (size % 2)
assert members["debian-binary"] == b"2.0\n"
control_tar = tarfile.open(fileobj=io.BytesIO(gzip.decompress(members["control.tar.gz"])))
control = control_tar.extractfile("./control").read().decode("utf-8")
assert "Package: activitywatch\n" in control
assert "Architecture: amd64\n" in control
assert "Version: 9.9.9-test\n" in control
assert "libc6 (>= 2.35)" in control
for dependency in (
    "libgcc-s1",
    "libx11-6",
    "libxtst6",
    "libxcb1",
    "libx11-xcb1",
    "libxcursor1",
    "libxi6",
    "libxkbcommon0",
    "libxkbcommon-x11-0",
    "libfontconfig1",
    "libwebkit2gtk-4.1-0",
    "libgtk-3-0",
    "libsoup-3.0-0",
    "libjavascriptcoregtk-4.1-0",
):
    assert dependency in control
data_tar = tarfile.open(fileobj=io.BytesIO(gzip.decompress(members["data.tar.gz"])))
assert "./opt/activitywatch/aw-app" in data_tar.getnames()
assert data_tar.getmember("./opt/activitywatch/aw-app").mode & 0o111
assert "./etc/xdg/autostart/activitywatch.desktop" in data_tar.getnames()
assert "./usr/share/applications/activitywatch.desktop" in data_tar.getnames()
assert "./usr/share/icons/hicolor/128x128/apps/activitywatch.png" in data_tar.getnames()
desktop = data_tar.extractfile("./opt/activitywatch/activitywatch.desktop").read()
assert b"Exec=/opt/activitywatch/aw-app" in desktop

rpm = open(rpm_path, "rb").read()
assert rpm.startswith(b"\xed\xab\xee\xdb")
assert len(rpm) > 96
header_magic = b"\x8e\xad\xe8\x01\x00\x00\x00\x00"
assert rpm[96:104] == header_magic
sig_entries, sig_store_len = struct.unpack_from(">II", rpm, 104)
signature_len = 16 + sig_entries * 16 + sig_store_len
signature_end = 96 + signature_len
signature_end += (8 - signature_len % 8) % 8
assert rpm[signature_end:signature_end + 8] == header_magic

def assert_region_tag(pos, expected_tag):
    entries, store_len = struct.unpack_from(">II", rpm, pos + 8)
    tag, tag_type, offset, count = struct.unpack_from(">IIiI", rpm, pos + 16)
    assert tag == expected_tag
    assert tag_type == 7
    assert count == 16
    assert offset + 16 == store_len
    trailer_pos = pos + 16 + entries * 16 + offset
    trailer_tag, trailer_type, trailer_offset, trailer_count = struct.unpack_from(">IIiI", rpm, trailer_pos)
    assert trailer_tag == expected_tag
    assert trailer_type == 7
    assert -trailer_offset == entries * 16
    assert trailer_count == 16
    return entries, store_len

assert_region_tag(96, 62)
main_entries, main_store_len = assert_region_tag(signature_end, 63)
main_tags = [
    struct.unpack_from(">I", rpm, signature_end + 16 + index * 16)[0]
    for index in range(main_entries)
]
assert 1046 not in main_tags

main_index_start = signature_end + 16
main_store_start = main_index_start + main_entries * 16

def header_entry(tag):
    for index in range(main_entries):
        entry_tag, entry_type, offset, count = struct.unpack_from(">IIII", rpm, main_index_start + index * 16)
        if entry_tag == tag:
            return entry_type, offset, count
    raise AssertionError(f"missing rpm tag {tag}")

def string_array(tag):
    entry_type, offset, count = header_entry(tag)
    assert entry_type == 8
    values = []
    cursor = main_store_start + offset
    for _ in range(count):
        end = rpm.index(b"\0", cursor)
        values.append(rpm[cursor:end].decode("utf-8"))
        cursor = end + 1
    return values

require_names = string_array(1049)
for dependency in (
    "libX11.so.6()(64bit)",
    "libXtst.so.6()(64bit)",
    "libxcb.so.1()(64bit)",
    "libX11-xcb.so.1()(64bit)",
    "libXcursor.so.1()(64bit)",
    "libXi.so.6()(64bit)",
    "libxkbcommon.so.0()(64bit)",
    "libxkbcommon-x11.so.0()(64bit)",
    "libwayland-client.so.0()(64bit)",
    "libwayland-cursor.so.0()(64bit)",
    "libwayland-egl.so.1()(64bit)",
    "libgio-2.0.so.0()(64bit)",
    "libfontconfig.so.1()(64bit)",
    "libwebkit2gtk-4.1.so.0()(64bit)",
    "libgtk-3.so.0()(64bit)",
    "libgdk-3.so.0()(64bit)",
    "libsoup-3.0.so.0()(64bit)",
    "libjavascriptcoregtk-4.1.so.0()(64bit)",
    "libgobject-2.0.so.0()(64bit)",
    "libglib-2.0.so.0()(64bit)",
    "libc.so.6()(64bit)",
    "libc.so.6(GLIBC_2.35)(64bit)",
    "libm.so.6()(64bit)",
    "libgcc_s.so.1()(64bit)",
):
    assert dependency in require_names
payload_start = signature_end + 16 + main_entries * 16 + main_store_len
payload = gzip.decompress(rpm[payload_start:])
assert payload.startswith(b"070701")
assert b"opt/activitywatch/aw-app\0" in payload
assert b"usr/share/applications/activitywatch.desktop\0" in payload
assert b"TRAILER!!!\0" in payload
PY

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
assert_contains "$AW_DIST_DIR/windows/activitywatch-setup.iss" '#define MyAppName "Acta"'
assert_contains "$AW_DIST_DIR/windows/activitywatch-setup.iss" "aw-app.exe"
assert_contains "$AW_DIST_DIR/windows/activitywatch-setup.iss" "WebView2RuntimeInstalled"
assert_contains "$AW_DIST_DIR/windows/activitywatch-setup.iss" "MicrosoftEdgeWebview2Setup.exe"
assert_contains "$AW_DIST_DIR/windows/activitywatch-setup.iss" "OwnsEntry := RegQueryStringValue"
assert_not_contains "$AW_DIST_DIR/windows/activitywatch-setup.iss" "OwnsEntry := not RegQueryStringValue"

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
    if [[ "$artifact" == *.AppImage ]]; then
        printf '\177ELF fixture artifact\n' > "$UPDATER_FIXTURES/$artifact"
    else
        printf 'fixture artifact\n' > "$UPDATER_FIXTURES/$artifact"
    fi
    printf 'fixture-signature\n' > "$UPDATER_FIXTURES/$artifact.sig"
done
python_exec "$PACKAGING_DIR/scripts/generate_update_manifest.py" \
    --version v0.14.0b5 \
    --notes "fixture notes" \
    --repo example/activitywatch-rune \
    --tag v0.14.0b5 \
    --dist "$UPDATER_FIXTURES" \
    --output "$TMP_ROOT/latest.json" >/dev/null
python_exec - "$TMP_ROOT/latest.json" <<'PY'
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
python_exec "$PACKAGING_DIR/scripts/generate_update_manifest.py" \
    --version v0.14.0b5 \
    --notes "research fixture notes" \
    --repo example/activitywatch-rune \
    --tag v0.14.0b5-research \
    --dist "$UPDATER_FIXTURES" \
    --output "$TMP_ROOT/latest-research.json" >/dev/null
python_exec - "$TMP_ROOT/latest-research.json" <<'PY'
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

# Manifest generation fail-closed checks: a signature without artifact bytes,
# an empty artifact/signature, and a filename family mismatched to its Tauri
# platform key are all release-composition errors rather than silently omitted.
BAD_UPDATER_FIXTURES="$TMP_ROOT/bad-updater-fixtures"
mkdir -p "$BAD_UPDATER_FIXTURES"
printf 'fixture-signature\n' > "$BAD_UPDATER_FIXTURES/activitywatch-rune-0.14.0b5-darwin-aarch64.app.tar.gz.sig"
if python_exec "$PACKAGING_DIR/scripts/generate_update_manifest.py" \
    --version v0.14.0b5 --notes fixture --repo example/activitywatch-rune \
    --tag v0.14.0b5 --dist "$BAD_UPDATER_FIXTURES" \
    --output "$TMP_ROOT/orphan.json" >/dev/null 2>&1; then
    fail "updater manifest accepted an orphan .sig without artifact bytes"
fi
rm -f "${BAD_UPDATER_FIXTURES:?}"/*
printf 'not a macOS app tarball\n' > "$BAD_UPDATER_FIXTURES/activitywatch-rune-0.14.0b5-darwin-aarch64.dmg"
printf 'fixture-signature\n' > "$BAD_UPDATER_FIXTURES/activitywatch-rune-0.14.0b5-darwin-aarch64.dmg.sig"
if python_exec "$PACKAGING_DIR/scripts/generate_update_manifest.py" \
    --version v0.14.0b5 --notes fixture --repo example/activitywatch-rune \
    --tag v0.14.0b5 --dist "$BAD_UPDATER_FIXTURES" \
    --output "$TMP_ROOT/wrong-family.json" >/dev/null 2>&1; then
    fail "updater manifest accepted a macOS .dmg as an updater artifact"
fi
rm -f "${BAD_UPDATER_FIXTURES:?}"/*
: > "$BAD_UPDATER_FIXTURES/activitywatch-rune-0.14.0b5-linux-x86_64-deb.deb"
printf 'fixture-signature\n' > "$BAD_UPDATER_FIXTURES/activitywatch-rune-0.14.0b5-linux-x86_64-deb.deb.sig"
if python_exec "$PACKAGING_DIR/scripts/generate_update_manifest.py" \
    --version v0.14.0b5 --notes fixture --repo example/activitywatch-rune \
    --tag v0.14.0b5 --dist "$BAD_UPDATER_FIXTURES" \
    --output "$TMP_ROOT/empty-artifact.json" >/dev/null 2>&1; then
    fail "updater manifest accepted an empty deb artifact"
fi

# The research publisher validates the complete upstream-style target matrix
# offline here. Its monotonic gate accepts only a higher SemVer precedence,
# treats byte-identical replay as a no-op, and refuses regressions and
# equal-precedence content conflicts (including build metadata changes).
RESEARCH_FIXTURE="$TMP_ROOT/research-feed-fixture"
mkdir -p "$RESEARCH_FIXTURE"
python_exec - "$PACKAGING_DIR/scripts/publish_research_feed.py" "$RESEARCH_FIXTURE" <<'PY'
import importlib.util
import json
from pathlib import Path
import subprocess
import sys

script = Path(sys.argv[1])
root = Path(sys.argv[2])
spec = importlib.util.spec_from_file_location("publish_research_feed", script)
publisher = importlib.util.module_from_spec(spec)
spec.loader.exec_module(publisher)

tag = "v0.14.0b5-research"
raw = "0.14.0b5"
base = f"https://github.com/definitelynotguru/acta/releases/download/{tag}/"
manifest = {
    "version": "0.14.0-beta.5",
    "notes": tag,
    "pub_date": "2026-09-09T00:00:00Z",
    "platforms": {},
}
release = {
    "tag_name": tag,
    "draft": False,
    "immutable": True,
    "published_at": "2026-09-09T00:00:00Z",
    "assets": [],
}
for target, extensions in publisher.TARGETS.items():
    name = f"activitywatch-rune-research-{raw}-{target}.{extensions[0]}"
    manifest["platforms"][target] = {"url": base + name, "signature": "fixture-signature"}
    for asset_name, content in ((name, "artifact"), (name + ".sig", "fixture-signature\n")):
        release["assets"].append({
            "name": asset_name,
            "state": "uploaded",
            "size": len(content),
            "browser_download_url": base + asset_name,
            "content": content,
        })
manifest_path = root / "latest-research.json"
release_path = root / "release.json"
manifest_path.write_text(json.dumps(manifest), encoding="utf-8")
release_path.write_text(json.dumps(release), encoding="utf-8")
# Keep the upstream positional fetch API working for release-validation callers.
publisher.validate_manifest(manifest, release, tag, lambda _: b"fixture-signature\n")
subprocess.run([
    sys.executable,
    str(script),
    "--manifest", str(manifest_path),
    "--tag", tag,
    "--expected-parent", "absent",
    "--work-dir", str(root / "unused-candidate"),
    "--release-json", str(release_path),
    "--validate-only",
], check=True, stdout=subprocess.PIPE)

assert publisher.compare_feed_versions(manifest, manifest) == "noop"
newer = dict(manifest, version="0.14.0-beta.10")
assert publisher.compare_feed_versions(manifest, newer) == "advance"
older = dict(manifest, version="0.14.0-beta.4")
try:
    publisher.compare_feed_versions(manifest, older)
except ValueError as exc:
    assert "regression" in str(exc)
else:
    raise AssertionError("research feed accepted a version regression")
conflict = dict(manifest, notes="changed")
try:
    publisher.compare_feed_versions(manifest, conflict)
except ValueError as exc:
    assert "Conflicting" in str(exc)
else:
    raise AssertionError("research feed accepted conflicting equal-version content")
build_conflict = dict(manifest, version="0.14.0-beta.5+build.1")
try:
    publisher.compare_feed_versions(manifest, build_conflict)
except ValueError as exc:
    assert "Conflicting" in str(exc)
else:
    raise AssertionError("research feed accepted a build-metadata-only conflict")
PY

# Release-signing fixtures. These are structurally valid Tauri/minisign
# envelopes made from deterministic test bytes. They are not cryptographic
# signatures and the fixture private key is not a real secret; the mock signer
# exists only to exercise the packaging pipeline without network or key material.
UPDATER_KEYS="$TMP_ROOT/updater-keys"
mkdir -p "$UPDATER_KEYS"
python_exec - "$UPDATER_KEYS" <<'PY'
import base64
import os
from pathlib import Path
import sys
import textwrap

root = Path(sys.argv[1])
key_id = bytes.fromhex("0011223344556677")
public_packet = b"Ed" + key_id + b"K" * 32
public_text = (
    "untrusted comment: fixture updater public key\n"
    + base64.b64encode(public_packet).decode()
    + "\n"
)
public_envelope = base64.b64encode(public_text.encode()).decode()
(root / "public-key.txt").write_text(public_envelope + "\n", encoding="utf-8")

mock = root / "mock-tauri-signer.py"
mock.write_text(textwrap.dedent('''\
    #!/usr/bin/env python3
    import base64
    import os
    from pathlib import Path
    import sys

    artifact = Path(sys.argv[-1])
    version = ""
    if "--app-version" in sys.argv:
        version = sys.argv[sys.argv.index("--app-version") + 1]
    key_id = bytes.fromhex("0011223344556677")
    packet = b"ED" + key_id + b"S" * 64
    global_signature = b"G" * 64
    text = "\\n".join([
        "untrusted comment: signature from fixture tauri secret key",
        base64.b64encode(packet).decode(),
        "trusted comment: timestamp:1\\tfile:" + os.path.basename(artifact) + "\\tversion:" + version,
        base64.b64encode(global_signature).decode(),
    ]) + "\\n"
    artifact.with_name(artifact.name + ".sig").write_text(
        base64.b64encode(text.encode()).decode() + "\\n", encoding="utf-8"
    )
    '''), encoding="utf-8")
mock.chmod(0o755)
PY
MOCK_SIGNER="$UPDATER_KEYS/mock-tauri-signer.py"
assert_executable "$MOCK_SIGNER"
export ACTA_UPDATE_PUBLIC_KEY
ACTA_UPDATE_PUBLIC_KEY="$(tr -d '\n' < "$UPDATER_KEYS/public-key.txt")"
export TAURI_SIGNING_PRIVATE_KEY="fixture-private-key-not-a-real-secret"
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD=""
export ACTA_TAURI_SIGNER_BIN="$MOCK_SIGNER"

python_exec "$PACKAGING_DIR/scripts/updater_signing.py" validate-public-key >/dev/null

# The signing key generator must refuse to write real keys into the repository.
if "$PACKAGING_DIR/scripts/generate-updater-keypair.sh" "$PACKAGING_DIR" >/dev/null 2>&1; then
    fail "updater key generation must refuse an in-repository output directory"
fi

# Signing without the compile-time public key fails before invoking even the
# mock signer, preventing a signed artifact that clients cannot validate.
printf 'unsigned fixture\n' > "$TMP_ROOT/unsigned-fixture.bin"
if (
    unset ACTA_UPDATE_PUBLIC_KEY
    python_exec "$PACKAGING_DIR/scripts/updater_signing.py" sign "$TMP_ROOT/unsigned-fixture.bin" --version 0.14.0b5
) >/dev/null 2>&1; then
    fail "updater signing must require ACTA_UPDATE_PUBLIC_KEY"
fi
[[ ! -e "$TMP_ROOT/unsigned-fixture.bin.sig" ]] || fail "failed signing left a .sig artifact behind"

# Package and mock-sign the macOS payload produced by the earlier fixture test.
# The payload archive must contain the complete Acta.app, not a bare executable.
rm -rf "$AW_DIST_DIR/updater"
AW_VERSION=0.14.0b5 \
AW_SIGN_UPDATER=1 \
AW_UPDATER_PLATFORM=macos \
AW_PACKAGE_ARCH=arm64 \
AW_REQUIRE_UPDATER_ARTIFACT=1 \
    "$PACKAGING_DIR/scripts/package-updater-artifacts.sh" >/dev/null
MAC_UPDATER="$AW_DIST_DIR/updater/activitywatch-rune-0.14.0b5-darwin-aarch64.app.tar.gz"
assert_file "$MAC_UPDATER"
assert_file "$MAC_UPDATER.sig"
grep -q '^Acta.app/Contents/MacOS/aw-app$' <<< "$(tar -tzf "$MAC_UPDATER" | tr -d '\r')" \
    || fail "macOS updater archive lacks Acta.app/Contents/MacOS/aw-app"
grep -q '^Acta.app/Contents/MacOS/aw-modules/aw-watcher-window$' <<< "$(tar -tzf "$MAC_UPDATER" | tr -d '\r')" \
    || fail "macOS updater archive lacks the window watcher"
python_exec "$PACKAGING_DIR/scripts/updater_signing.py" validate-signature \
    "$MAC_UPDATER.sig" --version 0.14.0-beta.5 --require-signed-version >/dev/null

# Linux uses the upstream-compatible unsuffixed platform key for AppImage.
printf '\177ELF fixture AppImage\n' > "$AW_DIST_DIR/linux/Acta-fixture-x86_64.AppImage"
AW_VERSION=0.14.0b5 \
AW_SIGN_UPDATER=1 \
AW_UPDATER_PLATFORM=linux \
AW_PACKAGE_ARCH=x86_64 \
AW_REQUIRE_LINUX_UPDATER=1 \
AW_REQUIRE_UPDATER_ARTIFACT=1 \
    "$PACKAGING_DIR/scripts/package-updater-artifacts.sh" >/dev/null
LINUX_UPDATER="$AW_DIST_DIR/updater/activitywatch-rune-0.14.0b5-linux-x86_64.AppImage"
LINUX_DEB_UPDATER="$AW_DIST_DIR/updater/activitywatch-rune-0.14.0b5-linux-x86_64-deb.deb"
LINUX_RPM_UPDATER="$AW_DIST_DIR/updater/activitywatch-rune-0.14.0b5-linux-x86_64-rpm.rpm"
assert_file "$LINUX_UPDATER"
assert_file "$LINUX_UPDATER.sig"
assert_file "$LINUX_DEB_UPDATER"
assert_file "$LINUX_DEB_UPDATER.sig"
assert_file "$LINUX_RPM_UPDATER"
assert_file "$LINUX_RPM_UPDATER.sig"
python_exec "$PACKAGING_DIR/scripts/validate_updater_artifact.py" "$LINUX_DEB_UPDATER" deb >/dev/null
python_exec "$PACKAGING_DIR/scripts/validate_updater_artifact.py" "$LINUX_RPM_UPDATER" rpm >/dev/null
printf 'not a deb\n' > "$TMP_ROOT/not-a.deb"
if python_exec "$PACKAGING_DIR/scripts/validate_updater_artifact.py" "$TMP_ROOT/not-a.deb" deb >/dev/null 2>&1; then
    fail "deb artifact family validation accepted non-deb bytes"
fi

# Windows support is present for a tested NSIS/MSI-compatible installer input.
# The fixture .exe only exercises archive composition; no installer is run.
printf 'MZ fixture installer\n' > "$TMP_ROOT/ActaUpdaterSetup.exe"
AW_VERSION=0.14.0b5 \
AW_SIGN_UPDATER=1 \
AW_UPDATER_PLATFORM=windows \
AW_PACKAGE_ARCH=x86_64 \
AW_WINDOWS_UPDATER_INSTALLER="$TMP_ROOT/ActaUpdaterSetup.exe" \
AW_REQUIRE_WINDOWS_UPDATER=1 \
AW_REQUIRE_UPDATER_ARTIFACT=1 \
    "$PACKAGING_DIR/scripts/package-updater-artifacts.sh" >/dev/null
WIN_UPDATER="$AW_DIST_DIR/updater/activitywatch-rune-0.14.0b5-windows-x86_64.nsis.zip"
assert_file "$WIN_UPDATER"
assert_file "$WIN_UPDATER.sig"
python_exec - "$WIN_UPDATER" <<'PY'
import sys
import zipfile
with zipfile.ZipFile(sys.argv[1]) as archive:
    assert archive.namelist() == ["ActaUpdaterSetup.exe"]
PY

# The final manifest consumes only signed artifacts and every signature must
# have the outer base64 Tauri envelope, minisign packet lengths, signed version,
# and public-key key ID expected by release clients.
python_exec "$PACKAGING_DIR/scripts/generate_update_manifest.py" \
    --version v0.14.0b5 \
    --notes "signed fixture notes" \
    --repo example/activitywatch-rune \
    --tag v0.14.0b5 \
    --dist "$AW_DIST_DIR/updater" \
    --output "$TMP_ROOT/signed-latest.json" >/dev/null
python_exec "$PACKAGING_DIR/scripts/updater_signing.py" validate-manifest \
    "$TMP_ROOT/signed-latest.json" >/dev/null
python_exec - "$TMP_ROOT/signed-latest.json" <<'PY'
import json
import sys
with open(sys.argv[1], encoding="utf-8") as handle:
    manifest = json.load(handle)
assert manifest["version"] == "0.14.0-beta.5"
assert set(manifest["platforms"]) == {
    "darwin-aarch64",
    "linux-x86_64",
    "linux-x86_64-deb",
    "linux-x86_64-rpm",
    "windows-x86_64",
}
for release in manifest["platforms"].values():
    assert release["signature"].strip()
    assert release["url"].startswith("https://github.com/example/activitywatch-rune/releases/download/v0.14.0b5/")
PY

# Negative controls: a truncated envelope and a key-ID mismatch are rejected.
cp "$MAC_UPDATER.sig" "$TMP_ROOT/truncated.sig"
python_exec - "$TMP_ROOT/truncated.sig" <<'PY'
import base64
import sys
path = sys.argv[1]
encoded = open(path, encoding="utf-8").read().strip()
raw = base64.b64decode(encoded).decode()
lines = raw.splitlines()
lines[1] = base64.b64encode(b"ED" + bytes.fromhex("0011223344556677") + b"short").decode()
open(path, "w", encoding="utf-8").write(base64.b64encode("\n".join(lines).encode()).decode() + "\n")
PY
if python_exec "$PACKAGING_DIR/scripts/updater_signing.py" validate-signature \
    "$TMP_ROOT/truncated.sig" --version 0.14.0-beta.5 >/dev/null 2>&1; then
    fail "truncated updater signature envelope was accepted"
fi

python_exec - "$UPDATER_KEYS/wrong-public-key.txt" <<'PY'
import base64
import sys
key_id = bytes.fromhex("8899aabbccddeeff")
packet = b"Ed" + key_id + b"K" * 32
text = "untrusted comment: wrong fixture key\n" + base64.b64encode(packet).decode() + "\n"
open(sys.argv[1], "w", encoding="utf-8").write(base64.b64encode(text.encode()).decode() + "\n")
PY
if (
    ACTA_UPDATE_PUBLIC_KEY="$(tr -d '\n' < "$UPDATER_KEYS/wrong-public-key.txt")"
    export ACTA_UPDATE_PUBLIC_KEY
    python_exec "$PACKAGING_DIR/scripts/updater_signing.py" validate-signature \
        "$MAC_UPDATER.sig" --version 0.14.0-beta.5
) >/dev/null 2>&1; then
    fail "updater signature with a mismatched key ID was accepted"
fi

echo "packaging layout tests passed"
