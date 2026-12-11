# Verification

Current verification status for the parity port. This file is intentionally conservative: a passing check here does not imply full upstream parity.

## Static, unit, and integration checks

```sh
cargo fmt --all -- --check
cargo check --workspace
cargo test --workspace
cargo test -p aw-app --test embedded_server
```

Latest central results:

- `cargo check -p aw-app`: passed after the first UI/watcher workflow wave.
- `cargo test -p aw-client-rust --lib`: 30 passed.
- `cargo test -p aw-watcher-afk`: 25 passed.
- `cargo test -p aw-watcher-window`: 37 passed.
- `cargo test -p aw-watcher-input`: 17 passed.
- `cargo test -p aw-app --lib`: 116 passed centrally after the canonical/privacy/lifecycle/sync/settings-validation additions.
- `cargo test -p aw-server --test api privacy`: vendored server-side privacy ingestion test passed.
- `cargo test -p aw-app sync_integration --lib`: 9 passed.
- `cargo test -p aw-app pages::home --lib`: 4 passed.
- `cargo test -p aw-app canonical_queries`: 35 passed after adversarial canonical-query validation.
- `embedded_server_serves_full_activitywatch_api`: passed.
- `embedded_server_preserves_core_activitywatch_contracts`: passed.
- `controlled_embedded_server_shutdown_stops_listening`: passed.
- `fetch_core_selects_requested_activity_period`: passed.
- The vendored upstream `api_tests::test_bucket` dependency-drift failure is fixed test-only by accepting both Rocket 0.5.1 and correct Rocket 0.5.4 empty-body behavior; both duplicate-bucket assertions now pass. Full `cargo test --workspace` still needs a clean post-workflow run.

The embedded contract tests cover server info, bucket create/get/list/delete, event insert/read/count/limit/single-event get/delete, heartbeat merging, bucket and global export, settings get/set, a canonical desktop query, a canonical editor query, controlled shutdown, and period-scoped core loading.

## Canonical query generation

`crates/aw-app/src/canonical_queries.rs` is a Rust port of upstream `aw-webui/src/queries.ts`. Unit tests cover:

- semicolons inside quoted category regexes;
- Android versus iOS merge keys;
- empty AFK bucket behavior;
- category filtering and stopwatch union;
- browser regex escaping;
- multidevice hostname suffix collisions;
- full desktop response shape;
- browser-search numeric suffixes.

A representative generated full-desktop query was compared with the upstream TypeScript output. The only exact-string difference observed was JSON object key order inside serialized category rules, which is not semantic query behavior. A broader oracle corpus is still pending.

## Embedded performance smoke

Explicit command:

```sh
cargo test -p aw-app --test performance -- --ignored --nocapture
```

Latest local measurement on this VM, using 1000 inserted window events and one long not-AFK interval:

```text
startup_ms=43.6 insert_1000_ms=17.0 canonical_query_mean_ms=2.6 shutdown_ms=0.5
```

These are smoke baselines, not benchmark conclusions. They measure a small deterministic fixture through loopback HTTP with debug builds.

## Visual oracle workflow

Oracle capture and comparison tools:

```sh
python3 -m venv .venv-tools
.venv-tools/bin/pip install -r tools/requirements.txt
tools/seed-oracle.py http://127.0.0.1:15611 oracle-host 2026-12-10
tools/capture-oracle.sh
tools/render-scenes.sh /tmp/aw-rune-scenes
.venv-tools/bin/python tools/compare-scenes.py docs/oracle-screenshots /tmp/aw-rune-scenes /tmp/aw-visual-report
tools/visual-parity.sh /tmp/aw-visual-report
```

The oracle fixture is deterministic. It seeds the same event set on 2026-12-10 and the current local date, uses exact event durations rather than heartbeat cadence accidents, and captures the Activity route at `/activity/oracle-host/day/2026-12-10`. Capture uses Playwright driving the installed Chrome so asynchronous Vue data loads complete before screenshots.

The comparison normalizes exact 2x retina Rune screenshots before pixel diffing. Pixel metrics are regression signals only; they do not prove content, interaction, accessibility, or state parity.

