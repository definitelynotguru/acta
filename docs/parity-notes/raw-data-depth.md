# Raw data depth parity notes

> Historical implementation-pass note. It is not the current parity status; later waves closed several “remaining” items below. Use `docs/parity-matrix.md` and `docs/verification.md` as the canonical current status.


Scope: `Buckets.vue`, `Bucket.vue`, `Stopwatch.vue`, `EventList.vue`, `EventEditor.vue`, and `InputTimeInterval.vue` in `activitywatch-upstream/aw-server/aw-webui`.

## Implemented in this pass

- Bucket detail now treats the interval control as a fixed emitted snapshot, like upstream `v-model`/`lastUpdate`, instead of recomputing `now` every frame. Quick durations, Last duration mode, Refresh, Apply, shift controls, inclusive end dates, invalid/empty/too-long states, and the 31-day maximum follow `InputTimeInterval.vue` (`crates/aw-app/src/pages/bucket_detail.rs:1096`).
- Bucket detail fetches the exact selected interval from the server with no event limit and uses it for the list, while retaining core fixture events only when no exact server result is available so existing oracle scenes do not blank (`crates/aw-app/src/pages/bucket_detail.rs:164`, `crates/aw-app/src/pages/buckets/util.rs:187`).
- Event editing fetches the authoritative event before opening a draft, exposes Start/End/computed Duration and typed boolean/number/string/JSON values, uses a trapped native dialog, keeps save/delete validation and server errors retryable in the dialog, and refreshes count/range data after successful mutation (`crates/aw-app/src/pages/bucket_detail.rs:739`, `crates/aw-app/src/pages/buckets/util.rs:206`).
- Stopwatch retrieval now uses upstream's filtered sentinel query over the broad `1677-09-22T00:00:00Z/2262-04-11T00:00:00Z` interval. Running and history are independently limited, retain old running timers outside the newest 100 rows, preserve rows on failure, and expose `Show more running timers`/`Show more history` only when the sentinel says more rows exist (`crates/aw-app/src/pages/stopwatch.rs:79`).
- Stopwatch rows match upstream behavior more closely: bold/no-label handling, `friendlyduration`, running start time as local `HH:mm`, stopped start time as relative friendly time, no direct row Delete button, Enter in the large input starts a timer, and edit opens the full event editor dialog rather than a label-only inline panel (`crates/aw-app/src/pages/stopwatch.rs:488`, `crates/aw-app/src/pages/stopwatch.rs:735`).
- The stopwatch event editor supports timestamps, computed duration, typed data values, cancel/save/delete, server-error persistence, and replace/delete semantics through the same utility API seam as bucket detail.
- Bucket menus are proper menu popups with outside/Escape dismissal through Rune modal semantics. Bucket delete and host delete confirmations are labelled trapped dialogs with working close buttons. Import/export alerts are focusable and dismissible. CSV export now uses upstream's exact `aw-events-export-{bucketId}.csv` filename (`crates/aw-app/src/pages/buckets.rs:98`, `crates/aw-app/src/pages/buckets.rs:456`, `crates/aw-app/src/pages/buckets.rs:607`, `crates/aw-app/src/pages/buckets.rs:647`).
- Focused unit tests cover inclusive/capped date ranges, editor scalar type preservation, stopwatch query event decoding, and stopwatch editor type preservation. `cargo test -p aw-app --lib` passes: 218 passed, 0 failed.

## Deliberate upstream observations

- There is no upstream bucket-detail event creation control in `Bucket.vue`, `EventList.vue`, or `EventEditor.vue`; editing and deletion exist, creation does not. No extra creation affordance was invented.
- No dedicated copy-to-clipboard button exists in these upstream raw-data/stopwatch pages. Browser text selection is not a separate upstream feature to reproduce with a button.
- Upstream uses datetime picker widgets in `EventEditor.vue`; the Rune port exposes validated RFC3339 text fields. This is behavioral parity for editing and validation, not pixel-identical widget parity.

## Remaining gaps needing shared architecture or product decisions

- Stopwatch upstream has a dedicated one-second clock interval. The app shell currently exposes only the central 10-second refresh/poll seam, and pages cannot register their own wakers/timers without editing shared files. Running durations therefore update on interaction/central refresh rather than every second. This is shared app-shell work, not a verified Rune framework limitation.
- Initial loading and `refreshing` states are mostly invisible because the available API seam is synchronous/blocking inside page code. Upstream's request-id race handling, pending spinner, and disabled refresh buttons have no exact asynchronous equivalent without shared latest-request/poll infrastructure.
- Exact bucket-range fetching is likewise synchronous at first use. The cache avoids repeated fetches for a stable range, but shared async data loading would be needed to match upstream non-blocking loading behavior.
- Failed event loading does not yet reproduce upstream's `draftReady=false` loading modal exactly; the port opens a draft populated from the row snapshot with the load error visible. Save/delete failures correctly remain open and retryable.
- Native calendar/datetime picker popups are not implemented here. Rune text inputs are editable/accessible, but a polished datetime widget is broader shared component work.
