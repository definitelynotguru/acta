# Verification

Current verification status for the Acta parity port. This file is conservative: a passing check does not by itself prove complete upstream interaction or platform parity.

## Static, unit, and integration checks

Recommended validation commands:

```sh
cargo fmt --all -- --check
cargo check --workspace
cargo test --workspace
cargo test -p aw-app --test embedded_server
cargo test -p aw-app --test api_matrix
tools/check-i18n.py
make -C packaging validate
```

Latest central results on this VM:

- `cargo fmt --all -- --check`: passed after the final formatting cleanup.
- `cargo check --workspace`: passed.
- `cargo test --workspace`: **1391 passed, 0 failed, 16 ignored** across 40 test suites.
- `cargo test -p aw-app --lib`: **541 passed, 0 failed**.
- `cargo test -p aw-app --test embedded_server`: **19 passed, 0 failed**.
- `cargo test -p aw-app --test api_matrix`: **8 passed, 0 failed**.
- `tools/check-i18n.py`: passed with **689 direct keys, 67 interpolation calls, and 16 locale catalogs** (`en.json` has 902 keys; translated upstream catalogs have 844, with English fallback for Acta/native additions).
- `make -C packaging validate`: passed; ShellCheck was unavailable, so the validator used `bash -n` plus its structural/package-layout checks.

The API matrix covers bucket CRUD/error shapes, event CRUD/ranges/order/limits/single-event operations, heartbeat edge cases, import tolerance/duplicate semantics/export shape, settings missing/delete/type replacement, query success/error/cache invalidation, CORS/host-header behavior, and the default/API-key authentication surface.

The embedded contract tests additionally cover server info, bucket create/get/list/delete, heartbeat merging, bucket/global export, canonical desktop/editor queries, controlled startup/shutdown, period-scoped core loading, multidevice behavior, category descendants, large All-time bucket ranges, and custom/out-of-standard bucket widening.

## Canonical query generation

`crates/aw-app/src/canonical_queries.rs` is a Rust port of upstream `aw-webui/src/queries.ts`. Focused tests cover semicolons inside quoted category regexes, Android versus iOS merge keys, empty AFK bucket behavior, category filtering and stopwatch union, browser regex escaping, multidevice hostname suffix collisions, full desktop response shape, browser-search numeric suffixes, and canonical editor/screentime/app query builders.

A representative generated full-desktop query was compared with the upstream TypeScript output. The only exact-string difference observed was JSON object key order inside serialized category rules, which is not semantic query behavior. Executable canonical-query behavior is covered through embedded-server and API-matrix tests rather than a separate large oracle corpus.

## Embedded performance smoke

Explicit command:

```sh
cargo test -p aw-app --test performance -- --ignored --nocapture
```

Latest local measurement on this VM, using 1000 inserted window events and one long not-AFK interval:

```text
startup_ms=45.7 insert_1000_ms=26.4 canonical_query_mean_ms=5.2 shutdown_ms=0.6
```

These are smoke baselines, not benchmark conclusions. They measure a small deterministic fixture through loopback HTTP with debug builds. Shutdown still prints upstream datastore-worker `RecvError` noise after the successful graceful close.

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

The oracle fixture seeds the same event set on 2026-12-10 and the current local date, uses exact event durations rather than heartbeat cadence accidents, and captures the Activity route at `/activity/oracle-host/day/2026-12-10`. It now explicitly writes `theme: "light"` because upstream's default `auto` theme otherwise makes screenshots depend on the host OS appearance.

The comparison normalizes exact 2x retina Rune screenshots before pixel diffing. Pixel metrics are regression signals only; they do not prove content, interaction, accessibility, or state parity.

Latest scale-2 oracle comparison after the Bootstrap geometry passes for raw-data pages, Trends, Report, Timeline, and Category Builder:

| Scene | Changed pixels | Mean channel error |
|---|---:|---:|
| activity | 6.54% | 5.45 |
| ai-summary | 5.18% | 3.97 |
| alerts | 3.70% | 2.15 |
| billing | 4.43% | 4.26 |
| bucket-detail | 9.46% | 7.33 |
| buckets | 5.33% | 3.83 |
| category-builder | 3.59% | 3.31 |
| dev | 1.54% | 1.21 |
| graph | 2.93% | 2.21 |
| home | 5.39% | 4.05 |
| not-found | 1.95% | 1.64 |
| query | 6.11% | 5.52 |
| report | 2.87% | 1.87 |
| search | 1.92% | 1.53 |
| settings | 4.65% | 3.88 |
| stopwatch | 3.45% | 3.38 |
| timeline | 3.89% | 3.50 |
| timespiral | 4.44% | 3.53 |
| trends | 5.30% | 4.44 |
| work-report | 5.23% | 5.26 |

