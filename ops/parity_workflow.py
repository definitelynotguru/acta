import asyncio

SCHEMA = {
    "type": "object",
    "properties": {
        "status": {"type": "string"},
        "summary": {"type": "string"},
        "files": {"type": "string"},
        "gaps": {"type": "string"},
        "rune_issues": {"type": "string"},
    },
    "required": ["status", "summary", "files", "gaps", "rune_issues"],
}

COMMON = """
You are one shared-VM implementation agent in a fan-out porting ActivityWatch to Rust + Rune.

User requirement, verbatim: "It should've been a 1:1 port into Rust & Rune. Should look almost 1:1 visually aswell. Don't leave anything out. If you run into issues with Rune, Document them as we can open issues on their GitHub repo."

Repository to edit: /Users/devin/repos/activitywatch-rune
Upstream reference: /Users/devin/repos/activitywatch-upstream
Upstream web UI: /Users/devin/repos/activitywatch-upstream/aw-server/aw-webui/src
Oracle server: http://127.0.0.1:15611
Oracle screenshots: /Users/devin/repos/activitywatch-rune/docs/oracle-screenshots
Rune revision: 76271df103869e47017b6a0a32879c745e18b0ff

Hard coordination rules:
- Edit ONLY files inside your assigned ownership scope. Never edit Cargo.toml, lib.rs, shell.rs, theme.rs, fixtures.rs, routes.rs, pages/mod.rs, server.rs, docs/parity-matrix.md, or another agent's files.
- No git mutation: do not commit, push, branch, rebase, reset, or clean. Do not kill/restart existing processes. Do not run repository-wide cargo fmt.
- Create private helper modules only under your assigned page/crate directory.
- First inspect the exact upstream Vue/TypeScript/Python/Rust implementation. Port behavior and visible copy closely; do not invent a different design.
- Use the existing AppState/pages/<module>::State field for persistent page state. Do not require central registration changes.
- Validate with cargo check for the affected package. If a failure is outside your ownership scope, report it rather than editing that file.
- Render assigned scenes headlessly and inspect the PNG. Example:
  cargo run -p aw-app -- --server http://127.0.0.1:15611 --scene SCENE --snap /tmp/aw-rune-SCENE.png
  Compare with the matching oracle screenshot and iterate once if time permits.
- Document only real verified Rune framework limitations in a file you own under docs/rune-issues/. Verify the API really is absent first. Missing port features are implementation gaps, not Rune issues.
- Report exact files changed, implemented behavior, remaining gaps, and verified Rune issues. Use status "done" only when your assigned scope compiles and the main behaviors are implemented; otherwise use "partial".
"""

def prompt(unit, owned, upstream, scenes, details):
    return COMMON + f"""
Assignment: {unit}
Exclusive ownership: {owned}
Primary upstream references: {upstream}
Headless scenes: {scenes}

Detailed expectations:
{details}
"""

