#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
out="${1:?usage: ledger-capture.sh <out-dir> <aw-app-binary> <server-url>}"
bin="${2:?missing aw-app binary}"
server="${3:-http://127.0.0.1:15611}"
mkdir -p "$out"
created_profile=0
if [ -n "${LEDGER_CAPTURE_HOME:-}" ]; then
  profile="$LEDGER_CAPTURE_HOME"
else
  profile="$(mktemp -d "${TMPDIR:-/tmp}/acta-ledger-capture.XXXXXX")"
  created_profile=1
fi
export DISPLAY="${DISPLAY:-:9}"
export TZ=UTC
export ACTA_CAPTURE_NOW="${ACTA_CAPTURE_NOW:-2026-12-26T00:30:00Z}"
export AW_ORACLE_PRODUCTION=1
export RUNE_GPU_LOG=1
export HOME="$profile"

if ! xdpyinfo -display "$DISPLAY" >/dev/null 2>&1; then
  Xvfb "$DISPLAY" -screen 0 1920x1080x24 >/dev/null 2>&1 &
  sleep 1
fi

# The app resolves its palette and locale from server settings; sync the server
# before each shot so dark captures cannot inherit the previous light setting.
set_setting() {
  curl -fsS -X POST -H 'Content-Type: application/json' -d "\"$2\"" \
    "$server/api/0/settings/$1" >/dev/null
}
set_theme() { set_setting theme "$1"; }
set_locale() { set_setting locale "$1"; }
cleanup() {
  set_theme light || true
  set_locale en || true
  if [ "$created_profile" = 1 ]; then
    rm -rf "$profile"
  fi
}
trap cleanup EXIT

capture() {
  local name="$1" scene="$2" theme="$3" size="$4" extra="${5:-}"
  mkdir -p "$(dirname "$out/$name.png")"
  set_theme "$theme"
  local args=(--server "$server" --scene "$scene" --theme "$theme" --size "$size" --snap "$out/$name.png" --settle)
  if [ "${LEDGER_REDUCED_MOTION:-0}" = "1" ]; then args+=(--prefer reduce-motion); fi
  # shellcheck disable=SC2206
  if [ -n "$extra" ]; then args+=($extra); fi
  "$bin" "${args[@]}" >"$out/$name.log" 2>&1
  if ! grep -q '^rune: capture-clock ' "$out/$name.log"; then
    echo "capture '$name' did not run a capture-clock build; build aw-app with --features rune/tooling,capture-clock" >&2
    exit 1
  fi
  echo "captured $name"
}

capture light/activity activity light 1280x900
capture light/timeline timeline light 1280x900
capture light/timeline-24h timeline light 1280x900 "--script tools/ledger-timeline-24h.json --realtime --at mark:end"
capture light/trends trends light 1280x900
capture dark/activity activity dark 1280x900
capture dark/timeline-24h timeline dark 1280x900 "--script tools/ledger-timeline-24h.json --realtime --at mark:end"
capture dark/trends trends dark 1280x900
capture sizes/activity-900x650 activity light 900x650
capture sizes/timeline-24h-900x650 timeline light 900x650 "--script tools/ledger-timeline-24h.json --realtime --at mark:end"
capture sizes/trends-900x650 trends light 900x650
capture sizes/activity-1600x1000 activity light 1600x1000
capture sizes/trends-1600x1000 trends light 1600x1000
set_locale de
capture locale/activity-de activity light 1280x900
capture locale/activity-de-900x650 activity light 900x650
capture locale/trends-de trends light 1280x900
set_locale en
LEDGER_REDUCED_MOTION=1 capture motion/activity-reduced-motion activity light 1280x900
for scene in home buckets bucket-detail report query alerts timespiral settings settings-builder category-builder stopwatch work-report billing ai-summary search graph dev not-found loading error; do
  capture "scenes/$scene" "$scene" light 1280x900
done

python3 - "$out" <<'PY'
import hashlib, json, os, sys
from pathlib import Path
out = Path(sys.argv[1])
rows = []
for png in sorted(out.rglob("*.png")):
    rows.append({
        "path": str(png.relative_to(out)),
        "sha256": hashlib.sha256(png.read_bytes()).hexdigest(),
        "bytes": png.stat().st_size,
    })
(out / "manifest.json").write_text(json.dumps({
    "captures": rows,
    "capture_clock": os.environ.get("ACTA_CAPTURE_NOW"),
    "timezone": os.environ.get("TZ"),
}, indent=2) + "\n")
print(f"wrote manifest for {len(rows)} captures")
PY
