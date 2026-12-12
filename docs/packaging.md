# Local packaging for the Rust+Rune port

This document describes the packaging scaffold in `packaging/` and the release workflow in `.github/workflows/release.yml`. The packaging scripts remain local-safe: they do not upload, publish, notarize, sign by default, or mutate git state. The workflow uses them for tag-driven packaging, signs updater artifacts only when the required GitHub secrets/variables are configured, and otherwise produces unsigned workflow artifacts without publishing them.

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
make -C packaging macos        # build + assemble dist/macos/Acta.app on macOS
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

## Updater release signing and publication

The updater release pipeline is a close port of upstream `release.yml`, `scripts/package/generate_latest_json.py`, `configure_tauri_release.py`, and Tauri v2 signer behavior. Its Acta-specific pieces are:

- `packaging/scripts/package-updater-artifacts.sh` composes updater payloads for macOS, Linux, and Windows-compatible installer inputs;
- `packaging/scripts/updater_signing.py` invokes the official Tauri v2 signer, validates the resulting signature envelope, and validates complete manifests;
- `packaging/scripts/generate_update_manifest.py` emits the upstream-shaped `latest.json` or `latest-research.json`;
- `packaging/scripts/generate-updater-keypair.sh` is an operator helper that refuses to write keys inside the repository;
- `.github/workflows/release.yml` builds the platform matrix, signs only when the edition's secrets are configured, generates the manifest, validates it, and creates a draft release on tag pushes.

The pinned signer is `@tauri-apps/cli@2.13.0` through `npm exec`. The pin is deliberate: update it explicitly after reviewing Tauri's signer behavior. `ACTA_TAURI_SIGNER_BIN` can point tests at a compatible mock; production release workflow does not set that override.

### Updater artifact shape

Artifact names keep the existing `activitywatch-rune` release-asset namespace, with `activitywatch-rune-research` for the research line. This is an asset filename compatibility decision, not the user-facing product name. Acta remains the app name. The macOS bundle identifier and Windows installer AppId intentionally remain upstream-compatible for replacement, TCC, and upgrade continuity as documented in their platform sections.

The platform keys follow Tauri/upstream lookup compatibility:

- macOS: `<prefix>-<version>-darwin-<arch>.app.tar.gz`, containing the complete final `Acta.app` including `aw-modules`;
- Linux AppImage: `<prefix>-<version>-linux-<arch>.AppImage`;
- Linux deb/rpm, when central packaging eventually produces them: `<prefix>-<version>-linux-<arch>-deb.deb` and `<prefix>-<version>-linux-<arch>-rpm.rpm`;
- Windows, only when a tested NSIS/MSI-compatible updater installer is supplied: `<prefix>-<version>-windows-<arch>.nsis.zip` or `.msi.zip`.

Windows requires special care. Upstream deliberately does not publish a Windows updater artifact today because its user-facing installer is Inno Setup, while the Tauri updater launches NSIS installers with `/P /UPDATE /R /ARGS` semantics. Acta has the same incompatibility. `package-updater-artifacts.sh` supports a future tested `.exe`, `.msi`, `.nsis.zip`, or `.msi.zip` through `AW_WINDOWS_UPDATER_INSTALLER`, and the fixture tests exercise that path, but the release workflow does not pretend the current Inno installer satisfies the NSIS contract. This preserves upstream behavior instead of publishing a broken update.

Signing behavior is fail-closed for publication:

1. `tauri signer sign --app-version <semver>` signs the exact updater artifact bytes. ActivityWatch spellings such as `0.14.0b5` are converted to Tauri SemVer such as `0.14.0-beta.5`, matching upstream `generate_latest_json.py`.
2. The `.sig` file must be Tauri's outer base64 envelope. Decoding it must yield the four-line minisign envelope: untrusted comment, 74-byte signature packet, trusted comment, and 64-byte global signature.
3. The trusted comment must carry `version:<manifest semver>` for release manifests.
4. The key ID inside the signature packet must match the key ID inside `ACTA_UPDATE_PUBLIC_KEY`.
5. Manifest validation repeats these checks for every platform before release publication.

The key-ID check is a release-integrity guard, not a substitute for cryptography. Clients verify the Ed25519 signature with `minisign-verify` before installing. The packaging tests use deterministic fake keys and mocked signature bytes; no real private key is committed or generated in the repository.

### Key provisioning

Private keys belong only in GitHub Secrets. Public keys are not secret because they are compiled into clients, so they belong in repository Variables. Never commit either generated key file as a convenience copy.

