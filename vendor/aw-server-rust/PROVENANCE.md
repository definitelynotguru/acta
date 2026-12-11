# Vendored upstream Rust compatibility crates

Copied from https://github.com/ActivityWatch/aw-server-rust at commit `113752ddbf27fd323dc930907b67030c7a647413`.

License: MPL-2.0. See `LICENSE`.

Rationale: ActivityWatch already contains a production-hardened Rust implementation of its server, datastore, query language, transforms, client, and sync logic. A faithful 1:1 port should preserve this behavior and invest new work in the Rust + Rune native shell, watcher/platform parity, packaging, and measurable migration rather than re-writing a subtly incompatible second implementation of the same contracts.

Local integration changes, when needed, should be minimal and documented here.

## Current local changes

None yet.
