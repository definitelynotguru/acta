# Rune framework findings index

Rune revision under test: `76271df103869e47017b6a0a32879c745e18b0ff`.

This directory separates **verified framework limitations** from port implementation gaps. Each issue-ready item has a minimal standalone reproduction under `repros/`; the notes below identify the exact API surface and evidence gathered during the port.

## Candidates verified against the Rune API/source

### 1. No proportional/percent positioning for out-of-flow children

Evidence: `crates/rune/src/el/layout/place.rs` exposes `.absolute(left, top)` and `.pin(...)` in raw logical pixels. `w_frac`/`h_frac` size children proportionally, but no equivalent exists for x/y position. Searches for proportional absolute-placement APIs found no layout-level counterpart.

Port impact: time-ruler "now" markers and similarly proportional overlays must estimate pixel positions or use fragile spacer structures, so they drift when resized.

Detailed note: `activity.md`. Issue-ready draft: `issue-ready/proportional-positioning.md`.

Suggested upstream issue type: feature request for percent/fractional inset placement, for example `.absolute_frac(x, y)` or percent values in `.pin(...)`.

### 2. No public embedded webview/HTML surface

Evidence: the pinned Rune revision exposes no app-facing `WebView`, iframe, or embedded HTML element in the native element tree. The only iframe code is an internal hidden print frame in the web platform implementation.

Port impact: upstream ActivityWatch `custom_vis` visualizations are server-hosted HTML pages embedded in Activity views. Acta can open them externally, but cannot render them in place, so that upstream feature is not fully portable without a Rune surface.

Detailed note: `activity.md`. Issue-ready draft: `issue-ready/embedded-webview-surface.md`.

Suggested upstream issue type: feature request for a native embeddable web/HTML surface with explicit navigation and remote-content policy controls.


### 3. No app-local root text scale independent of page zoom

Evidence: `Cx::zoom` is documented and implemented as browser-like page zoom, scaling fixed point dimensions and dividing the layout viewport; `El::scale` does not affect layout; and text/tree internals needed for an external font rewrite are crate-private.

Port impact: upstream ActivityWatch's `textSize` setting is root HTML font scaling. Acta can only approximate it as page zoom, so fixed-pixel dimensions and container breakpoints diverge from the web UI.

Issue-ready draft: `issue-ready/root-text-scale.md`. Compile-fail reproduction: `repros/root-text-scale`.

Suggested upstream issue type: feature request for an app-local root text scale/rem-like typography unit independent of page zoom, or public tree/font-style traversal sufficient for applications to implement one.

### 4. `Latest` cannot expose landed-but-untaken answers to headless settle logic

Evidence: `Latest::is_pending()` becomes false for every `Request::Settled(_)`, including a settled answer that has not been consumed with `take()`. No public API exposes the untaken-answer state, so `App::settle_ready` predicates can capture stale loading UI when a worker finishes before the first captured frame.

Port impact: asynchronous scenes need duplicate request/answer bookkeeping outside every `Latest` to make `--settle` deterministic. Acta hit this in CategoryBuilder before adding route-level state tracking.

Issue-ready draft: `issue-ready/latest-settle-visibility.md`. Compile-fail reproduction: `repros/latest-settle-visibility`.

Suggested upstream issue type: feature request or API defect fix exposing untaken-answer state, or settle integration that accounts for it.

### 5. No public shaped text-on-a-path layout

Evidence: Rune can rotate an entire text element but exposes no SVG `textPath` equivalent and no public shaped-glyph/advancement API sufficient for applications to implement curved text exactly.

Port impact: upstream Timespiral date labels follow quarter-circle spiral paths. Acta uses midpoint-tangent rigid rotated labels, so long or localized labels are not geometrically identical.

Issue-ready draft: `issue-ready/text-along-path.md`. Compile-fail reproduction: `repros/text-along-path`.

Suggested upstream issue type: feature request for SVG-like text-on-path layout or public shaped glyph placement data.

## Verified non-issues

These were initially suspected but are available in the pinned Rune revision:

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

- the port's remaining Bootstrap typography/spacing mismatches;
- missing application-level asset/logo pipeline;
- incomplete ActivityWatch behavior or interactions;
- upstream `aw-server` test/dependency drift;
- font-size differences caused by the port initially using Rune's 13 px defaults rather than Bootstrap's 16 px styles.

