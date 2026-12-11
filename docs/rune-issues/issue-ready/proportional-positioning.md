> Status: filed upstream as [anomalyco/rune#6476](https://github.com/anomalyco/rune/issues/6476). This is the historical pinned-revision draft.

# Issue: no proportional positioning for out-of-flow children

## Summary

`El::absolute(x, y)` and `El::pin(...)` accept only logical-pixel insets. Rune has proportional sizing (`w_frac`/`h_frac`), but there is no equivalent way to place an out-of-flow child at a fraction of its parent's width or height.

## Evidence

Rune revision: `76271df103869e47017b6a0a32879c745e18b0ff`

In `crates/rune/src/el/layout/place.rs`:

- `.absolute(left, top)` stores raw `length(left)` and `length(top)`;
- `.pin(left, top, right, bottom)` also maps each edge through `length(v)`;
- no percent/fraction variant exists in the public `El` layout API.

## Minimal example

Standalone reproduction: `docs/rune-issues/repros/proportional-positioning` in the Acta repository. Its hard-coded 240 px marker is correct only for a 640 px track and drifts as soon as the window changes size.

```rust
use rune::{Color, col, el};

fn marker_overlay() -> rune::El {
    col().w_full().h(40.0).child(
        // Desired: place this marker at 37.5% of the parent's width.
        // Available today: only a raw pixel x coordinate.
        el().absolute(120.0, 0.0).size(2.0, 40.0).fill(Color::WHITE),
    )
}
```

The hard-coded `120.0` is correct for exactly one parent width and becomes wrong after resizing. Spacer rows can sometimes approximate inline fractional placement, but they cannot generally overlay marks on top of existing chart geometry.

## Expected

A layout API such as one of these:

```rust
el().absolute_frac(0.375, 0.0)
el().pin_frac(Some(0.375), Some(0.0), None, None)
```

or percentage/relative units in absolute insets.

## Actual

Only pixel constants are available. Responsive overlays can measure parents through `on_layout_tx`/`LayoutHandler`, but that is imperative, indirect, and can introduce a frame of lag compared with declarative fractional placement.

## Impact in ActivityWatch-Rune

The Activity page's time ruler positions its "now" marker at `time_of_day / 24h` of a full-width track. The port currently estimates the x coordinate from a hard-coded width (`crates/aw-app/src/pages/activity.rs`), so the marker drifts out of proportion when the window is resized.

## Workaround used

Hard-code/estimate pixel positions, sometimes combined with weighted spacers where no overlay is required. `on_layout_tx` can measure parent geometry, but feeding that measurement back into an out-of-flow child is an imperative two-pass workaround rather than a declarative layout rule.
