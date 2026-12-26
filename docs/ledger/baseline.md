# Ledger baseline and capture protocol

Reference revision: `161dc20d4d4924c720b897773ff1b98ff992f12d` ("Rewrite README for Acta launch").
Rune pin: `f0dd0ea046689de89c42e386ff693ea7ba16ffcb`.
Fixtures, commands, environment and the 31 accepted **before** captures are recorded in
`~/.capy/artifacts/captain-acta/renders/ACTA-2/baseline-manifest.json` and
`reports/ACTA-2.md`. Fixture seed: `tools/seed-oracle.py <url> oracle-host 2026-12-10` on an
isolated `aw-server --testing --dbpath <db> --no-legacy-import`.

## Deterministic scene profile

- Tooling binary: `cargo build --release --locked -p aw-app --features rune/tooling`.
- Headless: `env DISPLAY=:9 AW_ORACLE_PRODUCTION=1 RUNE_GPU_LOG=1 HOME=<isolated> aw-app
  --server http://127.0.0.1:15611 --scene <scene> --theme <light|dark> [--size WxH]
  --snap <out.png> --settle`.
- Default viewport: 1280x900 logical points at scale 2 (2560x1800 pixels).
- Renderer on this machine: llvmpipe software rasterizer under Xvfb `:9`. No hardware GPU.

## Timeline 24h after the shell change

The reference script `handoffs/ACTA-2/harness/timeline-24h.json` clicks Range 24h at a
coordinate measured on the old top navbar. The Ledger shell moves that control, so after
captures use `tools/ledger-timeline-24h.json`, which focuses `timeline-duration-24` by key and
activates it with Return before settling. Both scripts select the same 24-hour trailing range.

## Reproduce the paired capture set

`tools/ledger-capture.sh <out-dir> <aw-app-binary> <server-url>` writes the Ledger capture set:
light and dark Activity, Timeline 24h and Trends at 1280x900, 900x650 narrow variants, German
locale variants, reduced-motion Activity, and all remaining scenes light 1280x900. Every image
is accompanied by hashes in `<out-dir>/manifest.json`. The script never edits expected files;
compare runs produce a report beside the captures.

Scene list: home, activity, buckets, bucket-detail, timeline, timeline-24h, trends, report,
query, alerts, timespiral, settings, settings-builder, category-builder, stopwatch,
work-report, billing, ai-summary, search, graph, dev, not-found, loading, error.

## Ledger candidate capture evidence

The Ledger candidate is captured on branch `ledger-native-redesign` against the same
fixture server. Both the seeded reference day `2026-12-10` and the capture day `2026-12-25`
contain six window events (2 h 37 m after AFK intersection) and seven AFK cycles; the
capture-day morning events start at 07:00 local time. The script writes 36 captures: the
matched baseline set plus the plain 4 h Timeline scene, dark variants for Activity,
Timeline 24 h and Trends, narrow 900x650 variants, German locale variants, reduced-motion
Activity, and the remaining light scenes. Before captures live in
`renders/ACTA-2/`; candidate captures, side-by-side pairs and changed-pixel overlays live in
`renders/ACTA-9/`, with hashes and provenance in `renders/ACTA-9/manifest.json`.

The scripted capture set covers stable scenes. Interaction states are captured separately
with `--script` against the same server: Settings Categorization and category edit/create
modals, Category Builder append/create modals, generated Report tables and charts, Graph
selection, Timespiral selection and tooltip, Query saved-query dialog, Work Report and
Billing calculated tables, Alerts form input, and real-window keyboard focus, narrow
drawer, dark controls and active navigation. These are evidence for review, not new golden
files.

Known exceptions in this profile:

- Two full capture passes of the final build produced 31 of 36 byte-identical images; five
  clock-dependent captures differed in that pair: `dark/timeline-24h`,
  `light/timeline-24h`, `light/timeline`, `scenes/bucket-detail` and
  `sizes/timeline-24h-900x650`. `scenes/timespiral` also renders a live "Now" marker and
  differed in an earlier pass pair when the minute boundary crossed. Timeline 24 h uses a
  trailing wall-clock range (`tools/ledger-timeline-24h.json`) and these six scenes render
  live current-time markers or relative time text tied to the capture minute. The other 30
  scenes are byte-identical across passes.
- Activity first shown after a cold launch can display doubled totals before settling; the
  candidate reproduces the existing defect and does not change query math. Correctness
  sign-off remains blocked until it is resolved separately.
- The production GUI started with its embedded server still outlives SIGTERM while its HTTP
  server stops; the candidate reproduces the existing shutdown defect without changing
  shutdown behavior.
- Only Linux x86_64 X11 under Xvfb with the llvmpipe software renderer was measured;
  macOS, Windows, Wayland, hardware GPU and real window-manager rows remain pending.
- Dense Timeline at 3,000 visible events still exceeds the diagnostic frame-time target on
  this software renderer; exact counts and ranges are recorded in `reports/ACTA-9.md`.
