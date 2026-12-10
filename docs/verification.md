# Verification

Current verification status for the first vertical slice.

## Static and unit/integration checks

```sh
cargo fmt --all -- --check
cargo check --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

Latest local result: all passed.

Coverage:

- 4 `aw-core` tests: heartbeat merge/rejection, fractional-second duration wire shape, usage aggregation.
- 3 `aw-store` tests: overlap clipping, heartbeat row coalescing, duplicate bucket conflict.
- 1 `aw-server` integration test: REST bucket creation, heartbeat preservation, event readback, server info through `aw-client`.

## Native watcher end-to-end smoke

A local server and both native watchers were run against a temporary SQLite database:

```sh
./target/debug/aw-server --listen 127.0.0.1:15600 --database /tmp/aw-rune-e2e.db
./target/debug/aw-watcher-window --server http://127.0.0.1:15600 --poll-time 0.2
./target/debug/aw-watcher-afk --server http://127.0.0.1:15600 --poll-time 0.2 --timeout 2
```

Observed result:

- `aw-watcher-window_<hostname>` bucket created.
- `aw-watcher-afk_<hostname>` bucket created.
- Window heartbeats coalesced into one row while the active window stayed constant.
- AFK heartbeats coalesced into one row.
- Sample stored payloads had upstream-compatible shapes, for example `{"app":"Simulator","title":"iPhone 17"}` and `{"status":"afk"}`.

## Rune headless render

Command:

```sh
cargo run -p aw-app -- --listen 127.0.0.1:0 --scene loaded --snap target/aw-app-loaded.png
```

Observed result: Rune rendered one headless frame successfully and wrote the dashboard PNG. The render reported 83 layout nodes, 336 glyphs, 355 instances, and no over-budget frames after the first frame.

The committed reference image is [assets/dashboard.png](assets/dashboard.png).

## Known unverified areas

- macOS accessibility/screen-recording permission onboarding.
- Windows and Linux watcher behavior.
- Wayland idle detection.
- Large-database performance.
- Query language behavior, import/export, settings, and upstream parity.
- Interactive input behavior beyond static scene rendering.
