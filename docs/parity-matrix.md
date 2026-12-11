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
| Server info | `GET /api/0/info` returns hostname, version, testing/profile, device id | vendored `aw-server` | vendored, integration pending |
| Bucket collection | list/get/create/delete buckets, metadata, created/last-updated behavior | vendored `aw-server` | vendored, integration pending |
| Event reads | range clipping, descending order, limits, CSV export, event count, single-event get | vendored `aw-server` | vendored, integration pending |
| Event writes | insert one/many, replace by id, delete one/many | vendored `aw-server` | vendored, integration pending |
| Heartbeats | exact data equality, monotonic timestamps, pulsetime tolerance, merged duration/endtime, duplicate prevention | vendored `aw-server`, `aw-transform`, `aw-datastore` | vendored, integration pending |
| Bucket export | JSON bucket export including events | vendored `aw-server` | vendored, integration pending |
| Global export | `GET /api/0/export` with all buckets/events | vendored `aw-server` | vendored, integration pending |
| Import | JSON and multipart import, malformed event tolerance/discard semantics | vendored `aw-server` | vendored, integration pending |
| Query endpoint | `POST /api/0/query`, named/cache query parameters, timeout, cache invalidation | vendored `aw-query` + server cache logic | vendored, integration pending |
| Settings | get/set/delete single key and full settings object | vendored `aw-server` | vendored, integration pending |
| Datastore | SQLite schema/migrations, nanosecond intervals, indexes, compaction/locking, WAL behavior | vendored `aw-datastore` | vendored, integration pending |
| Legacy import | optional import from Python peewee database | vendored `aw-datastore` | vendored, integration pending |
| Encryption | SQLCipher feature gates | preserve feature options and fail-fast behavior | not integrated |
| Reader datastore | separate read-only query connection where possible | vendored server state behavior | vendored, integration pending |
| Query cache | invalidation, write-read race protection, cache disable/timeout config | vendored server cache logic | vendored, integration pending |
| CORS | normal web UI CORS plus browser-extension scoped CORS behavior | vendored fairings | vendored, integration pending |
| Host check | DNS rebinding/host allowlist behavior | vendored fairing | vendored, integration pending |
| API key auth | optional bearer token checks | vendored fairing and client support | vendored, integration pending |
| Static/custom pages | embedded web assets and `/pages/<name>` custom static directories | preserve server behavior; Rune UI becomes primary shell | vendored, integration pending |
| Error shape/statuses | exact 304/404/422/etc and JSON error bodies | test against upstream oracle | not yet verified |
| Logging/config/profiles | profile directories, config file, device id, verbose logging | vendored server modules | vendored, integration pending |
| Port conflict UX | ActivityWatch-aware preflight and useful error | vendored server behavior | vendored, integration pending |

## Query language and transforms

| Surface | Upstream contract | Implementation plan | Status |
|---|---|---|---|
| Lexer/parser/AST | complete ActivityWatch query syntax | vendored `aw-query` | vendored, integration pending |
| Query functions | bucket lookup, event fetch, filtering, merging, splitting, categorization helpers, unions, sorting, sums | vendored `aw-query`/`aw-transform` | vendored, integration pending |
| Data types | event, bucket, number, string, bool, list, dict, duration/timeperiod semantics | vendored `aw-query` | vendored, integration pending |
| Heartbeat transform | canonical merge rules | vendored `aw-transform` | vendored, integration pending |
| Flood/chunk/merge/period union | exact overlap and period behavior | vendored `aw-transform` | vendored, integration pending |
| URL splitting/classification | web event transform behavior | vendored `aw-transform` | vendored, integration pending |
| Canonical UI queries | queries in `aw-webui/src/queries.ts` produce same shapes | implement query runner against vendored endpoint | not started |

## Web UI routes and pages

Every route must exist in the Rune app, preserve deep-link behavior where applicable, and visually track upstream Bootstrap/Vue layout closely.

