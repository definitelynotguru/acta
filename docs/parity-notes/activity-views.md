# Activity custom views parity notes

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

- Rune has no public embedded HTML iframe/webview surface. The only iframe references found in Rune are internal hidden print frames in `crates/rune/src/platform/web/platform.js`; no public `WebView`/embedded HTML component exists in `rune`, `rune-core`, or `rune-kit-core`. Therefore `custom_vis` cannot render the upstream iframe in-place. It shows the exact generated `/pages/{visname}/?hostname=...&start=...&end=...&title=...` endpoint and offers `Open custom visualization in browser` through `Tx::open_url`.
- Element ordering uses arrow buttons rather than drag-and-drop. This is a practical fallback, not a verified Rune impossibility: Rune exposes pointer/drag primitives. Implementing upstream-like list drag behavior would need a careful interaction design pass.
- `sunburst_clock` and `vis_timeline` are still simplified native approximations rather than faithful ports of upstream's D3 visualizations.
- Settings writes are synchronous direct `aw-client` calls inside UI callbacks. This was deliberate because the existing shared settings seam (`settings/categories.rs::save_setting`) is fire-and-forget and cannot return save errors, while upstream view semantics require surfacing failures and rolling back failed new-view creation. It can briefly block UI on network latency and should move to a proper shared async settings seam when one exists.
- Settings have no revision/ETag, so true concurrent external-write detection is impossible. The implementation mirrors upstream semantics as closely as possible: Cancel reloads server settings, Save snapshots local state, and a short post-save bridge avoids the shared 10-second core cache resurrecting stale server settings.
- `TopBucketData` uses the shared core event cache, whose per-bucket fetch cap is 5000, rather than upstream's `limit: -1` query. Raising that cap is a shared `api.rs` concern outside this agent's ownership.
