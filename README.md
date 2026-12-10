# ActivityWatch Rune

A Rust + Rune reimplementation scaffold for [ActivityWatch](https://github.com/ActivityWatch/activitywatch).

The project is local-first personal activity telemetry: native watchers capture active-window and AFK events, a localhost Rust API stores them in SQLite using ActivityWatch-compatible shapes, and a native Rune dashboard renders the data.

Status: **first vertical slice**, not full upstream parity.

![Rune dashboard scene](docs/assets/dashboard.png)

## Workspace

- `aw-core`: ActivityWatch-compatible domain models and heartbeat semantics.
- `aw-store`: SQLite datastore, range queries, heartbeat coalescing.
- `aw-server`: localhost REST API server.
- `aw-client`: blocking client used by watchers and UI background workers.
- `aw-watcher-window`: active-window watcher.
- `aw-watcher-afk`: AFK/idle watcher.
- `aw-app`: native Rune dashboard with embedded server.

See [docs/architecture.md](docs/architecture.md) for the migration architecture and [docs/rust-rewrite-playbook.md](docs/rust-rewrite-playbook.md) for the lessons extracted from successful Rust rewrites.

## Build

Requires Rust 1.99.1. The repository pins it in `rust-toolchain.toml`.

```sh
cargo check --workspace
cargo test --workspace
```

Rune is pinned to AnomalyCo's `dev` revision `76271df103869e47017b6a0a32879c745e18b0ff`, including the crate patches required by Rune's README.

## Run

Start the native app and embedded server:

```sh
cargo run -p aw-app
```

In separate terminals, start watchers:

```sh
cargo run -p aw-watcher-window
cargo run -p aw-watcher-afk
```

The embedded API listens on `http://127.0.0.1:5600` by default. To use an existing server instead:

```sh
cargo run -p aw-app -- --server http://127.0.0.1:5600
```

Run only the API server:

```sh
cargo run -p aw-server -- --listen 127.0.0.1:5600 --database activitywatch-rune.db
```

## Compatibility scope

Implemented in the first slice:

- bucket creation/list/get/delete
- event insertion and overlap range reads
- heartbeat coalescing
- fractional-second event duration wire shape
- upstream-style bucket ids and `!local` resolution
- window and AFK watcher event payloads

Explicitly not complete yet:

- full ActivityWatch query language
- import/export
- settings API
- browser/editor watchers
- category rules
- packaging/installers
- sync
- upstream feature parity

`/api/0/query` returns `501 Not Implemented` rather than pretending to support a subtly incompatible subset.

## Privacy

Activity data is sensitive. The server binds to localhost in this scaffold. Do not expose it to a network interface without adding authentication and access controls first.
