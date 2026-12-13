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
cargo test -p aw-datastore --features legacy_import_tests legacy_import
tools/check-i18n.py
make -C packaging validate
```

Latest central results on this VM:

- `cargo fmt --all -- --check`: passed after the final formatting cleanup.
- `cargo check --workspace`: passed.
- `cargo test --workspace`: **1652 passed, 0 failed, 16 ignored** across 40 test suites.
- `cargo test -p aw-app --lib`: **797 passed, 0 failed**.
- `cargo test -p aw-app --test embedded_server`: **21 passed, 0 failed**.
- `cargo test -p aw-app --test api_matrix`: **8 passed, 0 failed**.
- `cargo test -p aw-datastore --features legacy_import_tests legacy_import`: **12 passed, 0 failed**, covering pinned legacy database location, override paths, absent databases, bucket/event import, insertion failures, forced idempotent re-import, and merge-only-new-events behavior.
- `tools/check-i18n.py`: passed with **729 direct keys, 73 interpolation calls, and 16 locale catalogs** (`en.json` has 902 keys; translated upstream catalogs have 844, with English fallback for Acta/native additions).
- `make -C packaging validate`: passed with ShellCheck/actionlint available locally, including source-path-aware script checks, desktop-file validation, Windows archive/signing fixtures, and structural/package-layout checks.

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

These are smoke baselines, not benchmark conclusions. They measure a small deterministic fixture through loopback HTTP with debug builds. After the datastore reader/writer close-order fix, current runtime smokes no longer print the upstream datastore-worker `RecvError` noise during graceful shutdown.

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

Latest scale-2 oracle comparison after the residual exactness pass:

| Scene | Changed pixels | Mean channel error |
|---|---:|---:|
| activity | 6.53% | 5.44 |
| ai-summary | 5.18% | 3.98 |
| alerts | 3.70% | 2.16 |
| billing | 4.44% | 4.26 |
| bucket-detail | 9.36% | 7.36 |
| buckets | 5.34% | 3.85 |
| category-builder | 3.60% | 3.33 |
| dev | 1.55% | 1.21 |
| graph | 3.00% | 2.44 |
| home | 5.39% | 4.05 |
| not-found | 1.95% | 1.64 |
| query | 6.11% | 5.52 |
| report | 2.87% | 1.88 |
| search | 1.93% | 1.54 |
| settings | 4.65% | 3.88 |
| stopwatch | 3.46% | 3.38 |
| timeline | 3.95% | 3.57 |
| timespiral | 4.03% | 3.22 |
| trends | 5.31% | 4.45 |
| work-report | 5.23% | 5.26 |

Average changed pixels: **4.38%** across 20 oracle scenes. The largest remaining pixel differences are bucket-detail, activity, query, home, and trends. Bucket-detail and timeline are partly time-of-capture sensitive because relative-event labels and the moving Last-duration window necessarily differ between oracle capture and later Rune rendering. Other residual differences are mostly intentional Acta branding, exact icon geometry, text rasterization, wrapping, and browser-native rendering details. The tracked oracle images in `docs/oracle-screenshots/` are now the same retina-scale references produced by the current capture tooling.


## Rune headless rendering

Example:

```sh
cargo run -p aw-app -- --server http://127.0.0.1:15611 --scene activity --snap /tmp/aw-rune-activity.png --settle
```

`tools/render-scenes.sh` passes `--settle`; the app installs a `settle_ready` predicate over logical loading state and its `Latest` loaders so asynchronous page data is drained before capture instead of screenshotting transient loading rows. Acta now uses upstream Rune's `Latest::is_busy`, which covers both in-flight requests and landed-but-untaken answers. The historical report is `docs/rune-issues/issue-ready/latest-settle-visibility.md`; the upstream issue was filed as anomalyco/rune#6477 and is fixed in the pinned revision.

## Fixed Rune API adoption

Acta now pins Rune `dev` revision `f0dd0ea046689de89c42e386ff693ea7ba16ffcb`. The pin shape was checked with upstream's `scripts/check_rune_pins.py` (`Rune pins agree`). All five issues Acta filed are fixed at that revision and adopted here:

- anomalyco/rune#6476: Activity period-ruler hit targets and its today marker use fractional absolute insets rather than fixed-width pixel estimates.
- anomalyco/rune#6477: loading UI and `settle_ready` use `Latest::is_busy`.
- anomalyco/rune#6478: Timespiral date labels use `TextPath` on the same SVG arc endpoints as upstream. A fresh focused Timespiral comparison improved to **4.03% changed pixels** and **3.22 mean channel error**.
- anomalyco/rune#6479: Linux X11 custom visualizations use Rune `NativeView` plus wry/WebKitGTK at upstream's 300×150 size. Wayland still uses the external-link fallback because Rune upstream v1 explicitly cannot attach GTK/WebKitGTK to its Wayland subsurfaces when GTK owns a separate `wl_display`.
- anomalyco/rune#6599: Windows toast delivery uses rune-notify's dedicated process-lifetime WinRT MTA worker. Acta removed its caller-thread apartment-retention workaround, leaving UI/WebView2 COM ownership entirely to upstream.

Platform evidence for this update: on Ubuntu 22.04 X11, `cargo check -p aw-app --locked` passed, the X11-host guard test passed, the exact GLib-main-context pump implementation compiled, and `aw-app` started for over ten seconds with an X11 window and watcher modules. On Windows Server 2022 MSVC, `cargo check -p aw-app --locked` and the Timespiral arc endpoint test passed. The resulting Linux `NEEDED` entries were used to add exact deb/rpm WebKitGTK/GTK dependency metadata.

The later #6599 adoption at `f0dd0ea046689de89c42e386ff693ea7ba16ffcb` was validated on this macOS VM with upstream's pin checker, `cargo check -p aw-app`, `cargo fmt --all -- --check`, and **797/797** `aw-app` library tests. Windows runtime behavior was not rerun after replacing Acta's workaround with upstream's dedicated MTA worker; the fix itself is upstream-tested, and release dry-run [`49076530080`](https://github.com/definitelynotguru/acta/actions/runs/49076530080) passed the Windows x86_64 packaging compile plus the Linux x86_64, macOS arm64, macOS x86_64, release-config, and packaging-validator jobs.

## Data migration validation

`cargo test -p aw-datastore --features legacy_import_tests` passed: **58 passed, 0 failed** in the datastore library suite, including fixture-driven Python/peewee legacy-database import, idempotent re-import, collision handling, malformed-row behavior, custom legacy path handling, and the manually provisioned default legacy path smoke. The accompanying integration suites passed **42/42** datastore tests and **7/7** JSON-settings tests.

## Real watcher runtime smoke

Command after building the server and watcher binaries:

```sh
cargo build -p aw-server -p aw-watcher-window -p aw-watcher-afk -p aw-watcher-input
python3 tools/runtime-smoke.py --seconds 120
```

The smoke uses an isolated temporary database and loopback port, starts the real macOS window, AFK, and input watcher binaries, stops them, and reads back their server buckets. Latest central result on this VM after the platform-validation fixes: passed in a 15-second run. The server became ready; all three watcher buckets were created; AFK delivered 3 events, input delivered 2 events, and the window watcher delivered 1 real event (`app: "aw-app"`, `title: "Acta"`). All three watchers exited 0 through SIGINT; the macOS Swift-helper path now matches upstream's clean parent `KeyboardInterrupt` behavior while forwarding termination to the helper, and the server completed graceful SIGTERM shutdown with zero `RecvError` or `ERROR` lines after both datastore close requests. This is a real-runtime smoke, not a multi-hour soak test or a cross-platform matrix.

## Recent shell/server validation

- Vendored upstream crate suites are included in the workspace result above.
- Vendored `awatcher`: Linux-target cross-compile checking has passed using zig as a cross C toolchain; packaging validation covers staging it as `aw-awatcher`.
- Updater install logic has unit coverage for macOS app bundles, raw/tarred AppImages, Linux deb/rpm privilege installation, and Windows NSIS/MSI zip/exe installer handoff; the exact installer module compile-checks for `x86_64-pc-windows-msvc`.
- The native Windows window-watcher backend compile-checks for `x86_64-pc-windows-msvc` in an isolated target harness after commit `ea2cdd5`. It now uses upstream-style Win32 process/path lookup, a Toolhelp executable-name fallback for protected processes, first-foreign-process UWP child resolution, and dynamic-length titles; real elevated-process, UWP, secure-desktop, and long-title runtime validation remains part of the Windows machine pass.
- Manual daemon smoke previously confirmed isolated-profile startup, `/api/0/info`, and SIGTERM shutdown behavior.


## Windows and Linux runtime validation

Two platform-specific validation sessions first tested commit `cb8bde0`, then revalidated fixed revisions on real Windows and Linux machines. Their results are validation evidence, not proof of complete platform parity.

### Linux validation

Environment: Ubuntu 22.04.5, kernel 6.8, KDE Plasma 5 on X11 over Xtigervnc; no Wayland compositor or user D-Bus session bus. Rust 1.99.1 and Python 3.12 were used. Fedora RPM installation was tested in a `fedora:40` container with rpm 4.19.1.1.

First-pass runtime behavior already passed: real server plus window, AFK, and input watchers ran for 60 seconds, produced correct real events, and shut down. `aw-app` rendered Home, spawned watcher modules, and exited cleanly on SIGINT.

The first pass exposed platform defects that central fixes subsequently addressed:

- Unix module termination used procps `kill -s TERM -PGID`, which procps interpreted as `kill(0, SIGTERM)` and could signal the caller's own process group. Production code now uses `nix::sys::signal::killpg` directly.
- Linux release builds omitted required X11/Xtst/DBus/OpenSSL development packages.
- Linux lifecycle fixtures were Unix shell scripts rather than portable executables.
- Deb dependency metadata omitted windowing-system packages; the RPM header lacked modern immutable-region metadata and could not register in rpmdb.
- `vendor/awatcher/Cargo.lock` was stale under `--locked`.
- The Linux packaging path built the separate awatcher workspace into the main Cargo target directory, poisoning later main-workspace release builds with duplicate `chrono` versions.

Targeted Linux revalidation at `53241a5` passed:

- `cargo metadata --format-version=1 --locked` in `vendor/awatcher`: exit 0, lockfile unchanged.
- `cargo test -p aw-app --lib lifecycle::tests`: **12 passed, 0 failed**; the fixtures are compiled Rust helper executables and strace showed no `kill(0, ...)` calls.
- `DISPLAY=:0 python3 tools/runtime-smoke.py --seconds 60`: passed, server ready, all three watchers exited 0, buckets contained AFK/input/window events, and the server log had zero `RecvError` or `ERROR` lines. The writer checkpointed WAL on close after the reader closed.
- `make -C packaging validate`: passed.
- Fedora 40 `rpm -ivh`: registered the package; `rpm -q`, `rpm -qa`, `rpm -V`, and `rpm -e` all succeeded. `rpm -qip`, `rpm -qlp`, and `rpm -Kv` passed with all digests OK, and the “RPM v3 packages are deprecated” warning was gone.

RPM dependency validation at `fc6367f` passed for the direct ELF requirements then present (`libX11.so.6`, `libXtst.so.6`, `libxcb.so.1`, `libc.so.6`, `libm.so.6`, `libgcc_s.so.1`): plain `rpm -ivh` correctly refused a minimal Fedora image with missing dependencies, while `dnf install` of the local RPM resolved them, installed and registered the package, left no `not found` entries in `ldd`, and `aw-server --help`/`aw-watcher-input --help` exited 0.

Final packaging validation at `c85754f`/`2c6d6dc` passed with no new defects. Running `make -C packaging linux` twice from an empty target directory now succeeds; the second main and awatcher builds are no-ops rather than failing with duplicate `chrono` versions, because awatcher uses its own Cargo target root. At `2c6d6dc`, `make -C packaging validate` passed, all 16 RPM library capabilities resolved to Fedora 40 packages, Fedora `dnf install ./rpm` installed/registered/verified/removed the package successfully, all 15 deb `Depends` names existed on Ubuntu 22.04, and Ubuntu `apt-get install ./deb` installed/registered/verified/removed the package successfully. Installed binaries had no missing `ldd` entries on either distro, and `aw-server --help` exited 0. A strace of roughly 10 seconds of X11 `aw-app` startup found every opened shared library either declared or pulled in by a declared package, apart from the optional `dconf-gsettings-backend` GIO settings module; no GL/EGL/Vulkan library was opened in that X11 run.

After the fixed-Rune update added direct WebKitGTK/GTK linkage, the updated packaging metadata was validated again on real Linux packaging targets. The deb now declares 19 dependencies, including `libwebkit2gtk-4.1-0`, `libgtk-3-0`, `libsoup-3.0-0`, and `libjavascriptcoregtk-4.1-0`; every name resolved on Ubuntu 22.04, `apt-get install ./deb` installed and registered the package, and removal/verification succeeded. The rpm now declares 23 library capabilities, including the WebKitGTK/GTK/libsoup/JavaScriptCore/glib object capabilities; every capability resolved on Fedora 40, `dnf install ./rpm` installed and registered the package, and verification/removal succeeded. On both installs, `ldd` had no missing entries and `aw-server --help` exited 0. The Ubuntu install now pulls in 272 packages because WebKitGTK is a real runtime dependency of the Linux GUI binary.

Still unverified on Linux: Wayland runtime behavior and Wayland-specific dynamic library loading, Wayland custom-visualization hosting beyond the documented upstream v1 fallback, tray behavior in a full desktop D-Bus session, systemd user activation, real login autostart, AppImage execution, multi-hour soak behavior, updater handoff, and interactive WebKitGTK custom-visualization behavior beyond startup/compile validation. Generated package metadata now expresses the Ubuntu 22.04 build floor (`libc6 (>= 2.35)` and the corresponding RPM glibc capability), but rejection behavior on an older-glibc distribution has not been runtime-tested.

### Windows validation

Environment: Windows Server 2022 10.0.20348 x64, Administrator user, no GPU, Rust 1.99.1 MSVC, Visual Studio Build Tools 17.14.46/MSVC 14.44.35207, Windows SDK 10.0.26100.0, Python 3.13.12, Git for Windows 2.47.1, and WebView2 131.0.2903.86.

First-pass behavior already passed: native MSVC check/debug/release builds, a 60-second real server/watcher smoke, Rune Home/Activity rendering, WebView2 custom visualization at upstream's 300×150 size, tray/module operation, notifications, and clean module shutdown.

The first pass exposed platform defects that central fixes subsequently addressed:

- An `aw-watcher-window` test referenced a macOS-only helper.
- Unix shell-script lifecycle fixtures did not compile or run as Windows executables.
- Default CRLF Git for Windows checkouts corrupted shell scripts.
- The mock `.py` updater signer could not execute directly on Windows.
- Windows zip fallback paths mixed MSYS and native path forms.
- Stock python.org Windows often provides `python` but not `python3`.
- Runtime smoke used forced `TerminateProcess`, so graceful shutdown was not exercised.

Final targeted Windows revalidation at `53241a5` passed all scoped items:

- `cargo test -p aw-app lifecycle::tests --lib`: **11 passed, 0 failed** (the Unix-only process-group regression test is filtered); all first-pass lifecycle fixture failures now run and pass on Windows.
- `python tools/runtime-smoke.py --seconds 60`: passed with CTRL_BREAK shutdown; server ready, AFK/input/window buckets received real events, all three watchers exited 0, and the server log had zero `RecvError` or `ERROR` lines.
- Per-process CTRL_BREAK checks: server and all three watchers exited 0 in about 0.02 seconds each.
- Packaging under a stock python.org PATH with `python3` absent: `packaging/scripts/validate.sh` and `package-windows.sh` both exited 0.
- The resulting zip was valid, had 13 entries, no backslash archive names, and all entries under `activitywatch/`; fresh default-CRLF checkouts kept all packaging shell scripts LF.

Installer runtime validation of the CI artifact from run `48946020648` then ran on a second Windows Server 2022 VM without WebView2. Silent per-user Inno installation, shortcut creation, native app launch, server/watcher startup, `/api/0/info`, custom static pages, single-instance behavior, tray quit, and silent uninstall all passed. It exposed four Acta defects: the installer Startup shortcut and app's Run entry could duplicate because shortcut detection was missing; uninstall left an owned dead Run/StartupApproved pair; `reg.exe` autostart probes created visible focus-stealing console windows; and Windows notifications never registered because `available()` was checked before `register()`. It also showed that missing WebView2 made custom visualizations use the external-browser fallback. Central fixes are now in `6c655f4` (shortcut detection, hidden registry probes, notification registration, accurate fallback copy), `2f93bb9` (owned startup cleanup on uninstall), `3327df5` (external enabled autostart as a satisfied no-op), `2661353` (WebView2 bootstrapper packaging), and `1a62092` (compile-time GUI subsystem plus `CREATE_NO_WINDOW` module/aw-sync/taskkill spawning).

Follow-up runtime validation after the WebView2 bootstrapper and notification fixes passed on `e3fdf52`: WebView2 159.0.4402.55 was installed by the bundled bootstrapper, custom visualizations embedded, Acta-branded toasts posted, roughly 25 tray show/hide toggles plus 20/20 app restarts completed without an access violation, and silent install, launch, `/api/0/info`, tray quit, uninstall, the uninstall matrix, and no-console-window checks passed. Later leftover-cleanup fixes in `f4f14e5` were committed after validation stopped and therefore remain compile-tested rather than runtime-proven.

Still unverified on Windows: interactive Inno installer wizard execution, updater handoff, real login/reboot autostart, standard-user/UAC behavior, GNU fallback packaging, crash-restart behavior in the packaged app, and long-running operation. Windows' own startup-app notification named the raw `aw-app` executable in the pre-fix run; Acta's own toast branding could not be tested until notification registration was fixed. Application-managed module stop still uses `taskkill /T /F`; the graceful handlers apply to external supervisors and smoke shutdown.

### Release packaging CI

GitHub Actions release dry-run [`48946020648`](https://github.com/definitelynotguru/acta/actions/runs/48946020648), dispatched at fixed-Rune adoption commit `9ec6aa2`, completed successfully. The packaging validator and all four platform package jobs passed: Linux x86_64, Windows x86_64, macOS arm64, and macOS x86_64. Publishing correctly remained skipped because the manual dry run has no tag/signing release context. Later dry-run [`48951369992`](https://github.com/definitelynotguru/acta/actions/runs/48951369992) at `2661353` also completed successfully; in particular its Windows job compiled the Inno installer with the bundled Microsoft WebView2 bootstrapper path enabled and uploaded the Windows installer artifact. Dry-run [`48952963366`](https://github.com/definitelynotguru/acta/actions/runs/48952963366) at `c50afea` then repeated that green matrix with the Linux webview-teardown candidate `7d36406` and Windows uninstall-ownership fix `becd080`; its Windows job compiled the `[Code]` section, compressed the bundled `MicrosoftEdgeWebview2Setup.exe`, and produced `activitywatch-rune-setup.exe`. This CI evidence predates the later Acta installer-branding and notification commits. Earlier dry-runs [`48944368014`](https://github.com/definitelynotguru/acta/actions/runs/48944368014) at `2c6d6dc` and [`48941016393`](https://github.com/definitelynotguru/acta/actions/runs/48941016393) at `c85754f` also completed successfully. Dry-run [`49076530080`](https://github.com/definitelynotguru/acta/actions/runs/49076530080) at `1145233` completed successfully after the upstream Windows toast-worker adoption, with all four platform package jobs green and publishing correctly skipped.

## Known unverified or incomplete areas

- Cross-platform desktop/runtime matrices are only partially covered. A 120-second real macOS watcher smoke passes, and post-fix Windows/Linux targeted validation passed core server/watcher startup, event collection, graceful shutdown, lifecycle fixtures, packaging validation, and first-pass silent Windows install/uninstall; however multi-hour operation, full permission journeys, interactive installer/update execution, real login autostart, standard-user Windows operation, and validation of the final `f4f14e5` Windows cleanup candidates remain open.
- Production release signing keys, notarization/Authenticode, updater feed publication, and runtime validation of the installer handoff paths.
- Linux deb/rpm package construction is implemented as explicit opt-in packaging (`AW_BUILD_DEB=1`, `AW_BUILD_RPM=1`, or `AW_BUILD_LINUX_PACKAGES=1`) and structurally validated. RPM installation/registration and dependency resolution have now passed on Fedora 40, and deb installation/registration and dependency resolution have passed on Ubuntu 22.04; AppImage execution, older-glibc rejection behavior, and updater handoff remain unverified on Linux.
- Browser/editor watcher producers themselves remain outside the native port; their upstream bucket shapes and canonical query consumption are preserved.
- Custom server-hosted HTML visualizations now embed through Rune `NativeView` plus `WKWebView` on macOS, through `wry`/WebView2 on Windows, and through `wry`/WebKitGTK on Linux X11. The macOS path passed a manual loopback smoke on this VM, and first-pass Windows validation rendered and hid a WebView2 custom visualization correctly. Real Linux X11 validation proved embedding, painting, JavaScript execution, pointer input, second-page navigation, resize, visualization removal/retype, minimize/restore repaint, and direct-close shutdown. The prior leave/return fatal X11 `BadWindow` was reproduced 40/40 at `3c6403e` and then passed 40/40 valid trials at `7d36406` after Acta began dropping webviews before host teardown; removal/restore and retype/restore also passed 3/3 each. The prior black minimize/restore child was reproduced 0/3 at `7d36406` and then repainted in 17/17 restores at `78b65d7`, preserving clicked and second-page state. The first-paint scheduling fix in `8f343d5` painted in 50/50 fresh X11 starts, reducing median first paint from about 9.6 seconds to about 580 ms and WebKit child paint to about 109 ms median, with no stalls or crashes in that sample; this is strong evidence but not proof that the earlier rare stall is impossible. A quick KDE KWin 5.24.7 Wayland smoke also passed: Acta launched as a native Wayland window without X11, rendered Activity from the server, and exited cleanly. Wayland custom visualizations correctly used the external-browser fallback, as do unsupported platforms.
- Upstream root-font `textSize` behavior now scales Acta's Bootstrap-derived type ramp directly instead of using browser-like page zoom, so fixed reference-pixel layout dimensions no longer scale with the setting. Some native-control internals and intentionally fixed-pixel visualization/chart labels still do not participate in that type ramp, so the setting is close but not yet a complete browser-rem oracle.
- Timespiral curved date labels now use Rune `TextPath` on the upstream SVG arc. Residual differences are text rasterization/path flattening details rather than missing curved-label layout.
- Deep keyboard/focus/clipboard/drag/accessibility behavior is implemented in many controls but has not been exhaustively oracle-tested interactively.
- Large-database/progress behavior and long-running real-world watcher operation need further profiling beyond the deterministic smoke fixtures.