Average changed pixels: **4.39%** across 20 oracle scenes. The largest remaining pixel differences are bucket-detail, trends, activity, and query. Bucket-detail and timeline are partly time-of-capture sensitive because relative-event labels and the moving Last-duration window necessarily differ between oracle capture and later Rune rendering. Other residual differences are mostly intentional Acta branding, exact icon geometry, text rasterization, wrapping, and browser-native rendering details. The tracked oracle images in `docs/oracle-screenshots/` are now the same retina-scale references produced by the current capture tooling.

After upgrading the pinned Rune revision to `8e7af7183f35fafc91df4af7c4a17bdf7c68ce26`, a four-scene spot comparison (`home`, `activity`, `settings`, `timeline`) produced materially unchanged diffs: 11.60%, 13.89%, 9.45%, and 13.14% changed pixels respectively.

## Rune headless rendering

Example:

```sh
cargo run -p aw-app -- --server http://127.0.0.1:15611 --scene activity --snap /tmp/aw-rune-activity.png --settle
```

`tools/render-scenes.sh` passes `--settle`; the app installs a `settle_ready` predicate over logical loading state and its `Latest` loaders so asynchronous page data is drained before capture instead of screenshotting transient loading rows. During final validation this exposed a Rune API gap: `Latest::is_pending()` becomes false when an answer lands but before `take()` consumes it, with no public untaken-answer visibility. The historical report is `docs/rune-issues/issue-ready/latest-settle-visibility.md`; the upstream issue is filed as anomalyco/rune#6477.

## Data migration validation

`cargo test -p aw-datastore --features legacy_import_tests` passed: **58 passed, 0 failed** in the datastore library suite, including fixture-driven Python/peewee legacy-database import, idempotent re-import, collision handling, malformed-row behavior, custom legacy path handling, and the manually provisioned default legacy path smoke. The accompanying integration suites passed **42/42** datastore tests and **7/7** JSON-settings tests.

## Real watcher runtime smoke

Command after building the server and watcher binaries:

```sh
cargo build -p aw-server -p aw-watcher-window -p aw-watcher-afk -p aw-watcher-input
python3 tools/runtime-smoke.py --seconds 120
```

The smoke uses an isolated temporary database and loopback port, starts the real macOS window, AFK, and input watcher binaries, stops them, and reads back their server buckets. Latest 120-second result on this VM after the final depth-parity wave: passed. The server became ready; all three watcher buckets were created; AFK delivered 3 events, input delivered 2 events, and the window watcher delivered 1 real event (`app: "aw-app"`, `title: "ActivityWatch"`). AFK/input exited cleanly through SIGINT; the window watcher exited with signal status 130 by its intentional macOS termination path, and the server completed graceful SIGTERM shutdown. This is a real-runtime smoke, not a multi-hour soak test or a cross-platform matrix.

## Recent shell/server validation

- Vendored upstream crate suites are included in the workspace result above.
- Vendored `awatcher`: Linux-target cross-compile checking has passed using zig as a cross C toolchain; packaging validation covers staging it as `aw-awatcher`.
- Updater install logic has unit coverage for macOS app bundles, raw/tarred AppImages, Linux deb/rpm privilege installation, and Windows NSIS/MSI zip/exe installer handoff; the exact installer module compile-checks for `x86_64-pc-windows-msvc`.
- Manual daemon smoke previously confirmed isolated-profile startup, `/api/0/info`, and SIGTERM shutdown behavior.

## Known unverified or incomplete areas

- Cross-platform desktop/runtime matrices for watchers, tray modules, permissions, autostart, notifications, and installer/update execution. A 120-second real macOS watcher smoke now passes, but multi-hour operation, full permission journeys, and Windows/Linux runtime validation remain open.
- Production release signing keys, notarization/Authenticode, updater feed publication, and runtime validation of the installer handoff paths.
- Linux deb/rpm package construction is implemented as explicit opt-in packaging (`AW_BUILD_DEB=1`, `AW_BUILD_RPM=1`, or `AW_BUILD_LINUX_PACKAGES=1`) and structurally validated, but real Linux runtime installation and updater handoff remain unverified on Linux.
- Browser/editor watcher producers themselves remain outside the native port; their upstream bucket shapes and canonical query consumption are preserved.
- Custom server-hosted HTML visualizations now embed through Rune `NativeView` plus `WKWebView` on macOS and through `wry`/WebView2 on Windows. The macOS path passed a manual loopback smoke on this VM; the Windows path compile-checks for `x86_64-pc-windows-gnu` but still needs runtime validation on Windows. Linux support remains the filed upstream gap, and unsupported platforms use the external-link fallback.
- Upstream root-font `textSize` behavior is approximated with Rune page zoom. Acta now pins a Rune revision with text-scale hooks that supersede the original broad framework finding, but Acta still needs exact rem-only integration.
- Timespiral curved date labels are approximated because Rune has no public shaped text-on-a-path layout.
- Deep keyboard/focus/clipboard/drag/accessibility behavior is implemented in many controls but has not been exhaustively oracle-tested interactively.
- Large-database/progress behavior and long-running real-world watcher operation need further profiling beyond the deterministic smoke fixtures.
