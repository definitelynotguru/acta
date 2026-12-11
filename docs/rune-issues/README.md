# Rune framework findings index

Acta pins Rune revision `8e7af7183f35fafc91df4af7c4a17bdf7c68ce26`. Before filing upstream issues, each finding was checked against Rune `dev` at `e4a1b8386a5bda1302828b79844c6eaeba7a280b` because Rune is moving quickly.

This directory separates verified framework limitations from Acta implementation gaps. Reproductions under `repros/` target the original pinned revision `76271df103869e47017b6a0a32879c745e18b0ff` and are historical evidence for the original findings.

## Filed upstream issues

### 1. No proportional or percent positioning for out-of-flow children

Filed as [anomalyco/rune#6476](https://github.com/anomalyco/rune/issues/6476).

Evidence: `El::absolute(left, top)` and `El::pin(...)` accept fixed logical-point insets. `w_frac` and `h_frac` size children proportionally, but no public equivalent exists for x/y position. `El::style` is crate-private, so applications cannot use Taffy's percentage inset representation directly.

Port impact: time-ruler "now" markers and similar proportional overlays must estimate pixel positions or use fragile spacer structures, so they drift when resized.

Detailed note: `activity.md`. Historical issue-ready draft: `issue-ready/proportional-positioning.md`.

### 2. `Latest` cannot expose landed-but-untaken answers to headless settle logic

Filed as [anomalyco/rune#6477](https://github.com/anomalyco/rune/issues/6477).

Evidence: `Latest::is_pending()` becomes false for every `Request::Settled(_)`, including a settled answer that has not been consumed with `take()`. No public API exposes the untaken-answer state. Current headless settle logic handles readiness that flips during a drain or frame, but not an answer that was already settled before the first readiness check.

Port impact: asynchronous scenes need duplicate request/answer bookkeeping outside every `Latest` to make `--settle` deterministic. Acta hit this in CategoryBuilder before adding route-level state tracking.

Historical issue-ready draft: `issue-ready/latest-settle-visibility.md`. Compile-fail reproduction: `repros/latest-settle-visibility`.

### 3. No public shaped text-on-a-path layout primitive

Filed as [anomalyco/rune#6478](https://github.com/anomalyco/rune/issues/6478).

Evidence: Rune can rotate an entire text element but exposes no SVG `textPath` equivalent and no integrated public per-glyph placement API for curved text. `rune_text` re-exports `parley`, but using `parley` directly requires the application to recreate font selection, fallback, shaping integration, and rendering behavior that Rune already owns.

Port impact: upstream Timespiral date labels follow quarter-circle spiral paths. Acta uses midpoint-tangent rigid rotated labels, so long or localized labels are not geometrically identical.

Historical issue-ready draft: `issue-ready/text-along-path.md`. Compile-fail reproduction: `repros/text-along-path`.

### 4. Linux `NativeView` hosting is unbacked

Filed as [anomalyco/rune#6479](https://github.com/anomalyco/rune/issues/6479).

Evidence: current Rune `dev` has `El::native_view` for macOS, iOS, Windows, and the web, but Linux still uses an unbacked stub. `NativeView::is_supported()` excludes Linux, and `window_handle()` returns `HandleError::Unavailable` there.

Port impact: upstream ActivityWatch `custom_vis` visualizations are server-hosted HTML pages embedded in Activity views. Current Rune makes in-place hosting possible on some platforms, but Linux cannot host the visualization inline. This issue is narrower than the original broad embedded-webview finding.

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