| Release line | GitHub Secret | GitHub Variable | Purpose |
| --- | --- | --- | --- |
| standard | `TAURI_SIGNING_PRIVATE_KEY` | `ACTA_UPDATE_PUBLIC_KEY` | updater private key and compile-time public key |
| standard | `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | none | private-key password when encrypted; omit for an unencrypted key |
| research | `TAURI_SIGNING_PRIVATE_KEY_RESEARCH` | `ACTA_UPDATE_PUBLIC_KEY_RESEARCH` | research-only updater trust |
| research | `TAURI_SIGNING_PRIVATE_KEY_PASSWORD_RESEARCH` | none | research key password when encrypted |

Generate a real key only outside the repository, for example:

```sh
packaging/scripts/generate-updater-keypair.sh "$HOME/.secure/acta-updater-keygen"
```

The helper prints the exact secret/variable mapping. Copy the private key file contents only into the GitHub Secrets UI. Copy the `.pub` file contents exactly into the public variable. For research, generate a second unrelated keypair; the workflow intentionally never falls back from a missing research secret to the standard secret.

### Workflow publication contract

`.github/workflows/release.yml` has three distinct outcomes:

- `workflow_dispatch`: build and package only. Signing is exercised when secrets exist, but no release is published.
- tag push with a complete edition key pair: build, sign, validate, and create a draft GitHub release containing platform artifacts, updater artifacts, `.sig` files, and the manifest;
- tag push with no key pair or only half of a pair: build unsigned artifacts, skip the manifest/publication job, and leave workflow artifacts for inspection.

The release is a draft because Apple code signing, notarization, installer Authenticode signing, runtime update verification, and payload equivalence still require operator validation or central integration. Merging the workflow does not perform a release or upload anything.

A local composition dry run, after platform packages already exist, looks like:

```sh
AW_VERSION=0.14.0b5 \
AW_SIGN_UPDATER=1 \
AW_UPDATER_PLATFORM=macos \
ACTA_UPDATE_PUBLIC_KEY='<public key envelope>' \
TAURI_SIGNING_PRIVATE_KEY='<private key from a secure local test key>' \
packaging/scripts/package-updater-artifacts.sh
```

Do not paste real private-key values into shell history or documentation. Use a disposable test key outside the repository for local end-to-end signer checks.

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
dist/macos/Acta.app/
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
- The Rust window watcher uses platform-native backends: macOS JXA/AppleScript/Swift, Windows Win32 foreground-window probing with an executable-name fallback and UWP child-window resolution, and direct XCB on Linux X11. It does not provide the broad Wayland compositor coverage of upstream `awatcher`; GNOME/Sway support must not be claimed from it. This is a deliberate dependency-level difference from the modern upstream watcher packaging path even though it preserves legacy upstream `aw-watcher-window` behavior.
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

`activitywatch-setup.iss` is adapted from upstream's Inno Setup script. It intentionally uses the upstream legacy AppId so this replacement upgrades an existing ActivityWatch installation instead of installing as a side-by-side product, while installer text, shortcut names, and the default install directory use Acta branding. The installer is optional and unsigned; `AW_BUILD_INSTALLER=1` invokes local Inno Setup only.

When the installer is built, `package-windows.sh` downloads Microsoft's evergreen WebView2 bootstrapper from the official `https://go.microsoft.com/fwlink/p/?LinkId=2124703` link into `dist/windows/MicrosoftEdgeWebview2Setup.exe`, outside the portable `activitywatch/` directory. The installer extracts it to `{tmp}`, checks the documented WebView2 `pv` registry keys, and runs it as `/silent /install` only when the runtime is absent. Microsoft documents both packaging the bootstrapper and per-user installation from an unelevated process. The portable zip therefore stays free of installer-only content, but online installer builds need network access to fetch the current bootstrapper; `AW_WEBVIEW2_BOOTSTRAPPER_URL` can override the source in controlled environments. If runtime installation fails (for example because the install machine is offline), Acta's external-browser custom-visualization fallback remains available.

The `.ico` is generated locally as a PNG-in-ICO container from the exact vendored PNG, avoiding an ImageMagick/Pillow dependency.

### Windows console hiding

Upstream uses two mechanisms:

- legacy `aw.spec` builds `aw-qt` with `console=False` on Windows;
- `aw-tauri` uses `CREATE_NO_WINDOW` when spawning managed modules.

