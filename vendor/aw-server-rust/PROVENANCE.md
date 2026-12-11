# Vendored upstream Rust compatibility crates

Copied from https://github.com/ActivityWatch/aw-server-rust at commit `113752ddbf27fd323dc930907b67030c7a647413`.

License: MPL-2.0. See `LICENSE`.

Rationale: ActivityWatch already contains a production-hardened Rust implementation of its server, datastore, query language, transforms, client, and sync logic. A faithful 1:1 port should preserve this behavior and invest new work in the Rust + Rune native shell, watcher/platform parity, packaging, and measurable migration rather than re-writing a subtly incompatible second implementation of the same contracts.

Local integration changes, when needed, should be minimal and documented here.

## Current local changes

- `aw-client-rust`: added additive `new_with_protocol_unlocked` constructors for async and blocking clients. The original watcher-oriented single-instance filesystem lock remains the default. The Rune application uses the unlocked constructor because it is an analysis/UI client that may hold several short-lived connections to one server inside a single process; serializing those through a watcher lock is not part of the ActivityWatch HTTP contract. This delta is a candidate upstream patch.

- `aw-server/tests/api.rs`: made the duplicate-bucket 304 assertion accept either the legacy Rocket 0.5.1 body or the correctly empty body produced by Rocket 0.5.4. This is test-only dependency-drift tolerance; runtime behavior is unchanged.
- `aw-client-rust`: when no explicit API key is supplied, local loopback clients now read the matching local `aw-server-rust` config key just as `aw-client-python` does. This keeps managed watchers, sync clients and native UI calls connected when server authentication is enabled; explicit keys still win. The implementation intentionally does not create config directories. The client also bypasses environment proxies for loopback servers, matching aw-client-python. This delta is a candidate upstream patch.
- `aw-server/Cargo.toml`: disabled doctest harness generation for the library. The crate is built as both `lib` and `cdylib` for Android, and Rust 1.99's rustdoc link line selects duplicate incompatible `aw_models` artifacts before even reaching the single non-Rust TOML documentation fence. Integration/unit coverage is unaffected; this avoids a toolchain artifact-selection failure rather than removing real doctests.
