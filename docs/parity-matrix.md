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
| Bucket collection | list/get/create/delete buckets, metadata, created/last-updated behavior | vendored `aw-server` | create/get/list/delete embedded contract-tested; metadata matrix pending |
| Event reads | range clipping, descending order, limits, CSV export, event count, single-event get | vendored `aw-server` | read/count/limit/single-event embedded contract-tested; range/export matrix pending |
| Event writes | insert one/many, replace by id, delete one/many | vendored `aw-server` | wired through vendored server; write matrix pending |
| Heartbeats | exact data equality, monotonic timestamps, pulsetime tolerance, merged duration/endtime, duplicate prevention | vendored `aw-server`, `aw-transform`, `aw-datastore` | basic merge embedded contract-tested; full tolerance matrix pending |
| Bucket export | JSON bucket export including events | vendored `aw-server` | embedded contract-tested |
| Global export | `GET /api/0/export` with all buckets/events | vendored `aw-server` | embedded contract-tested |
| Import | JSON and multipart import, malformed event tolerance/discard semantics | vendored `aw-server` | compiled into embedded server; behavioral verification pending |
| Query endpoint | `POST /api/0/query`, named/cache query parameters, timeout, cache invalidation | vendored `aw-query` + server cache logic | basic query embedded smoke-tested; cache/error matrix pending |
| Settings | get/set/delete single key and full settings object | vendored `aw-server` | get/set embedded contract-tested; delete matrix pending |
| Datastore | SQLite schema/migrations, nanosecond intervals, indexes, compaction/locking, WAL behavior | vendored `aw-datastore` | compiled into embedded server; behavioral verification pending |
| Legacy import | optional import from Python peewee database | vendored `aw-datastore` | compiled into embedded server; behavioral verification pending |
| Encryption | SQLCipher feature gates | preserve feature options and fail-fast behavior | not integrated |
| Reader datastore | separate read-only query connection where possible | vendored server state behavior | compiled into embedded server; behavioral verification pending |
| Query cache | invalidation, write-read race protection, cache disable/timeout config | vendored server cache logic | compiled into embedded server; behavioral verification pending |
| CORS | normal web UI CORS plus browser-extension scoped CORS behavior | vendored fairings | compiled into embedded server; behavioral verification pending |
| Host check | DNS rebinding/host allowlist behavior | vendored fairing | compiled into embedded server; behavioral verification pending |
| API key auth | optional bearer token checks | vendored fairing and client support | compiled into embedded server; behavioral verification pending |
| Static/custom pages | embedded web assets and `/pages/<name>` custom static directories | preserve server behavior; Rune UI becomes primary shell | compiled into embedded server; behavioral verification pending |
| Error shape/statuses | exact 304/404/422/etc and JSON error bodies | test against upstream oracle | not yet verified |
| Logging/config/profiles | profile directories, config file, device id, verbose logging | vendored server modules | compiled into embedded server; behavioral verification pending |
| Port conflict UX | ActivityWatch-aware preflight and useful error | vendored server behavior | compiled into embedded server; behavioral verification pending |

## Query language and transforms

| Surface | Upstream contract | Implementation plan | Status |
|---|---|---|---|
| Lexer/parser/AST | complete ActivityWatch query syntax | vendored `aw-query` | compiled into embedded server; behavioral verification pending |
| Query functions | bucket lookup, event fetch, filtering, merging, splitting, categorization helpers, unions, sorting, sums | vendored `aw-query`/`aw-transform` | compiled into embedded server; behavioral verification pending |
| Data types | event, bucket, number, string, bool, list, dict, duration/timeperiod semantics | vendored `aw-query` | compiled into embedded server; behavioral verification pending |
| Heartbeat transform | canonical merge rules | vendored `aw-transform` | compiled into embedded server; behavioral verification pending |
| Flood/chunk/merge/period union | exact overlap and period behavior | vendored `aw-transform` | compiled into embedded server; behavioral verification pending |
| URL splitting/classification | web event transform behavior | vendored `aw-transform` | compiled into embedded server; behavioral verification pending |
| Canonical UI queries | queries in `aw-webui/src/queries.ts` produce same shapes | `canonical_queries.rs` port plus vendored query endpoint | canonical desktop/android/multidevice/editor/browser/search/screentime/app query builders adversarially ported; 35/35 focused tests passed centrally; UI consumption integration review pending |

## Web UI routes and pages

Every route must exist in the Rune app, preserve deep-link behavior where applicable, and visually track upstream Bootstrap/Vue layout closely.

