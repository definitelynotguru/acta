> Status: filed upstream as [anomalyco/rune#6478](https://github.com/anomalyco/rune/issues/6478). This is the historical pinned-revision draft.

# Issue: no public shaped text-on-a-path layout

## Summary

Rune can rotate a whole text element, but it does not expose a public API that lays out shaped text along an SVG-like path or circular arc, with per-glyph positions and tangents. There is also no public shaped-glyph/advancement API sufficient for an application to implement exact curved text itself.

## Evidence

Rune revision: `76271df103869e47017b6a0a32879c745e18b0ff`

- Public element transforms include `rotate`/`live_rotation` for an entire element.
- No public `textPath`, `text_on_path`, curved text layout, glyph-run positioning, or per-glyph advance/placement API exists in `crates/rune` or the public re-export surface of `rune-text`.
- `rune-text` exposes whole-string measurement (`advance`), but curved text requires shaped glyph clusters, advances, baseline offsets, font fallbacks, and rotation per glyph.

Compile-fail reproduction: `docs/rune-issues/repros/text-along-path` in the Acta repository. It uses a desired `rune::text_on_path(...).arc(...)` shape and fails because no such API exists.

## Expected

A text layout primitive conceptually like SVG `textPath`, for example:

```rust
text_on_path("2026-12-10")
    .arc(center, radius, start_angle, end_angle)
    .anchor(TextAnchor::Middle)
```

or a lower-level public shaped-glyph API that reports cluster glyphs, advances, offsets, and font fallback runs so applications can place those glyphs along their own curves.

## Actual

Applications can rotate the complete string as one rigid element, but cannot curve individual glyphs along the path. Reimplementing this accurately outside Rune requires private font shaping and fallback internals.

## Impact in ActivityWatch-Rune

Upstream ActivityWatch's Timespiral uses SVG `textPath` for date labels. Each label follows a quarter-circle spiral segment whose radius grows over time. Acta currently approximates the label as a rigid rotated string at the estimated midpoint tangent (`crates/aw-app/src/pages/timespiral.rs`). This is close at short label lengths but is not geometrically identical to upstream, especially for long localized dates or narrow spiral radii.

## Workaround used

Estimate the text width, choose the midpoint of the arc it would occupy, and rotate the entire label to that point's tangent. This avoids the earlier fixed-offset approximation but remains a visual approximation rather than SVG `textPath` behavior.
