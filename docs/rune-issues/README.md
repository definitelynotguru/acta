# Rune framework findings index

Acta now pins Rune revision `7f249a58d598119ec15a6df28c124e6b2a9f012f`, which includes upstream fixes for the first four filed issues. Before filing upstream issues, each finding had been checked against current Rune `dev` because Rune was moving quickly.

This directory separates verified framework limitations from Acta implementation gaps. Reproductions under `repros/` target the original pinned revision `76271df103869e47017b6a0a32879c745e18b0ff` and are historical evidence for the original findings.

## Filed upstream issues

### 1. No proportional or percent positioning for out-of-flow children

Filed as [anomalyco/rune#6476](https://github.com/anomalyco/rune/issues/6476).

Evidence: `El::absolute(left, top)` and `El::pin(...)` accept fixed logical-point insets. `w_frac` and `h_frac` size children proportionally, but no public equivalent exists for x/y position. `El::style` is crate-private, so applications cannot use Taffy's percentage inset representation directly.

Status: fixed upstream and adopted in Acta. Activity period-ruler hit targets and the today marker now use fractional absolute insets rather than fixed-width pixel estimates.

Detailed note: `activity.md`. Historical issue-ready draft: `issue-ready/proportional-positioning.md`.

### 2. `Latest` cannot expose landed-but-untaken answers to headless settle logic

Filed as [anomalyco/rune#6477](https://github.com/anomalyco/rune/issues/6477).

Evidence: `Latest::is_pending()` becomes false for every `Request::Settled(_)`, including a settled answer that has not been consumed with `take()`. No public API exposes the untaken-answer state. Current headless settle logic handles readiness that flips during a drain or frame, but not an answer that was already settled before the first readiness check.

Status: fixed upstream and adopted in Acta. Acta uses `Latest::is_busy` for loading UI and `settle_ready`, covering both in-flight requests and landed-but-untaken answers.

Historical issue-ready draft: `issue-ready/latest-settle-visibility.md`. Compile-fail reproduction: `repros/latest-settle-visibility`.

### 3. No public shaped text-on-a-path layout primitive

Filed as [anomalyco/rune#6478](https://github.com/anomalyco/rune/issues/6478).

Evidence: Rune can rotate an entire text element but exposes no SVG `textPath` equivalent and no integrated public per-glyph placement API for curved text. `rune_text` re-exports `parley`, but using `parley` directly requires the application to recreate font selection, fallback, shaping integration, and rendering behavior that Rune already owns.

Status: fixed upstream and adopted in Acta. Timespiral date labels now render on the same upstream SVG arc through `TextPath`; the former midpoint-tangent approximation is removed.

Historical issue-ready draft: `issue-ready/text-along-path.md`. Compile-fail reproduction: `repros/text-along-path`.

### 4. Linux `NativeView` hosting is unbacked

Filed as [anomalyco/rune#6479](https://github.com/anomalyco/rune/issues/6479).

Evidence: current Rune `dev` has `El::native_view` for macOS, iOS, Windows, and the web, but Linux still uses an unbacked stub. `NativeView::is_supported()` excludes Linux, and `window_handle()` returns `HandleError::Unavailable` there.

Status: fixed upstream and adopted in Acta for X11. Linux `NativeView` now backs the slot and Acta attaches WebKitGTK through wry on X11. Rune upstream still explicitly documents that GTK/WebKitGTK cannot attach to Rune-owned Wayland subsurfaces in v1 because GTK opens its own `wl_display`; Acta keeps the external-link fallback there.

### 5. Windows toast objects can outlive the scoped WinRT apartment

Filed as [anomalyco/rune#6599](https://github.com/anomalyco/rune/issues/6599).

Evidence: Windows runtime validation observed an intermittent `0xc0000005` crash inside rune-notify's `XmlDocument` activation path. Source inspection at current `dev` showed that `post()` scopes `RoInitialize`/`RoUninitialize` to the call while successful `ToastNotification` objects and `Activated` handlers remain in the long-lived `POSTED` tracker. On a worker thread that was not already initialized, the apartment can therefore close and later recreate underneath retained toast objects.

Status: open upstream. Acta has a local candidate workaround in `e3fdf52`: worker threads that can post retain one process-lifetime WinRT reference before calling rune-notify, while the UI thread is deliberately excluded because retaining an MTA reference there before WebView2 setup prevented embedded WebView2 creation in Windows validation. Windows runtime validation is stress-testing that candidate; it is not yet counted as a proven upstream fix.

## Superseded original findings

These findings were true at Acta's original pinned revision but should not be filed in their original form because current Rune `dev` added relevant APIs:

- **Embedded webview/HTML surface.** Current Rune has the general `El::native_view` host. Applications can attach platform webviews on supported targets and iframes on the web. The remaining Linux gap is filed as #6479. Historical draft: `issue-ready/embedded-webview-surface.md`.
- **App-local text scale.** Current Rune has `Cx::system_text_scale()` and `Kit::with_text_scale(...)`. Acta now pins a revision that includes them but still needs implementation work to use them; the original broad framework gap no longer applies to current `dev`. Historical draft: `issue-ready/root-text-scale.md`.

## Verified non-issues

These were initially suspected but are available in both the original and current pinned Rune revisions:

- modal/dialog support: `El::modal`, escape handling, overlays and portals;
- native open/save file dialogs: `Tx::open_file`, `Tx::open_files`, `Tx::save_file`;
- file drag/drop: `El::on_drop_files` and extension filtering;
- external links: `Tx::open_url`;
- bordered sides and dividers: `.border_sides` and related layout primitives;
- multiline text editing through the documented `TextEdit::new`/`replace_text` APIs;
- tray menus: actions, checkboxes, separators, submenus, dynamic `set_menu`;
- color emoji fallback: a minimal exact-glyph reproduction (`🖥 📱 🗑 ⬇`) rendered legible system emoji/symbol glyphs in the one-frame headless PNG on this macOS VM, not tofu. The earlier black-box observation is not reproducible as a framework limitation here;
- headless `--snap`/`El::on_mount` ordering: a minimal text and `TextEdit` reproduction rendered `MOUNTED` in the one-frame PNG, so the Settings empty-input observation was app async-state synchronization, not a Rune capture bug;
- interactive inline text: `Link` byte ranges plus `El::link`, `El::on_link`, hover/secondary handlers, and `El::inline`/`InlineBox` are available. The earlier per-word wrapping approach in `home.rs` was a port implementation workaround, not evidence of a missing Rune primitive.

## Not Rune framework issues

Do not file these upstream as Rune defects:

- Acta's remaining Bootstrap typography/spacing mismatches;
- missing application-level asset/logo pipeline;
- incomplete ActivityWatch behavior or interactions;
- upstream `aw-server` test/dependency drift;
- font-size differences caused by Acta initially using Rune's 13 px defaults rather than Bootstrap's 16 px styles;
- APIs missing only at Acta's pinned revision when current Rune `dev` already provides them.