| Route | Major behavior | Rune status |
|---|---|---|
| `/` | landing-page redirect from local setting | not started |
| `/home` | home/landing view, server/device overview and entry points | implemented by workflow agent; central verification pending |
| `/activity/:host/:periodLength?/:date?` | host activity shell, day/week/month period navigation, view selection | implemented; server-backed period/date/filter refresh and canonical summary consumption wired; visual/interaction parity review pending |
| `/activity/.../view/:view_id?` | summary/activity visualization composition | basic tabs/custom views implemented; full editable view layout composition pending |
| `/buckets` | bucket table, validation, merge/export/delete affordances | implemented by workflow agent; central verification pending |
| `/buckets/:id` | bucket detail, event list/editor, metadata | implemented by workflow agent; central verification pending |
| `/timeline` | full timeline inspection, zoom/select/event details | implemented by workflow agent, including filters/list/swimlanes/zoom/pan; central verification pending |
| `/trends` and `/trends/:host` | historical trend visualization | implemented by workflow agent, including period controls/category/host/stat cards/charts; central verification pending |
| `/report` | configurable report generation | implemented by workflow agent; central verification pending |
| `/query` | query explorer/editor, timeperiods, results and errors | implemented by workflow agent with saved queries, execution, visualizations, and category substitution; central verification pending |
| `/alerts` | watcher/liveness alert surface | implemented by workflow agent; central verification pending |
| `/timespiral` | timespiral visualization | implemented by workflow agent; central verification pending |
| `/settings` and `/settings/:group` | general/appearance/categorization/privacy/developer/notifications panels | implemented by workflow agent; central verification pending |
| `/category-builder` | visual category tree/rule builder | implemented by workflow agent; central verification pending |
| `/stopwatch` | manual stopwatch entries | implemented by workflow agent; central verification pending |
| `/work-report` | work report generation/export | implemented by workflow agent; central verification pending |
| `/billing` | supporter/billing integration view | implemented by workflow agent; central verification pending |
| `/analysis/activity` | AI summary view | implemented by workflow agent; central verification pending |
| `/search` | cross-event search | implemented by workflow agent with API-backed canonical window/browser search; central verification pending |
| `/graph` | force graph visualization | implemented by workflow agent; central verification pending |
| `/dev` | developer/testing page | implemented by workflow agent; central verification pending |
| `*` | not-found page | basic route/page implemented; visual/interaction verification pending |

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
| Privacy filters | exact redaction/filtering behavior | server ingestion privacy tests pass; watcher-side exclusion/redaction transforms and config parsing are implemented; settings UI/runtime matrix remains under verification |

## Visualizations

| Visualization | Upstream implementation reference | Rune status |
|---|---|---|
| Summary | `Summary.vue` | implemented in Activity and query/result surfaces; central verification pending |
| Timeline bar chart | `TimelineBarChart.vue` | implemented in Activity/Timeline/Query surfaces; central fidelity verification pending |
| Timeline simple/inspect/event list | timeline visualizations | implemented by workflow agents in Timeline/bucket/event surfaces; central verification pending |
| Calendar | `Calendar.vue` | not started |
| Category tree | `CategoryTree.vue` | implemented in Activity/category settings; central verification pending |
| Sunburst categories/clock | D3 visualizations | data-driven implementation present; visual fidelity verification pending |
| Timespiral | D3 visualization | implemented by workflow agent; central verification pending |
| Force graph | D3 visualization | implemented by workflow agent; central verification pending |
| Top bucket data | `TopBucketData.vue` | implemented in Activity summary lists; central verification pending |
| Period usage/score | `PeriodUsage.vue`, `Score.vue` | not started |
| Custom visualization | user-defined visualization composition | not started |

If Rune lacks a required primitive (rich text measurement, clipping, hit-testing, gestures, virtualized lists, canvas-like immediate drawing, SVG/path APIs, zoom/pan interaction, drag/drop, clipboard, file dialogs, accessibility, focus/input behavior), record it in `docs/rune-issues.md` before choosing a workaround.

## Watchers and data producers

