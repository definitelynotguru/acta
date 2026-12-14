# Acta

Acta is an ActivityWatch-compatible time tracker written in Rust and Rune. It records application, window, AFK, input, and manual activity locally. It exposes that record through a native interface, the ActivityWatch query language, and the upstream HTTP API.

Acta uses the vendored upstream Rust server, datastore, query, transform, client, and sync crates as its compatibility core. The Rune shell replaces the browser-hosted ActivityWatch web UI with a native interface. It preserves upstream routes, data shapes, and deep links.

Every upstream application route is implemented. The core API, watcher, query, lifecycle, packaging, and migration surfaces are in place. The workspace currently passes 1652 tests. The visual oracle averages 4.38% changed pixels across 20 scenes. Release signing, long-running platform validation, and a small set of documented edge cases remain on the roadmap. [docs/verification.md](docs/verification.md) has the current evidence.

<p align="center">
  <img src="docs/assets/demo.gif" width="720" alt="Acta activity, timeline, trends, and query demo">
</p>

## Screenshots

<table>
  <tr>
    <td align="center"><img src="docs/assets/screenshots/activity.png" width="240"><br><sub>Activity dashboard</sub></td>
    <td align="center"><img src="docs/assets/screenshots/timeline.png" width="240"><br><sub>Timeline</sub></td>
    <td align="center"><img src="docs/assets/screenshots/trends.png" width="240"><br><sub>Trends</sub></td>
  </tr>
  <tr>
    <td align="center"><img src="docs/assets/screenshots/query.png" width="240"><br><sub>Query explorer</sub></td>
    <td align="center"><img src="docs/assets/screenshots/category-builder.png" width="240"><br><sub>Category builder</sub></td>
    <td align="center"><img src="docs/assets/screenshots/buckets.png" width="240"><br><sub>Buckets</sub></td>
  </tr>
  <tr>
    <td align="center"><img src="docs/assets/screenshots/stopwatch.png" width="240"><br><sub>Stopwatch</sub></td>
    <td align="center"><img src="docs/assets/screenshots/ai-summary.png" width="240"><br><sub>AI activity summary</sub></td>
    <td align="center"><img src="docs/assets/screenshots/settings.png" width="240"><br><sub>Settings</sub></td>
  </tr>
</table>

## What Acta does today

- Records active window, AFK, input, and manual stopwatch events through native watchers.
- Builds and packages the upstream Linux `awatcher` binary as `aw-awatcher` for Wayland coverage.
- Includes Home, Activity, Timeline, Trends, Timespiral, Search, and Graph pages.
- Includes Report, Work Report, Billing, Query Explorer, and AI Summary pages.
- Includes Buckets, Alerts, Category Builder, Stopwatch, Settings, and developer pages.
- Runs canonical ActivityWatch queries through the vendored query and transform engine.
- Preserves bucket, event, heartbeat, import, export, settings, authentication, CORS, and legacy database migration behavior.
- Supports categories, category rules, privacy filters, custom Activity views, saved queries, sync controls, notifications, and 16 locale catalogs.
- Supervises watcher modules, autostart entries, tray actions, update checks, installer handoff logic, and graceful shutdown.
- Embeds custom server-hosted visualizations through WKWebView on macOS, WebView2 on Windows, and WebKitGTK on Linux X11. Other platforms use the external-browser fallback.
- Accepts events from upstream-compatible browser and editor watcher producers. Those producers remain external projects.

## Supported platforms

| Platform | Current support | Known limits |
|---|---|---|
| macOS arm64 and x86_64 | Builds and packages in CI. A real watcher smoke passes. Custom visualizations embed through WKWebView. | Signing, notarization, updater handoff validation, and long-running soak testing remain open. |
| Windows x86_64 | MSVC builds and Inno packaging pass in CI. Silent install, launch, server and watcher startup, tray operation, WebView2 embedding, notifications, and uninstall passed on Windows Server 2022. | Interactive installer flow, standard-user and UAC cases, real reboot autostart, updater handoff, crash recovery, and long-running operation remain open. |
| Linux x86_64 | Builds and packages in CI. Deb and RPM installation passed on Ubuntu 22.04 and Fedora 40. Server, watchers, packaging, and X11 embedded visualizations passed targeted validation. A KDE Wayland launch smoke passed. | Wayland custom visualizations use the external-browser fallback. AppImage execution, systemd activation, real login autostart, older-glibc rejection, and long-running operation remain open. |
| Other platforms and architectures | No supported build yet. | Use the upstream ActivityWatch application instead. |

