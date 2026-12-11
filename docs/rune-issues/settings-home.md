# Rune framework issues found while porting Settings, Category Builder, and Home

Rune revision: `76271df103869e47017b6a0a32879c745e18b0ff`

These are behaviors verified against the pinned Rune revision while porting
the Settings, Category Builder, and Home pages. Missing port features are
tracked as implementation gaps elsewhere; this file is only for framework
behavior that surprised or blocked the port.

## 1. `El::on_mount` headless capture concern: withdrawn after reproduction

Initial Settings captures appeared to show that `on_mount` mutations missed
the one-frame `--snap` render. A minimal reproduction against the pinned Rune
revision disproved that for both plain text state and `TextEdit::replace_text`:
the one-frame PNG rendered `MOUNTED`. The Settings behavior is instead an
application-level async synchronization problem: server values can arrive
after the input first mounts, and the current mirror fallback handles that
late-arriving state. Do not file this as a Rune issue.

## 2. Inline interactive text: withdrawn after API verification

Initial port work treated mixed wrapping text and links as a framework gap and
split copy into per-word elements. That conclusion was wrong for the pinned
Rune revision: `Link` byte ranges can be attached with `El::link` and handled
with `El::on_link`, including hover/secondary handlers, and `El::inline` can
embed `InlineBox` children inside wrapping text. The remaining per-word layout
in `home.rs` is an implementation debt item, not a Rune issue and not something
to file upstream.

## Notes that are not Rune issues

- Mirroring asynchronously-loaded server state into `TextEdit` fields is
  inherently awkward in a one-way `view(&S)` model. `El::on_mount` exists,
  but it does not refire when async server state arrives unless the element
  is remounted; the app needs a state synchronization/remount seam there.
- Applying the `theme` / `textSize` / `contentWidth` settings at runtime
  needs seams in this app's central shell (`lib.rs` currently hardcodes
  `theme(false)`), not in Rune itself.
