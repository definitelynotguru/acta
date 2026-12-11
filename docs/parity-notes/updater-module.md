# Updater module parity note

## Implemented scope

`crates/aw-app/src/updater.rs` is a standalone, dependency-light updater core based on `aw-tauri` and `tauri-plugin-updater` 2.11.0 behavior. It intentionally performs no network access, no install, and no restart.

Implemented behavior:

- Static and dynamic update manifest shapes, including `version`/`name`, notes, RFC 3339 `pub_date`, static `platforms`, dynamic top-level `url` and `signature`, URL syntax validation, and endpoint interpolation for `{{target}}`, `{{os}}`, `{{arch}}`, `{{bundle_type}}`, and `{{current_version}}`.
- Upstream endpoints and the checked-in standard minisign public key. The research endpoint is represented as a configuration input because upstream injects its research key at packaging time.
- Tauri updater platform keys. Static manifests prefer `{os}-{arch}-{installer}` and then fall back to `{os}-{arch}`; portable bundles only use `{os}-{arch}`. Dynamic responses use the already selected top-level artifact.
- SemVer parsing and precedence, including unlimited-width numeric prerelease identifiers, release-over-prerelease precedence, build metadata equality ordering, and Tauri/Rust-semver build metadata comparison semantics.
- Update availability state (`UpToDate`, `UpdateAvailable`, `DowngradeAvailable`) and exact aw-tauri action branching for automatic versus manual download.
- `AW_DISABLE_AUTO_UPDATE` handling with upstream truthy values only: `1`, `true`, `yes`, and `on`, case-insensitive.
- Endpoint fallback: transport failures and invalid manifests advance to the next endpoint; HTTP 204 means up to date and does not consume later endpoints.
- Minisign public-key envelope parsing, key-id extraction, signature trait seam, trusted-comment signed-version extraction, signed-version comparison, and exact upstream distinction between enforced and warning-only signed-version validation.
- Download transport seam, captured progress chunks, verifier seam, content-length-aware progress bucketing matching aw-tauri (10% log buckets, 1% UI buckets, about 256 KiB status updates for unknown sizes), and exact user-facing prompt/status strings.
- Artifact classification and non-executing install decision model for macOS `.app.tar.gz`, AppImage, deb, rpm, NSIS zip/exe, and MSI zip/msi. The model records upstream platform behavior: macOS bundle replacement with privilege fallback, AppImage replacement with backup/restore, Linux package-manager privilege escalation chain, and Windows passive installer launch/process-exit/default-restart caveats.
- Post-install decision model with aw-tauri's fallback restart prompt text. The core never restarts anything.

`crates/aw-app/src/app_config.rs` now has direct coverage that `[updates] auto_download` defaults true and explicit false is preserved, matching upstream.

## Packaging integration

`packaging/scripts/generate_update_manifest.py` is a local-only upstream-shaped feed generator. It scans sibling artifacts and `.sig` files, partitions standard and research editions, normalizes versions into Tauri-compatible SemVer (`0.14.0b5` to `0.14.0-beta.5`, `.dev-<hash>` to `dev.g<hash>`), prefers the updater-safe NSIS zip over raw exe/MSI candidates on Windows, and emits `latest.json` or `latest-research.json` without signing, uploading, publishing, or installing.

`packaging/scripts/validate.sh` requires the updater manifest generator, and `packaging/tests/test-packaging.sh` exercises standard/research partitioning, version normalization, platform extraction, and NSIS zip preference.

Packaging implication: update artifacts must be published with sibling `.sig` files produced by the release-signing system. The local generator refuses to invent signatures. Artifact names use the local `activitywatch-rune` and `activitywatch-rune-research` prefixes rather than upstream's `activitywatch-tauri` prefix; the generated Tauri feed schema is unchanged.

## Precise central wiring points

These files are owned by central integration and were not edited:

1. `crates/aw-app/src/lib.rs` module list around lines 3-21: add `pub mod updater;`. Without this export the module is not compiled by Cargo.
2. `crates/aw-app/src/main.rs` after config load at lines 823-825 and after GUI/non-daemon/non-mini branching has been established around lines 874-958: construct `UpdaterConfig::standard` using the application version, `PlatformTarget::current()` or the packaged target override, and `config.updates.auto_download`.
3. The background startup check belongs in GUI startup, not module initialization. Upstream aw-tauri checks once in background during GUI setup. Do not run it in daemon mode or mini mode: upstream `run_mini` bypasses the Tauri GUI setup where the updater check is installed.
4. `main.rs` currently creates the app at line 916, computes mini/main-window behavior at lines 930-934, initializes state at lines 936-943, and uses `on_ready` at lines 952-958. A central integration can start the one-shot updater task in or near `on_ready`, after the mini/headless decision, and surface progress in the shell-owned UI.
5. User confirmation should pass the exact strings exposed by the updater core. On approval, call `download_and_verify_offer`; on completion use `install_plan_for_offer` only as a decision model until a separately reviewed installer executor exists.
6. Restart actions can use Rune's existing relaunch support (`Tx::relaunch`/`AppHandle::relaunch`). There is no Rune framework relaunch blocker.

## Upstream details not implemented safely in this standalone core

- Real HTTP(S) transport. The trait preserves response-status, redirect/body, byte-stream, timeout, and content-length semantics, but production wiring still needs an HTTP implementation and a dependency decision.
- Real minisign/Ed25519 artifact verification. The public-key parser, trusted-comment signed-version checks, and verifier seam are implemented, but cryptographic verification needs a vetted backend/dependency. This is a dependency and security-boundary decision, not a Rune limitation.
- Actual installer execution. Tauri's platform code contains nontrivial macOS bundle swap/admin fallback, AppImage replacement/rollback, Linux GUI/terminal privilege escalation, archive extraction, and Windows ShellExecute/process-exit behavior. Running that from this module would violate the no-auto-install requirement and needs central review.
- Windows restart behavior has an upstream ambiguity. aw-tauri's custom UI says restart is manual, while tauri-plugin-updater's Windows path exits after launching the installer and the plugin default is restart-after-install true. Central integration must verify Windows behavior before claiming exact parity in copy or UX.
- Research signing keys/endpoints are packaging-time inputs upstream. They cannot be reconstructed from the standard release config alone.
- The updater is not yet compiled into `aw-app` because central integration owns `lib.rs`.

## Validation

- Direct Rust test build of `crates/aw-app/src/updater.rs`: 24 tests passed.
- Packaging validation passed after the packaging changes.
- `cargo check -p aw-app` was attempted but is currently blocked by unrelated shared-tree compile errors in page files outside this module's ownership. The latest run reports missing stopwatch state fields (`editing_id`, `edit_label`) around `crates/aw-app/src/pages/stopwatch.rs` lines 375-524; an earlier run also showed in-flight errors in `query.rs` and `timeline.rs`. These files were not changed.
