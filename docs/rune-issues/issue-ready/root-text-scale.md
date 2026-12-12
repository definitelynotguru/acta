> Status: superseded in current Rune `dev` by `Cx::system_text_scale()` and `Kit::with_text_scale(...)`. This is the historical pinned-revision draft.

# Issue: no app-local root text scale independent of page zoom

## Summary

Rune exposes browser-like page zoom through `Cx::zoom`, but no public API for scaling only text/root-font metrics inside an application. ActivityWatch's web UI implements its `textSize` setting as `document.documentElement.style.fontSize = '<percent>%'`, which scales rem/em-based layout while leaving explicit pixel dimensions and the CSS viewport unchanged. Neither `Cx::zoom` nor element scaling has those semantics.

## Evidence

Rune revision: `76271df103869e47017b6a0a32879c745e18b0ff`

- `crates/rune/src/runtime/zoom.rs` explicitly describes `Cx::zoom` as browser-like page zoom: the layout viewport is divided by zoom, the effective scale is `window_scale * zoom`, and every border, icon, glyph and pixel snap scales. Fixed point dimensions therefore scale visually and media/viewport breakpoints change, unlike CSS root font size.
- `El::scale` scales painting and hit-testing while explicitly retaining unscaled layout, so it cannot implement root-font-driven layout.
- `screen_text`/`ScaleMode::ScreenUnits` only opt text or strokes out of element scaling; they do not provide a root font unit or an app-local text multiplier.
- `highlight_texts` shows that Rune can recursively inspect text inside the crate, but `El.children` and the text internals are crate-private, so applications cannot externally rewrite a completed tree's font sizes either.

Compile-fail reproduction: `docs/rune-issues/repros/root-text-scale`. It uses a desired `cx.text_scale(1.25)` API and fails because no such API exists.

## Expected

A public app-local text scale/root-font primitive, for example:

```rust
cx.text_scale(1.25);
```

with semantics that scale glyph sizes and text-derived/rem-like metrics without scaling explicit point widths, fixed borders, icons, or changing viewport breakpoints. A lower-level alternative would be public tree/font-style traversal sufficient for applications to apply the same transform themselves.

## Actual

The only close public API is page zoom. It scales the whole UI and changes the effective layout viewport. Applications that need CSS-like root font scaling must thread a manual scale through every text style and every rem-derived layout dimension, while fixed pixel dimensions must be carefully excluded. In a port of a Bootstrap UI, that distinction is not recoverable automatically because both kinds of upstream lengths arrive as numbers.

## Impact in ActivityWatch-Rune

Upstream ActivityWatch's `textSize` setting accepts whole percentages 80–150 and applies them as the root HTML font size. Acta currently applies the setting through its Bootstrap-derived type ramp plus Rune Kit text/control scaling (`crates/aw-app/src/lib.rs` and `crates/aw-app/src/theme.rs`). This covers text metrics and rem-like control dimensions without the viewport/border/fixed-layout side effects of `Cx::zoom`, but it intentionally remains approximate because Acta's explicit fixed layout spacing does not participate in CSS-style rem sizing.

## Workaround used

Scale Acta's centralized text styles by `textSize / 100`; do not use `Cx::zoom`, which is browser-like page zoom and scales fixed reference-pixel layout. Document the remaining spacing divergence rather than claiming exact upstream behavior.
