import asyncio

REPO = "/Users/devin/repos/activitywatch-rune"
UPSTREAM_UI = "/Users/devin/repos/activitywatch-upstream/aw-server/aw-webui"
UPSTREAM_ROOT = "/Users/devin/repos/activitywatch-upstream"

COMMON = f"""
You are one shared-VM implementation agent working inside {REPO}, a local-only Rust + Rune 1:1 ActivityWatch port. The upstream oracle is {UPSTREAM_ROOT}; the web UI oracle is {UPSTREAM_UI}. The user's requirement is exact: port ActivityWatch into Rust + Rune, visually and behaviorally almost 1:1, do not leave features out, and document real Rune framework blockers. Do not upload anything, open PRs, or mutate git state.

Hard rules:
- Do not run git commit/push/branch/rebase/reset/clean or otherwise mutate git/session state.
- Do not edit files outside your assigned ownership. Shared agents are writing concurrently.
- Never rewrite a whole file when a focused edit works.
- Do not run repository-wide cargo fmt. You may run rustfmt only on files you own, and cargo check/test scoped to aw-app or the crate you own.
- Do not kill/restart existing processes or servers. Use isolated temporary ports/directories for tests.
- Keep upstream behavior as the oracle; inspect upstream source before inventing behavior.
- Prefer deep behavioral parity over cosmetic placeholder controls. If a Rune limitation is real, verify it minimally and report exact evidence; do not claim already-disproven limitations.
- At the end write a concise agent-specific note at docs/parity-notes/<your-agent-name>.md (this file is yours) and return structured output.

Validation baseline: the tree currently compiles. Preserve that as much as possible, but transient compile errors from other agents can occur while shared work is in flight. If a failure is clearly outside your files, identify it rather than fixing it.
"""

SCHEMA = {
    "type": "object",
    "properties": {
        "summary": {"type": "string"},
        "implemented": {"type": "array", "items": {"type": "string"}},
        "validation": {"type": "array", "items": {"type": "string"}},
        "remaining_gaps": {"type": "array", "items": {"type": "string"}},
        "files_changed": {"type": "array", "items": {"type": "string"}},
    },
    "required": ["summary", "implemented", "validation", "remaining_gaps", "files_changed"],
}

