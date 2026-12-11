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

# Release-signing fixtures. These are structurally valid Tauri/minisign
# envelopes made from deterministic test bytes. They are not cryptographic
# signatures and the fixture private key is not a real secret; the mock signer
# exists only to exercise the packaging pipeline without network or key material.
UPDATER_KEYS="$TMP_ROOT/updater-keys"
mkdir -p "$UPDATER_KEYS"
python3 - "$UPDATER_KEYS" <<'PY'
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

python3 "$PACKAGING_DIR/scripts/updater_signing.py" validate-public-key >/dev/null

# The signing key generator must refuse to write real keys into the repository.
if "$PACKAGING_DIR/scripts/generate-updater-keypair.sh" "$PACKAGING_DIR" >/dev/null 2>&1; then
    fail "updater key generation must refuse an in-repository output directory"
fi

# Signing without the compile-time public key fails before invoking even the
# mock signer, preventing a signed artifact that clients cannot validate.
printf 'unsigned fixture\n' > "$TMP_ROOT/unsigned-fixture.bin"
if (
    unset ACTA_UPDATE_PUBLIC_KEY
    python3 "$PACKAGING_DIR/scripts/updater_signing.py" sign "$TMP_ROOT/unsigned-fixture.bin" --version 0.14.0b5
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
tar -tzf "$MAC_UPDATER" | grep -q '^Acta.app/Contents/MacOS/aw-app$' \
    || fail "macOS updater archive lacks Acta.app/Contents/MacOS/aw-app"
tar -tzf "$MAC_UPDATER" | grep -q '^Acta.app/Contents/MacOS/aw-modules/aw-watcher-window$' \
    || fail "macOS updater archive lacks the window watcher"
python3 "$PACKAGING_DIR/scripts/updater_signing.py" validate-signature \
    "$MAC_UPDATER.sig" --version 0.14.0-beta.5 --require-signed-version >/dev/null

# Linux uses the upstream-compatible unsuffixed platform key for AppImage.
printf 'fixture AppImage\n' > "$AW_DIST_DIR/linux/Acta-fixture-x86_64.AppImage"
AW_VERSION=0.14.0b5 \
AW_SIGN_UPDATER=1 \
AW_UPDATER_PLATFORM=linux \
AW_PACKAGE_ARCH=x86_64 \
AW_REQUIRE_LINUX_UPDATER=1 \
AW_REQUIRE_UPDATER_ARTIFACT=1 \
    "$PACKAGING_DIR/scripts/package-updater-artifacts.sh" >/dev/null
LINUX_UPDATER="$AW_DIST_DIR/updater/activitywatch-rune-0.14.0b5-linux-x86_64.AppImage"
assert_file "$LINUX_UPDATER"
assert_file "$LINUX_UPDATER.sig"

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
python3 - "$WIN_UPDATER" <<'PY'
import sys
import zipfile
with zipfile.ZipFile(sys.argv[1]) as archive:
    assert archive.namelist() == ["ActaUpdaterSetup.exe"]
PY

# The final manifest consumes only signed artifacts and every signature must
# have the outer base64 Tauri envelope, minisign packet lengths, signed version,
# and public-key key ID expected by release clients.
python3 "$PACKAGING_DIR/scripts/generate_update_manifest.py" \
    --version v0.14.0b5 \
    --notes "signed fixture notes" \
    --repo example/activitywatch-rune \
    --tag v0.14.0b5 \
    --dist "$AW_DIST_DIR/updater" \
    --output "$TMP_ROOT/signed-latest.json" >/dev/null
python3 "$PACKAGING_DIR/scripts/updater_signing.py" validate-manifest \
    "$TMP_ROOT/signed-latest.json" >/dev/null
python3 - "$TMP_ROOT/signed-latest.json" <<'PY'
import json
import sys
with open(sys.argv[1], encoding="utf-8") as handle:
    manifest = json.load(handle)
assert manifest["version"] == "0.14.0-beta.5"
assert set(manifest["platforms"]) == {
    "darwin-aarch64",
    "linux-x86_64",
    "windows-x86_64",
}
for release in manifest["platforms"].values():
    assert release["signature"].strip()
    assert release["url"].startswith("https://github.com/example/activitywatch-rune/releases/download/v0.14.0b5/")
PY

# Negative controls: a truncated envelope and a key-ID mismatch are rejected.
cp "$MAC_UPDATER.sig" "$TMP_ROOT/truncated.sig"
python3 - "$TMP_ROOT/truncated.sig" <<'PY'
import base64
import sys
path = sys.argv[1]
encoded = open(path, encoding="utf-8").read().strip()
raw = base64.b64decode(encoded).decode()
lines = raw.splitlines()
lines[1] = base64.b64encode(b"ED" + bytes.fromhex("0011223344556677") + b"short").decode()
open(path, "w", encoding="utf-8").write(base64.b64encode("\n".join(lines).encode()).decode() + "\n")
PY
if python3 "$PACKAGING_DIR/scripts/updater_signing.py" validate-signature \
    "$TMP_ROOT/truncated.sig" --version 0.14.0-beta.5 >/dev/null 2>&1; then
    fail "truncated updater signature envelope was accepted"
fi

python3 - "$UPDATER_KEYS/wrong-public-key.txt" <<'PY'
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
    python3 "$PACKAGING_DIR/scripts/updater_signing.py" validate-signature \
        "$MAC_UPDATER.sig" --version 0.14.0-beta.5
) >/dev/null 2>&1; then
    fail "updater signature with a mismatched key ID was accepted"
fi

echo "packaging layout tests passed"