Latest expanded-scene baseline after the shared-VM visual-polish wave (the expanded oracle now covers bucket detail, report, alerts, category builder, work report, billing, AI summary, dev, and not-found in addition to the original routes):

| Scene | Changed pixels | Mean channel error |
|---|---:|---:|
| activity | 11.13% | 8.47 |
| ai-summary | 11.79% | 8.83 |
| alerts | 8.67% | 6.05 |
| billing | 5.94% | 4.70 |
| bucket-detail | 26.00% | 16.84 |
| buckets | 18.81% | 8.93 |
| category-builder | 8.28% | 8.38 |
| dev | 2.46% | 1.75 |
| graph | 4.29% | 2.53 |
| home | 13.71% | 12.96 |
| not-found | 2.66% | 2.02 |
| query | 7.57% | 5.90 |
| report | 6.83% | 4.56 |
| search | 2.75% | 1.66 |
| settings | 9.48% | 8.21 |
| stopwatch | 4.19% | 3.56 |
| timeline | 10.03% | 6.99 |
| timespiral | 5.95% | 4.06 |
| trends | 10.26% | 8.36 |
| work-report | 6.71% | 5.61 |


These metrics are regression signals rather than parity proof: unchanged rows can still hide interaction/state differences, and improved rows remain affected by icon geometry, upstream image-asset quirks, viewport scaling, and text rasterization. The largest remaining pixel differences are bucket-detail/buckets/home/activity, mostly table density, exact icon geometry, wrapping, and visualization details. Category Builder's prior substantive copy/query mismatch was corrected in the visual-polish wave.

## Rune headless rendering

Example:

```sh
cargo run -p aw-app -- --server http://127.0.0.1:15611 --scene activity --snap /tmp/aw-rune-activity.png --settle
```

`tools/render-scenes.sh` passes `--settle`; the app installs a `settle_ready` predicate over its `Latest` loaders so asynchronous page data is drained before capture instead of screenshotting transient loading rows. The current Activity scene renders successfully headlessly. Latest observed first frame was about 125 ms in a debug build, with no post-first-frame over-budget frames in the one-frame headless run.


## Recent shell/server validation

- `cargo test -p aw-app --lib`: 137 passed.
- `cargo test -p aw-app --bin aw-app`: 7 passed.
- `cargo test -p aw-app --test embedded_server`: 5 passed, including import/re-import identity and explicit daemon shutdown-trigger coverage.
- `cargo test -p aw-server`: 108 unit, 9 integration, 31 API, 1 additional integration, and 4 archive tests passed.
- `cargo test -p aw-sync`: all unit, integration, and roundtrip suites passed after disabling meaningless rustdoc harness generation for the upstream `rlib` + `cdylib` layout.
- `cargo test -p aw-notify-rs`: 22 passed.
- Manual daemon smoke: isolated temporary `HOME`, `--daemon --port 15880` served `/api/0/info`, then exited on SIGTERM after the explicit graceful-shutdown fix.
- Vendored `awatcher`: `cargo check --target x86_64-unknown-linux-gnu` passes using zig as a cross C toolchain; packaging validation covers staging it as `aw-awatcher`.

## Known unverified or incomplete areas

- Full upstream route interaction/state parity.
- Category-by-period timeline query behavior.
- Multidevice, Android/iOS, browser-only, and analysis-context query integration.
- Watcher runtime behavior on real platforms and permission onboarding.
- Autostart, packaging, notifications, and sync UI integration; tray module lifecycle is implemented and unit-tested but still needs a real desktop/runtime matrix.
- Browser/editor/input producer completion.
- Import/export UI validation, large-database behavior, API error matrix, and CORS/host matrix; loopback API-key bootstrap now matches the Python client behavior and has client unit coverage.
- Interactive input, keyboard/focus, clipboard, drag/drop, and accessibility behavior beyond static scenes.
- Controlled shutdown passes its port-close and daemon-trigger tests, but datastore worker shutdown still logs upstream `RecvError` noise.
