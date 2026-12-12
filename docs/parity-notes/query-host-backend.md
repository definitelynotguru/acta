# query-host-backend parity note

> Historical implementation-pass note. It is not the current parity status; later waves closed several “remaining” items below. Use `docs/parity-matrix.md` and `docs/verification.md` as the canonical current status.


Implemented in `crates/aw-app/src/model.rs` and `crates/aw-app/src/api.rs`:

- Host parsing and formatting now follow the web UI: `@all`, comma separators, double-percent-encoding for entries containing commas, and literal decoding of other percent escapes.
- Bucket selectors use the real server-returned IDs rather than reconstructed conventional names. Browser is exactly `web.tab.current`; window excludes `aw-watcher-android`; Android sources are Android `currentwindow` plus ScreenTime `app`; ScreenTime is preferred and marks the source as iOS.
- Browser, editor, and stopwatch selectors fall back to hostname `unknown` only when the selected host has no bucket of that type, matching `stores/buckets.ts`.
- Desktop activity uses the first actual window/AFK buckets, exact browser/stopwatch selectors, daily query splitting for multi-day periods, and merged per-day results. Multidevice uses ordered hosts, window/AFK overrides, Android/iOS overrides, `period_union`, and first-host overlap priority through the canonical query.
- Settings are loaded as untyped per-key JSON rather than through `aw-client-rust`'s obsolete fixed `Settings` schema. Categories merge `active_set_ids`/`category_sets` in upstream priority order, honor primary-set tombstones, preserve valid `select_keys`, normalize blank regex rules to `none`, drop null-rule Uncategorized exactly like `classes_for_query`, and decode legacy JSON-string category storage.
- Calendar periods use the upstream 04:00 day-start and Monday week-start defaults, support custom start times/week days, calendar months/years, rolling 7/30-day windows, inclusive `start..end` dates, and exact RFC3339 intervals without a second day-start offset.
- Event fetch failures are retained per bucket in `CoreData.event_errors` instead of making unrelated bucket data disappear. Query absence is still represented as JSON null, matching upstream unavailable visualizations.
- Embedded-server tests were added for synced bucket IDs, unknown-host editor/browser/stopwatch fallbacks, Android versus ScreenTime/iOS merge keys, multidevice overlap union, and Uncategorized/descendant category filtering.

Canonical-query exact tests in `canonical_queries.rs` were preserved unchanged in behavior; the file was only rustfmt-formatted.

## Exact UI/Rune-facing seams still needed

1. `CoreRequest` currently receives only already-computed `start`/`end`. Upstream computes ranges after loading settings, so Rune must either load settings before computing the route period or extend the request with the original `period`, raw `date`, `startOfDay`, and `startOfWeek`. Otherwise custom `startOfDay` cannot affect calendar boundaries exactly.
2. `CoreRequest` lacks `include_stopwatch`. The backend compatibility path currently defaults it to true because upstream Activity's default is true. The UI request layer must expose this boolean or pass it through from the Activity state.
3. Category route parsing outside this agent's ownership (`crates/aw-app/src/lib.rs`) uses `.split(" > ")`; upstream uses `.split('>')` and then expands the selection to the selected category plus strict descendants. Backend helper `filter_categories_for_selection` implements the correct expansion, but the route seam must stop dropping spaces-only and descendant semantics.
4. Upstream stores load buckets, settings, events, and queries independently and retry invalidation independently. `CoreData` remains a monolithic snapshot, so the UI must not treat `activity_query == null` as server failure; use `availability` plus `event_errors` separately. A future Rune loader should keep independent per-store error/retry state.
5. Host picker state must preserve `CoreData.query_hosts` verbatim for query identity, while device labels/pickers may use `device_hostnames()` only as display filtering. Do not rewrite `@all`/multihost query results into a synthetic single host.
8. Settings are fetched key-by-key because the vendored client has no untyped whole-store GET. Query-relevant upstream keys are exact, but unknown future plugin keys will not appear in `CoreData.settings` until added to the key list.

## Validation

- `cargo check -p aw-app --lib` passed with no diagnostics in owned files.
- The embedded-server test binary passed all 9 black-box tests, including the newly added host/bucket/query tests.
- The canonical-query test filter passed all 35 tests, preserving the exact canonical-query oracle tests.
- The model/API backend test filter passed all 10 tests.
- A full `cargo test -p aw-app --lib` run reached 220 passing tests but currently has one failure in outside-owned `pages::query::tests::summary_colors_follow_explicit_category_and_fallback_rules`; no owned backend test failed.

## Central integration follow-up

- `CoreRequest` now carries optional route period/date and computes the final range after settings load, so custom `startOfDay`/`startOfWeek` affect the effective query period. Covered by `api::tests::effective_period_range_waits_for_custom_start_settings`.
- `CoreRequest` now carries `include_stopwatch` (currently the upstream default true from the shell seam) and raw `filter_category`. `fetch_core` expands the selected category to strict descendants after loading server-side category sets. Covered by the expanded embedded category-filter test.
- Multidevice ScreenTime events now execute `screentimeNamesQuery` over the same period and apply upstream's cosmetic remap: bundle IDs move to `classname` and human-readable titles become `app` in app, app/category, and title aggregates. Lookup failure remains non-fatal, matching upstream. Covered by `embedded_multidevice_screentime_names_remap_bundle_ids`.
- Activity now queries upstream `categoryQuery` once per barchart bucket and stores the resulting canonical `cat_events` in `CoreData.category_by_period`; the Summary timeline renders those server aggregates instead of redistributing period-wide category totals across hours. Covered by `embedded_category_by_period_queries_hourly_canonical_categories`.
