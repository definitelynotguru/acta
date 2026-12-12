# Updater parity note

> Historical implementation-pass note. It is not the current parity status; later waves closed several “remaining” items below. Use `docs/parity-matrix.md` and `docs/verification.md` as the canonical current status.


## Implemented scope

`crates/aw-app/src/updater.rs` implements the updater decision/download core from `aw-tauri` and `tauri-plugin-updater` 2.11.0 behavior:

- static and dynamic manifest shapes, endpoint interpolation, endpoint fallback, HTTP 204 up-to-date semantics, SemVer precedence, platform keys, and automatic-versus-manual update actions;
- upstream truthy handling for `AW_DISABLE_AUTO_UPDATE`;
- minisign public-key envelopes, trusted-comment signed-version checks, download progress bucketing, and verified-download construction;
- artifact classification for macOS `.app.tar.gz`, AppImage, deb, rpm, NSIS, and MSI artifacts.

`crates/aw-app/src/updater_runtime.rs` provides the production reqwest transport and `minisign-verify` cryptographic verifier.

`crates/aw-app/src/updater_install.rs` executes verified downloads only:

- macOS `.app` replacement extracts a verified tarball, moves the current bundle aside as a backup, copies the replacement, and restores the backup on failure;
- AppImage replacement atomically writes a sibling executable and renames it over the target;
- raw AppImage artifacts and `.tar.gz` artifacts containing exactly one `.AppImage` are accepted, with executable permission preservation;
- deb/rpm bytes are magic-validated and installed through the upstream privilege chain: `pkexec`, zenity/kdialog plus `sudo -S`, then terminal `sudo`;
- Windows exe/MSI and zipped NSIS/MSI artifacts are extracted as needed and launched through `ShellExecuteW` with upstream passive-install/restart argument escaping, after which the running process exits so the installer owns the update.

`crates/aw-app/src/updater_ui.rs` wires the Rune shell flow: one-shot startup check, automatic download notification or manual prompt, the small always-on-top progress window, installing/ready/error states, and an explicit restart action through Rune relaunch. Install completion never restarts automatically, matching aw-tauri's user-visible confirmation flow.

`main.rs` configures Acta's updater from `[updates] auto_download` and starts the check only in the full GUI path. Daemon, mini, and headless/scene runs do not check for updates.

## Acta-specific feed configuration

Acta deliberately does **not** use upstream ActivityWatch update artifacts: installing those would replace Acta with upstream aw-tauri. `UpdaterConfig::acta` defaults to:

`https://github.com/definitelynotguru/acta/releases/latest/download/latest.json`

The endpoint list and public key are compile-time release inputs:

- `ACTA_UPDATE_ENDPOINTS`: semicolon-separated endpoint list;
- `ACTA_UPDATE_PUBLIC_KEY`: base64 minisign public key envelope.

Development/portable builds with no public key are ineligible for self-update. This fail-closed behavior is intentional.

`packaging/scripts/generate_update_manifest.py` scans sibling artifacts and `.sig` files, partitions standard/research editions, normalizes versions into Tauri-compatible SemVer, prefers updater-safe NSIS zip artifacts, and emits the Tauri-shaped feed. It does not invent signatures, sign artifacts, upload, publish, or install anything.

## Remaining gaps

- No release-signing key generation/storage or release publication workflow exists yet. Until that exists, packaged builds cannot safely enable the updater.
- Windows NSIS/MSI execution is compile-checked for `x86_64-pc-windows-msvc` but not runtime-validated on a real Windows installation because this machine is macOS.
- Linux deb/rpm installation is implemented but has not been runtime-validated on real Debian/RPM systems because this machine is macOS.
- macOS admin-permission fallback for bundles not writable by the user is not implemented; replacement failure is surfaced in the updater error state.
- Windows restart behavior intentionally follows the underlying Tauri plugin rather than aw-tauri's contradictory copy: after a successful installer handoff the process exits and installer arguments request relaunch. On macOS/Linux, successful replacement returns to the progress UI and restart is explicit.
- Research-update keys/endpoints remain packaging-time inputs and are not yet part of Acta's release process.
- The updater window is a close Rune-native approximation of aw-tauri's 420x240 progress UI, not a pixel-verified replica.

## Validation

Latest focused validation:

- 33 updater core/runtime/UI tests passed;
- 8 installer tests passed, including macOS bundle replacement, AppImage replacement/permissions/tarball extraction, Linux package validation, and Windows artifact detection; a minimal crate containing the exact installer module also passed `cargo check --target x86_64-pc-windows-msvc`;
- route/landing-page tests passed 4/4.

The updater is compiled into `aw-app`; earlier notes about it being a standalone unintegrated module are obsolete.
