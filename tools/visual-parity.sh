#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
out="${1:-/tmp/aw-visual-report}"
rune_scenes="$out/rune-scenes"
mkdir -p "$out" "$rune_scenes"
./tools/render-scenes.sh "$rune_scenes"
.venv-tools/bin/python tools/compare-scenes.py docs/oracle-screenshots "$rune_scenes" "$out" >/dev/null
cat "$out/report.md"
