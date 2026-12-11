# Vendored awatcher provenance

Source: `https://github.com/2e3s/awatcher`
Vendored revision: `c32ca62c66e6ff4f2949b841ec20d30c778d11ba`
License: MPL-2.0 (upstream `LICENSE` is retained)

This is the Linux Wayland/X11 window+idle watcher shipped by the root
ActivityWatch repository as `aw-awatcher`.

Local integration changes:

- The nested upstream workspace is preserved so the Linux-only crate does not
  become part of the macOS/Windows root workspace build.
- Upstream git dependencies on `aw-server-rust` were rewritten to the vendored
  sibling crates under `vendor/aw-server-rust` so the compatibility core cannot
  drift independently.
- The copied nested `Cargo.lock` was removed and regenerated because the
  dependency rewrite changes resolution for the nested workspace.
- No upstream watcher behavior was intentionally changed.

Validation status: `cargo check --target x86_64-unknown-linux-gnu` passes from
this macOS VM using zig as the cross C toolchain and pkg-config metadata for
xkbcommon. That validates Rust dependency/API compilation, not linking,
compositor availability, or runtime behavior. Linux runtime validation remains
pending.