## Install

Acta does not publish release artifacts yet. Build it from source or build an unsigned local package.

### Prerequisites

Install Rust through [rustup](https://rustup.rs/). The repository pins Rust 1.99.1 in `rust-toolchain.toml`.

On macOS, install the Xcode command line tools.

```sh
xcode-select --install
```

On Windows, install Visual Studio Build Tools with the MSVC x64 compiler. Install Git Bash and Python 3. Install Inno Setup 6 only if you want to build the installer.

On Debian or Ubuntu Linux, install the native build dependencies.

```sh
sudo apt-get install pkg-config libfontconfig-dev libwayland-dev \
  libxcb1-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev \
  libxkbcommon-dev libx11-dev libxi-dev libxtst-dev libdbus-1-dev libssl-dev \
  libgtk-3-dev libwebkit2gtk-4.1-dev
```

### Build and run

Clone the repository and start the native app.

```sh
git clone https://github.com/definitelynotguru/acta.git
cd acta
cargo run -p aw-app
```

The app embeds the ActivityWatch-compatible API server. The API listens on `http://127.0.0.1:5600` by default.

For explicit watcher control, start the watchers in separate terminals.

```sh
cargo run -p aw-watcher-window
cargo run -p aw-watcher-afk
cargo run -p aw-watcher-input
```

To use an existing server instead of the embedded server, pass its URL.

```sh
cargo run -p aw-app -- --server http://127.0.0.1:5600
```

To run only the API server, use `aw-server`.

```sh
cargo run -p aw-server -- --host 127.0.0.1 --port 5600
```

### Build local packages

Package output goes under `dist/`. These commands do not upload or publish artifacts.

Validate the packaging tree.

```sh
make -C packaging validate
```

Build the host package.

```sh
make -C packaging macos
make -C packaging linux
make -C packaging windows
```

Build an optional package variant.

```sh
AW_ADHOC_SIGN=1 make -C packaging macos
AW_BUILD_LINUX_PACKAGES=1 make -C packaging linux
AW_BUILD_INSTALLER=1 make -C packaging windows
```

The macOS command ad-hoc signs the bundle for local use. The Linux command writes deb and RPM files in addition to the portable archive. The Windows command builds the installer and requires Inno Setup 6.

## Roadmap

| Priority | Planned work |
|---|---|
| Release engineering | Add production signing keys, macOS notarization, Windows Authenticode signing, and release publication. Publish the updater feed and validate updater handoff. |
| Platform hardening | Run multi-hour watcher soak tests and full permission journeys. Validate interactive installers, real login autostart, standard-user Windows operation, and crash recovery. |
| Linux coverage | Validate AppImage execution, systemd user activation, older-glibc rejection, and tray behavior in full desktop sessions. Test more Wayland compositors. Keep the browser fallback for custom visualizations until Rune supports GTK embedding on Wayland. |
| Scale and interaction depth | Profile large databases and long-running watcher operation. Expand keyboard, focus, clipboard, drag, and accessibility oracle coverage. |
| Compatibility maintenance | Track upstream ActivityWatch API, query, watcher, packaging, and web UI changes. Keep browser and editor watcher data compatibility current. |

## Development

The controlling scope document is [docs/parity-matrix.md](docs/parity-matrix.md). Verification commands and evidence live in [docs/verification.md](docs/verification.md). Migration lessons live in [docs/rust-rewrite-playbook.md](docs/rust-rewrite-playbook.md). Rune framework reports live in [docs/rune-issues](docs/rune-issues).

Run the standard validation set before sending changes.

```sh
cargo fmt --all -- --check
cargo check --workspace
cargo test --workspace
cargo test -p aw-app --test embedded_server
cargo test -p aw-app --test api_matrix
cargo test -p aw-datastore --features legacy_import_tests legacy_import
tools/check-i18n.py
make -C packaging validate
```

## Compatibility and privacy

Acta is an independent reimplementation of [ActivityWatch](https://github.com/ActivityWatch/activitywatch). Internal crate, module, bucket, API, config, and producer names keep `aw` and `activitywatch`. Those names preserve the contracts that existing tools use.

Activity data is sensitive. The server binds to localhost by default. Do not expose it to a network interface without authentication and access controls.

## License

Acta is available under the [Mozilla Public License 2.0](LICENSE).
