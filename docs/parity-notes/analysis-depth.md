# analysis-depth parity note

Scope audited: production Timeline, Trends, Timespiral, Graph, and their visualization behavior against `aw-server/aw-webui`. The upstream Calendar remains inside `aw-devonly` and was not prioritized.

## Implemented in this pass

- Timeline keeps the control-selected query interval separate from the vis-timeline viewport. Horizontal wheel/arrow panning and pointer-centered zoom now move only the viewport, clamp it inside custom date ranges, preserve the date inputs, honor the upstream 10 minute / about 3 month zoom bounds, and reset the viewport when the user applies or shifts a range (`crates/aw-app/src/pages/timeline.rs:1106`, `:1137`).
- Timeline list pagination now resets to the upstream 100-row page when the filtered row set changes and expands in 100-row increments (`crates/aw-app/src/pages/timeline.rs:1795`).
- Timeline initializes duration mode from the upstream `durationDefault` setting instead of always hard-coding four hours. Applying, shifting, refreshing, or re-entering a custom date range now fetches every bucket directly for that exact range, so arbitrary ranges are no longer limited by Activity's day-scoped shared cache (`crates/aw-app/src/pages/timeline.rs:2035`). Last-duration mode now stores the fixed interval emitted when mount/duration/mode/refresh changes, matching upstream `input-timeinterval`; it no longer silently advances on every render.
- Timeline, Trends, Timespiral, and Graph were checked against upstream `bucketsStore.hosts` ordering. The existing ranked `CoreData::hostnames()` implementation was retained; Trends now applies the correct `deviceHostnames` unknown-host filtering and Graph applies `preferKnownHostnames`.
- Timeline grouping, raw event editing, deletion/save failure retention, categorized-row non-editability, dynamic swimlane keys, grouped-event expansion/collapse, clipped-list markers, and host-scoped AFK filtering were already implemented and were compile/test validated again.
- Trends now uses upstream ranked known-host ordering (unknown omitted when a real host exists), exact server canonical category queries for each current day plus one contiguous previous-period query, configured startOfDay/startOfWeek, route host selection, descendant category filters, and upstream's zero/empty rendering after query failure (`crates/aw-app/src/pages/trends.rs:173`).
- Timespiral fetches the trailing seven days of raw AFK events directly from the first AFK bucket of the first bucket-store host, instead of relying on the day-scoped core cache (`crates/aw-app/src/pages/timespiral.rs:301`). Its drawing now scales the 600x600 coordinate space responsively, scales stroke widths and label positions, and applies the upstream bounded text compensation (`crates/aw-app/src/pages/timespiral.rs:93`). Time scales extrapolate like unclamped d3 scales.
- Graph no longer misuses the day-scoped core cache. Generate executes the upstream canonical-events server query for the arbitrary selected date range, snapshots inputs/results, preserves query time, reports request errors in the danger alert, honors always-active-pattern, truncates depth before coloring, orders events descending before transition counting, supports +1 week, and handles the empty result state (`crates/aw-app/src/pages/graph.rs:136`).
- Graph nodes use a baked force-layout snapshot and can be dragged with cancellation restoring the original position (`crates/aw-app/src/pages/graph.rs:488`).
- Focused tests cover timespiral hour splitting, graph depth clipping/transitions/exclusion, and custom-range timeline viewport pan/zoom semantics.

## Remaining true gaps

2. Timeline's categorized row now executes upstream `categoryTimelineQuery` on the server for the current query interval/filter selection, merges identical touching intervals, strips derived payloads, applies the duration filter after merging, and shows upstream's warning when the query fails. The local reconstruction remains only as a first-frame fallback before the page-owned query finishes. Raw per-bucket AFK filtering is still local rather than upstream's per-window-bucket canonical query with fallback.
3. Graph dragging moves nodes but does not reheat a live physics simulation or make other nodes react. This is an implementation gap, not a verified Rune limitation.
4. Timeline custom-range, Trends, Graph, and Timespiral server requests currently run synchronously in mount/press handlers. Upstream shows non-blocking spinner states. This is an application architecture gap in the current port; I did not verify a fundamental Rune async limitation, so it should not be documented as a framework blocker.
5. Timeline filter/category/host/client and Graph host controls are functional cycling chips rather than exact HTML select dropdowns. Behavior is reachable, but visual/interaction polish is not yet 1:1.
6. Timespiral date labels approximate upstream SVG textPath placement with rotated text; geometry and scaling are close but not pixel-identical.
7. Timeline event editing fetches the stored event before opening, but failure handling is not yet upstream's full draft-loading state with a Retry/Refresh button and non-editable incomplete draft.

No new verified Rune framework blocker was found in this pass.