`aw-app` now sets `#![windows_subsystem = "windows"]` at compile time, and the application uses `CREATE_NO_WINDOW` when spawning managed modules, `aw-sync`, registry probes, and `taskkill`. The packaging script still uses `packaging/scripts/pe_subsystem.py`, a strict PE32/PE32+ two-byte subsystem patcher, as a packaging-level mitigation for managed watcher/sync/notification helpers because cargo does not encode upstream's console-free helper semantics in those binaries. By default it marks `aw-app.exe` (redundantly) and those helpers as `WINDOWS_GUI`; `aw-server.exe` remains a console executable for CLI use.

This mitigation is transparent but not ideal:

- it happens after linking, so any future Authenticode signature must be applied afterward;
- it makes helper consoles harder to use for manual debugging.

Central integration now owns the important runtime behavior (`aw-app` is linked as a GUI executable and child process creation uses `CREATE_NO_WINDOW`). The helper patch can be retired if the watcher crates gain compile-time Windows GUI configuration without losing CLI diagnostics.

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
- fixture-based composition tests for all three platform layouts using dummy executable files, without executing those fixtures or building cargo artifacts;
- fixture-based updater packaging tests for macOS, Linux AppImage, and Windows-compatible installer inputs using deterministic fake keys and a mocked Tauri signer, including signature envelope shape, signed-version, key-ID, manifest validation, and negative rejection cases.

The fixture tests verify the executable locations, discovery-compatible module layout, desktop file, AppRun shell syntax, systemd unit copies, installer copy, icon copies, license notices, rendered plist identity/keys through `plistlib`, the byte-exact PE subsystem patcher, the template renderer, updater payload composition, upstream-compatible asset/platform naming, Tauri/minisign envelope validation, and manifest generation. The updater signatures are structural fixtures only; they are not represented as valid Ed25519 signatures.

## What cannot be validated on this macOS VM

- Windows process execution, PE subsystem behaviour at runtime, console-window flashing, installer wizard behaviour, uninstall/upgrade semantics, or Windows code signing.
- Linux runtime behaviour, X11/Wayland window/idle capture, desktop-file installation, systemd user services, or AppImage runtime behaviour; `awatcher` has a Linux-target cross-compile `cargo check` but no compositor runtime matrix yet.
- macOS TCC approval/prompt behaviour for Accessibility, Automation, and Input Monitoring, because permission state is user/machine/signature dependent and the fixture executables are not real app binaries.
- Developer ID signing, notarization, stapling, Gatekeeper first-run behaviour, DMG creation, Windows Authenticode signing, or runtime installer/update execution. The new release workflow signs updater artifacts with Tauri/minisign but does not yet solve these platform code-signing and runtime-validation gates.
- Whether the real cargo release binaries fit the layout end-to-end; this validation pass used fixtures rather than running a full Rune release build. The scripts do run the real cargo build by default when invoked normally.
- Icon visual quality above 128 px. The bundled source is the upstream 128 px awatcher logo; the referenced high-resolution upstream icon assets are absent from the incomplete local upstream submodule checkout.

## Known application-level integration gaps outside packaging scope

These are packaging observations, not packaging fixes:

1. The tray/module manager discovers modules but this checkout does not appear to implement upstream's full autostart module policy; packaging only places modules where discovery can find them.
2. `aw-watcher-input` has real platform backends in this checkout, but its Windows hook coverage, Linux X11-only limitation, and macOS TCC approval flow have not been runtime-validated by packaging fixture tests.
3. The macOS window/input watchers currently lack upstream's user-facing missing-permission prompt implementation; packaging documents the permissions but cannot grant them.
4. `crates/aw-app/src/updater_ui.rs` uses `CARGO_PKG_VERSION` as the current updater version. Release automation cannot inject the tag version without a central version integration seam.
5. The current Inno Setup installer does not implement the Tauri NSIS `/P /UPDATE /R /ARGS` updater contract. Publishing it as a Windows updater artifact would be incorrect; central installer/runtime integration must provide and validate a compatible NSIS/MSI path before Windows entries appear in `latest.json`.
6. Research updater artifacts can be signed and partitioned, but the upstream-style `research-updates` branch feed publisher and monotonic feed-update gate are not implemented in this checkout.
7. Linux deb/rpm updater bundles are supported by the packaging collector and client model. `packaging/scripts/build_linux_packages.py` can build unsigned legacy-compatible deb/rpm layouts when explicitly enabled, but real Linux installation, dependency metadata review, and updater runtime handoff still require Linux validation.
