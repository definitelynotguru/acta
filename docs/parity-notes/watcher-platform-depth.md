# Watcher platform depth parity notes

> Historical implementation-pass note. It is not the current parity status; later waves closed several “remaining” items below. Use `docs/parity-matrix.md` and `docs/verification.md` as the canonical current status.


Scope: `aw-watcher-afk`, `aw-watcher-window`, and `aw-watcher-input`. Upstream Python watchers were used as the oracle, with `aw-watcher-input` at `dd52313b9f52e0c45528dc0639e9510344278a0c` and its pinned AFK listener dependency at `9f9a4fd3c51635ba362a51ac8e7bc47abd56fa05`.

## Implemented parity highlights

- AFK heartbeats use `pulsetime = timeout + poll_time`, exact transition pairs separated by 1 ms, lock-triggered anchoring, Python microsecond clock rounding, and aw-core millisecond timestamp flooring (`crates/aw-watcher-afk/src/main.rs:50`, `:109`; `crates/aw-watcher-afk/src/state.rs:53`).
- Linux AFK no longer uses a screen-saver idle approximation. It implements the upstream listener model with held-key activity, 300-second stale-release expiry, listener restart idle re-anchoring, X11 keyboard/mouse events, and optional evdev gamepad buttons (`crates/aw-watcher-afk/src/unix_input.rs:14`, `:57`, `:75`, `:125`, `:194`).
- Input keeps the fixed 5-second wall-clock cadence, previous-poll timestamp/current-poll duration, all-zero pulsetime `poll_time + 0.1`, nonzero pulsetime `0.0`, and direct non-queued startup bucket creation after `wait_for_start` (`crates/aw-watcher-input/src/main.rs:55`, `:88`, `:96`).
- macOS input now uses a direct CoreGraphics tap whose event mask includes `NSSystemDefined` (14). Media-key subtype/data1 decoding follows pynput, including known-key filtering and press/release bits. The safe `core-graphics` crate cannot represent event type 14 in its `CGEventType` callback ABI, so the raw C tap is used for that event class (`crates/aw-watcher-input/src/platform.rs:61`, `:171`, `:223`).
- Window heartbeats use `max(poll_time * 1.5, poll_time + 1.0)`, millisecond-floored UTC timestamps, exclusion-induced pulsetime-zero chain breaks, and configured client commit intervals (`crates/aw-watcher-window/src/main.rs:120`, `:124`, `:371`, `:519`).
- Linux window tracking is now direct persistent XCB rather than `active-win-pos-rs`: `_NET_ACTIVE_WINDOW`, UTF-8 `_NET_WM_NAME`, Latin-1 `WM_NAME`, second-field `WM_CLASS`, parent recursion, `unknown` fallbacks, X connection death as fatal, and initial X authorization/connection backoff with XAUTHORITY guidance (`crates/aw-watcher-window/src/platform_window.rs:141`; `crates/aw-watcher-window/src/main.rs:441`).
- Window exclusion/privacy regexes use `fancy-regex`, covering Python-style lookahead and backreferences that the base Rust `regex` crate rejects (`crates/aw-watcher-window/src/transform.rs:9`, `:100`).
- Windows secure-desktop/no-foreground hwnd 0 now returns `None` and skips the poll instead of becoming a backend error (`crates/aw-watcher-window/src/platform_window.rs:448`).
- Offline queue coverage now proves that a registered AFK heartbeat is durably written and reloaded without a server (`crates/aw-watcher-afk/src/main.rs:259`). The window watcher uses the same vendored queue registration path; input intentionally does not queue startup bucket creation because upstream makes that direct startup step fatal.

## Runtime permission and platform matrix

