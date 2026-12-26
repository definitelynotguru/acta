# Acta / Native migration specification

**For review, not implemented.** Reference checkout [161dc20](https://github.com/definitelynotguru/acta/tree/161dc20d4d4924c720b897773ff1b98ff992f12d). Read alongside DESIGN.md and the comparative studies. This specification controls scope. The research appendices inventory options, not additional work orders.

## The test of the redesign

Pick a day. Identify its largest use of time, find its exact intervals, then decide whether that day was unusual. Today those questions span independent tools. The new shell should let the eye follow one time range through Activity, Timeline and Trends without losing the host, unit, selected category or evidence of gaps. A selection that cannot transfer must be named and left on its original page, never silently translated into a different query. Test with a returning user as well as someone unfamiliar with ActivityWatch. Ask them to find a gap, explain it and reconcile the total against the table without coaching.

Keep the working parts. Page-owned state, canonical queries, editable views, deep links, native canvases and the existing isolated custom visualization host are assets. Keep Rune, rune-kit and rune-notify at `f0dd0ea046689de89c42e386ff693ea7ba16ffcb`. No new shell runtime, server, state framework or upstream edits. No changes to schema, migrations, watchers, import/export, sync, privacy defaults, identifiers, URL syntax, tray semantics, startup, updater or release contracts. Keep existing attribution and help destinations accessible. Changing a displayed label does not authorize a bundle or executable rename.

## What to change first

The centered header splits navigation across a brand area, fixed wings and Tools. The footer repeats project links at the expense of working space. The inherited Bootstrap color ramp, 4 px boxes, uneven glyphs, repeated controls and inconsistent chart framing make the pages look assembled independently. `theme.rs` is the first repair. Acta has a flat palette but builds Kit with `neutral(false)` even when dark colors are selected. A new sidebar alone would leave pickers behind. The current primary on white measures about 3.98:1, below 4.5:1 for normal text. Some category fills have far less contrast. Confirm each actual foreground/background pairing before labeling a runtime violation.

Preserve current discoverability gates. Group visible destinations under **Track** (Overview, Activity, Timeline, Stopwatch), **Analyze** (Search and currently exposed analysis tools), **Work** (Work Report, Billing), **Data** (Buckets, Category Builder, Query Explorer) and **Settings**. Place gated tools in the relevant group only when their current predicate passes. The studies show an analytical session with Trends available. Do not infer permission to promote Trends, Timespiral, Report, Alerts or AI Summary, or to expose Graph/debug tools. Keep existing aliases, direct access behavior, tab history, open-in-new-window behavior where present, and the browser-independent back path. Status occupies one quiet line with actual connection or error information. No invented recording indicator.

## Implementation order and rollback

Use one reviewable PR with numbered commits and a capture index per phase. Every commit should build. Test behavior first on the unchanged revision, then rerun the same scenario after the change. Revert in reverse dependency order rather than carrying two permanent shells. No database rollback should ever be necessary.

| Commit / depends on | Scope and file ownership | Evidence to advance / rollback |
|---|---|---|
| 01 / none | Freeze the reference revision, Rune lock, platform and fixture inventory. Record command lines and matched before captures. Add only missing characterization tests under `crates/aw-app/tests/` and measurement tooling under `tools/`. | Reproduce identical query outputs, screenshots twice per deterministic profile, and paired runtime baselines. Investigate instability before changing UI. Keep captured history if a later commit reverts. |
| 02 / 01 | Approve one study and its narrow/translated states. Land `DESIGN.md`, contracts and test manifest schema. Separate existing upstream references from new Acta expectations. | Design owner accepts interaction, palette and first three screens. No concept image is a golden. Revise study if tasks cannot be completed. |
| 03 / 02 | Under `crates/aw-app/src/`, adapt `theme.rs`, register a small shared `ui` module in `lib.rs`, bridge the Kit palette. Add token/contrast, text-scale and state-gallery checks. | Compare every state in both themes. Switching OS mode updates open controls without changing stored explicit choices. Revert theme and bridge together. |
| 04 / 03 | `shell.rs`, `lib.rs`, existing route and localization modules. Replace header/footer composition. Migrate shared toolbar, field, date, overlay and notice patterns at actual call sites. | Route and deep-link round trip, keyboard-only return focus, resize through breakpoints, no duplicated query or reset of a dirty edit. Revert shell wiring with its adapters. |
| 05a-c / 04 | `pages/activity/` including `vis.rs`, `pages/timeline.rs`, `pages/trends.rs`, one commit each. Introduce shared axis/legend/selection geometry only where semantics agree. | Compare exact canonical totals, saved layouts, intervals, selections, tooltip readouts and exports. Sign off native images for each before reusing a pattern. Revert one page without changing data. |
| 06 / 05 | Migrate page families in the order below. Use the per-route targets and preserved actions in `surface-contracts.md` §§1-4. Delete duplicate presentation helpers only after the last caller. | One commit per family. Check normal, loading, empty, partial, denied/error, translated and keyboard scenarios where applicable. Revert a family with its expected images. |
| 07 / 05-06 | Add static masks and narrowly scoped transitions, each in a separate commit. Keep chart hit testing and text outside effect layers. | Compare effects off/on. Identical values and hit regions. No idle invalidation. Revert masks or transitions independently. |
| 08 / 07 | Run platform matrix and fix only confirmed UI defects. Add PR checks separately from release packaging. | Attach runtime evidence by target and mark missing rows pending. Drop an unsupported effect rather than change a dependency or platform promise. |
| 09 / 08 | Finalize docs, fixture provenance, visual approvals, parity matrix and verification instructions. Remove obsolete presentation-only paths. | Full suite and manual matrix pass. Publish reviewed before/after evidence, changed-pixel overlays and known exceptions. Withhold merge if any requirement lacks evidence. |

## Page migration checklist

These are the minimum changes. See `surface-contracts.md` for findings, file paths, secondary controls, risk and state details. Its optional new controls, data products, route promotions and settings are not approved scope. A new comparison, filter or action may only be exposed if the current data model supports it without changing a contract.

| Surface | First read and interaction | Non-negotiable check | Risk |
|---|---|---|---|
| Activity | Range and host above a duration breakdown. Align ranked rows with exact times. Keep view editing separate from reading. | Restore saved order, tabs, filters, custom embeds, unknown series and exports. | High |
| Timeline | Shared ruler, source lanes and a pinned event inspector. Keep edits distinct from pan and zoom. | Select the same event after zoom, cancel edits, verify timezone and day boundaries. | High |
| Trends | Period totals over aligned time bins, direct series labels, accessible table and incomplete-period key. | Same host and aggregation, no interpolation over gaps, partial days never become zeros. | High |
| Home | Operational overview with existing host and service links. Move project information to Help. | First run and disconnected state remain actionable. | Medium |
| Search | Persistent query and scoped filters above a chronological result list. Keep match context when returning. | Preserve query syntax, paging, empty and error distinctions. | Medium |
| Timespiral | Put date scale, orientation and legend beside the spiral. Expose equivalent values in rows. | Preserve radial mapping, dates, existing controls and gate. | High |
| Graph | Reserve canvas space, place generation controls above it and selection facts beside it. | Same directed edges, weights, layout controls and gate. No continuous physics under reduced motion. | High |
| Report | Align period, grouping and table. Keep chart and export subordinate to exact totals. | Compare every grouping and exported value. | High |
| Work Report | Separate rule inputs from calculated rows and totals. Clearly mark pending edits. | Preserve work boundaries, breaks, rounding and output. | High |
| Billing | Right-align units, rates and amounts. Put currency next to totals and preview before export. | Compare saved rates, precision and exported lines, not just formatted sums. | High |
| Buckets / Detail | Scannable source index, search and metadata, then event rows with an explicit editor. | Do not conflate absent and empty. Check pagination, import, edit, delete confirmation and refresh. | High |
| Category Builder | Hierarchical rules next to the active rule editor. Show order and validation before save. | Preserve match precedence, names, user colors, nesting, cancellation and stored mappings. | High |
| Query Explorer | Adjustable editor and result split with distinct running, parse and server errors. | Preserve source text, templates, execution and raw results. Never execute on selection. | High |
| AI Summary | Inputs and privacy context first. Keep explicit generation and a readable result. | No automatic network request. Preserve provider, consent, failure handling and gate. | High |
| Stopwatch | Emphasize elapsed digits and the current legal action, then session history. | Start, stop, restore, sleep/resume and background timing remain correct. | Medium |
| Alerts | Rules list and editor, distinct enabled and delivery states. | Preserve schedules, permissions, notifications and gate. No duplicate triggers. | High |
| Settings | Group by task, separate diagnostics and destructive controls, indicate saved versus pending. | Round-trip old settings, privacy, locale, theme, autostart and server choices. | High |
| Developer surfaces | Compact diagnostic tables with selectable values. Retain debug-only controls and warnings. | Release build exposes no new debug action. Verify hidden routes and tools independently. | Medium |

## State and analytical invariants

Keep the app's page-owned async flow. `lib.rs` manually tracks busy work across many loaders. Avoid a global loader refactor. Derive presentation at the page boundary from existing inputs. Distinguish first load, refresh with a known range, success with zero, no observations, partial coverage, disconnected and failure. On a slow A then fast B request, only B may label the visible data. Preserve the last result with its **original** range while refreshing or remove it. Never show A's total beneath B's date. If stale delivery exists today, record it separately and seek approval before changing ownership or backend behavior.

Use one transformation for plot, cursor, tooltip, keyboard selection and table. Compare raw durations before formatting. A day is bounded by the current local-calendar semantics, not 86,400 seconds. Exercise 23- and 25-hour days, midnight crossings, overlapping sources, AFK, unsorted events and subpixel intervals. Do not sum overlapping lanes or infer inactivity from absent telemetry. Use a zero baseline for quantitative bars. Preserve steps and discontinuities. Thin ticks to measured label widths before shortening units. Cull offscreen marks first. If display aggregation is needed, preserve extrema and boundaries, never feed display samples into totals, queries or exports. Show exact source rows on inspection. Keep a selected interval anchored during zoom, clamp pan to known extents and offer a keyboard reset. A legend highlight is not a query filter. Announce the difference.

## What ran and what remains open

The release desktop window ran on Ubuntu 24.04 x86_64 under Xvfb using llvmpipe. A separate release build with Rune tooling produced the deterministic scenes. These are distinct observations. German, Tab/Return, resizing, the developer menu, both themes and a second dataset are covered in the evidence, not exhaustive passes. The main failure at 900 px is legibility, not merely density. Timeline tick labels collide and Trends clips comparison text. Dark controls have bright fields with unreadable text. The contact sheet shows both problems.

Two cold Activity launches showed 5 h 14 min before settling to the fixture's 2 h 37 min. Record the first presented value, every subsequent change and the final result. Trace server response, loader generation and presentation on the untouched revision before attributing a cause. Do not freeze a doubled number into a golden, cover it with a timed splash or change query math in this PR. If the cause is outside presentation, separate it for approval and block correctness sign-off until resolved. Embedded GUI shutdown also outlived SIGTERM after HTTP stopped. Keep that reproduction separate from the redesign. Verify no new shutdown regression and document the known exception. Neither issue is a license to rewrite the backend.

**Performance contract.** Use `runtime.md` §6 as the same-rig budget, superseding exploratory figures in the other appendices. Apply +20% to each dataset's own measured wall time, not the small fixture as a cap on the large one. Compare the same release profile, fixture, backend, build flags and window. Warm once, alternate reference/candidate order, repeat at least five launches and ten navigation transitions each way, and run three visible and three hidden 30-second intervals. Retain samples, tails, failed runs and frame traces. The scripted 24-hour view includes four seconds of script time. Don't call that render latency. The 7.9 s large Timeline CPU frame is the reason to prototype visible-range culling first. Compare exact event count, boundaries and hit identity before accepting any binning. The 800 ms worst-frame and six-second scripted goals are diagnostic targets, not a claim of interactive performance.

On real GPUs take paired baselines before changing UI. Compare idle process GPU over five minutes, visible then minimized, with the same profiler, monitor and refresh rate. Allow at most one percentage point above idle reference and zero decorative submissions when hidden. During continuous 60 Hz pan aim for p95 frame time ≤16.7 ms, pair with p99 and dropped frames, and reject >10% degradation from reference even at other refresh rates. Record missed targets as existing or new. Repeat with effects off. For watchers use a fixed event stream, compare captured event counts and timestamp tolerances, then idle over 30 minutes. Treat a measured zero as below the sampler's resolution, not a denominator. The Xvfb smoke cannot prove real foreground capture, AFK, permissions, hardware GPU use or tray behavior.

## Two independent acceptance tracks

1. **Behavior.** Run the following at the reference and candidate head. Save logs, failure lists and deterministic data assertions even if pixels match. The planning audit ran localization and packaging validation (ShellCheck and actionlint unavailable). It did not certify this full suite.

```sh
cargo fmt --all -- --check
cargo check --workspace
cargo test --workspace
cargo test -p aw-app --test embedded_server
cargo test -p aw-app --test api_matrix
cargo test -p aw-datastore --features legacy_import_tests legacy_import
python3 tools/check-i18n.py
make -C packaging validate
```

2. **Appearance.** Preserve the 20 upstream reference images as history. Crosswalk the 21 capture routes and 23 Rune scenes by ID, not count or file order. Mark missing views explicitly. Keep the current native captures as **before**, not accepted **after**. Freeze synthetic database, clock, timezone, host, fonts, locale, scale, theme, window, renderer, motion, selection, scroll and readiness. Replace the coordinate-driven 24-hour click with a named state or scripted semantic action and assert the resulting range. Reuse scene rendering and comparison math. The current comparator reports differences without enforcing failure. Require a nonzero gate for missing/extra captures, size changes, unexpected differences and absent approval. Compare two repeated captures byte-for-byte in the pinned deterministic profile. For real platforms compare within an OS/font/backend profile, calibrate tolerance from repeated unchanged runs and keep geometry, text, focus and data assertions exact. Do not blanket-mask charts, clocks or labels. A drifting fixture is a test defect.

For each intentional change store old/new hash, scene, reason, reviewer, revision and linked behavioral check. CI produces expected, actual and diff, never updates expected files. Only reviewed native captures can become Acta goldens. An accepted change in geometry does not waive a data mismatch. Keep parity-matrix entries for functional behavior and move visual correspondence into a historical column. In the PR show adjacent full-size **before → after** pairs for Activity, Timeline and Trends, light and dark, plus the narrow-window fixes. Include a short motion clip only if it explains interruption or focus better. Use synthetic content and check window titles, paths and tooltips before publishing.

## Runtime sign-off matrix

| Target | Required on a real session | Evidence now |
|---|---|---|
| macOS arm64 | Retina and external display, system appearance, VoiceOver, Reduce Motion, Cmd shortcuts, menu/tray, permissions, packaged launch and update path | Pending |
| macOS x86_64 | Native Intel session, not translation on arm64. Repeat with older GPU, text metrics, permission denial/recovery and sleep/wake | Pending |
| Windows x86_64 | 100/125/150/200%, move between monitors, Narrator, high contrast, Ctrl/Alt navigation, tray, autostart, installer and updater | Pending |
| Linux x86_64 X11 | Real WM, fractional scale where available, AT-SPI/Orca, tray hide/restore, global focus, font fallback, software and accelerated presentation | Xvfb software subset only |
| Linux x86_64 Wayland | Compositor fractional scaling, popup placement, focus, clipboard, portal/permission behavior, watcher limits, tray support and fallback | Pending |

Each row needs OS build, architecture, graphics backend, locale, scale, capture, test outcome and operator. Test smallest supported width plus 900×650, 1280×900, maximized and ultrawide. Drag continuously across thresholds. Verify no lost focus, stale tooltip, stuck capture or inaccessible controls. Run long German and pseudolocalized text, RTL probes, combining marks, emoji, CJK, long unbroken titles, no events, one event, missing values and large histories. Verify accessible name, role, value, selection, announcements and Escape return through the native accessibility tree, not headless text alone. A missing bridge is a release risk to isolate, not a reason to claim accessibility or quietly upgrade Rune.

## Evidence index

- `runtime.md`, `renders/ACTA-2/` and `handoffs/ACTA-2/measurements/` record native observations and limits.
- `native-architecture.md` maps pins, state, boundaries, component decisions and file targets.
- `surface-contracts.md` is the route-by-route implementation and visualization checklist.
- `design-research.md` traces all eight Emil skills, Taste, motion and interruption cases. Direct Threads access returned 403. Secondary material is identified separately.
- `native-patterns.md` compares engine, port, assets and native primitives, licensing and bounded CPU experiments. These are not frame benchmarks.
- `verification.md` details oracle schema, CI proposals, platform procedures and compatibility checks. Proposed scripts are not present commands.
