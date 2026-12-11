# Query, Search, and Dev depth parity

Audited against upstream `QueryExplorer.vue`, `Search.vue`, `Dev.vue`,
`SelectableEventView.vue`, `EventList.vue`, `Summary.vue`/`summary.ts`,
`savedQueries.ts`, `queryResult.ts`, `queries.ts`, hostname helpers, and the
settings/category stores.

## Implemented in owned files

- Saved queries: alphabetical list, first-run empty state, exact draft snapshot
  behavior for save/update, slugged collision-free IDs, legacy hour-offset
  rounding, sorted persistence, external-delete stale-selection preservation,
  rename/delete target snapshots, cancellation without mutation, close buttons,
  dim modal scrims, dialog roles, right-aligned Bootstrap-style footers with
  Cancel first, and initial focus on the primary field/action.
- Query execution: upstream semicolon parsing with escaped quotes, `ctrl-enter` support, `timeperiods` normalization, multiline
  statements folded before the Rust client's newline splitter, empty-query
  warnings, joined server error text, and category substitution through the
  shared exact `classes_for_query_from_settings` implementation.
- Query results: strict upstream `isEventLike` validation, event list/header
  counts, relative friendly timestamps, floored duration formatting, missing-key
  rendering, Vue-like scalar/array value rendering, expand/condense behavior,
  400 px collapsed scroll viewport with horizontal overflow, desktop-style
  nowrap rows, plain Bootstrap-like `<pre>` raw output, input-order first-five
  summary rows, zero-duration filtering, empty-key headings, 80-character
  labels, full-label tooltips, explicit `$color`, inherited category colors,
  regex priority/fallback behavior, timeline ordering, tooltips, generic
  search-bucket title fallbacks, and direct event colors.
- Search: exact upstream canonical window query construction via the shared
  canonical-query generator, shared exact browser-search query generation,
  no-browser empty state, URL/title case-insensitive matching, category marker
  stripping, timestamp sorting, lodash-accurate `uniqBy(e => e.id)` semantics,
  host ordering by self/capability/recency with `unknown` last, input/search/
  result errors, browser rows with minute-resolution timestamps, raw URL deep
  links through `tx.open_url`, full browser tables rather than arbitrary caps,
  semantic table/list roles, expanded/collapsed event overflow behavior, plain
  raw `<pre>` output, and spinner markup.
- Dev: upstream `Dev.vue` has no endpoint/debug tools at all. It is only the
  static "Developer zone" page, and the local copy matches its title, intro,
  empty-state copy, and lack of API/error behavior.

## Focused tests

Owned tests cover parser quoting/semicolons, strict event detection, saved-query
IDs/names/day offsets, event-data interpolation, generic timeline titles,
summary explicit/category/fallback colors, canonical query shape and AFK
toggle, browser query regexes, category stripping, missing-ID dedup collapse,
host ordering, invalid timestamps, and minute-resolution browser timestamps.

Validation: `cargo check -p aw-app --lib` passes; `cargo test -p aw-app --lib
--no-fail-fast` passes all 223 tests.

## True shared seams and remaining differences

- `?q=` deep links: upstream reads `this.$route.query.q`. `Route::Query` is a
  unit variant and `Route::path` returns only `/query` in
  `crates/aw-app/src/routes.rs:42,92`; query parameters cannot be represented
  without the shared route/navigation seam.
- True async/concurrent execution: upstream starts independent asynchronous
  browser/window searches and invalidates stale responses. Owned pages currently
  use synchronous requests. `Latest` needs an application waker, while
  `AppState::setup` exposes the waker only to `core_loader` in
  `crates/aw-app/src/lib.rs:283`; a page-local or shared polling seam is needed
  for correct asynchronous loading and cancellation semantics.
- Saved-query settings are initialized from the core settings snapshot rather
  than continuously reconciled with external settings writes; a shared reactive
  settings-store seam would be needed for exact cross-page/store behavior.
- Upstream bucket arrays preserve server ordering. `CoreData.buckets` is a
  `HashMap`, so equal-capability/equal-recency host ordering is unavailable;
  owned code uses hostname as a deterministic final tiebreak.
- Upstream vis-timeline zoom/pan/grouping/virtualization is much richer than
  the owned absolute-position approximation. Titles, tooltips, colors, and
  ordering now match the generic logic, but interaction and dense-event scale
  remain incomplete and the timeline still caps rendering at 300 rows.
- Upstream event-list mobile CSS wraps below 575.98 px. No owned viewport-width
  layout seam was found, so the implementation follows the desktop nowrap /
  horizontal-overflow path.
- JavaScript truncation uses UTF-16 string indices, while Rust `.chars()` uses
  Unicode scalar values. Non-BMP characters can therefore differ slightly from
  upstream tooltip/label truncation.
- JavaScript regex supports constructs Rust's `regex` crate rejects (notably
  lookaround/backreferences). Such category patterns silently fail locally;
  this is a dependency semantics limitation shared with other query/category
  code, not a Rune rendering limitation.
- serde_json map key ordering and JavaScript object insertion ordering differ
  unless the workspace adopts ordered maps, so raw JSON and event-data key order
  can differ. That feature/workspace decision is outside owned files.
