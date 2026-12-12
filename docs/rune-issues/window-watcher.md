# Rune framework findings from the window watcher port

Scope: `crates/aw-watcher-window/**`, checked against Rune revision
`76271df103869e47017b6a0a32879c745e18b0ff`.

## Verified Rune issues

None. The window watcher is a headless operating-system/backend process and does
not use Rune UI, rendering, event-loop, or widget APIs, so no Rune framework
limitation was encountered or worked around.

## Notes (not Rune issues)

No dependency-level active-window limitation remains in the current port: the
watcher uses platform-native macOS, Windows, and Linux X11 backends. Wayland
window coverage is intentionally delegated to vendored upstream `awatcher`;
that is an application/platform support boundary, not a Rune framework issue.