| Route | Major behavior | Rune status |
|---|---|---|
| `/` | landing-page redirect from local setting | not started |
| `/home` | home/landing view, server/device overview and entry points | not started |
| `/activity/:host/:periodLength?/:date?` | host activity shell, day/week/month period navigation, view selection | not started |
| `/activity/.../view/:view_id?` | summary/activity visualization composition | not started |
| `/buckets` | bucket table, validation, merge/export/delete affordances | not started |
| `/buckets/:id` | bucket detail, event list/editor, metadata | not started |
| `/timeline` | full timeline inspection, zoom/select/event details | not started |
| `/trends` and `/trends/:host` | historical trend visualization | not started |
| `/report` | configurable report generation | not started |
| `/query` | query explorer/editor, timeperiods, results and errors | not started |
| `/alerts` | watcher/liveness alert surface | not started |
| `/timespiral` | timespiral visualization | not started |
| `/settings` and `/settings/:group` | general/appearance/categorization/privacy/developer/notifications panels | not started |
| `/category-builder` | visual category tree/rule builder | not started |
| `/stopwatch` | manual stopwatch entries | not started |
| `/work-report` | work report generation/export | not started |
| `/billing` | supporter/billing integration view | not started |
| `/analysis/activity` | AI summary view | not started |
| `/search` | cross-event search | not started |
| `/graph` | force graph visualization | not started |
| `/dev` | developer/testing page | not started |
| `*` | not-found page | not started |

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
| Privacy filters | exact redaction/filtering behavior |

## Visualizations

| Visualization | Upstream implementation reference | Rune status |
|---|---|---|
| Summary | `Summary.vue` | not started |
| Timeline bar chart | `TimelineBarChart.vue` | not started |
| Timeline simple/inspect/event list | timeline visualizations | not started |
| Calendar | `Calendar.vue` | not started |
| Category tree | `CategoryTree.vue` | not started |
| Sunburst categories/clock | D3 visualizations | not started |
| Timespiral | D3 visualization | not started |
| Force graph | D3 visualization | not started |
| Top bucket data | `TopBucketData.vue` | not started |
| Period usage/score | `PeriodUsage.vue`, `Score.vue` | not started |
| Custom visualization | user-defined visualization composition | not started |

If Rune lacks a required primitive (rich text measurement, clipping, hit-testing, gestures, virtualized lists, canvas-like immediate drawing, SVG/path APIs, zoom/pan interaction, drag/drop, clipboard, file dialogs, accessibility, focus/input behavior), record it in `docs/rune-issues.md` before choosing a workaround.

## Watchers and data producers

| Producer | Upstream behavior | Implementation plan | Status |
|---|---|---|---|
| Window watcher | poll active app/title, heartbeat coalescing, exclude/zero-data handling, platform-specific backend behavior, bucket type `currentwindow` | Rust native watcher using upstream client semantics and platform backends | partial prototype only |
| AFK watcher | input idle detection, configurable timeout/polling, status transitions, bucket type `afkstatus` | Rust native watcher using upstream client semantics | partial prototype only |
| Input watcher | keyboard/mouse activity counts where shipped/supported | research/port behavior | not started |
| Browser watchers | browser extension buckets/events and filtering/query consumption | preserve consumed data shapes and query behavior; extension itself may remain external initially | not started |
| Editor watchers | editor watcher bucket shapes and query consumption | preserve data shapes/query behavior | not started |
| Stopwatch/manual events | UI-produced manual events | port | not started |
| Custom watcher modules | external `aw-*` module ecosystem compatibility | retain server/client/API compatibility | not started |

## Native shell and lifecycle

| Surface | Upstream behavior | Status |
|---|---|---|
| App shell/tray | aw-qt tray/menu/module lifecycle, autostart and module discovery | not started |
| Server embedding | spawn/manage server process or embed safely, shutdown, restart, crash behavior | not started |
| Config directories | per-OS config/data/log/cache dirs and profiles | server vendored; shell integration pending |
| Updates/release notices | UI/server version checks where upstream implements them | not started |
| Packaging | Windows/macOS/Linux installer/bundles, signing/permissions, browser extension/server discovery | not started |
| Accessibility/permissions | macOS accessibility screen/window permission guidance, Linux Wayland/X11 distinctions, Windows behavior | not started |
| Sync | aw-sync behavior and UI/API integration where applicable | vendored crate present, integration not started |

## Data compatibility and migration

| Surface | Required behavior | Status |
|---|---|---|
| Wire compatibility | ActivityWatch JSON shape, duration fractional seconds, timestamps RFC3339, bucket type/data contracts | vendored models preserve it; tests pending |
| Database compatibility | read existing aw-server-rust database without loss | vendored datastore; tests pending |
| Python legacy migration | optional exact peewee import behavior | vendored datastore; tests pending |
| Export/import roundtrip | lossless JSON exports for supported shapes and tolerant imports | tests pending |
| Query compatibility | same result JSON for canonical UI queries and fixtures | tests pending |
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
