# Rune framework findings from the window watcher port

Scope: `crates/aw-watcher-window/**`, checked against Rune revision
`76271df103869e47017b6a0a32879c745e18b0ff`.

## Verified Rune issues

None. The window watcher is a headless operating-system/backend process and does
not use Rune UI, rendering, event-loop, or widget APIs, so no Rune framework
limitation was encountered or worked around.

## Notes (not Rune issues)

The remaining platform/backend differences are implementation or dependency
constraints in the Rust port (not Rune): `active-win-pos-rs` exposes only a
narrow cross-platform active-window API and collapses backend errors to `()`,
and the crate manifest could not be extended under the fan-out ownership rules.
