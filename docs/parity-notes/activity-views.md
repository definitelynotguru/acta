# Activity custom views parity notes

> Historical implementation-pass note. It is not the current parity status; later waves closed several “remaining” items below. Use `docs/parity-matrix.md` and `docs/verification.md` as the canonical current status.


Implemented in `crates/aw-app/src/pages/activity.rs` and `crates/aw-app/src/pages/activity/`:

- Server-persisted `views` setting with the upstream shapes `{id, name, elements}` and `{type, size?, props?}`. Missing `views` means desktop defaults; an explicitly saved empty array stays empty.
- Desktop default views exactly match upstream order and element composition: summary, window, browser, editor.
- Stable-ID view routing. `default`/missing route parameters resolve to the first view; explicit stale IDs render upstream's missing-view warning and `Go to the default view` rather than silently falling back.
- View editing: add/remove visualizations, compact upstream-like type menu, arrow-key ordering controls, remove-view confirmation, draft save/cancel/restore-defaults, custom view renaming, empty-draft Save/Cancel/Restore edge case, overlapping-save guard, and rollback for failed new-view creation.
- Custom visualization creation flow: type selection defers mutation until modal confirmation, watcher defaults to `aw-watcher-`, both watcher/title are required, and `{visname,title}` are stored in element props.
- Non-edit rendering hides visualizations whose watcher prerequisites are unavailable, matching `hideUnsupportedVisualizations`; edit mode keeps them visible as unsupported placeholders.
- `TopBucketData` supports bucket/type and field selectors, discovers data keys from up to the first 100 events, supports nested custom paths, groups values by canonical JSON-like identity, annotates duplicate non-string labels, and displays event counts.
- Focused logic tests cover defaults, missing-vs-empty settings serialization, stale IDs, validation, ordering bounds, canonical bucket identity, and dashboard-token stripping from custom visualization URLs.

## Known deviations and blockers

- Custom visualizations now embed in place on macOS through Rune `NativeView` + `WKWebView`, on Windows through `wry`/WebView2, and on Linux X11 through `wry`/WebKitGTK at upstream's default 300×150 iframe size. Windows and Linux X11 are compile/startup validated but not fully interaction-validated. Rune upstream v1 cannot host GTK surfaces in its Wayland native views because GTK owns a separate `wl_display`, so Wayland and unsupported platforms retain the external-browser fallback.
- Element ordering uses arrow buttons rather than drag-and-drop. This is a practical fallback, not a verified Rune impossibility: Rune exposes pointer/drag primitives. Implementing upstream-like list drag behavior would need a careful interaction design pass.
- `sunburst_clock` and `vis_timeline` now implement upstream event flooding, ordering, geometry, category/color precedence, labels, wall-clock ticks, and timezone edge behavior. Remaining differences are renderer/text-measurement and pointer fidelity rather than known data mismatches.
- Settings writes now use background loaders with stale-answer protection, save-error surfacing, and rollback for failed new-view creation. The remaining caveat is upstream's lack of a revision/ETag for detecting true concurrent external writes.
- Cancel reloads server settings, Save snapshots local state, and a short post-save bridge avoids the shared 10-second core cache resurrecting stale server settings.
- `TopBucketData` raw-event fetches are unlimited like upstream's `limit: -1`; very large periods can still differ interactively because rendering and event processing are not virtualized to the same degree as the browser UI.
