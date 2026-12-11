import asyncio
import json

SCHEMA = {
    "type": "object",
    "properties": {
        "status": {"type": "string"},
        "summary": {"type": "string"},
        "files": {"type": "array", "items": {"type": "string"}},
        "gaps": {"type": "array", "items": {"type": "string"}},
        "rune_issues": {"type": "array", "items": {"type": "string"}},
    },
    "required": ["status", "summary", "files", "gaps", "rune_issues"],
}

COMMON = """
You are one shared-VM implementation agent in /Users/devin/repos/activitywatch-rune, a LOCAL-ONLY Rust + Rune port of ActivityWatch. The user requires a complete/near-1:1 port and near-identical upstream visuals. Do not upload anything, create a PR, push, or mutate git.

Hard coordination rules:
- Edit ONLY files inside your assigned ownership scope. Never edit root Cargo.toml/Cargo.lock, crates/aw-app/Cargo.toml, lib.rs, shell.rs, theme.rs, fixtures.rs, routes.rs, pages/mod.rs, server.rs, docs/parity-matrix.md, or another agent's files.
- No git mutation: do not commit, push, branch, rebase, reset, or clean. Do not kill/restart existing processes. Do not run repository-wide cargo fmt.
- The central session may be editing/validating concurrently. Treat compile errors outside your scope as someone else's in-progress work; fix only your files.
- Run cargo commands WITHOUT AW_WEBUI_DIR overrides; .cargo/config.toml is correct.
- Use upstream sources as the oracle: /Users/devin/repos/activitywatch-upstream and vendored Rust in vendor/aw-server-rust. Read the exact upstream implementation before coding.
- Follow red-green TDD at the module public seam where practical. Put tests inside your owned module/crate.
- If you use a Rune capability, verify it in /Users/devin/repos/rune-upstream first. Document only real verified Rune limitations in your structured rune_issues, not missing APIs you merely failed to find.
- Report precise remaining gaps honestly; do not claim parity you did not implement/verify.
"""


def prompt(unit):
    return COMMON + unit["body"]


