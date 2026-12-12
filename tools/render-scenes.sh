#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
out="${1:-/tmp/aw-rune-scenes}"
mkdir -p "$out"
scenes=(home activity buckets bucket-detail timeline trends report query alerts timespiral settings settings-builder category-builder stopwatch work-report billing ai-summary search graph dev not-found loading error)
for scene in "${scenes[@]}"; do
  AW_ORACLE_PRODUCTION=1 cargo run -p aw-app -- --server "${AW_ORACLE_URL:-http://127.0.0.1:15611}" --scene "$scene" --snap "$out/$scene.png" --settle >/tmp/aw-rune-render-"$scene".log 2>&1
  echo "rendered $scene"
done
