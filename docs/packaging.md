# Local packaging for the Rust+Rune port

This document describes the packaging scaffold in `packaging/`. It is local-only scaffolding: the scripts do not upload, publish, notarize, sign by default, or mutate git state. No root build/workspace files are required or changed; the central integration can later expose these targets however it chooses.

The implementation oracle was the upstream ActivityWatch repository, especially:

- `activitywatch-upstream/aw.spec` for the legacy PyInstaller bundle identity, macOS keys, and Windows `console=False` behaviour;
- `activitywatch-upstream/scripts/package/build_app_tauri.sh` for the current `.app` layout, `net.activitywatch.ActivityWatch`, `LSUIElement`, `NSAppleEventsUsageDescription`, and inside-out signing order;
- `activitywatch-upstream/scripts/package/package-appimage.sh` for the Linux AppRun/linuxdeploy shape;
- `activitywatch-upstream/scripts/package/activitywatch-setup.iss` and `aw-tauri.iss` for the Windows installer shape;
- `activitywatch-upstream/aw-tauri/src-tauri/src/manager.rs` for recursive `aw-*` module discovery and Windows `CREATE_NO_WINDOW` behaviour;
- `activitywatch-upstream/aw-watcher-window/aw_watcher_window/macos_permissions.py` for macOS Accessibility permission guidance;
- `activitywatch-upstream/awatcher/README.md` for Linux X11/Wayland support caveats.

## Commands

Run from the repository root:

```sh
make -C packaging validate     # static checks plus fixture layout tests; no cargo build
make -C packaging build        # cargo release build of app/server/sync/notify/watchers
make -C packaging macos        # build + assemble dist/macos/ActivityWatch.app on macOS
make -C packaging linux        # build + assemble dist/linux/activitywatch on Linux
make -C packaging windows      # build + assemble dist/windows/activitywatch on Windows/Git Bash
```

Useful environment variables:

| Variable | Default | Meaning |
| --- | --- | --- |
| `AW_VERSION` | `0.0.0` | Version written to plist/archive/installer metadata. The fallback is numeric because Apple bundle versions are not arbitrary suffix-bearing semver strings. |
| `AW_DIST_DIR` | `<repo>/dist` | Parent output directory. The platform scripts append `macos`, `linux`, or `windows`. |
| `AW_SKIP_BUILD` | unset | `1` uses existing binaries rather than running cargo. |
| `CARGO_TARGET_DIR` | `<repo>/target` | Cargo target root. Relative values are interpreted from the repository root. |
| `CARGO_TARGET_TRIPLE` | unset | If set, passed as `cargo --target` and binaries are read from `<target>/<triple>/release`. |
| `AW_PACKAGE_ARCHIVE` | `1` | `0` leaves only the staged layout, no zip/tar archive. |
| `AW_ALLOW_CROSS_LAYOUT` | unset | `1` composes a non-native layout from prebuilt binaries. The result is not executable on the host. |
| `AW_PACKAGE_ARCH` | host architecture | Architecture token used in archive names. |
| `AW_ADHOC_SIGN` | `0` | On macOS, ad-hoc signs the bundle for local use. |
| `APPLE_PERSONALID` | unset | On macOS, signs inside out with this codesigning identity. No notarization or upload is performed. |
| `AW_BUILD_APPIMAGE` | `0` | On Linux, requires already-installed `linuxdeploy` and `appimagetool`; tools are not downloaded implicitly. |
| `AW_BUILD_INSTALLER` | `0` | On Windows, invokes a locally installed Inno Setup 6 `iscc.exe`. |
| `AW_WINDOWS_SUBSYSTEM` | `1` | Patches `aw-app.exe` to the Windows GUI subsystem when it is a real PE binary. |
| `AW_WINDOWS_SUBSYSTEM_HELPERS` | `1` | Patches managed watcher/sync/notification helpers to the Windows GUI subsystem when they are real PE binaries. |

The scripts never override `AW_WEBUI_DIR`; the repository `.cargo/config.toml` remains authoritative.

## Common binary set

The release build packages these binaries:

- `aw-app`: Rune GUI/tray application with the vendored `aw-server` embedded in-process;
- `aw-server`: standalone server kept for upstream CLI/API parity and troubleshooting, excluded from module autodiscovery;
- `aw-sync`: sync executable, discoverable as a module in the same spirit as upstream Tauri;
- `aw-notify`: opt-in notification daemon, discoverable and controlled by the tray;
- `aw-watcher-afk`, `aw-watcher-window`, `aw-watcher-input`: native watcher binaries;
- Linux only: upstream `awatcher`, staged as `aw-awatcher` exactly as the root ActivityWatch bundle does, covering both window and idle watching across X11 and compositor-specific Wayland backends.