PROMPTS = {
"activity-views": COMMON + """
Your agent name is activity-views.
Ownership: crates/aw-app/src/pages/activity.rs and crates/aw-app/src/pages/activity/** only. Do not edit api.rs/model.rs/shared components.

Implement the upstream Activity custom-view system as faithfully as possible:
- server-persisted `views` setting loaded/saved through the existing server settings seam;
- desktop default views summary/window/browser/editor in upstream order and element composition;
- create/rename/remove views with stable IDs;
- edit mode with visualization add/remove/type selection, element ordering controls if drag-and-drop is unavailable, restore defaults, save/cancel, error and concurrency handling matching upstream semantics;
- custom visualization watcher/title flow;
- unknown/stale view IDs must not silently render the wrong view.
Use upstream src/stores/views.ts, src/views/activity/Activity.vue, ActivityView.vue and selectable visualization components as oracle. Preserve current visual polish. Add focused unit/headless-testable logic tests inside files you own where feasible. Report any behavior blocked by missing shared seams rather than editing those seams.
""",
"raw-data-depth": COMMON + """
Your agent name is raw-data-depth.
Ownership: crates/aw-app/src/pages/buckets.rs, bucket_detail.rs, stopwatch.rs and crates/aw-app/src/pages/buckets/**, crates/aw-app/src/pages/stopwatch/** only.

Audit and implement behavior/interaction completeness against upstream Buckets.vue, Bucket.vue, Stopwatch.vue and their components. Cover exact empty/loading/error states, bucket create/delete/import/export affordances, bucket detail event editing/creation/deletion/pagination/filtering/refresh, duration/timestamp handling, clipboard/copy behavior where present, stopwatch lifecycle/persistence/edit-stop behavior, keyboard focus/accessibility labels, and upstream toasts/errors represented suitably in native Rune. Preserve visual polish and existing oracle scenes. Use existing app state/API seams; do not edit shared files. Add focused tests in owned files where feasible. Report gaps that truly require shared API work.
""",
"query-search-dev-depth": COMMON + """
Your agent name is query-search-dev-depth.
Ownership: crates/aw-app/src/pages/query.rs, search.rs, dev.rs and crates/aw-app/src/pages/query/**, search/**, dev/** only.

Audit and implement behavior completeness against upstream QueryExplorer.vue, Search.vue, Dev.vue and supporting components/stores. Cover saved query list/new/save/delete/cancel/error states, timeperiod parsing and exact editor/query result behavior, query output rendering, search filters/results/deep links, devtools endpoints/error handling, keyboard/focus/accessibility semantics, loading/empty/error states. Preserve visual polish. Use existing API/state seams; do not edit shared files. Add focused tests in owned files where feasible and report true shared seams rather than editing them.
""",
"analysis-depth": COMMON + """
Your agent name is analysis-depth.
Ownership: crates/aw-app/src/pages/timeline.rs, trends.rs, timespiral.rs, graph.rs and crates/aw-app/src/pages/timeline/** only.

Audit and implement behavior completeness against upstream Timeline.vue, Trends.vue, Timespiral.vue, Graph.vue and their visualization components. Cover timeline/list modes, event filtering/editing/deletion/save behavior, category query fallbacks, swimlane/group controls, zoom/pan/range synchronization, trends period navigation/data selection, timespiral date/data interaction, graph controls and exact empty/loading/error states. Preserve visual polish. Note: upstream Calendar is inside aw-devonly and hidden in production; do not prioritize it over production-visible behavior. Use existing seams only. Add focused tests in owned files where feasible and report true shared gaps.
""",
"productivity-settings-depth": COMMON + """
Your agent name is productivity-settings-depth.
Ownership: crates/aw-app/src/pages/home.rs, settings.rs, category_builder.rs, report.rs, work_report.rs, billing.rs, alerts.rs, ai_summary.rs and crates/aw-app/src/pages/settings/** only.

Audit and implement behavior completeness against upstream Home.vue, Settings views, CategoryBuilder/CategorySettings, Report, WorkReport, Billing, Alerts and AI summary/summary-related upstream behavior. Cover server settings persistence and rollback/error states, category rule validation/test behavior, exact period/date/data controls, export/copy/download interactions, settings validation and reset/restore behavior, supporter/privacy/update-related visible state where already represented, keyboard/focus/accessibility semantics. Preserve visual polish and fixture rendering. Use existing seams only. Add focused tests in owned files where feasible and report true shared gaps.
""",
"query-host-backend": COMMON + """
Your agent name is query-host-backend.
Ownership: crates/aw-app/src/canonical_queries.rs, api.rs, model.rs, fixtures.rs, crates/aw-app/tests/** only. Do not edit page files.

Audit and correct host/multidevice/query/data-loading semantics against upstream webui query generation, stores/buckets, activity store and server behavior. Cover host selector behavior, unknown host/device_id handling, browser bucket unions and empty-array JavaScript truthiness exactly, editor bucket selection, Android/iOS type differences, stopwatch inclusion, canonical query timeperiod construction, uncategorized/category filtering, settings loading, and failure/retry behavior. Strengthen black-box tests against the embedded vendored server where feasible. Preserve existing exact canonical query tests. Do not implement UI; report exact UI-facing state/seam requirements in your note.
""",
"updater-module": COMMON + """
Your agent name is updater-module.
Ownership: crates/aw-app/src/updater.rs (new), crates/aw-app/src/app_config.rs, packaging/scripts/** and packaging/tests/** only. Do not wire into main.rs/tray/shell because central integration owns those shared files.

Implement a standalone upstream-compatible updater core based on aw-tauri: release metadata retrieval, version comparison, update availability state, signature/public-key verification shape, download/progress/error modeling, platform artifact selection, install/restart decision model, disabled/testing/self-update configuration behavior, and packaging integration implications. Use dependency-light testable design with mocked transport/fixtures. Do not actually auto-install or restart anything. Update packaging validation only if updater packaging requirements change. Report the precise central wiring points and any upstream details that cannot be implemented safely.
""",
"watcher-platform-depth": COMMON + """
Your agent name is watcher-platform-depth.
Ownership: crates/aw-watcher-afk/**, crates/aw-watcher-window/**, crates/aw-watcher-input/** only. You may create docs/parity-notes/watcher-platform-depth.md but no other docs.

Audit watcher behavior deeply against upstream aw-watcher-afk, aw-watcher-window, aw-watcher-input and vendored awatcher. Implement missing observable semantics inside the native watchers: exact heartbeat/pulsetime edge cases, bucket IDs/client names, offline queue behavior through the vendored client, platform fallback behavior, permission error surfacing, logging, shutdown/signals, timezone/timestamp/duration invariants, and Linux awatcher interoperability expectations. Do not edit shared app/lifecycle code. Strengthen unit/integration tests that do not require OS accessibility permissions. Report exact runtime permission/platform matrix gaps and central lifecycle integration needs.
""",
}

async def run_agent(name):
    return await agent(
        PROMPTS[name],
        phase="implement",
        schema=SCHEMA,
        label=name,
        # User explicitly approved: "Yes, use a shared-VM workflow".
        vm_mode="shared",
        soft_time_limit_minutes=45,
    )

async def main():
    await register_workflow({
        "name": "hard-parity-depth",
        "description": "Implement deepest remaining ActivityWatch behavior gaps in disjoint Rust+Rune areas",
        "product": "local Rust + Rune ActivityWatch replacement",
        "soft_time_limit_minutes": 45,
        "phases": [{
            "title": "implement",
            "detail": "shared-VM agents implement disjoint backend, watcher, updater, and UI-depth units",
            "count": len(PROMPTS),
            "labels": sorted(PROMPTS),
        }],
    })
    names = sorted(PROMPTS)
    results = await parallel([lambda name=name: run_agent(name) for name in names])
    for name, result in zip(names, results):
        log(f"{name}: {result.get('summary', 'completed')}")

asyncio.run(main())