| Watcher | macOS | Windows | Linux X11 | Linux Wayland |
| --- | --- | --- | --- | --- |
| AFK | Uses `CGEventSourceSecondsSinceLastEventType`; no accessibility grant is normally needed for idle time. Lock state uses the CoreGraphics session dictionary. | Uses `GetLastInputInfo`/`GetTickCount64`; lock detection remains upstream-compatible `false`. | X11/XRecord keyboard/mouse listener needs a connectable display and Xauthority. Gamepads additionally need readable `/dev/input/event*` nodes, usually `input` group membership. Lock detection remains `false`. | Native Wayland global input is not available through upstream pynput/rdev X11 backends. XWayland input may be visible; there is no Wayland protocol fallback. |
| Input | Session event tap requires the applicable macOS input-monitoring TCC grant. The same upstream `AXIsProcessTrusted` warning is emitted before tap creation. Tap failure is surfaced as `EventTapError` and the watcher continues with zero-input heartbeats. | Uses rdev low-level keyboard/mouse hooks, matching pynput's backend class. Secure desktops are not represented. | X11/XRecord through rdev; needs X11, Xi, and XTest runtime libraries plus display authorization. | Same native Wayland limitation as upstream. |
| Window | `jxa`/`applescript` need Accessibility for window titles and per-browser automation approval for URL/incognito fields. `swift` uses the bundled exact upstream Swift helper. Privacy-filtered configs refuse Swift as upstream does. | Uses Win32 foreground-window data through `active-win-pos-rs`, with basename normalization. Elevated-process and UWP cases remain the main gaps below. | Needs `DISPLAY` and Xauthority. Native X11 windows are exact; Wayland warns once and native Wayland clients appear as `unknown`/XWayland-only, as upstream. | No upstream-compatible native Wayland fallback in this crate; upstream points users to `aw-watcher-window-wayland`. |

## Remaining runtime gaps

1. Windows window fallback is not exact: the WMI process-name fallback for elevated processes is not implemented, `active-win-pos-rs` caps titles at about 255 UTF-16 units, and its UWP resolution uses focused GUI-thread process resolution rather than upstream's first child window owned by a different process. Basename reporting and hwnd-0 skipping are corrected locally.
2. Linux received compile-time validation only. This host is macOS, so no live X11/Xauthority, XRecord, evdev gamepad, lock-screen, or Wayland runtime matrix could be executed here. Cross-check used zig plus temporary pkg-config placeholders for Xi/XTest; it validates Rust code generation/type checking, not system library linkage or live event delivery.
3. macOS input could not be runtime-tested without changing TCC/input-monitoring state. The binary does link AppKit, CoreGraphics, ApplicationServices, and CoreFoundation; media-key decoding is unit-tested at the bit level.
4. Input uses one combined macOS event tap rather than upstream's separate keyboard and mouse pynput listener threads. Normal aggregation is identical, but a rare failure of only one tap class is less independent than upstream.
5. `fancy-regex` improves Python `re` coverage but is not a complete Python regex engine; exotic constructs outside fancy-regex remain a compatibility gap.
6. SIGINT is handled gracefully in AFK/input, while upstream Python exposes KeyboardInterrupt traceback/log behavior in some paths. Shutdown exit text is therefore not byte-identical, although heartbeats and queue flushing are preserved.

## Central lifecycle/client integration needs

These are intentionally not fixed in watcher-owned files:

- The vendored client must finish exact profile/baseurl parity from current aw-client-python: named `AW_PROFILE` isolation, `[server] baseurl` URL handling, per-profile queue filenames, and testing legacy migration ordering. Watchers already consume host/port/commit-interval independently and should not duplicate that logic.
- Central startup should launch watchers with the same environment/profile variables as upstream `aw-qt` and must not hold watcher stdout/stderr closed; upstream explicitly treats closed stdio plus X connection failure as fatal-prone.
- Central shutdown should send SIGTERM/Ctrl-Break and allow queue drop/flushing. macOS Swift window helper termination is watcher-owned and installed, but lifecycle code must preserve process-group semantics.
- Single-instance lock behavior belongs in the vendored client. Current watcher construction uses `AwClient::new`, so lifecycle code must not create a second long-lived client for the same watcher/host/port outside the watcher process.

## Linux awatcher interoperability

Bucket identity and payloads follow the upstream watchers: `aw-watcher-afk_{hostname}`/`afkstatus`, `aw-watcher-window_{hostname}`/`currentwindow`, and `aw-watcher-input_{hostname}`/`os.hid.input`. This also matches the vendored awatcher bucket naming despite awatcher's client name being `awatcher`. No awatcher-specific protocol extension is required; interoperability depends on exact bucket type/data shape and heartbeat timing, which are covered above.

## Validation performed

- `cargo test -p aw-watcher-afk -p aw-watcher-input -p aw-watcher-window`: 32 + 19 + 39 tests passed.
- Linux type check: `cargo check -p aw-watcher-afk -p aw-watcher-input -p aw-watcher-window --target x86_64-unknown-linux-gnu` passed using the temporary cross toolchain/pkg-config setup described above.
- `cargo build -p aw-watcher-input` passed on macOS; `otool -L` confirmed AppKit, CoreGraphics, ApplicationServices, and CoreFoundation linkage.