The app module manager discovers executable `aw-*` files from the executable directory and `PATH`, descending only into `aw-*` subdirectories, while excluding `aw-app`, `aw-server`, legacy `aw-qt`, and related non-module executables (`crates/aw-app/src/lifecycle.rs`). Therefore watcher placement beside the main executable, or below it in an `aw-*` directory, is intentional.

`packaging/assets/activitywatch.png` is the 128x128 MPL-2.0 logo copied from the upstream `awatcher` oracle. It is structurally correct but only 128 px; macOS icon generation necessarily upscales some sizes. The local upstream checkout does not contain the higher-resolution ActivityWatch icon files referenced by the incomplete `aw-qt`/`aw-tauri` submodules, so a faithful high-resolution replacement asset remains unavailable locally.

License material is copied into every staged layout:

- `LICENSE.txt` from the repository root MPL-2.0 license;
- `THIRD_PARTY_NOTICES.txt`, generated from `cargo metadata` with crate license expressions.

The generated notice inventory is not a full license-text aggregation. A signed/public release should additionally run `cargo-about` or an equivalent audited license aggregation flow.

## macOS layout

`packaging/scripts/package-macos.sh` creates:

```text
dist/macos/ActivityWatch.app/
  Contents/
    Info.plist
    PkgInfo
    MacOS/
      aw-app                         # main executable; embedded server
      aw-server                      # standalone diagnostic/CLI parity binary
      aw-modules/                    # aw-* name is required for discovery
        aw-sync
        aw-notify
        aw-watcher-afk
        aw-watcher-window
        aw-watcher-input
    Resources/
      activitywatch.icns             # when iconutil is available
      activitywatch.png
      notices/
        LICENSE.txt
        THIRD_PARTY_NOTICES.txt
```

The `aw-modules/` subdirectory is under `Contents/MacOS` deliberately. Upstream Tauri copies module trees into resources, but this port's module discovery starts at the current executable directory and, exactly like upstream `find_modules_in`, descends only into subdirectories whose own names start with `aw-` (`crates/aw-app/src/lifecycle.rs`). A generic `modules/` directory would therefore be invisible. Keeping helpers in `Contents/MacOS/aw-modules` makes them discoverable without changing application code.

`packaging/macos/Info.plist.in` follows the upstream bundle metadata:

- bundle identifier `net.activitywatch.ActivityWatch` for replacement/TCC continuity;
- `CFBundleExecutable` = `aw-app`;
- `LSUIElement` = true, matching upstream tray-only/no-Dock behaviour;
- `NSAppleEventsUsageDescription` because the watcher uses osascript/Apple Events paths;
- `NSHighResolutionCapable` and `NSPrincipalClass` as upstream does;
- deployment target defaulting to macOS 12.0.

### macOS permissions and entitlements

The packaging template uses two entitlement files:

- `macos/app-entitlements.plist` contains `com.apple.security.automation.apple-events`, the one upstream app entitlement with a demonstrated native-watcher need;
- `macos/helper-entitlements.plist` is intentionally empty.

Upstream's app and PyInstaller helper entitlement files also contain `allow-jit` and `allow-unsigned-executable-memory`. Those are deliberately not copied into the Rust port because native Rust watchers have no known JIT or unsigned-executable-memory requirement. Reintroducing them would weaken the hardened-runtime profile without evidence.

Runtime TCC permissions cannot be baked into a package:

1. **Accessibility** is required for full window-title capture through the macOS Accessibility/API path. Upstream explicitly prompts users to open `Privacy_Accessibility`; users may need to remove and re-add the app after rebuilding or changing signatures.
2. **Automation/Apple Events** can be requested when browser/window JXA paths control other applications. The usage description is present, but macOS still decides when to prompt.
3. **Input Monitoring** is required for `aw-watcher-input` when its macOS `CGEventTap` global listener is used. Depending on macOS version, tap type, and prior TCC state, macOS can also route the user through Accessibility permission. Neither permission can be embedded or pre-granted; a failed tap currently surfaces as the watcher's `EventTapError` path rather than a packaging-time error. The AFK idle probe (`CGEventSourceSecondsSinceLastEventType`) and window watcher do not themselves require Input Monitoring.
4. **Screen Recording** is not required: no watcher captures pixels/screenshots.