UNITS = [
    ("activity-page", "ultra", 55, prompt(
        "Activity page and summary visualizations",
        "crates/aw-app/src/pages/activity.rs, crates/aw-app/src/pages/activity/**, docs/rune-issues/activity.md",
        "views/activity/**, visualizations/**, components/Selectable*.vue, queries.ts, util/color.ts, util/time.ts",
        "activity",
        "Port title/date/host/active time, period controls, date navigation, filters/refresh, today ruler, Summary/Window/Browser/Editor tabs, New view, top applications/titles/categories, category tree, timeline barchart, and sunburst. Use vendored aw-client-rust canonical query behavior where practical. Preserve colors, spacing, durations, limits, show-more behavior, loading/error/empty states, and interactions. Use pages::activity::State only."
    )),
    ("raw-data-pages", "normal", 40, prompt(
        "Raw Data buckets pages",
        "crates/aw-app/src/pages/buckets.rs, crates/aw-app/src/pages/buckets/**, crates/aw-app/src/pages/bucket_detail.rs, crates/aw-app/src/pages/bucket_detail/**, docs/rune-issues/raw-data.md",
        "views/Buckets.vue, views/Bucket.vue, components/ImportExport.vue, components/EventTable.vue, components/EditableBucket.vue",
        "buckets and bucket-detail",
        "Port host grouping, bucket rows, updated times, detail navigation/actions, import/export panel, event table pagination/expansion, timestamps/durations/data, metadata, edit/delete behavior. Implement import/export through the server API. Verify and document file-picker/drag-drop limitations only after checking Rune APIs."
    )),
    ("query-search-dev", "ultra", 45, prompt(
        "Query Explorer, Search, and Dev pages",
        "crates/aw-app/src/pages/query.rs, crates/aw-app/src/pages/query/**, crates/aw-app/src/pages/search.rs, crates/aw-app/src/pages/search/**, crates/aw-app/src/pages/dev.rs, crates/aw-app/src/pages/dev/**, docs/rune-issues/query-search.md",
        "views/QueryExplorer.vue, views/Search.vue, views/Dev.vue, components/QueryExplorer*.vue, components/EventTable.vue, queries.ts",
        "query, search, dev",
        "Port saved query select/save/rename/delete, date inputs, editor, execution, count, result/event rendering, errors, and upstream default query. Port Search inputs/filters/results. Port Dev content. Use rune-kit inputs/selects where useful while matching Bootstrap visuals."
    )),
    ("analysis-pages", "ultra", 50, prompt(
        "Timeline, Trends, Timespiral, and Graph pages",
        "crates/aw-app/src/pages/timeline.rs, crates/aw-app/src/pages/timeline/**, crates/aw-app/src/pages/trends.rs, crates/aw-app/src/pages/trends/**, crates/aw-app/src/pages/timespiral.rs, crates/aw-app/src/pages/timespiral/**, crates/aw-app/src/pages/graph.rs, crates/aw-app/src/pages/graph/**, docs/rune-issues/analysis-viz.md",
        "views/Timeline.vue, views/Trends.vue, views/Timespiral.vue, views/Graph.vue, visualizations/timeline*, visualizations/timespiral*, visualizations/graph*",
        "timeline, trends, timespiral, graph",
        "Port layouts, controls, empty/loading states, and visualization behavior. Implement GPU Shape/canvas visualizations natively with exact colors/time formatting. Do not leave placeholders. Reproduce as much as possible before claiming a Rune limitation."
    )),
    ("productivity-pages", "normal", 40, prompt(
        "Stopwatch, Report, Work Report, Billing, Alerts, and AI Summary pages",
        "crates/aw-app/src/pages/stopwatch.rs, crates/aw-app/src/pages/stopwatch/**, crates/aw-app/src/pages/report.rs, crates/aw-app/src/pages/report/**, crates/aw-app/src/pages/work_report.rs, crates/aw-app/src/pages/work_report/**, crates/aw-app/src/pages/billing.rs, crates/aw-app/src/pages/billing/**, crates/aw-app/src/pages/alerts.rs, crates/aw-app/src/pages/alerts/**, crates/aw-app/src/pages/ai_summary.rs, crates/aw-app/src/pages/ai_summary/**, docs/rune-issues/productivity-pages.md",
        "views/Stopwatch.vue, views/Report.vue, views/WorkReport.vue, views/Billing.vue, views/Alerts.vue, views/ai/**, components/Stopwatch*.vue, components/Report*.vue",
        "stopwatch, report, work-report, billing, alerts, ai-summary",
        "Port content, controls, state, and visible behavior. Stopwatch must implement upstream event creation behavior using the API, not a mock. Reports use real bucket/query data. Premium/upsell/support copy matches upstream. Alerts/AI summary preserve unavailable-provider behavior."
    )),
    ("settings-categories-home", "ultra", 50, prompt(
        "Settings, Category Builder, and Home polish",
        "crates/aw-app/src/pages/settings.rs, crates/aw-app/src/pages/settings/**, crates/aw-app/src/pages/category_builder.rs, crates/aw-app/src/pages/category_builder/**, crates/aw-app/src/pages/home.rs, crates/aw-app/src/pages/home/**, docs/rune-issues/settings-home.md",
        "views/settings/**, views/CategoryBuilder.vue, views/Home.vue, components/Category*.vue, components/Settings*.vue, util/classes.ts",
        "settings, category-builder, home",
        "Port every settings group: general, appearance/theme, categorization, privacy, developer, notifications; read/write server settings. Port category tree/rules/color editing. Polish Home exact copy/layout/wrapping/links. Report any needed central runtime-theme seam rather than editing central files."
    )),
    ("window-watcher", "ultra", 45, COMMON + """
Assignment: full window watcher parity.
Exclusive ownership: crates/aw-watcher-window/**, docs/rune-issues/window-watcher.md
Primary upstream references: /Users/devin/repos/activitywatch-upstream/aw-watcher-window/aw_watcher_window/**

Detailed expectations:
- Compare every CLI flag, config key, default, polling/error behavior, exclusion semantics, privacy filter, research mode, macOS strategy behavior, title/url/incognito fields, platform backend selection, and parent-death behavior.
- Implement everything technically possible in Rust using active-win-pos-rs and focused platform additions. Preserve exact heartbeat queue semantics, especially pulsetime zero after excluded apps.
- Add tests for pure/extractable behavior. Validate cargo test/check for aw-watcher-window. Report platform gaps explicitly.
"""),
    ("afk-watcher", "ultra", 45, COMMON + """
Assignment: full AFK watcher parity.
Exclusive ownership: crates/aw-watcher-afk/**, docs/rune-issues/afk-watcher.md
Primary upstream references: /Users/devin/repos/activitywatch-upstream/aw-watcher-afk/aw_watcher_afk/**

Detailed expectations:
- Compare every CLI flag, config key, timeout/poll defaults, transition timestamps, +1ms paired heartbeat behavior, screen lock/unlock handling, logging, error handling, and parent-death behavior.
- Implement real screen lock detection on macOS at minimum and preserve exact state machine semantics. Add tests for pure/extractable behavior. Validate cargo test/check for aw-watcher-afk. Do not leave is_screen_locked as unconditional false without explicitly reporting it incomplete.
"""),
]

