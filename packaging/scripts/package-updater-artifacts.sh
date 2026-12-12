#!/usr/bin/env bash
# Compose and optionally sign Tauri-compatible updater artifacts for Acta.
# This script never uploads or publishes anything. By default it signs when a
# Tauri private key is present in the environment; set AW_SIGN_UPDATER=1 to
# require signing or AW_SIGN_UPDATER=0 to force unsigned local artifacts.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=common.sh
source "$SCRIPT_DIR/common.sh"

raw_version="${AW_VERSION:?AW_VERSION is required, for example 0.14.0b5}"
raw_version="${raw_version#v}"
edition="${AW_EDITION:-}"
if [[ -z "$edition" ]]; then
    if [[ "$raw_version" == *-research ]]; then
        edition=research
    else
        edition=standard
    fi
fi
case "$edition" in
    standard|research) ;;
    *) die "AW_EDITION must be standard or research, not $edition" ;;
esac
version="${raw_version%-research}"

if [[ -n "${AW_ASSET_PREFIX:-}" ]]; then
    asset_prefix="$AW_ASSET_PREFIX"
elif [[ "$edition" == research ]]; then
    asset_prefix="activitywatch-rune-research"
else
    asset_prefix="activitywatch-rune"
fi

platform="${AW_UPDATER_PLATFORM:-$(host_platform)}"
case "$platform" in
    macos) os_key=darwin ;;
    linux) os_key=linux ;;
    windows) os_key=windows ;;
    *) die "AW_UPDATER_PLATFORM must be macos, linux, or windows, not $platform" ;;
esac
arch="${AW_PACKAGE_ARCH:-$(host_arch)}"
case "$arch" in
    arm64) arch=aarch64 ;;
esac
platform_key="${os_key}-${arch}"

dist_root="${AW_DIST_DIR:-$(repo_root)/dist}"
updater_dir="${AW_UPDATER_DIST_DIR:-$dist_root/updater}"
install -d -m 0755 "$updater_dir"
updater_dir="$(cd "$updater_dir" && pwd)"