UNITS = [
    {
        "label": "canonical-query-core",
        "body": """
Ownership scope: crates/aw-app/src/canonical_queries.rs and crates/aw-app/examples/query_fixture.rs only.

Central has already implemented a first Rust port of upstream aw-server/aw-webui/src/queries.ts in canonical_queries.rs and integrated full_desktop_query. Your job is adversarial oracle validation and correction, not a greenfield rewrite.

Build a compact comparison harness using the already-installed upstream node_modules: bundle /Users/devin/repos/activitywatch-upstream/aw-server/aw-webui/src/queries.ts with its local esbuild into a temporary CJS file, generate upstream outputs for a matrix of representative inputs, and compare semantically/exactly against this Rust module through query_fixture.rs or additional temporary example modes. Cover at least: desktop with/without browsers, include_audible, always_active_pattern, stopwatch, category filters, semicolon-containing regexes, Android vs iOS vs keep_event_timestamps, empty AFK bucket, browser fork regex/exclusions, browser search escaping, editor/activity/browser-only/android-browser/category/analysis-context/multidevice/screentime helpers, and multidevice hostname suffix collisions.

Fix any real semantic mismatches inside canonical_queries.rs. Key order inside serialized JSON objects is not semantic if the query parser treats objects as data; document that rather than churning. Add regression tests inside canonical_queries.rs derived from upstream test expectations. Do not integrate further into api.rs; central owns integration.

Validate with cargo test -p aw-app canonical_queries and cargo check -p aw-app --lib when the shared tree compiles. Report exact remaining mismatches as gaps.
""",
    },
    {
        "label": "shell-lifecycle-tray",
        "body": """
Ownership scope: crates/aw-app/src/main.rs only.

Integrate the existing crates/aw-app/src/lifecycle.rs ModuleManager with the native Rune tray. Do not edit lifecycle.rs; treat its public API as the seam and report any missing capability precisely. Do not change headless scene behavior.

Required:
- discover aw-* watcher/module executables beside the app and in PATH using ModuleManager;
- add a Modules submenu to the tray with never-started modules as actions and started modules as checkbox items, grouped/sorted like aw-tauri where practical;
- toggle modules from tray menu events and refresh checkbox state as process events are polled;
- poll the manager without blocking the Rune frame loop;
- shut down managed modules when quitting the app;
- do not autostart watchers unless persisted configuration says so; if config is not yet available, discovery plus manual toggles is the correct milestone;
- keep headless snapshot/scene runs free of process spawning and tray side effects;
- handle duplicate/stale menu events and disappearing modules conservatively.

Rune tray API is in /Users/devin/repos/rune-upstream/crates/rune/src/tray.rs. Validate cargo check -p aw-app and, if practical, a non-invasive runtime smoke test that does not leave watcher processes running. No git mutation.
""",
    },
    {
        "label": "autostart-config-logging",
        "body": """
Ownership scope: crates/aw-app/src/autostart.rs only.

Implement platform autostart/login-item behavior for the Rust+Rune shell, using aw-tauri/src-tauri/src/autostart.rs, autostart_entry.rs, docs/autostart-detection-spec.md, config_edit.rs, dirs.rs, and logging.rs as oracle references.

Required:
- small public API: is_enabled, enable, disable, autostart_status/diagnostics;
- macOS LaunchAgent implementation using the correct per-user LaunchAgents plist, executable path resolution, load/unload or modern replacement behavior where appropriate;
- Linux XDG autostart desktop-entry implementation and detection of legacy/mismatched entries;
- Windows registry Run-key implementation behind cfg/windows with compile-safe structure (cannot execute here);
- preserve configured command arguments and packaged-vs-development path distinctions where upstream defines them;
- redact/avoid secrets and never write logs/config outside test tempdirs in tests.

Write pure tests for plist/desktop/registry-entry rendering and state detection using injected temp paths/injectable home/executable seams. Validate with cargo test -p aw-app autostart and cargo check -p aw-app --lib when the shared tree compiles.
""",
    },
    {
        "label": "input-watcher",
        "body": """
Ownership scope: crates/aw-watcher-input/** only.

Implement the upstream aw-watcher-input behavior as a complete Rust watcher crate. The upstream submodule is missing locally, so research the current ActivityWatch aw-watcher-input repository online if network access works; otherwise document that provenance gap and infer conservatively from aw-watcher-afk/window and ActivityWatch docs. Do not edit workspace Cargo.toml; it is already registered.

Required target behavior, insofar as upstream defines it: keyboard/mouse input event counting or activity detection, correct bucket type/data shape, polling/timeout configuration, heartbeat cadence, offline request queue/retry, exclusion/privacy behavior if any, logging, CLI flags/config behavior, and platform-specific backends. Reuse aw-client-rust queue/client patterns. Keep platform-specific code behind cfg and ensure macOS compilation; implement Linux/Windows structure even if untestable here.

Write unit tests for aggregation/state transitions/heartbeat decisions using injected clocks/input events, plus CLI/config parsing. Validate cargo test -p aw-watcher-input and cargo check -p aw-watcher-input. Report exact upstream facts you could not verify as gaps.
""",
    },
    {
        "label": "sync-integration",
        "body": """
Ownership scope: crates/aw-app/src/sync_integration.rs only.

Implement a Rune-app integration module for vendored vendor/aw-server-rust/aw-sync. Read that crate and upstream sync documentation first; do not invent a separate sync protocol.

Required:
- discover/read sync configuration using upstream-compatible config locations and shapes;
- start/sync-now semantics against configured remotes using aw-sync APIs where available;
- expose a small UI-consumable state machine: disabled/configured/running/success/error with timestamps and diagnostic messages;
- preserve multi-device identity and never mutate the datastore outside aw-sync/server public behavior;
- support cancellation/cleanup where the crate permits;
- tests using temp config/directories and local fake/in-process server endpoints where practical.

Do not edit settings UI or server code. Validate cargo test -p aw-app sync_integration and cargo check -p aw-app --lib when the shared tree compiles. Report any aw-sync API limitations precisely.
""",
    },
    {
        "label": "privacy-permissions",
        "body": """
Ownership scope: crates/aw-app/src/privacy.rs only.

Implement the upstream privacy/filtering/redaction model as a reusable Rust module. Read aw-webui privacy settings/components, watcher exclude-title/exclude-apps behavior, and aw-server settings behavior as oracle.

Required:
- represent privacy settings exactly, including redaction/exclusion patterns and defaults;
- apply title/app filtering consistently for display/query-facing watcher-independent UI behavior;
- helper behavior for watcher configuration generation/consumption where upstream exposes it;
- validation of regexes and safe fallback behavior;
- macOS permission guidance/state model for accessibility and screen recording, plus structured Linux Wayland/X11 and Windows capability notes (pure state/helpers only; no platform FFI required in this module);
- tests for exact redaction/exclusion behavior and malformed regex handling.

Do not edit settings UI or watchers. Validate cargo test -p aw-app privacy and cargo check -p aw-app --lib when the shared tree compiles.
""",
    },
    {
        "label": "packaging-assets",
        "body": """
Ownership scope: packaging/** and docs/packaging.md only (create them).

Design and implement local packaging scaffolding for the Rust+Rune ActivityWatch replacement across macOS, Windows, and Linux, using upstream activitywatch packaging, aw-tauri release config, and native watcher permission requirements as oracle.

Required:
- packaging layout for app binary, embedded server, watcher binaries, icons/assets, license notices;
- macOS bundle metadata/plist and entitlement/permission guidance;
- Linux desktop entry/AppImage-or-tar layout and X11/Wayland notes;
- Windows executable/installer layout and console-hiding notes;
- build scripts or Make-style commands that work locally where possible without uploading/signing;
- document what cannot be validated on this macOS VM;
- do not alter root build/workspace files; central session will integrate.

Validate scripts at least with shellcheck-style manual inspection/bash -n where applicable. Report exact gaps honestly.
""",
    },
]

async def run_unit(unit):
    return await agent(
        prompt(unit),
        # User explicitly approved same-VM agents: "Yes, use a shared-VM workflow".
        vm_mode="shared",
        phase="port",
        schema=SCHEMA,
        label=unit["label"],
    )

async def main():
    await register_workflow({
        "name": "activitywatch-rune-platform-parity",
        "description": "Shared-VM implementation of canonical queries, lifecycle, sync, privacy, input watcher, and packaging",
        "soft_time_limit_minutes": 45,
        "phases": [
            {
                "title": "port",
                "detail": "Implement disjoint platform/compatibility surfaces in the shared checkout",
                "labels": [u["label"] for u in UNITS],
            }
        ],
    })
    log(f"starting {len(UNITS)} disjoint platform parity units")
    results = await parallel([lambda u=u: run_unit(u) for u in UNITS])
    for unit, result in zip(UNITS, results):
        log(f"{unit['label']}: {result.get('status')} - {result.get('summary')}")

asyncio.run(main())
