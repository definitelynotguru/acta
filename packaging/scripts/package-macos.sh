#!/usr/bin/env bash
# Assemble a local macOS ActivityWatch.app. No uploading or notarization is
# performed. Signing is opt-in through APPLE_PERSONALID or AW_ADHOC_SIGN=1.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=common.sh
source "$SCRIPT_DIR/common.sh"

require_or_allow_cross_layout macos
# shellcheck disable=SC2119
# Package scripts intentionally use default cargo arguments.
build_release_binaries

VERSION="$(aw_version)"
APP_NAME="${AW_APP_NAME:-Acta}"
# Keep the executable name fixed: module discovery explicitly excludes aw-app,
# while aw-* watcher siblings remain discoverable.
EXECUTABLE="aw-app"
BUNDLE_ID="${AW_BUNDLE_ID:-net.activitywatch.ActivityWatch}"
DIST_DIR="${AW_DIST_DIR:-$(repo_root)/dist}/macos"
APP_DIR="$DIST_DIR/${APP_NAME}.app"
ARCH="${AW_PACKAGE_ARCH:-$(host_arch)}"

rm -rf "$APP_DIR"
install -d -m 0755 \
    "$APP_DIR/Contents/MacOS/aw-modules" \
    "$APP_DIR/Contents/Resources/notices" \
    "$APP_DIR/Contents/Resources/assets"

copy_required_binary aw-app "" "$APP_DIR/Contents/MacOS"
# The server is embedded in aw-app for normal operation. The standalone server
# remains in the bundle for upstream CLI/API parity and troubleshooting; the
# module manager explicitly excludes aw-server from autodiscovery.
copy_required_binary aw-server "" "$APP_DIR/Contents/MacOS"
# Keep helpers in a directory whose own name starts with aw-. The current
# ModuleManager mirrors upstream discovery and only descends into aw-*
# subdirectories; a generic modules/ directory would be invisible.
copy_required_binary aw-sync "" "$APP_DIR/Contents/MacOS/aw-modules"
copy_required_binary aw-notify "" "$APP_DIR/Contents/MacOS/aw-modules"
copy_required_binary aw-watcher-afk "" "$APP_DIR/Contents/MacOS/aw-modules"
copy_required_binary aw-watcher-window "" "$APP_DIR/Contents/MacOS/aw-modules"
copy_required_binary aw-watcher-input "" "$APP_DIR/Contents/MacOS/aw-modules"

copy_licenses "$APP_DIR/Contents/Resources/notices"
copy_icon_png "$APP_DIR/Contents/Resources/activitywatch.png"

ICON_FILE="activitywatch.png"
if command -v sips >/dev/null 2>&1 && command -v iconutil >/dev/null 2>&1; then
    ICONSET="$DIST_DIR/activitywatch.iconset"
    rm -rf "$ICONSET"
    install -d -m 0755 "$ICONSET"
    # The vendored oracle currently provides a 128 px PNG. Upscaling keeps the
    # bundle structurally complete; replace assets/activitywatch.png with the
    # upstream high-resolution source when the central asset owner adds it.
    sips -z 16 16 "$(packaging_dir)/assets/activitywatch.png" --out "$ICONSET/icon_16x16.png" >/dev/null
    sips -z 32 32 "$(packaging_dir)/assets/activitywatch.png" --out "$ICONSET/icon_16x16@2x.png" >/dev/null
    sips -z 32 32 "$(packaging_dir)/assets/activitywatch.png" --out "$ICONSET/icon_32x32.png" >/dev/null
    sips -z 64 64 "$(packaging_dir)/assets/activitywatch.png" --out "$ICONSET/icon_32x32@2x.png" >/dev/null
    sips -z 128 128 "$(packaging_dir)/assets/activitywatch.png" --out "$ICONSET/icon_128x128.png" >/dev/null
    sips -z 256 256 "$(packaging_dir)/assets/activitywatch.png" --out "$ICONSET/icon_128x128@2x.png" >/dev/null
    sips -z 256 256 "$(packaging_dir)/assets/activitywatch.png" --out "$ICONSET/icon_256x256.png" >/dev/null
    sips -z 512 512 "$(packaging_dir)/assets/activitywatch.png" --out "$ICONSET/icon_256x256@2x.png" >/dev/null
    sips -z 512 512 "$(packaging_dir)/assets/activitywatch.png" --out "$ICONSET/icon_512x512.png" >/dev/null
    sips -z 1024 1024 "$(packaging_dir)/assets/activitywatch.png" --out "$ICONSET/icon_512x512@2x.png" >/dev/null
    if iconutil -c icns "$ICONSET" -o "$APP_DIR/Contents/Resources/activitywatch.icns" >/dev/null 2>&1; then
        ICON_FILE="activitywatch.icns"
    fi
    rm -rf "$ICONSET"
fi

python_exec "$SCRIPT_DIR/render_template.py" \
    "$(packaging_dir)/macos/Info.plist.in" \
    "$APP_DIR/Contents/Info.plist" \
    APP_NAME="$APP_NAME" \
    EXECUTABLE="$EXECUTABLE" \
    BUNDLE_ID="$BUNDLE_ID" \
    VERSION="$VERSION" \
    MIN_MACOS="${MACOSX_DEPLOYMENT_TARGET:-12.0}" \
    ICON_FILE="$ICON_FILE"
printf 'APPL????' > "$APP_DIR/Contents/PkgInfo"

sign_macho_tree() {
    local identity="$1"
    local adhoc="$2"
    local candidate
    while IFS= read -r -d '' candidate; do
        if grep -q 'Mach-O' <<< "$(file -b "$candidate")"; then
            if [[ "$adhoc" == "1" ]]; then
                codesign --force --sign - "$candidate"
            else
                codesign --force --options runtime --timestamp \
                    --entitlements "$(packaging_dir)/macos/helper-entitlements.plist" \
                    --sign "$identity" "$candidate"
            fi
        fi
    done < <(find "$APP_DIR/Contents/MacOS" -type f -print0)

    if [[ "$adhoc" == "1" ]]; then
        codesign --force --sign - "$APP_DIR"
    else
        codesign --force --options runtime --timestamp \
            --entitlements "$(packaging_dir)/macos/app-entitlements.plist" \
            --sign "$identity" "$APP_DIR"
    fi
}

if [[ -n "${APPLE_PERSONALID:-}" ]]; then
    echo "signing with APPLE_PERSONALID inside out (no notarization/upload)"
    sign_macho_tree "$APPLE_PERSONALID" 0
elif [[ "${AW_ADHOC_SIGN:-0}" == "1" ]]; then
    echo "ad-hoc signing bundle for local use"
    sign_macho_tree "-" 1
else
    echo "unsigned: set AW_ADHOC_SIGN=1 for a local ad-hoc signature or APPLE_PERSONALID for Developer ID signing"
fi

if [[ "${AW_PACKAGE_ARCHIVE:-1}" == "1" ]]; then
    ARCHIVE="$DIST_DIR/activitywatch-${VERSION}-macos-${ARCH}.zip"
    rm -f "$ARCHIVE"
    (cd "$DIST_DIR" && ditto -c -k --keepParent "${APP_NAME}.app" "$ARCHIVE")
    echo "archive: $ARCHIVE"
fi

echo "macOS bundle: $APP_DIR"
