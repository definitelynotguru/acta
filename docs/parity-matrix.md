# ActivityWatch parity matrix

This matrix is the controlling inventory for the Rust + Rune port. “Vendored” means the production upstream Rust implementation is present in `vendor/aw-server-rust` and must remain behaviorally compatible; “port” means new Rust/Rune work; “oracle” means upstream behavior is the acceptance reference.

Baselines:

- `aw-server-rust`: `113752ddbf27fd323dc930907b67030c7a647413`
- `aw-webui`: `911288b3c0d19b48c01c30aa27c8e193ddc4b9de`
- meta repository and sibling watcher/module sources as checked out under `/Users/devin/repos/activitywatch-upstream`

Status values are intentionally conservative. Nothing is “done” until it is implemented, wired into the app, tested, and compared with the oracle.

## Server API and behavior

| Surface | Upstream contract | Implementation plan | Status |
|---|---|---|---|
| Server info | `GET /api/0/info` returns hostname, version, testing/profile, device id | vendored `aw-server` | embedded integration smoke-tested |
| Bucket collection | list/get/create/delete buckets, metadata, created/last-updated behavior | vendored `aw-server` | create/get/list/delete and metadata/error behavior covered by embedded contract and API-matrix tests |
| Event reads | range clipping, descending order, limits, CSV export, event count, single-event get | vendored `aw-server` | read/range/order/limit/count/single-event/export behavior covered by embedded contract and API-matrix tests |
| Event writes | insert one/many, replace by id, delete one/many | vendored `aw-server` | insert/replace/delete behavior covered by API-matrix tests |
| Heartbeats | exact data equality, monotonic timestamps, pulsetime tolerance, merged duration/endtime, duplicate prevention | vendored `aw-server`, `aw-transform`, `aw-datastore` | merge and heartbeat edge cases covered by embedded contract and API-matrix tests |
| Bucket export | JSON bucket export including events | vendored `aw-server` | embedded contract-tested |
| Global export | `GET /api/0/export` with all buckets/events | vendored `aw-server` | embedded contract-tested |
| Import | JSON and multipart import, malformed event tolerance/discard semantics | vendored `aw-server` | covered by vendored upstream tests and embedded-server integration; production runtime matrix may still be pending |
| Query endpoint | `POST /api/0/query`, named/cache query parameters, timeout, cache invalidation | vendored `aw-query` + server cache logic | success, errors, timeout surface, and cache invalidation covered by embedded contract and API-matrix tests |
| Settings | get/set/delete single key and full settings object | vendored `aw-server` | get/set/delete/missing/type-replacement behavior covered by embedded contract and API-matrix tests |
| Datastore | SQLite schema/migrations, nanosecond intervals, indexes, compaction/locking, WAL behavior | vendored `aw-datastore` | covered by vendored upstream tests and embedded-server integration; production runtime matrix may still be pending |
| Legacy import | optional import from Python peewee database | vendored `aw-datastore` | implementation preserved; focused fixture coverage passes for location/override, absent databases, import failures, idempotent re-import, and merge-only-new-events behavior |
| Encryption | SQLCipher feature gates | preserve feature options and fail-fast behavior | feature surface preserved in vendored core; production encrypted-database validation not integrated |
| Reader datastore | separate read-only query connection where possible | vendored server state behavior | covered by vendored upstream tests and embedded-server integration; production runtime matrix may still be pending |
| Query cache | invalidation, write-read race protection, cache disable/timeout config | vendored server cache logic | covered by vendored upstream tests and embedded-server integration; production runtime matrix may still be pending |
| CORS | normal web UI CORS plus browser-extension scoped CORS behavior | vendored fairings | covered by vendored upstream tests and embedded-server integration; production runtime matrix may still be pending |
| Host check | DNS rebinding/host allowlist behavior | vendored fairing | covered by vendored upstream tests and embedded-server integration; production runtime matrix may still be pending |
| API key auth | optional bearer token checks | vendored fairing and client support | covered by vendored upstream tests and embedded-server integration; production runtime matrix may still be pending |
| Static/custom pages | embedded web assets and `/pages/<name>` custom static directories | preserve server behavior; Rune UI becomes primary shell | vendored server now matches Flask custom-static redirects, errors, dotfiles/path handling, MIME/encoding, ETag/conditional and single-range behavior in focused tests; Rune shell is primary |
| Error shape/statuses | exact 304/404/422/etc and JSON error bodies | test against upstream oracle | covered by API-matrix tests |
| Logging/config/profiles | profile directories, config file, device id, verbose logging | vendored server modules | covered by vendored upstream tests and embedded-server integration; production runtime matrix may still be pending |
| Port conflict UX | ActivityWatch-aware preflight and useful error | vendored server behavior | covered by vendored upstream tests and embedded-server integration; production runtime matrix may still be pending |

