# Rune framework findings from the Raw Data (buckets) port

Scope: `views/Buckets.vue`, `views/Bucket.vue`, `visualizations/EventList.vue`,
`components/EventEditor.vue` ported to `crates/aw-app/src/pages/buckets.rs` and
`crates/aw-app/src/pages/bucket_detail.rs` against Rune revision
`76271df103869e47017b6a0a32879c745e18b0ff`.

## Verified non-issues (APIs exist and were used)

These were suspected limitations before checking the Rune API surface; they are
**not** Rune issues:

- **File picker**: `Tx::open_file` / `Tx::open_files` / `Tx::save_file` exist
  (`crates/rune/src/file_dialog/tx.rs`) with native dialogs on macOS/Windows/Linux
  and scripted answers in headless runs. Used for bucket import and JSON/CSV export.
- **Drag and drop of files**: `El::on_drop_files` plus `El::accepts_extensions`
  exist (`crates/rune/src/el/drop.rs`) on macOS, Windows, Wayland and X11. Wired to
  the import dropzone, matching the upstream `b-form-file` drop behavior.
- **Modal dialogs**: `El::modal` / `El::on_escape` plus same-window inline portals
  (`El::overlay_target`, `El::portal`) exist, so upstream `b-modal` behavior is
  implementable. The port currently uses simpler `pin()`-positioned overlays.
- **Opening external links**: `Tx::open_url` exists (the watchers docs link).

## Earlier emoji concern: withdrawn after reproduction

The initial port substituted geometric glyphs because color emoji were believed
to render as black boxes. A minimal exact-glyph reproduction against the pinned
revision (`🖥 📱 🗑 ⬇`) rendered legible system glyphs in a one-frame headless
PNG on this macOS VM. Treat the earlier tofu observation as unreproduced
environmental noise, not a Rune issue.

## Implementation gaps (not Rune issues)

Tracked here only for clarity; these are port simplifications, not framework bugs:

- Event count and the most-recent-events fallback are fetched in the navigation
  press handler (blocking), because page modules cannot register `Latest` wakers
  or `poll` hooks without central `lib.rs` changes. Async per-page data loading
  therefore only refreshes on user action or the 10s core refresh.
- The `input-timeinterval` date-range picker is rendered read-only; events always
  come from the core day's fetch. No Rune limitation prevents a full port.