async def run_unit(unit):
    label, mode, minutes, text = unit
    try:
        result = await agent(
            text,
            phase="port",
            schema=SCHEMA,
            label=label,
            mode=mode,
            # User explicitly approved same-VM agents: "Yes, use a shared-VM workflow".
            vm_mode="shared",
            soft_time_limit_minutes=minutes,
        )
        log(f"{label}: {result['status']} - {result['summary']}")
        return result
    except Exception as err:
        log(f"{label}: failed - {err}")
        return {"status": "failed", "summary": str(err), "files": "", "gaps": "agent failed", "rune_issues": ""}

async def main():
    await register_workflow({
        "name": "activitywatch-rune-parity-fanout",
        "description": "Parallel shared-VM implementation of disjoint ActivityWatch Rune parity surfaces",
        "product": "Local ActivityWatch Rust+Rune port",
        "subscribe": "none",
        "soft_time_limit_minutes": 45,
        "phases": [{
            "title": "port",
            "detail": "Implement disjoint UI and watcher parity surfaces without touching shared integration files",
            "count": len(UNITS),
            "labels": [u[0] for u in UNITS],
        }],
    })
    log(f"starting {len(UNITS)} disjoint parity units")
    results = await parallel([(lambda u=u: run_unit(u)) for u in UNITS])
    done = sum(1 for r in results if r.get("status") == "done")
    failed = sum(1 for r in results if r.get("status") == "failed")
    log(f"fanout complete: {done} done, {failed} failed, {len(results) - done - failed} other")

asyncio.run(main())