## Query language and transforms

| Surface | Upstream contract | Implementation plan | Status |
|---|---|---|---|
| Lexer/parser/AST | complete ActivityWatch query syntax | vendored `aw-query` | covered by vendored upstream tests and embedded-server integration; production runtime matrix may still be pending |
| Query functions | bucket lookup, event fetch, filtering, merging, splitting, categorization helpers, unions, sorting, sums | vendored `aw-query`/`aw-transform` | covered by vendored upstream tests and embedded-server integration; production runtime matrix may still be pending |
| Data types | event, bucket, number, string, bool, list, dict, duration/timeperiod semantics | vendored `aw-query` | covered by vendored upstream tests and embedded-server integration; production runtime matrix may still be pending |
| Heartbeat transform | canonical merge rules | vendored `aw-transform` | covered by vendored upstream tests and embedded-server integration; production runtime matrix may still be pending |
| Flood/chunk/merge/period union | exact overlap and period behavior | vendored `aw-transform` | covered by vendored upstream tests and embedded-server integration; production runtime matrix may still be pending |
| URL splitting/classification | web event transform behavior | vendored `aw-transform` | covered by vendored upstream tests and embedded-server integration; production runtime matrix may still be pending |
| Canonical UI queries | queries in `aw-webui/src/queries.ts` produce same shapes | `canonical_queries.rs` port plus vendored query endpoint | canonical desktop/android/multidevice/editor/browser/search/screentime/app query builders adversarially ported and consumed by UI surfaces; canonical execution covered by embedded contract tests |

## Web UI routes and pages

Every route must exist in the Rune app, preserve deep-link behavior where applicable, and visually track upstream Bootstrap/Vue layout closely.

| Route | Major behavior | Rune status |
|---|---|---|
| `/` | landing-page redirect from local setting | implemented, including local/server settings precedence |
| `/home` | home/landing view, server/device overview and entry points | implemented; final oracle/contract validation recorded in `verification.md` |
| `/activity/:host/:periodLength?/:date?` | host activity shell, day/week/month period navigation, view selection | implemented with server-backed period/date/filter refresh, canonical summary consumption, custom views, and localized controls; visual/interaction caveats remain in `verification.md` |
| `/activity/.../view/:view_id?` | summary/activity visualization composition | implemented, including editable/synchronized custom views; deep layout interaction caveats remain in `verification.md` |
| `/buckets` | bucket table, validation, merge/export/delete affordances | implemented; final oracle/contract validation recorded in `verification.md` |
| `/buckets/:id` | bucket detail, event list/editor, metadata | implemented; final oracle/contract validation recorded in `verification.md` |
| `/timeline` | full timeline inspection, zoom/select/event details | implemented, including filters/list/swimlanes/zoom/pan; final oracle/contract validation recorded in `verification.md` |
| `/trends` and `/trends/:host` | historical trend visualization | implemented, including period controls/category/host/stat cards/charts; final oracle/contract validation recorded in `verification.md` |
| `/report` | configurable report generation | implemented; final oracle/contract validation recorded in `verification.md` |
| `/query` | query explorer/editor, timeperiods, results and errors | implemented with saved queries, execution, visualizations, and category substitution; final oracle/contract validation recorded in `verification.md` |
| `/alerts` | watcher/liveness alert surface | implemented; final oracle/contract validation recorded in `verification.md` |
| `/timespiral` | timespiral visualization | implemented; final oracle/contract validation recorded in `verification.md` |
| `/settings` and `/settings/:group` | general/appearance/categorization/privacy/developer/notifications panels | implemented; final oracle/contract validation recorded in `verification.md` |
| `/category-builder` | visual category tree/rule builder | implemented; final oracle/contract validation recorded in `verification.md` |
| `/stopwatch` | manual stopwatch entries | implemented; final oracle/contract validation recorded in `verification.md` |
| `/work-report` | work report generation/export | implemented; final oracle/contract validation recorded in `verification.md` |
| `/billing` | supporter/billing integration view | implemented; final oracle/contract validation recorded in `verification.md` |
| `/analysis/activity` | AI summary view | implemented; final oracle/contract validation recorded in `verification.md` |
| `/search` | cross-event search | implemented with API-backed canonical window/browser search; final oracle/contract validation recorded in `verification.md` |
| `/graph` | force graph visualization | implemented; final oracle/contract validation recorded in `verification.md` |
| `/dev` | developer/testing page | implemented; final oracle/contract validation recorded in `verification.md` |
| `*` | not-found page | implemented; final visual-oracle validation recorded in `verification.md` |

## Web UI components and state behavior

