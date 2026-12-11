# Rune framework issues found while porting the Activity page

Verified against Rune rev `76271df103869e47017b6a0a32879c745e18b0ff`
(`crates/rune/src/el.rs`, `crates/rune/src/el/**`). Only confirmed API gaps
are listed here; unimplemented port features are tracked as implementation
gaps, not Rune issues.

## 1. No proportional (fraction/percent) positioning of children

`El::absolute(x, y)` takes raw pixel coordinates only. There is no API to
position a child at a fraction of its parent's width (searched for
`fract`, `percent`, `proportional`, `rel_x`/`rel_y` across
`crates/rune/src/el*` — only unrelated hits such as
`max_zone_fraction`).

Impact: the "Today" ruler on the Activity page (`aw-periodusage` upstream)
positions its now-marker at `time_of_day / 24h` of the track width. Because
the track is `w_full()` and the marker can only be placed in absolute
pixels, the x position must be estimated from a hard-coded pixel width
(`crates/aw-app/src/pages/activity.rs`, `marker_x`). It drifts out of
proportion whenever the window is resized. A `x_fraction(f32)` /
percent-based placement, or weighted spacers usable as a positioning
hack, would fix this.

## Notes (checked, NOT issues)

- Modals exist: `El::modal(click_outside, dismiss)` in
  `crates/rune/src/el/focus/modal.rs`. The simplified "New view" inline
  panel is an implementation gap (text inputs are not wired anywhere in
  the app yet), not a Rune limitation.
- `Shape` has no circle primitive, but `stroke_path`/`fill_path` with a
  manually tessellated circle path works fine for the sunburst ring.