The bundle is unsigned by default. `AW_ADHOC_SIGN=1 make -C packaging macos` ad-hoc signs for local use. `APPLE_PERSONALID='Developer ID Application: ...' make -C packaging macos` signs inside out with helper entitlements first and the app entitlement last, following upstream's ordering. Notarization, stapling, DMG creation, and upload are deliberately out of scope.

## Linux layout

`packaging/scripts/package-linux.sh` creates an AppDir-like tar layout:

```text
dist/linux/activitywatch/
  AppRun
  aw-app
  aw-server
  aw-sync
  aw-notify
  aw-watcher-afk
  aw-watcher-window
  aw-watcher-input
  aw-awatcher
  activitywatch.desktop
  activitywatch.png
  icons/hicolor/128x128/apps/activitywatch.png
  licenses/
    LICENSE.txt
    THIRD_PARTY_NOTICES.txt
  systemd/
    activitywatch.service
    aw-watcher-afk.service
    aw-watcher-window.service
```

This preserves upstream's flat executable zip shape and adds a standard desktop/icon/license/systemd layout. `AppRun` mirrors the upstream AppImage launcher shape but executes `aw-app`:

```sh
DIR="$(dirname "$(readlink -f "$0")")"
exec "$DIR/aw-app" "$@"
```

A gzip tarball is produced by default as `activitywatch-<version>-linux-<arch>.tar.gz`. AppImage generation is opt-in (`AW_BUILD_APPIMAGE=1`) and uses locally installed `linuxdeploy` and `appimagetool` only. Unlike upstream's CI script, this scaffold does not download continuous AppImage tooling implicitly.

The systemd units are optional user-service templates for standalone deployment. They are not needed for the normal app-managed module lifecycle; do not run the standalone watcher units concurrently with copies managed by `aw-app`.

### Linux display-server notes

- X11 requires the usual `DISPLAY` and X authority environment. No special package permission bit or setuid helper is required.
- The Rust window watcher uses `active-win-pos-rs` 0.11. Inspection of that dependency shows that when `WAYLAND_DISPLAY` exists it tries KDE/KWin through `kdotool` and Hyprland through `hyprland-rs`, then falls back to X11/XCB. It does not provide the broad compositor coverage of upstream `awatcher`; GNOME/Sway support must not be claimed from this dependency alone. This is still a deliberate dependency-level difference from legacy upstream `aw-watcher-window`, which was X11-only.
- Upstream `awatcher` is vendored and staged as `aw-awatcher`. It documents broader Wayland coverage through compositor-specific protocols: X11 is fully covered, Sway/Hyprland/COSMIC have native protocol paths, KDE is partial/script-based, and GNOME needs the Focused Window D-Bus extension. The Linux-first default module selection intentionally prefers `aw-awatcher` when installed or on Wayland. The support matrix still needs runtime validation on real compositors; do not treat protocol presence in source as proof of compositor behavior.
- Upstream also warns that neither Flatpak nor AppImage supports querying Wayland activity in the `awatcher` packaging context. This scaffold's tarball is the safer local artifact; the optional AppImage has not been runtime-validated on Wayland.
- Wayland idle/window/input support is compositor- and dependency-backend-dependent. No packaging step can grant a compositor protocol that the compositor does not expose.
- `aw-watcher-afk` uses `user-idle` without its `dbus` feature. Inspection of that dependency shows the Linux backend is X11 XScreenSaver, so Wayland idle capture is not implemented by the packaged watcher.
- `aw-watcher-input` uses `rdev` on Linux, documented in its implementation as the X11 XRecord-style backend. It has no demonstrated Wayland input-capture path in this port; the tarball cannot add one.

## Windows layout

`packaging/scripts/package-windows.sh` creates:

```text
dist/windows/activitywatch/
  aw-app.exe
  aw-server.exe
  aw-sync.exe
  aw-notify.exe
  aw-watcher-afk.exe
  aw-watcher-window.exe
  aw-watcher-input.exe
  assets/
    activitywatch.png
    activitywatch.ico
  licenses/
    LICENSE.txt
    THIRD_PARTY_NOTICES.txt
dist/windows/activitywatch-setup.iss
```

`activitywatch-setup.iss` is adapted from upstream's Inno Setup script. It intentionally uses the upstream legacy AppId so this replacement upgrades an existing ActivityWatch installation instead of installing as a side-by-side product. The installer is optional and unsigned; `AW_BUILD_INSTALLER=1` invokes local Inno Setup only.

