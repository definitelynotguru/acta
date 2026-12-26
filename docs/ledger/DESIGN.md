# Acta design system · Ledger

**Proposed for approval.** A time ledger you can inspect. Give duration, period, host and source a stable place. Favor alignment over boxes. A gap is evidence about coverage, never evidence that a person was idle. This is the proposed repository guide, not a change to the checkout.

## Choose the structure, not just a palette

Open `acta-studies.html`. Switch Ledger/Signal, then Activity, Timeline and Trends. Toggle dark. Step through events and inspect a missing interval. Change the Trends grouping, select a category and return to Activity. Reset restores the synthetic study. Edits are local. The black study bar, sample data, unimplemented destinations and study notices do not ship.

**Ledger, recommended.** A warm reading surface with a fixed index, serif time figures, petrol selection and a right-side inspector. Read the day vertically, compare aligned durations, then inspect one interval without covering the table. Vertical time bars match the left-to-right calendar. Thin dividers carry grouping. In dark mode paper becomes green-black and the selection becomes light petrol. It scales to the full route inventory without hiding everything behind a menu. Cost: the index consumes width and serif figures need native metric checks. Collapse the index before shrinking analytical text.

**Signal, alternative.** Instrument Sans, graphite or cool white, periwinkle selection, a compact workspace tab bar, synchronized time lanes and a bottom editor. Trends uses horizontal stacked rows. It gives an interval more width and makes concurrent activity easier to compare. But the bottom strip consumes scarce vertical space, and three workspaces do not explain where Billing, Reports or Buckets live. Adopting it means solving cross-workspace navigation and synchronized scrolling first. Preserve its aligned lanes as a Timeline technique, not a second shell or optional theme.

Both use a static stipple for unrecorded spans. The study models 7 h 49 min active plus 1 h 41 min idle and 30 min unrecorded in a ten-hour window. Only the first two contribute to recorded time. This is **not** the native baseline fixture. Do not present it as matched before/after evidence. Do not infer coverage unless source intervals and expected boundaries establish it. If unknown, say so and omit the computed percentage.

## One theme, one set of controls

Resolve stored Light, Dark or System into one palette at the window root. Map existing preferences without rewriting values. System follows OS changes. Explicit choices override the OS except applicable accessibility overrides. Validate live changes on every host and refresh open popups and chart caches in the same commit. Derive Kit and the existing `AwTheme` adapters from that resolved value. Do not maintain a parallel color table. If the pin cannot observe a preference, document the gap and retain a manual safe fallback.

| Semantic role | Light | Dark |
|---|---|---|
| Window / content | `#F2EDE1` / `#F8F4EA` | `#111413` / `#161B18` |
| Recess / pressed | `#EDE7DA` / `#E2DAC9` | `#1C221F` / `#252D29` |
| Text / secondary / quiet | `#1B1A16` / `#4F4A3F` / `#6C6557` | `#EDE6D7` / `#B5AD9C` / `#938B7A` |
| Selection and focus / on selection | `#0D5660` / `#F8F4EA` | `#7CC2C8` / `#0E1E1F` |
| Stipple | `#5F594C` | `#AFA794` |
| Success / error | `#1D5E43` / `#8C3B28` | `#8AD0B4` / `#E5A08C` |
| Chart sequence | `#2E7556` `#6F685A` `#2A6A94` `#5C7018` `#A74E38` | `#5FBF8E` `#9A9484` `#6FAEDB` `#A7C25A` `#D98670` |

Use ink at 16% light or 14% dark for decorative rules only. Control outlines use a tested 3:1 edge. Text must reach 4.5:1, large text 3:1, meaningful marks and focus 3:1 against adjacent colors. Test final composites. Promote quiet text to secondary if it fails. Keep category IDs and user colors stable across pages. Fall back to a stable assigned slot, never current rank. Supplement color with text, geometry and direct labels. If custom ink fails, use a contrasting outline and put the name outside. Do not recolor stored data. Warning uses readable body text and a labeled triangle; success and failure always include words.

**Type.** Use Newsreader Medium at 28/34 for page titles and 24/30 for prominent durations. Use IBM Plex Sans 600 at 16/22 for sections, 500 at 14/20 for controls, 400 at 14/20 for rows, 12/16 for ticks and secondary metadata. Use tabular digits where verified, otherwise right-align in measured columns with a native tabular face. Reserve monospace for query text, IDs and raw payloads. Prefer licensed original font files plus OFL notices, not the study subsets. Check shaping, fallback, cold startup and package size. Use system UI and serif substitutes if embedding fails. Fall back per script to the system cascade (SF, Segoe UI, distro sans, Noto where installed, system emoji). Never assume Latin metrics or truncate within a grapheme. Follow text scale and expand rows before clipping.

