#!/usr/bin/env bash
# Assemble a Windows zip/installer layout. The script is intended for Git Bash
# on Windows but can compose a cross-built tree anywhere when the .exe files
# already exist. It never signs, uploads, or publishes artifacts.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=common.sh
source "$SCRIPT_DIR/common.sh"

require_or_allow_cross_layout windows
# shellcheck disable=SC2119
# Package scripts intentionally use default cargo arguments.
build_release_binaries

VERSION="$(aw_version)"
DIST_DIR="${AW_DIST_DIR:-$(repo_root)/dist}/windows"
STAGE="$DIST_DIR/activitywatch"
ARCH="${AW_PACKAGE_ARCH:-$(host_arch)}"

rm -rf "$STAGE"
install -d -m 0755 "$STAGE/assets" "$STAGE/licenses"

copy_required_binary aw-app .exe "$STAGE"
copy_required_binary aw-server .exe "$STAGE"
copy_required_binary aw-sync .exe "$STAGE"
copy_required_binary aw-notify .exe "$STAGE"
copy_required_binary aw-watcher-afk .exe "$STAGE"
copy_required_binary aw-watcher-window .exe "$STAGE"
copy_required_binary aw-watcher-input .exe "$STAGE"
copy_licenses "$STAGE/licenses"
copy_icon_png "$STAGE/assets/activitywatch.png"
python_exec "$SCRIPT_DIR/png_to_ico.py" \
    "$(packaging_dir)/assets/activitywatch.png" \
    "$STAGE/assets/activitywatch.ico"
ISS_DIST_DIR="$DIST_DIR"
if command -v cygpath >/dev/null 2>&1; then
    # Inno expects native Windows paths even when this script runs in Git Bash.
    ISS_DIST_DIR="$(cygpath -w "$DIST_DIR")"
fi
python_exec "$SCRIPT_DIR/render_template.py" \
    "$(packaging_dir)/windows/activitywatch-setup.iss" \
    "$DIST_DIR/activitywatch-setup.iss" \
    DIST_DIR="$ISS_DIST_DIR"

patch_subsystem_if_pe() {
    local binary="$1"
    # Fixture layout tests use placeholder bytes. Real cargo PE output starts
    # with MZ; only patch real PE files so cross-layout composition stays testable.
    if [[ $(dd if="$binary" bs=2 count=1 2>/dev/null) == "MZ" ]]; then
        python_exec "$SCRIPT_DIR/pe_subsystem.py" "$binary" windows
    else
        echo "note: skipping subsystem patch for non-PE fixture/file: $binary" >&2
    fi
}

# Upstream aw-qt is built console=False on Windows, and upstream aw-tauri uses
# CREATE_NO_WINDOW for child modules. The Rust app does not yet have either code
# integration in this ownership scope, so the package defaults to marking the GUI
# executable and managed watcher helpers as WINDOWS_GUI. This is transparently
# opt-out for CLI debugging.
if [[ "${AW_WINDOWS_SUBSYSTEM:-1}" == "1" ]]; then
    patch_subsystem_if_pe "$STAGE/aw-app.exe"
fi
if [[ "${AW_WINDOWS_SUBSYSTEM_HELPERS:-1}" == "1" ]]; then
    patch_subsystem_if_pe "$STAGE/aw-sync.exe"
    patch_subsystem_if_pe "$STAGE/aw-notify.exe"
    patch_subsystem_if_pe "$STAGE/aw-watcher-afk.exe"
    patch_subsystem_if_pe "$STAGE/aw-watcher-window.exe"
    patch_subsystem_if_pe "$STAGE/aw-watcher-input.exe"
fi

if [[ "${AW_PACKAGE_ARCHIVE:-1}" == "1" ]]; then
    ARCHIVE="$DIST_DIR/activitywatch-${VERSION}-windows-${ARCH}.zip"
    rm -f "$ARCHIVE"
    if command -v 7z >/dev/null 2>&1; then
        (cd "$DIST_DIR" && 7z a "$ARCHIVE" activitywatch >/dev/null)
    elif command -v zip >/dev/null 2>&1; then
        (cd "$DIST_DIR" && zip -qr "$ARCHIVE" activitywatch)
    else
        DIST_NATIVE="$DIST_DIR"
        ARCHIVE_NATIVE="$ARCHIVE"
        if command -v cygpath >/dev/null 2>&1; then
            DIST_NATIVE="$(cygpath -w "$DIST_DIR")"
            ARCHIVE_NATIVE="$(cygpath -w "$ARCHIVE")"
        fi
        python_exec "$SCRIPT_DIR/zip_directory.py" "$DIST_NATIVE" activitywatch "$ARCHIVE_NATIVE"
    fi
    [[ -f "$ARCHIVE" ]] && echo "archive: $ARCHIVE"
fi

if [[ "${AW_BUILD_INSTALLER:-0}" == "1" ]]; then
    # Match Tauri-style WebView2 installer behavior: ship Microsoft's small
    # evergreen bootstrapper with the installer and run it only when the runtime
    # is absent. The bootstrapper downloads the architecture-matched runtime at
    # install time; packaging needs network access unless a local override URL is
    # supplied. It is kept outside the portable activitywatch directory so the
    # zip does not carry installer-only content.
    WEBVIEW2_SETUP="$DIST_DIR/MicrosoftEdgeWebview2Setup.exe"
    WEBVIEW2_URL="${AW_WEBVIEW2_BOOTSTRAPPER_URL:-https://go.microsoft.com/fwlink/p/?LinkId=2124703}"
    if [[ $(dd if="$WEBVIEW2_SETUP" bs=2 count=1 2>/dev/null || true) != "MZ" ]]; then
        curl -fL --retry 3 -o "$WEBVIEW2_SETUP" "$WEBVIEW2_URL"             || die "failed to download the Microsoft WebView2 evergreen bootstrapper"
    fi
    [[ $(dd if="$WEBVIEW2_SETUP" bs=2 count=1 2>/dev/null || true) == "MZ" ]]         || die "Microsoft WebView2 bootstrapper is not a PE executable: $WEBVIEW2_SETUP"
    ISCC=""
    if command -v iscc.exe >/dev/null 2>&1; then
        ISCC="$(command -v iscc.exe)"
    elif [[ -x "/c/Program Files (x86)/Inno Setup 6/iscc.exe" ]]; then
        ISCC="/c/Program Files (x86)/Inno Setup 6/iscc.exe"
    elif [[ -x "/c/Program Files/Inno Setup 6/iscc.exe" ]]; then
        ISCC="/c/Program Files/Inno Setup 6/iscc.exe"
    fi
    [[ -n "$ISCC" ]] || die "AW_BUILD_INSTALLER=1 requires Inno Setup 6 iscc.exe"
    AW_VERSION="$VERSION" "$ISCC" "$DIST_DIR/activitywatch-setup.iss"
fi

echo "Windows layout: $STAGE"