These are the reusable seams that must be represented in the Rune UI architecture. Visual fidelity includes spacing, typography, controls, empty/loading/error states, responsive behavior, dark/light themes, icons, colors, and keyboard/pointer interaction where Rune supports them.

| Surface | Required parity |
|---|---|
| Header/navigation | logo/title, nav sections, active states, host/server state, theme affordances |
| Footer | version/links/status |
| Error boundary and notifications | errors, release notices, satisfaction poll, uncategorized hints, watcher liveness banners |
| Time controls | date/period controls, duration inputs, navigation and URL state |
| Bucket tools | merge, validation, export, import, delete, raw metadata display |
| Event tools | event list, editor, inspect panel, selectable event views, search/filter |
| Query tools | query options, saved queries, examples, result rendering, error display |
| Categories | edit modal/tree, color picker, categorization rules, uncategorized behavior |
| Settings stores | persistence to server/local storage, defaults, migration, theme/language/day-start/privacy/filter options |
| Activity store | query lifecycle, caching/cancellation/refresh/error state |
| Views/layout settings | user-configured activity view layouts |
| Privacy filters | exact redaction/filtering behavior | server ingestion privacy tests pass; watcher-side exclusion/redaction transforms, config parsing, and settings UI are implemented; runtime matrix remains under verification |

## Visualizations

| Visualization | Upstream implementation reference | Rune status |
|---|---|---|
| Summary | `Summary.vue` | implemented in Activity and query/result surfaces; final validation recorded in `verification.md` |
| Timeline bar chart | `TimelineBarChart.vue` | implemented in Activity/Timeline/Query surfaces; visual fidelity caveats remain in `verification.md` |
| Timeline simple/inspect/event list | timeline visualizations | implemented in Timeline/bucket/event surfaces; final validation recorded in `verification.md` |
| Calendar | `Calendar.vue` | implemented in Timeline/dev calendar surfaces; interactive fidelity caveats remain in `verification.md` |
| Category tree | `CategoryTree.vue` | implemented in Activity/category settings; final validation recorded in `verification.md` |
| Sunburst categories/clock | D3 visualizations | data-driven implementation present; visual fidelity caveats remain in `verification.md` |
| Timespiral | D3 visualization | implemented; final oracle/contract validation recorded in `verification.md` |
| Force graph | D3 visualization | implemented; final oracle/contract validation recorded in `verification.md` |
| Top bucket data | `TopBucketData.vue` | implemented in Activity summary lists; final validation recorded in `verification.md` |
| Period usage/score | `PeriodUsage.vue`, `Score.vue` | implemented using canonical per-period query results; visual fidelity caveats remain in `verification.md` |
| Custom visualization | user-defined visualization composition | composition/settings implemented; macOS embeds server-hosted HTML through Rune NativeView + WKWebView, Windows through wry/WebView2, and Linux X11 through wry/WebKitGTK at upstream iframe size. Linux X11 interaction is validated, including a 40/40 leave/return teardown regression pass at `7d36406` and 17/17 minimize/restore repaints at `78b65d7`; an occasional first-paint startup case remains under investigation. Windows first-pass render/hide validation passed, while deeper runtime validation is still open. Wayland cannot host GTK surfaces in Rune NativeView v1, so it and unsupported platforms use the external-browser fallback |

If Rune lacks a required primitive (rich text measurement, clipping, hit-testing, gestures, virtualized lists, canvas-like immediate drawing, SVG/path APIs, zoom/pan interaction, drag/drop, clipboard, file dialogs, accessibility, focus/input behavior), record it in `docs/rune-issues/` before choosing a workaround.

## Watchers and data producers

| Producer | Upstream behavior | Implementation plan | Status |
|---|---|---|---|
| Window watcher | poll active app/title, heartbeat coalescing, exclude/zero-data handling, platform-specific backend behavior, bucket type `currentwindow` | Rust native watcher using upstream client semantics and platform backends | substantial macOS implementation; 37/37 tests and oracle runtime smoke passed centrally; cross-platform/permission matrix pending |
| AFK watcher | input idle detection, configurable timeout/polling, status transitions, bucket type `afkstatus` | Rust native watcher using upstream client semantics | substantial implementation; 25/25 tests and oracle runtime smoke passed centrally; positive physical screen-lock validation pending |
| Input watcher | keyboard/mouse activity counts where shipped/supported | research/port behavior | substantial implementation; 17/17 tests passed centrally; runtime/platform backend matrix pending |
| awatcher Linux watcher | upstream awatcher window+idle coverage across X11/Wayland compositors, packaged as `aw-awatcher` | vendored at upstream revision with Linux packaging integration; Linux-target cross-compile `cargo check` passes; runtime compositor matrix pending |
| Browser watchers | browser extension buckets/events and filtering/query consumption | preserve consumed data shapes and query behavior; browser extension itself remains an external upstream-compatible producer | canonical browser/window query consumption implemented; producer extension remains external |
| Editor watchers | editor watcher bucket shapes and query consumption | canonical editor query consumption implemented; editor-specific producer plugins remain external upstream-compatible modules |
| Stopwatch/manual events | UI-produced manual events | port | API-backed implementation; final validation recorded in `verification.md` |
| Custom watcher modules | external `aw-*` module ecosystem compatibility | server/client/API compatibility retained through vendored core; lifecycle discovery can supervise external modules, with runtime matrix pending |