| Producer | Upstream behavior | Implementation plan | Status |
|---|---|---|---|
| Window watcher | poll active app/title, heartbeat coalescing, exclude/zero-data handling, platform-specific backend behavior, bucket type `currentwindow` | Rust native watcher using upstream client semantics and platform backends | substantial macOS implementation; 37/37 tests and oracle runtime smoke passed centrally; cross-platform/permission matrix pending |
| AFK watcher | input idle detection, configurable timeout/polling, status transitions, bucket type `afkstatus` | Rust native watcher using upstream client semantics | substantial implementation; 25/25 tests and oracle runtime smoke passed centrally; positive physical screen-lock validation pending |
| Input watcher | keyboard/mouse activity counts where shipped/supported | research/port behavior | substantial implementation; 17/17 tests passed centrally; runtime/platform backend matrix pending |
| awatcher Linux watcher | upstream awatcher window+idle coverage across X11/Wayland compositors, packaged as `aw-awatcher` | vendored at upstream revision with Linux packaging integration; Linux-target cross-compile `cargo check` passes; runtime compositor matrix pending |
| Browser watchers | browser extension buckets/events and filtering/query consumption | preserve consumed data shapes and query behavior; extension itself may remain external initially | not started |
| Editor watchers | editor watcher bucket shapes and query consumption | preserve data shapes/query behavior | not started |
| Stopwatch/manual events | UI-produced manual events | port | API-backed implementation by workflow agent; central verification pending |
| Custom watcher modules | external `aw-*` module ecosystem compatibility | retain server/client/API compatibility | not started |

## Native shell and lifecycle

| Surface | Upstream behavior | Status |
|---|---|---|
| App shell/tray | aw-qt tray/menu/module lifecycle, autostart and module discovery | discovery, autostart modules/args, toggles, polling, shutdown, crash watchdogs, persistent tray state, notification opt-in with parent-owned output-only forwarding, supporter visibility, folder actions, login-item reconciliation, dynamic Wayland watcher substitution, crash/recovery status events, and native module-alert window scaffolding are implemented; real desktop/runtime matrix pending |
| Server embedding | spawn/manage server process or embed safely, shutdown, restart, crash behavior | embedded startup/controlled shutdown contract-tested; daemon SIGTERM smoke exits cleanly after explicit graceful-shutdown handling; process lifecycle integrated into tray quit path; crash/autostart runtime matrix pending |
| CLI daemon/mini modes | aw-tauri `--daemon`, `--mini`, `--port`, `--testing`, `--profile`, verbose logging, first-run visibility | flags parse and daemon lifecycle are implemented; daemon mode now polls modules for restarts/notification forwarding; first-run window visibility/notification implemented best-effort; real desktop UX matrix pending |
| Config directories | per-OS config/data/log/cache dirs and profiles | profile-aware shell config/log paths implemented through upstream directory rules; rotating shell logs implemented; broader runtime matrix pending |
| Updates/release notices | aw-tauri updater metadata, endpoint fallback, SemVer ordering, signature verification, download progress, installer/restart behavior | updater core and packaging feed generator implemented/tested; compiled into app; production HTTP/signature transport and installer/restart shell wiring pending |
| Packaging | Windows/macOS/Linux installer/bundles, signing/permissions, browser extension/server discovery | local macOS/Linux/Windows staging scripts, fixtures, notices, icons, systemd templates, Windows subsystem patching, aw-notify packaging, and Linux aw-awatcher staging implemented and validator-tested; signing/notarization/runtime installers pending |
| Accessibility/permissions | macOS accessibility screen/window permission guidance, Linux Wayland/X11 distinctions, Windows behavior | structured guidance/state model implemented and unit-tested; UI/platform integration pending |
| Sync | aw-sync behavior and UI/API integration where applicable | vendored aw-sync binary is packaged and module-lifecycle compatible; reusable sync state machine passes 9/9 tests; user-facing UI integration pending |

## Data compatibility and migration

| Surface | Required behavior | Status |
|---|---|---|
| Wire compatibility | ActivityWatch JSON shape, duration fractional seconds, timestamps RFC3339, bucket type/data contracts | vendored models plus embedded contract smoke coverage; exhaustive matrix pending |
| Database compatibility | read existing aw-server-rust database without loss | vendored datastore; tests pending |
| Python legacy migration | optional exact peewee import behavior | vendored datastore; tests pending |
| Export/import roundtrip | lossless JSON exports for supported shapes and tolerant imports | embedded-server contract test covers export, import, and duplicate-resistant re-import; exhaustive shape matrix pending |
| Query compatibility | same result JSON for canonical UI queries and fixtures | generated full-desktop query embedded-tested; 35 focused upstream-shape tests passed; executable query-result oracle corpus pending |
| Multi-host/device behavior | hostname/device id separation, sync identity | tests pending |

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
