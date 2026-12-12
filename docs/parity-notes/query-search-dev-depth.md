# Query, Search, and Dev depth parity

> Historical implementation-pass note. It is not the current parity status; later waves closed several “remaining” items below. Use `docs/parity-matrix.md` and `docs/verification.md` as the canonical current status.


Audited against upstream `QueryExplorer.vue`, `Search.vue`, `Dev.vue`,
`SelectableEventView.vue`, `EventList.vue`, `Summary.vue`/`summary.ts`,
`savedQueries.ts`, `queryResult.ts`, `queries.ts`, hostname helpers, and the
settings/category stores.

## Implemented in owned files

- Saved queries: alphabetical list, first-run empty state, exact draft snapshot
  behavior for save/update, slugged collision-free IDs, legacy hour-offset
  rounding, sorted persistence, external-delete stale-selection preservation,
  rename/delete target snapshots, cancellation without mutation, close buttons,
  50% black modal scrims, dialog roles, BootstrapVue top/centered placement,
  responsive 500 px dialogs, correct primary/secondary/danger button variants,
  right-aligned footers with Cancel first, and initial focus on the input for
  save/rename or the programmatically focusable dialog content for confirmations.
- Query execution: upstream semicolon parsing with escaped quotes, `ctrl-enter` support, `timeperiods` normalization, multiline
  statements folded before the Rust client's newline splitter, empty-query
  warnings, joined server error text, and category substitution through the
  shared exact `classes_for_query_from_settings` implementation.
- Query results: strict upstream `isEventLike` validation, event list/header
  counts, relative friendly timestamps, floored duration formatting, missing-key
  rendering, Vue 2 `_s` event-data rendering (including whitespace-collapsed two-space JSON),
  native JavaScript `ToString` conversion for SVG summary labels, raw timestamp
  tooltips, expand/condense behavior,
  400 px collapsed scroll viewport with horizontal overflow, desktop-style
  nowrap rows, plain Bootstrap-like `<pre>` raw output, input-order first-five
  summary rows, zero-duration filtering, empty-key headings, 80-character
  labels, full-label tooltips, explicit `$color`, inherited category colors,
  regex priority/fallback behavior, exact custom fallback colors and UTF-16 hashing,
  legacy default-color migration, active category-set priority/tombstone merging,
  synthesized missing parent categories, replacement rather than additive merging
  of stored classes, timeline ordering, tooltips, generic search-bucket title
  fallbacks, and direct event colors.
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
toggle, browser query regexes, category stripping, missing-ID dedup collapse and type-distinct IDs,
host ordering, invalid timestamps, and minute-resolution browser timestamps.

Validation: `cargo check -p aw-app --lib` passes; `cargo test -p aw-app --lib
--no-fail-fast` passes all 235 tests.

## True shared seams and remaining differences

- `?q=` deep links: upstream reads `this.$route.query.q`. `Route::Query` is a
  unit variant and `Route::path` returns only `/query` in
  `crates/aw-app/src/routes.rs:42,92`; query parameters cannot be represented
  without the shared route/navigation seam.
- True async/concurrent execution: upstream starts independent asynchronous
  browser/window searches and invalidates stale responses. Owned pages currently
  use synchronous requests. `Latest` needs an application waker, while
  `AppState::setup` exposes the waker only to `core_loader` in
  `crates/aw-app/src/lib.rs:289`; a page-local or shared polling seam is needed
  for correct asynchronous loading and cancellation semantics.
- Saved-query pending/busy states are not observable: upstream disables actions
  and locks modal dismissal during asynchronous settings writes, while owned
  writes are synchronous. This is part of the async seam above. Successful
  writes patch the shared core settings snapshot so other pages see them.
- Upstream bucket arrays preserve server ordering. `CoreData.buckets` is a
  `HashMap`, so equal-capability/equal-recency host ordering is unavailable;
  the shared host-ordering seam uses hostname as a deterministic final tiebreak.
- Upstream's summary key uses `v-model.lazy.trim`: visualization keys commit on
  input blur/change, not every keystroke. Rune's owned text-input seam exposes
  edit and submit hooks but no blur hook, so the local key currently updates
  immediately (still trimmed for use).
- With zero loaded buckets, upstream leaves the hostname effectively undefined
  and bucket selection accidentally matches every host. The local state uses
  strings and a self/unknown fallback, so this pathological empty-inventory case
  is not exact.
- Invalid local dates: upstream formats them as the string `Invalid date` and
  lets the server reject the query. The owned API seam accepts typed `DateTime`
  period pairs (`crates/aw-app/src/api.rs:1113`), so owned code must reject
  incomplete/invalid picker values before issuing the request.
- Saved-query sorting uses Rust scalar ordering, not ICU `localeCompare`; names
  outside ASCII or with locale-sensitive case ordering can sort differently.
- Percent-decoding of category-array segments (`decodeURIComponent`) is not yet
  reproduced in summary color lookup; ordinary categorized events are already
  stored decoded, so this affects manually encoded/custom arrays.
- JavaScript coerces non-string summary values before regex testing (`null`,
  `undefined`, numbers, booleans). Owned matching uses the SVG text conversion
  instead; these pathological non-string keys can therefore differ.
- Explicit `$color` and category colors support hex forms (including shorthand),
  but not the full CSS color-name/rgb()/hsl() grammar accepted by upstream's
  Color library. No general CSS color parser exists in the owned seams.
- Upstream timeline tooltips are sanitized HTML tables with linked URLs; Rune
  help text is plain text here, so the same start/stop/duration/data content is
  presented without table markup or link styling.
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
