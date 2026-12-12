# shellcheck shell=bash
# Shared helpers for local ActivityWatch packaging. This file is sourced; it
# does not execute packaging by itself.

packaging_dir() {
    cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd
}

repo_root() {
    cd "$(packaging_dir)/.." && pwd
}

die() {
    echo "packaging error: $*" >&2
    exit 1
}

select_python() {
    if [[ -n "${PYTHON:-}" ]]; then
        printf '%s' "$PYTHON"
        return 0
    fi
    local candidate
    for candidate in python3 python py; do
        if command -v "$candidate" >/dev/null 2>&1 \
            && "$candidate" -c 'import sys; raise SystemExit(sys.version_info.major != 3)' >/dev/null 2>&1; then
            command -v "$candidate"
            return 0
        fi
    done
    return 1
}

python_exec() {
    if [[ -z "${PYTHON_BIN:-}" ]]; then
        PYTHON_BIN="$(select_python)" || die "Python 3 is required for packaging (tried PYTHON, python3, python, py)"
    fi
    "$PYTHON_BIN" "$@"
}

host_platform() {
    local platform
    platform="$(uname | tr '[:upper:]' '[:lower:]')"
    case "$platform" in
        darwin) echo macos ;;
        linux) echo linux ;;
        msys*|mingw*|cygwin*) echo windows ;;
        *) echo "$platform" ;;
    esac
}

host_arch() {
    case "$(uname -m)" in
        x86_64|amd64) echo x86_64 ;;
        arm64|aarch64) echo arm64 ;;
        *) uname -m ;;
    esac
}

aw_version() {
    # Local packages intentionally do not inspect git state. Central release
    # automation can pass AW_VERSION. Keep the fallback numeric: Apple bundle
    # versions are not arbitrary semver strings with suffixes.
    printf '%s' "${AW_VERSION:-0.0.0}"
}

cargo_target_dir() {
    local target_dir
    target_dir="${CARGO_TARGET_DIR:-$(repo_root)/target}"
    case "$target_dir" in
        /*) ;;
        *) target_dir="$(repo_root)/$target_dir" ;;
    esac
    printf '%s' "$target_dir"
}

target_release_dir() {
    if [[ -n "${CARGO_TARGET_TRIPLE:-}" ]]; then
        printf '%s/%s/release' "$(cargo_target_dir)" "$CARGO_TARGET_TRIPLE"
    else
        printf '%s/release' "$(cargo_target_dir)"
    fi
}

awatcher_target_dir() {
    # awatcher is a separate workspace whose lockfile/feature resolution can
    # differ from Acta's while still sharing the vendored aw-server crates.
    # Cargo caches build scripts and metadata per target directory, so sharing
    # the main directory makes a second packaging build fail with duplicate
    # chrono versions. Give the nested workspace its own target root.
    printf '%s/awatcher' "$(cargo_target_dir)"
}

awatcher_release_dir() {
    if [[ -n "${CARGO_TARGET_TRIPLE:-}" ]]; then
        printf '%s/%s/release' "$(awatcher_target_dir)" "$CARGO_TARGET_TRIPLE"
    else
        printf '%s/release' "$(awatcher_target_dir)"
    fi
}

build_release_binaries() {
    if [[ "${AW_SKIP_BUILD:-0}" == "1" ]]; then
        echo "AW_SKIP_BUILD=1: using existing binaries in $(target_release_dir)"
        return 0
    fi

    local args=(
        build
        --release
        -p aw-app
        -p aw-server
        -p aw-sync
        -p aw-notify-rs
        -p aw-watcher-afk
        -p aw-watcher-window
        -p aw-watcher-input
    )
    if [[ -n "${CARGO_TARGET_TRIPLE:-}" ]]; then
        args+=(--target "$CARGO_TARGET_TRIPLE")
    fi

    echo "building release binaries with cargo"
    (cd "$(repo_root)" && cargo "${args[@]}" "$@")
}

linux_build_target() {
    if [[ -n "${CARGO_TARGET_TRIPLE:-}" ]]; then
        [[ "$CARGO_TARGET_TRIPLE" == *linux* ]]
    else
        [[ "$(host_platform)" == "linux" ]]
    fi
}

build_linux_awatcher() {
    if [[ "${AW_SKIP_BUILD:-0}" == "1" ]]; then
        return 0
    fi
    linux_build_target || return 0

    local args=(
        build
        --release
        --manifest-path "$(repo_root)/vendor/awatcher/Cargo.toml"
        --target-dir "$(awatcher_target_dir)"
    )
    if [[ -n "${CARGO_TARGET_TRIPLE:-}" ]]; then
        args+=(--target "$CARGO_TARGET_TRIPLE")
    fi

    echo "building Linux awatcher release binary with cargo"
    (cd "$(repo_root)" && cargo "${args[@]}")
}

copy_required_binary() {
    local name="$1"
    local suffix="$2"
    local destination_dir="$3"
    local source
    source="$(target_release_dir)/${name}${suffix}"
    [[ -f "$source" ]] || die "required binary missing: $source (run packaging/scripts/build-release.sh first or unset AW_SKIP_BUILD)"
    install -m 0755 "$source" "$destination_dir/${name}${suffix}"
}

copy_licenses() {
    local destination_dir="$1"
    install -d -m 0755 "$destination_dir"
    install -m 0644 "$(repo_root)/LICENSE" "$destination_dir/LICENSE.txt"
    install -m 0644 "$(packaging_dir)/notices/THIRD_PARTY_NOTICES.txt" "$destination_dir/THIRD_PARTY_NOTICES.txt"
}

copy_icon_png() {
    local destination_dir="$1"
    install -d -m 0755 "$(dirname "$destination_dir")"
    install -m 0644 "$(packaging_dir)/assets/activitywatch.png" "$destination_dir"
}

require_or_allow_cross_layout() {
    local wanted="$1"
    if [[ "$(host_platform)" != "$wanted" && "${AW_ALLOW_CROSS_LAYOUT:-0}" != "1" ]]; then
        die "host is $(host_platform), not $wanted; set AW_ALLOW_CROSS_LAYOUT=1 only to assemble an unexecutable layout from prebuilt binaries"
    fi
}
