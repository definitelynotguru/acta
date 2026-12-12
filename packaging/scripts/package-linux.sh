#!/usr/bin/env bash
# Assemble a Linux tarball/AppDir layout. AppImage creation is opt-in and uses
# only locally installed linuxdeploy/appimagetool; this script never downloads,
# uploads, signs, or publishes artifacts.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=common.sh
source "$SCRIPT_DIR/common.sh"

require_or_allow_cross_layout linux
# shellcheck disable=SC2119
# Package scripts intentionally use default cargo arguments.
build_release_binaries
build_linux_awatcher

VERSION="$(aw_version)"
DIST_DIR="${AW_DIST_DIR:-$(repo_root)/dist}/linux"
APPDIR="$DIST_DIR/activitywatch"
ARCH="${AW_PACKAGE_ARCH:-$(host_arch)}"

rm -rf "$APPDIR"
install -d -m 0755 \
    "$APPDIR/icons/hicolor/128x128/apps" \
    "$APPDIR/licenses" \
    "$APPDIR/systemd"

# Upstream's zip puts executables in one flat directory. That shape is kept:
# the Rune module manager recursively discovers aw-* executables beside the
# main binary, while explicitly excluding aw-server and aw-app.
copy_required_binary aw-app "" "$APPDIR"
copy_required_binary aw-server "" "$APPDIR"
copy_required_binary aw-sync "" "$APPDIR"
copy_required_binary aw-notify "" "$APPDIR"
copy_required_binary aw-watcher-afk "" "$APPDIR"
copy_required_binary aw-watcher-window "" "$APPDIR"
copy_required_binary aw-watcher-input "" "$APPDIR"
# Upstream stages the awatcher binary under the module-manager name aw-awatcher.
AWATCHER_SOURCE="$(awatcher_release_dir)/awatcher"
[[ -f "$AWATCHER_SOURCE" ]] || die "required binary missing: $AWATCHER_SOURCE (Linux packages require awatcher for Wayland support)"
install -m 0755 "$AWATCHER_SOURCE" "$APPDIR/aw-awatcher"

install -m 0644 "$(packaging_dir)/linux/activitywatch.desktop.in" "$APPDIR/activitywatch.desktop"
install -m 0644 "$(packaging_dir)/linux/systemd/activitywatch.service" "$APPDIR/systemd/activitywatch.service"
install -m 0644 "$(packaging_dir)/linux/systemd/aw-watcher-afk.service" "$APPDIR/systemd/aw-watcher-afk.service"
install -m 0644 "$(packaging_dir)/linux/systemd/aw-watcher-window.service" "$APPDIR/systemd/aw-watcher-window.service"
copy_licenses "$APPDIR/licenses"
copy_icon_png "$APPDIR/icons/hicolor/128x128/apps/activitywatch.png"
install -m 0644 "$(packaging_dir)/assets/activitywatch.png" "$APPDIR/activitywatch.png"

cat > "$APPDIR/AppRun" <<'EOF'
#!/bin/sh
DIR="$(dirname "$(readlink -f "$0")")"
exec "$DIR/aw-app" "$@"
EOF
chmod 0755 "$APPDIR/AppRun"

if [[ "${AW_PACKAGE_ARCHIVE:-1}" == "1" ]]; then
    ARCHIVE="$DIST_DIR/activitywatch-${VERSION}-linux-${ARCH}.tar.gz"
    rm -f "$ARCHIVE"
    COPYFILE_DISABLE=1 tar -C "$DIST_DIR" -czf "$ARCHIVE" activitywatch
    echo "archive: $ARCHIVE"
fi

if [[ "${AW_BUILD_APPIMAGE:-0}" == "1" ]]; then
    if ! command -v linuxdeploy >/dev/null 2>&1 || ! command -v appimagetool >/dev/null 2>&1; then
        die "AW_BUILD_APPIMAGE=1 requires linuxdeploy and appimagetool in PATH; network downloads are intentionally not implicit"
    fi
    (
        cd "$DIST_DIR"
        linuxdeploy \
            --appdir "$APPDIR" \
            --executable "$APPDIR/aw-app" \
            --desktop-file "$APPDIR/activitywatch.desktop" \
            --icon-file "$APPDIR/icons/hicolor/128x128/apps/activitywatch.png" \
            --icon-filename activitywatch \
            --output appimage
    )
fi

# deb/rpm generation is explicit: the writers are host-neutral and deterministic,
# but runtime installation still needs validation on the relevant Linux family
# before a release operator chooses to publish these updater artifacts.
linux_package_formats=()
if [[ "${AW_BUILD_DEB:-0}" == "1" || "${AW_BUILD_LINUX_PACKAGES:-0}" == "1" ]]; then
    linux_package_formats+=(deb)
fi
if [[ "${AW_BUILD_RPM:-0}" == "1" || "${AW_BUILD_LINUX_PACKAGES:-0}" == "1" ]]; then
    linux_package_formats+=(rpm)
fi
if (( ${#linux_package_formats[@]} > 0 )); then
    edition="${AW_EDITION:-standard}"
    case "$edition" in
        standard|research) ;;
        *) die "AW_EDITION must be standard or research when building Linux packages" ;;
    esac
    package_version="${VERSION%-research}"
    formats_csv="$(IFS=,; printf '%s' "${linux_package_formats[*]}")"
    python_exec "$(packaging_dir)/scripts/build_linux_packages.py" \
        --appdir "$APPDIR" \
        --version "$package_version" \
        --arch "$ARCH" \
        --edition "$edition" \
        --output-dir "$DIST_DIR" \
        --formats "$formats_csv"
fi

echo "Linux AppDir/tar layout: $APPDIR"
