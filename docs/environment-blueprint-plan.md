# Environment blueprint plan

Because this project is still local-only and has no remote repository, a repo-level blueprint cannot be attached yet. The useful shared setup is an organization-wide macOS block that prepares the Rust toolchain used by this project.

Proposed organization blueprint:

```yaml
runs-on: macos
initialize:
  - name: install rustup
    run: |
      if ! command -v rustup >/dev/null 2>&1; then
        curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
      fi
  - name: install Rust 1.99.1
    run: |
      export PATH="$HOME/.cargo/bin:$PATH"
      rustup toolchain install 1.99.1 --component rustfmt --component clippy
maintenance: ""
knowledge:
  - name: rust-rune
    contents: |
      Rust is installed through rustup. This project pins Rust 1.99.1 in rust-toolchain.toml; run cargo commands through ~/.cargo/bin/cargo when PATH is not yet updated.
```

Once the user names and creates the remote repository, replace or supplement this with a repo-level blueprint that clones dependencies and caches cargo artifacts.
