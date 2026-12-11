# Acta

**Acta** — Latin for deeds, actions, and records — is a faithful Rust + Rune reimplementation of [ActivityWatch](https://github.com/ActivityWatch/activitywatch). It targets upstream API, data, watcher, query, lifecycle, packaging, and near-visual parity while evolving into its own product.

Status: **active parity port**. The production upstream Rust server/datastore/query/transform/client/sync crates are vendored and integrated as the compatibility core. Most application pages, native watchers, lifecycle behavior, settings/privacy/sync surfaces, packaging scaffolding, and oracle validation are implemented; deep interaction/runtime parity work is still active.

![Current Rune scene](docs/assets/dashboard.png)

## Workspace

- `vendor/aw-server-rust`: vendored upstream ActivityWatch Rust implementation (`aw-models`, `aw-datastore`, `aw-transform`, `aw-query`, `aw-server`, `aw-client-rust`, `aw-sync`) at the commit recorded in `vendor/aw-server-rust/PROVENANCE.md`.
- `vendor/aw-notify-rs`: vendored upstream notification daemon.
- `vendor/awatcher`: vendored upstream Linux watcher/packaging reference.
- `aw-app`: native Rune application; embeds the vendored ActivityWatch-compatible server in-process.
- `aw-watcher-window`: native active-window watcher using ActivityWatch-compatible queued heartbeats.
- `aw-watcher-afk`: native AFK/idle watcher using ActivityWatch-compatible queued heartbeats.
- `aw-watcher-input`: native input-activity watcher.

The controlling scope document is [docs/parity-matrix.md](docs/parity-matrix.md). Migration lessons are in [docs/rust-rewrite-playbook.md](docs/rust-rewrite-playbook.md). Upstream visual reference captures are in `docs/oracle-screenshots/`; verification instructions are in [docs/verification.md](docs/verification.md).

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

## Naming and compatibility

Acta is the product/project name. Internal crate, module, bucket, API, config, and producer names deliberately retain `aw-*`/`activitywatch` compatibility where existing ActivityWatch tools depend on those wire and filesystem contracts. User-facing shell branding is being migrated to Acta; upstream references remain when documenting or linking to ActivityWatch itself.

## Privacy

Activity data is sensitive. The server binds to localhost by default. Do not expose it to a network interface without authentication and access controls.
