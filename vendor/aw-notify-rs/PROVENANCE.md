# Vendored upstream notification daemon

Copied from https://github.com/ActivityWatch/aw-notify-rs at commit `ba31a7da6a5973fc252d4fcf9acf368d64aeae8f`. This is newer than the aw-notify submodule revision pinned by the root ActivityWatch checkout (`87e83cca65276b2278e4361db74087764c3ecf2c`), deliberately preserving upstream master fixes needed by the current aw-webui alert configuration surface.

License: MPL-2.0. See `LICENSE`.

Rationale: as with the server compatibility crates, ActivityWatch already has a production Rust implementation of the notification daemon. Vendoring it preserves the opt-in setting contract, summary/threshold/server-down notification behavior, local notification API, and platform notification details instead of creating a second subtly incompatible implementation.

## Local integration changes

- `Cargo.toml`: removed the nested workspace declaration and rewrote `aw-client-rust`/`aw-models` dependencies to the workspace-vendored `aw-server-rust` crates. Runtime behavior is unchanged; this avoids compiling a second upstream revision.
- Upstream CI metadata, examples, Makefile, and Python integration tests are retained for provenance even though they are not part of the Rust workspace build.
- The upstream `Cargo.lock` is not vendored because this package is built as part of the root workspace lockfile.
- Release profile settings remain in the vendored package but are ignored by Cargo because they are not workspace-root profiles.
