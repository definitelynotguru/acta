# Productivity and settings depth parity note

> Historical implementation-pass note. It is not the current parity status; later waves closed several “remaining” items below. Use `docs/parity-matrix.md` and `docs/verification.md` as the canonical current status.


Scope: `home.rs`, `settings.rs`, `settings/categories.rs`, `category_builder.rs`, `report.rs`, `work_report.rs`, `billing.rs`, `alerts.rs`, and `ai_summary.rs`.

Oracle: upstream `aw-webui` views, stores, and utilities in `/Users/devin/repos/activitywatch-upstream/aw-server/aw-webui`.

## Implemented in this pass

- Settings writes now use the existing synchronous client seam and remove optimistic overrides when the server write fails. Explicit high-risk editors keep visible errors: privacy filters, supporter, and layout.
- Privacy filters use the same structural validator as the Rust privacy engine: every rule needs `enabled`, `pattern`, `action`, and `field`; actions are `drop` or `redact`; redaction requires a nonempty replacement. Invalid input cannot be saved, valid dirty input shows the unsaved warning, successful saves canonicalize formatting, and failed saves roll back the local override while showing the server error.
- Supporter state combines the server `supporter` setting with the legacy local `aw-supporter` honor flag. Saving clears the legacy flag only after the server write succeeds, and failures are visible.
- Layout appearance is an explicit draft form with Save and Reset. Validation matches upstream: text size integer 80 to 150, content width 600 to 2400 or automatic width represented by zero. Failed writes roll back local overrides.
- Category editing validates regex syntax, rejects invalid regexes, and shows the upstream broad-pattern probe warning. Advanced unedited rule and data fields (`priority`, `select_keys`, `weight`, `score`, `private`, and other unknown fields) now round trip instead of being stripped by a save.
- Category settings has import and export through native file dialogs. Imports stage changes as unsaved, validate the export shape, preserve a deliberate empty list, and do not silently write partial data.
- Category Builder append and create flows validate names and regexes, require a target category for append, escape the selected word by default, allow editing the pattern, show broad-pattern warnings, and merge append patterns with `|` like upstream.
- Report supports existing-category and custom-regex modes, multi-category badges with removal, automatic descendant expansion for categories with regex rules, newest-first event ordering, AFK filtering, explicit start and end validation, CSV and JSON download interactions, and the upstream plus-one-week retry after empty or nonempty results.
- Report CSV follows upstream exactly for formula neutralization, including leading spaces, tabs, CR, and LF before `=`, `+`, `-`, or `@`, and formats category arrays with JavaScript-like comma joining rather than Rust debug syntax.
- Report result rendering now has the upstream visualization modes: event list, timeline, key-based summary, and raw JSON. The timeline is a compact single-lane approximation rather than the upstream multi-lane vis-timeline.
- Work Report uses multi-host selection, initializes to all supported hosts, skips or rejects unsupported AFK-less hosts, combines host streams with `union_no_overlap`, expands selected parent categories to descendants, honors `startOfDay` in day periods, and computes bridged work sessions with the upstream gap algorithm.
- The Work Report break control is a real keyboard-accessible slider (`role="slider"`, range value, arrow stepping, assistive absolute value updates) plus explicit minus and plus controls.
- Billing uses the same multi-host union model and adds editable per-category rate overrides. Empty override fields inherit the default hourly rate; export and totals use the effective per-row rate.
- Alerts validate stored goals item by item, preserve a stored empty list while showing sample goals only when nothing was stored, reject invalid new goals, roll back failed add/delete persistence, query the real server data for the current activity day, respect `startOfDay`, filter to hosts with both window and AFK buckets, and sum descendant categories into parent goals.
- AI Summary persists provider and model locally but never persists the API key, switches provider default models without overwriting custom models, invalidates generated data when inputs or privacy controls change, excludes private or uncategorized activity as requested, includes browser domains only when privacy filters are off, discloses `unknown` hostname browser-bucket fallback, uses contiguous-block focus statistics with correct even-length medians, and keeps copy/raw-data interactions visible.
- Keyboard and accessibility semantics were added to the custom host toggles, category badges, slider, switches, buttons, inputs, and alert deletion controls using roles, labels, focusability, Return activation, and slider range metadata.

## Validation performed

- `cargo check -p aw-app` passes for library and binary.
- `cargo test -p aw-app --lib` passes: 216 passed, 0 failed.
- Focused tests cover CSV formula whitespace and category formatting, work-session bridging and `startOfDay`, billing rates and overrides, alert cleaning and descendant totals, category regex validation and broadness, advanced category field round trips, privacy editor synchronization, layout ranges, and AI browser-domain parsing.
- `rustfmt` was run only on the owned files listed above.

## Remaining parity gaps

- Category sets are not implemented. Upstream now supports multiple named category sets, layering additional sets, switching, creating, deleting, and importing a named set either by replacement or on top. The Rune editor still writes the legacy flat `classes` setting only.
- The category inline editor exposes name, regex, ignore case, and color. It preserves but does not yet expose priority, match fields, or productivity score editing. Parent selection is represented by editing the full `➤` path rather than a separate parent dropdown.
- Unsaved-category navigation protection and browser `beforeunload` behavior are not wired into the current Rune router shell.
- Report timeline is functional but not visually equivalent to upstream `vis-timeline`: no multi-lane overlap layout, zooming, tooltips, or item selection. Summary uses a duration table rather than upstream's graphical summary component.
- Date controls remain validated text fields. Rune kit has calendar wheel primitives, but the app currently has no shared desktop calendar popover seam matching upstream HTML date inputs.
- Home supporter nudge implements setup and install-age signals plus snooze/server/legacy suppression. The upstream regular-use signal, which requires active visible-time accumulation over multiple days, is not implemented because this shell has no page-local recurring visible timer lifecycle wired into `Home`.
- AI Summary is synchronous and blocks the UI while querying and calling the provider. It does not yet implement upstream's race-proof invocation snapshots across asynchronous edits, exact local-midnight splitting for multi-day events, provider cancellation, or automatic reset of the copied indicator after two seconds.
- Browser domain handling is approximate compared with the upstream canonical query: it groups raw browser events client-side instead of using the server's exact merge-by-domain transform.
- Most simple settings switches now roll back failed writes but do not surface a per-row visible error. Only privacy, supporter, layout, notify, and category saving have explicit visible status text.

## Rune framework blocker assessment

No verified hard Rune framework blocker was found in this owned scope. Native file open and save dialogs, secure text input, keyboard activation, focus metadata, popup menus, slider roles and range updates, clipboard copy, and URL opening all have existing seams and were used. The remaining gaps above are application integration work or missing shared app-shell behavior, not proven missing Rune capabilities.