signing=0
case "${AW_SIGN_UPDATER:-auto}" in
    1|true|yes)
        signing=1
        ;;
    0|false|no)
        signing=0
        ;;
    auto)
        if [[ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" || -n "${TAURI_SIGNING_PRIVATE_KEY_PATH:-}" ]]; then
            signing=1
        fi
        ;;
    *) die "AW_SIGN_UPDATER must be auto, 0, or 1" ;;
esac

sign_count=0
artifact_count=0

sign_artifact() {
    local artifact="$1"
    if [[ "$signing" == 1 ]]; then
        python_exec "$SCRIPT_DIR/updater_signing.py" sign "$artifact" --version "$version"
        sign_count=$((sign_count + 1))
    fi
    artifact_count=$((artifact_count + 1))
}

copy_and_sign() {
    local source="$1"
    local output_name="$2"
    [[ -f "$source" ]] || die "updater input missing: $source"
    local output="$updater_dir/$output_name"
    rm -f "$output" "$output.sig"
    install -m 0644 "$source" "$output"
    sign_artifact "$output"
}

zip_installer_and_sign() {
    local source="$1"
    local output_name="$2"
    [[ -f "$source" ]] || die "updater input missing: $source"
    local output="$updater_dir/$output_name"
    rm -f "$output" "$output.sig"
    python_exec - "$source" "$output" <<'PY'
import os
import sys
import zipfile

source, output = sys.argv[1:]
with zipfile.ZipFile(output, "w", compression=zipfile.ZIP_DEFLATED) as archive:
    archive.write(source, arcname=os.path.basename(source))
PY
    sign_artifact "$output"
}

case "$platform" in
    macos)
        app_path="${AW_MACOS_APP:-$dist_root/macos/Acta.app}"
        [[ -d "$app_path" ]] || die "macOS app missing: $app_path"
        [[ -x "$app_path/Contents/MacOS/aw-app" ]] || die "macOS app lacks executable aw-app: $app_path"
        # Upstream refuses to ship a bare shell as an updater payload. Keep the
        # same payload invariant for Acta's module-discovery layout.
        for helper in aw-sync aw-notify aw-watcher-afk aw-watcher-window aw-watcher-input; do
            [[ -x "$app_path/Contents/MacOS/aw-modules/$helper" ]] || die "macOS updater payload lacks aw-modules/$helper"
        done
        output="$updater_dir/${asset_prefix}-${version}-${platform_key}.app.tar.gz"
        rm -f "$output" "$output.sig"
        # The updater strips the top-level directory. Disable AppleDouble files
        # so replacement does not poison the app bundle's code signature.
        (cd "$(dirname "$app_path")" && COPYFILE_DISABLE=1 tar -czf "$output" "$(basename "$app_path")")
        python_exec "$SCRIPT_DIR/validate_updater_artifact.py" "$output" macos-app >/dev/null
        sign_artifact "$output"
        ;;
    linux)
        linux_dir="$dist_root/linux"
        shopt -s nullglob
        appimages=()
        if [[ -n "${AW_LINUX_APPIMAGE:-}" ]]; then
            appimages=("$AW_LINUX_APPIMAGE")
        else
            appimages=("$linux_dir"/*.AppImage)
        fi
        if (( ${#appimages[@]} == 0 )); then
            if [[ "${AW_REQUIRE_LINUX_UPDATER:-0}" == 1 ]]; then
                die "no Linux .AppImage found; set AW_LINUX_APPIMAGE or build one first"
            fi
            echo "note: no Linux AppImage found; skipping Linux updater artifact" >&2
        elif (( ${#appimages[@]} != 1 )); then
            die "expected exactly one Linux AppImage, found ${#appimages[@]}"
        else
            python_exec "$SCRIPT_DIR/validate_updater_artifact.py" "${appimages[0]}" appimage >/dev/null
            copy_and_sign "${appimages[0]}" "${asset_prefix}-${version}-${platform_key}.AppImage"
        fi

        # deb/rpm are first-class Tauri updater families and use installer-
        # suffixed platform keys. package-linux.sh can build host-neutral local
        # packages explicitly; prebuilt central artifacts can also be supplied.
        for family in deb rpm; do
            inputs=()
            uppercase="$(printf '%s' "$family" | tr '[:lower:]' '[:upper:]')"
            env_name="AW_LINUX_${uppercase}"
            if [[ -n "${!env_name:-}" ]]; then
                inputs=("${!env_name}")
            else
                inputs=("$linux_dir"/*."$family")
            fi
            if (( ${#inputs[@]} > 1 )); then
                die "expected at most one Linux .$family updater input, found ${#inputs[@]}"
            elif (( ${#inputs[@]} == 1 )); then
                python_exec "$SCRIPT_DIR/validate_updater_artifact.py" "${inputs[0]}" "$family" >/dev/null
                copy_and_sign "${inputs[0]}" "${asset_prefix}-${version}-${platform_key}-${family}.${family}"
            fi
        done
        ;;
    windows)
        input="${AW_WINDOWS_UPDATER_INSTALLER:-}"
        if [[ -z "$input" ]]; then
            # This is the deliberate upstream behavior: ActivityWatch's Inno
            # installer is not a Tauri NSIS installer and does not implement
            # the updater's /P /UPDATE /R /ARGS contract. Do not publish a
            # misleading Windows updater entry. A tested NSIS/MSI-compatible
            # installer can be supplied through AW_WINDOWS_UPDATER_INSTALLER.
            if [[ "${AW_REQUIRE_WINDOWS_UPDATER:-0}" == 1 ]]; then
                die "AW_WINDOWS_UPDATER_INSTALLER is required for a Windows updater artifact"
            fi
            echo "note: skipping Windows updater artifact; no tested NSIS/MSI updater installer input" >&2
        else
            lower="$(printf '%s' "$input" | tr '[:upper:]' '[:lower:]')"
            case "$lower" in
                *.nsis.zip)
                    python_exec "$SCRIPT_DIR/validate_updater_artifact.py" "$input" nsis-zip >/dev/null
                    copy_and_sign "$input" "${asset_prefix}-${version}-${platform_key}.nsis.zip"
                    ;;
                *.msi.zip)
                    python_exec "$SCRIPT_DIR/validate_updater_artifact.py" "$input" msi-zip >/dev/null
                    copy_and_sign "$input" "${asset_prefix}-${version}-${platform_key}.msi.zip"
                    ;;
                *.exe)
                    python_exec "$SCRIPT_DIR/validate_updater_artifact.py" "$input" nsis-exe >/dev/null
                    zip_installer_and_sign "$input" "${asset_prefix}-${version}-${platform_key}.nsis.zip"
                    ;;
                *.msi)
                    python_exec "$SCRIPT_DIR/validate_updater_artifact.py" "$input" msi >/dev/null
                    zip_installer_and_sign "$input" "${asset_prefix}-${version}-${platform_key}.msi.zip"
                    ;;
                *) die "Windows updater input must be .nsis.zip, .msi.zip, .exe, or .msi: $input" ;;
            esac
        fi
        ;;
esac

if (( artifact_count == 0 )); then
    if [[ "${AW_REQUIRE_UPDATER_ARTIFACT:-0}" == 1 ]]; then
        die "no updater artifacts were produced for $platform_key"
    fi
    echo "no updater artifacts produced for $platform_key"
elif (( signing == 1 )); then
    echo "produced $artifact_count updater artifact(s), signed $sign_count, in $updater_dir"
else
    echo "produced $artifact_count unsigned updater artifact(s) in $updater_dir"
fi
