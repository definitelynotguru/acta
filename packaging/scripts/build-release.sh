#!/usr/bin/env bash
# Build the release binaries consumed by all platform package layouts.
# Extra arguments after the package list are forwarded to cargo.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=common.sh
source "$SCRIPT_DIR/common.sh"

build_release_binaries "$@"

echo "release binary directory: $(target_release_dir)"
