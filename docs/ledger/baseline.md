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
