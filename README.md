# ActivityWatch Rune

A faithful Rust + Rune port of [ActivityWatch](https://github.com/ActivityWatch/activitywatch), targeting upstream API, data, watcher, and visual parity.

Status: **active parity port**. The production upstream Rust server/datastore/query/transform/client/sync crates are vendored and integrated as the compatibility core. The Rune-native interface and remaining watcher/platform/shell behavior are not complete yet.

![Current Rune scene](docs/assets/dashboard.png)

## Workspace

- `vendor/aw-server-rust`: vendored upstream ActivityWatch Rust implementation (`aw-models`, `aw-datastore`, `aw-transform`, `aw-query`, `aw-server`, `aw-client-rust`, `aw-sync`) at the commit recorded in `vendor/aw-server-rust/PROVENANCE.md`.
- `aw-app`: native Rune application; embeds the vendored ActivityWatch server in-process.
- `aw-watcher-window`: native active-window watcher using ActivityWatch-compatible queued heartbeats.
- `aw-watcher-afk`: native AFK/idle watcher using ActivityWatch-compatible queued heartbeats.

The controlling scope document is [docs/parity-matrix.md](docs/parity-matrix.md). Migration lessons are in [docs/rust-rewrite-playbook.md](docs/rust-rewrite-playbook.md). Upstream visual reference captures are in `docs/oracle-screenshots/`.

## Build

Requires Rust 1.99.1. The repository pins it in `rust-toolchain.toml`.

```sh
cargo check --workspace
cargo test --workspace --lib --bins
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

Run the vendored upstream-compatible API server directly:

```sh
cargo run -p aw-server -- --host 127.0.0.1 --port 5600
```

## Parity expectations

The vendored compatibility core already supplies the full upstream server surface: buckets, events, heartbeats, query language, transforms, settings, import/export, privacy filtering, query caching, profiles, legacy migration, CORS/host/API-key fairings, and sync primitives. Integration and product completion are still in progress; see the parity matrix instead of treating this README as a completeness claim.

Known current gaps include the Rune-native 1:1 UI, exact watcher configuration/research/privacy/platform behavior, tray/module lifecycle, packaging, browser/editor producer integration, and full visual/API oracle validation.

## Privacy

Activity data is sensitive. The server binds to localhost by default. Do not expose it to a network interface without authentication and access controls.
