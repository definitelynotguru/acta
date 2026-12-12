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
- `cargo test --workspace`: **1385 passed, 0 failed, 16 ignored** across 40 test suites.
- `cargo test -p aw-app --lib`: **535 passed, 0 failed**.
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

Latest comparison after the final depth-parity wave for Activity D3 visualizations, shared event-editor datetime behavior, report timelines, category runtime identity, and Home notifications:

| Scene | Changed pixels | Mean channel error |
|---|---:|---:|
| activity | 13.89% | 10.94 |
| ai-summary | 11.75% | 8.77 |
| alerts | 8.63% | 5.98 |
| billing | 5.37% | 4.47 |
| bucket-detail | 20.77% | 13.31 |
| buckets | 16.27% | 7.88 |
| category-builder | 8.25% | 8.31 |
| dev | 2.42% | 1.69 |
| graph | 4.25% | 2.46 |
| home | 11.60% | 10.46 |
| not-found | 2.57% | 1.79 |
| query | 7.54% | 5.83 |
| report | 6.79% | 4.33 |
| search | 2.72% | 1.60 |
| settings | 9.45% | 8.14 |
| stopwatch | 4.16% | 3.50 |
| timeline | 11.38% | 6.59 |
| timespiral | 5.78% | 3.83 |
| trends | 9.61% | 7.12 |
| work-report | 6.35% | 5.45 |

Average changed pixels: **8.48%** across 20 oracle scenes. The largest remaining pixel differences are bucket-detail/buckets/activity/home/timeline, mostly intentional Acta branding, table density, exact icon geometry, wrapping, and browser-native rendering details. Category Builder settles to real uncategorized-word results instead of a transient loading state.

After upgrading the pinned Rune revision to `8e7af7183f35fafc91df4af7c4a17bdf7c68ce26`, a four-scene spot comparison (`home`, `activity`, `settings`, `timeline`) produced materially unchanged diffs: 11.60%, 13.89%, 9.45%, and 13.14% changed pixels respectively.

## Rune headless rendering

Example:

```sh
cargo run -p aw-app -- --server http://127.0.0.1:15611 --scene activity --snap /tmp/aw-rune-activity.png --settle
```

`tools/render-scenes.sh` passes `--settle`; the app installs a `settle_ready` predicate over logical loading state and its `Latest` loaders so asynchronous page data is drained before capture instead of screenshotting transient loading rows. During final validation this exposed a Rune API gap: `Latest::is_pending()` becomes false when an answer lands but before `take()` consumes it, with no public untaken-answer visibility. The historical report is `docs/rune-issues/issue-ready/latest-settle-visibility.md`; the upstream issue is filed as anomalyco/rune#6477.

## Real watcher runtime smoke

Command after building the server and watcher binaries:

```sh
cargo build -p aw-server -p aw-watcher-window -p aw-watcher-afk -p aw-watcher-input
python3 tools/runtime-smoke.py --seconds 12
```

The smoke uses an isolated temporary database and loopback port, starts the real macOS window, AFK, and input watcher binaries, stops them, and reads back their server buckets. Latest result on this VM after the final depth-parity wave: passed. The server became ready; all three watcher buckets were created; AFK delivered 3 events, input delivered 2 events, and the window watcher delivered 1 real event (`app: "aw-app"`, `title: "ActivityWatch"`). AFK/input exited cleanly through SIGINT; the window watcher exited with signal status 130 by its intentional macOS termination path, and the server completed graceful SIGTERM shutdown. This is a short real-runtime smoke, not a long-running soak test or a cross-platform matrix.

## Recent shell/server validation

- Vendored upstream crate suites are included in the workspace result above.
- Vendored `awatcher`: Linux-target cross-compile checking has passed using zig as a cross C toolchain; packaging validation covers staging it as `aw-awatcher`.
- Updater install logic has unit coverage for macOS app bundles, raw/tarred AppImages, Linux deb/rpm privilege installation, and Windows NSIS/MSI zip/exe installer handoff; the exact installer module compile-checks for `x86_64-pc-windows-msvc`.
- Manual daemon smoke previously confirmed isolated-profile startup, `/api/0/info`, and SIGTERM shutdown behavior.

## Known unverified or incomplete areas

- Cross-platform desktop/runtime matrices for watchers, tray modules, permissions, autostart, notifications, and installer/update execution. A short real macOS watcher smoke now passes, but long-running operation, full permission journeys, and Windows/Linux runtime validation remain open.
- Production release signing keys, notarization/Authenticode, updater feed publication, and runtime validation of the installer handoff paths.
- Linux deb/rpm package construction is implemented as explicit opt-in packaging (`AW_BUILD_DEB=1`, `AW_BUILD_RPM=1`, or `AW_BUILD_LINUX_PACKAGES=1`) and structurally validated, but real Linux runtime installation and updater handoff remain unverified on Linux.
- Browser/editor watcher producers themselves remain outside the native port; their upstream bucket shapes and canonical query consumption are preserved.
- Custom server-hosted HTML visualizations now embed through Rune `NativeView` plus `WKWebView` on macOS. A manual loopback smoke on this VM rendered the served custom page in place and exposed its DOM through the native accessibility tree; unsupported platforms still use the external-link fallback. Windows `NativeView` hosting exists in Rune but Acta does not yet integrate WebView2 there, and Linux support remains the filed upstream gap.
- Upstream root-font `textSize` behavior is approximated with Rune page zoom. Acta now pins a Rune revision with text-scale hooks that supersede the original broad framework finding, but Acta still needs exact rem-only integration.
- Timespiral curved date labels are approximated because Rune has no public shaped text-on-a-path layout.
- Deep keyboard/focus/clipboard/drag/accessibility behavior is implemented in many controls but has not been exhaustively oracle-tested interactively.
- Large-database/progress behavior and long-running real-world watcher operation need further profiling beyond the deterministic smoke fixtures.