The `.ico` is generated locally as a PNG-in-ICO container from the exact vendored PNG, avoiding an ImageMagick/Pillow dependency.

### Windows console hiding

Upstream uses two mechanisms:

- legacy `aw.spec` builds `aw-qt` with `console=False` on Windows;
- `aw-tauri` uses `CREATE_NO_WINDOW` when spawning managed modules.

The current Rune application ownership files do not yet contain either `#![windows_subsystem = "windows"]` or `CREATE_NO_WINDOW` process flags. Since those files are outside this packaging ownership scope, the packaging script uses `packaging/scripts/pe_subsystem.py`, a strict PE32/PE32+ two-byte subsystem patcher, as a local packaging-level mitigation. By default it marks `aw-app.exe` and managed watcher/sync/notification helpers as `WINDOWS_GUI`; `aw-server.exe` remains a console executable for CLI use.

This mitigation is transparent but not the ideal final integration:

- it happens after linking, so any future Authenticode signature must be applied afterward;
- it makes helper consoles harder to use for manual debugging;
- it does not replace correct `CREATE_NO_WINDOW` process creation in the module manager.

Central integration should eventually add compile-time Windows GUI subsystem configuration for `aw-app` and `CREATE_NO_WINDOW` in the process manager, then disable the packaging helper patch.

### Windows watcher permission notes

`aw-watcher-input` uses the `rdev` low-level keyboard/mouse hook backend on Windows. No installer manifest or Administrator elevation is added: upstream runs as the user, and elevating a privacy-sensitive input watcher would be a regression. Windows UI privilege isolation can still prevent user-level hooks from observing input delivered to elevated applications; packaging cannot override that operating-system boundary.

## Validation performed on this macOS VM

Executed successfully:

```sh
packaging/scripts/validate.sh
```

That validator performs:

- `bash -n` over every packaging shell script;
- Python bytecode compilation of every packaging Python helper;
- `plutil -lint` over the macOS plist templates on macOS;
- optional `desktop-file-validate` when available;
- optional ShellCheck when installed (it is not installed on this VM, so manual inspection plus `bash -n` was the validation);
- fixture-based composition tests for all three platform layouts using dummy executable files, without executing those fixtures or building cargo artifacts.

The fixture tests verify the executable locations, discovery-compatible module layout, desktop file, AppRun shell syntax, systemd unit copies, installer copy, icon copies, license notices, rendered plist identity/keys through `plistlib`, the byte-exact PE subsystem patcher, and the template renderer.

## What cannot be validated on this macOS VM

- Windows process execution, PE subsystem behaviour at runtime, console-window flashing, installer wizard behaviour, uninstall/upgrade semantics, or Windows code signing.
- Linux runtime behaviour, X11/Wayland window/idle capture, desktop-file installation, systemd user services, or AppImage runtime behaviour; `awatcher` has a Linux-target cross-compile `cargo check` but no compositor runtime matrix yet.
- macOS TCC approval/prompt behaviour for Accessibility, Automation, and Input Monitoring, because permission state is user/machine/signature dependent and the fixture executables are not real app binaries.
- Developer ID signing, notarization, stapling, Gatekeeper first-run behaviour, DMG creation, or universal/x86_64+arm64 packaging.
- Whether the real cargo release binaries fit the layout end-to-end; this validation pass used fixtures rather than running a full Rune release build. The scripts do run the real cargo build by default when invoked normally.
- Icon visual quality above 128 px. The bundled source is the upstream 128 px awatcher logo; the referenced high-resolution upstream icon assets are absent from the incomplete local upstream submodule checkout.

## Known application-level integration gaps outside packaging scope

These are packaging observations, not packaging fixes:

1. `crates/aw-app/src/main.rs` does not currently set a Windows GUI subsystem at compile time.
2. `crates/aw-app/src/lifecycle.rs` does not currently use Windows `CREATE_NO_WINDOW` when spawning modules.
3. The tray/module manager discovers modules but this checkout does not appear to implement upstream's full autostart module policy; packaging only places modules where discovery can find them.
4. `aw-watcher-input` has real platform backends in this checkout, but its Windows hook coverage, Linux X11-only limitation, and macOS TCC approval flow have not been runtime-validated by packaging fixture tests.
5. The macOS window/input watchers currently lack upstream's user-facing missing-permission prompt implementation; packaging documents the permissions but cannot grant them.