**Geometry in logical pixels.** Space scale 2, 4, 8, 12, 16, 24, 32. Row 32 minimum, toolbar 40, targets at least 24×24, comfortable controls 32. One-pixel separators snapped at device scale, radii 2 for controls and 4 for overlays. No shadow on content. Floating menus may use a single restrained shadow plus a border, never shadow alone. Use a coherent 16/20 px line icon set, consistent 1.5 px strokes and explicit names. Keep platform window chrome and menus. Never draw fake OS controls.

**Layout.** Start at 200 px for the index and 300 for the inspector. Preserve at least 600 for the central plot when available. Below the measured fit, move inspection below the active row, then collapse the index into a labeled drawer. At 900×650 wrap secondary actions before clipping comparison text. Drop every other tick until measured bounds clear by 8 px. At narrow widths use a single scrolling column and a table alternative. On ultrawide windows grow the time plot, cap prose near 75 characters and avoid stretching rows across the whole screen. Preserve selection, focus, scroll anchor and in-progress edits across reflow.

## Component ownership

- **Improve in place.** Keep shell routing, page state, Kit selects/date inputs, existing field models, editor, native menus, tray and custom visualization boundary. Test themed controls before replacing any. Keep view customization and explicit actions discoverable.
- **Share presentation.** Extract the second proven use of a toolbar, date range, icon action, field row, notice, dialog frame, sortable table, legend or axis. A shared event editor renders the caller's existing draft and actions; it must not own persistence. Keep domain-specific validation, totals and callbacks in their page. Use one popup owner and return focus to the invoker.
- **Replace composition.** Remove the centered website header, repeated link footer and local button/glyph variants as callers migrate. Replace per-event layout with a culled native drawing layer only if the dense trace proves the need and accessible row navigation remains equivalent. Do not swap chart engines or rewrite existing query loaders.

## Interaction contract

Hover adds a subtle recess without moving geometry. Press deepens it. Selection adds a marker and programmatic selected state. Focus is a 2 px contrast ring with 2 px separation, never clipped or hidden by sticky chrome. Disabled actions cannot fire and explain the missing prerequisite. Preserve OS tab order, Enter/Space activation, arrows within composites, Escape dismissing only the top layer, and Cmd on macOS versus Ctrl elsewhere for existing platform shortcuts. Trap focus only in modal dialogs. Tooltips must work on focus and be dismissible. Destructive actions name the item and retain existing confirmation semantics. Save success is a quiet status, not a new modal.

Reserve layout for loading without shimmer. A genuine empty state offers the next applicable action. A missing source explains recovery. A refresh failure keeps the previous range labeled and offers retry. Attach invalid-input text to its field. Announce state changes once, never each second of a stopwatch. Charts need an accessible name, units, selected value, keyboard traversal and a textual equivalent. Check native roles and focus with actual assistive technology.

**Motion.** Verify Rune's implicit transitions first. Set page content to instant changes and opt in locally. Routes, day stepping, keyboard commands, selection, graph refresh, chart values and theme changes take 0 ms. Modal enter/exit 220/160 ms from 0.97 scale, drawer 240/180 ms, disclosure 160/120 ms, anchored picker 140/100 ms from its anchor. Optional pointer acknowledgement 100/160 ms only for infrequent actions. Ease out `(0.23,1,0.32,1)` without bounce. Retarget from current progress on reversal. Commit logical state and input immediately. Cancel on teardown, focus loss or hide. Reduced motion removes interpolation and graph movement. Test open-close-open, rapid date changes, resize during drag, stale replies and Escape during dismissal.

**Texture.** Use an independent 4×4 Bayer rank tile, six of sixteen cells inked for the study’s gap key. This encodes a binary status, not a magnitude. Compare rank to integer ink count, not unrounded continuous coverage. Cache one alpha mask per scale and density, tint with semantic ink and tile at integer device-pixel steps through Rune Pixels with nearest sampling. Clip to known missing spans only. Do not run one widget per dot. At too little width draw a boundary and label the gap in the inspector. High contrast or effects off uses an outlined gap and the same words. No WebGL, shaders, animation, body texture or heatmap decoration. A packaged tile is a fallback if native tiling fails; it needs scale variants. Direct web integration adds runtime and accessibility costs, a full Rust port adds maintenance with no analytical gain. If copying dithercn code or assets, retain MIT copyright and license notices. Prefer the independent ordered pattern. See `native-patterns.md` for source comparison and limits.

## Contributor check

For each change show a populated, empty and error example; verify dark, keyboard, translated and reduced-motion states; compare actual totals and image diffs separately. Any new token must express a role not already covered. No second component catalog, no new backend contract and no blind baseline update.