## Native shell and lifecycle

| Surface | Upstream behavior | Status |
|---|---|---|
| App shell/tray | aw-qt tray/menu/module lifecycle, autostart and module discovery | discovery, autostart modules/args, toggles, polling, shutdown, crash watchdogs, persistent tray state, notification opt-in with parent-owned output-only forwarding, supporter visibility, folder actions, login-item reconciliation, dynamic Wayland watcher substitution, crash/recovery status events, and native module-alert window scaffolding are implemented; real desktop/runtime matrix pending |
| Server embedding | spawn/manage server process or embed safely, shutdown, restart, crash behavior | embedded startup/controlled shutdown contract-tested; daemon SIGTERM smoke exits cleanly after explicit graceful-shutdown handling; process lifecycle integrated into tray quit path; crash/autostart runtime matrix pending |
| CLI daemon/mini modes | aw-tauri `--daemon`, `--mini`, `--port`, `--testing`, `--profile`, verbose logging, first-run visibility | flags parse and daemon lifecycle are implemented; daemon mode now polls modules for restarts/notification forwarding; first-run window visibility/notification implemented best-effort; real desktop UX matrix pending |
| Config directories | per-OS config/data/log/cache dirs and profiles | profile-aware shell config/log paths implemented through upstream directory rules; rotating shell logs implemented; broader runtime matrix pending |
| Updates/release notices | aw-tauri updater metadata, endpoint fallback, SemVer ordering, signature verification, download progress, installer/restart behavior | updater core, signed artifact verification, background checks/downloads, progress UI, restart handoff, and installer/update replacement logic implemented/tested; production signing keys/feed publication and real OS runtime validation pending |
| Packaging | Windows/macOS/Linux installer/bundles, signing/permissions, browser extension/server discovery | local macOS/Linux/Windows staging scripts, fixtures, notices, icons, systemd templates, Windows subsystem patching, aw-notify packaging, and Linux aw-awatcher staging implemented and validator-tested; signing/notarization/runtime installers pending |
| Accessibility/permissions | macOS accessibility screen/window permission guidance, Linux Wayland/X11 distinctions, Windows behavior | structured guidance/state model and native settings/permission surfaces implemented; real platform permission-flow validation pending |
| Sync | aw-sync behavior and UI/API integration where applicable | vendored aw-sync binary is packaged and module-lifecycle compatible; reusable state machine and native Sync settings/control UI are implemented; real multi-device runtime validation pending |

## Data compatibility and migration

| Surface | Required behavior | Status |
|---|---|---|
| Wire compatibility | ActivityWatch JSON shape, duration fractional seconds, timestamps RFC3339, bucket type/data contracts | vendored models plus embedded contract smoke coverage; exhaustive matrix pending |
| Database compatibility | read existing aw-server-rust database without loss | vendored datastore; compatibility inherited from upstream implementation, with migration-specific oracle coverage still limited |
| Python legacy migration | optional exact peewee import behavior | vendored datastore; focused fixture coverage passes for location/override, absent databases, import failures, idempotent re-import, and merge-only-new-events behavior |
| Export/import roundtrip | lossless JSON exports for supported shapes and tolerant imports | embedded-server and API-matrix tests cover export, import, tolerance, duplicate semantics, and duplicate-resistant re-import |
| Query compatibility | same result JSON for canonical UI queries and fixtures | generated desktop/android/multidevice/editor/browser/search/screentime/app queries are unit-tested and canonical desktop/editor execution is embedded-tested |
| Multi-host/device behavior | hostname/device id separation, sync identity | multidevice union/screentime/remapping embedded-tested; real sync-fleet runtime validation pending |

## Explicit parity oracle checks

For every completed area, add at least one automated check comparing Rust + Rune behavior with upstream behavior or upstream tests. Visual pages additionally need paired screenshots from equivalent fixture data.

Minimum oracle suites:

1. vendored upstream crate test suites, unmodified where possible;
2. HTTP API probes against upstream `aw-server` and the integrated server with identical fixtures;
3. canonical query fixture corpus;
4. export/import roundtrips;
5. watcher heartbeat sequences over time;
6. paired web UI/Rune screenshots for each route and state;
7. platform watcher smoke matrix.
