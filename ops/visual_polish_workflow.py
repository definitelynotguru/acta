import asyncio

SCHEMA = {
    "type": "object",
    "properties": {
        "status": {"type": "string"},
        "summary": {"type": "string"},
        "files": {"type": "array", "items": {"type": "string"}},
        "before_after": {"type": "array", "items": {"type": "string"}},
        "gaps": {"type": "array", "items": {"type": "string"}},
        "rune_issues": {"type": "array", "items": {"type": "string"}},
    },
    "required": ["status", "summary", "files", "before_after", "gaps", "rune_issues"],
}

COMMON = """
You are one shared-VM visual-parity implementation agent in /Users/devin/repos/activitywatch-rune, a LOCAL-ONLY Rust + Rune port of ActivityWatch. The user requires near-identical upstream visuals, not merely the same features. Do not upload anything, create a PR, push, or mutate git.

Hard coordination rules:
- Edit ONLY files inside your assigned ownership scope. Never edit root Cargo files, crates/aw-app/Cargo.toml, lib.rs, main.rs, fixtures.rs, routes.rs, pages/mod.rs, server.rs, docs/parity-matrix.md, or another agent's files.
- No git mutation: do not commit, push, branch, rebase, reset, or clean. Do not kill/restart existing processes. Do not run repository-wide cargo fmt.
- Other agents are editing disjoint files concurrently. Compile errors outside your scope are not yours.
- Oracle screenshots are docs/oracle-screenshots/*.png (1280x900), covering home, activity, buckets, bucket-detail, timeline, trends, report, query, alerts, timespiral, settings, category-builder, stopwatch, work-report, billing, ai-summary, search, graph, dev, and not-found. Render your scenes headlessly, normalize mentally for Rune's 2x output, inspect side by side, and iterate on spacing, typography, control dimensions, alignment, colors, borders, icons/glyph choices, empty states, and visualization geometry.
- Use upstream Vue/Bootstrap sources in /Users/devin/repos/activitywatch-upstream/aw-server/aw-webui as the behavioral and visual oracle. Measure actual oracle pixels in the screenshots where useful.
- Do not stop at 'close enough' if a concrete visible mismatch remains in your assigned static scene. Preserve behavior while polishing.
- If you suspect a Rune limitation, verify the API in /Users/devin/repos/rune-upstream before reporting it. Most layout/typography gaps are implementation gaps, not Rune bugs.
- Validate cargo check -p aw-app --lib when possible. Render assigned scenes with cargo run -p aw-app -- --server http://127.0.0.1:15611 --scene SCENE --snap /tmp/aw-polish-SCENE.png.
- Report precise remaining visual gaps honestly.
"""

def prompt(body):
    return COMMON + body

async def run(body, phase, label):
    return await agent(
        prompt(body),
        # User explicitly approved same-VM agents: "Yes, use a shared-VM workflow".
        vm_mode="shared",
        phase=phase,
        schema=SCHEMA,
        label=label,
        soft_time_limit_minutes=45,
    )

async def main():
    await register_workflow({
        "name": "activitywatch-rune-visual-parity",
        "description": "Shared-VM visual oracle polish across shell, typography, and disjoint page groups",
        "soft_time_limit_minutes": 45,
        "phases": [
            {"title": "foundation", "detail": "Bootstrap-like typography and shell metrics", "labels": ["shell-typography"]},
            {"title": "pages", "detail": "Scene-by-scene visual polish", "labels": [
                "activity-visual", "raw-data-visual", "query-search-visual",
                "analysis-visual", "productivity-settings-visual",
            ]},
        ],
    })

    # shell-typography completed substantial shell.rs/theme.rs work but exited
    # without submitting its schema. Central inspection/compile validation keeps
    # that shared-tree result and avoids re-running a duplicate foundation pass.
    foundation = {
        "status": "recovered",
        "summary": "central recovered completed shell/typography edits after missing structured output",
    }

    units = [
        ("activity-visual", """
Ownership scope: crates/aw-app/src/pages/activity.rs, crates/aw-app/src/pages/activity/**, and crates/aw-app/src/visualizations/summary.rs only.

Polish scene `activity` against docs/oracle-screenshots/activity.png using the deterministic fixture. Adopt the new theme type tokens where appropriate. Focus on: title/date/time-active hierarchy, period/filter controls and date input, tabs, summary list row typography/truncation/bar geometry/colors, timeline axis/grid/tick labels/bar positioning, category tree indentation/percent alignment, sunburst size/colors/labels, card spacing, and empty/loading states. Preserve canonical query data consumption and interactions.
"""),
        ("raw-data-visual", """
Ownership scope: crates/aw-app/src/pages/buckets.rs and crates/aw-app/src/pages/bucket_detail.rs only.

Polish scenes `buckets` and `bucket-detail` against docs/oracle-screenshots/buckets.png and bucket-detail.png. Adopt the new theme type tokens. Focus on host/group headers, device icons/badges, alerts, table row density, monospace ids/timestamps, kebab menus, import/export cards, empty states, buttons, modal geometry, and exact Bootstrap-like spacing/colors. Preserve import/export/delete/editor behavior.
"""),
        ("query-search-visual", """
Ownership scope: crates/aw-app/src/pages/query.rs, crates/aw-app/src/pages/query/**, crates/aw-app/src/pages/search.rs, and crates/aw-app/src/pages/dev.rs only.

Polish scenes `query`, `search`, and `dev` against oracle screenshots. Adopt the new theme type tokens. Focus on form labels/control heights/date segment formatting, saved-query row, code editor font/spacing/border, buttons, result count, visualization select, event table heading/empty state, search options/results/cards, spacing, and exact copy. Preserve query execution/saved-query/search behavior.
"""),
        ("analysis-visual", """
Ownership scope: crates/aw-app/src/pages/timeline.rs, crates/aw-app/src/pages/timeline/**, crates/aw-app/src/pages/trends.rs, crates/aw-app/src/pages/timespiral.rs, and crates/aw-app/src/pages/graph.rs only.

Polish scenes `timeline`, `trends`, `timespiral`, and `graph` against oracle screenshots. Adopt the new theme type tokens. Focus on controls/card hierarchy, empty zero-event states, axes/grid/legend/swimlane geometry, stat cards, stacked chart proportions/labels, timespiral rings/clock labels, graph controls/canvas spacing, and Bootstrap typography/colors. Preserve interactions and query behavior.
"""),
        ("productivity-settings-visual", """
Ownership scope: crates/aw-app/src/pages/home.rs, crates/aw-app/src/pages/settings.rs, crates/aw-app/src/pages/settings/**, crates/aw-app/src/pages/category_builder.rs, crates/aw-app/src/pages/stopwatch.rs, crates/aw-app/src/pages/stopwatch/**, crates/aw-app/src/pages/report.rs, crates/aw-app/src/pages/work_report.rs, crates/aw-app/src/pages/billing.rs, crates/aw-app/src/pages/alerts.rs, and crates/aw-app/src/pages/ai_summary.rs only.

Polish scenes `home`, `settings`, `stopwatch`, `report`, `work-report`, `billing`, `alerts`, `ai-summary`, and `category-builder` against oracle screenshots. Category Builder has a known substantive mismatch: upstream standalone `settings/CategoryBuilder.vue` is titled "Categorization helper", shows search options/hostname/range, uses second-based row text like `word (3000s)`, uses New rule/Append rule/Ignore/Show events ordering and modal-based category editing, and does NOT render the settings category editor inline. Treat the current upstream Vue file as oracle, not older assumptions. Adopt the new theme type tokens. Focus on supporter nudge, home wrapping/columns/bullets/footer spacing (replace the per-word wrapping workaround with Rune `Link` byte ranges/`El::link` where feasible), settings nav/rows/controls/toggles/inputs, category tree colors/rules/buttons, stopwatch input/button/history empty state, and shared productivity control dimensions. Preserve server settings writes, category behavior, nudge persistence, exports, and API behavior.
"""),
    ]

    results = await parallel([lambda u=u: run(u[1], "pages", u[0]) for u in units])
    log(f"foundation: {foundation.get('status')} - {foundation.get('summary')}")
    for (label, _), result in zip(units, results):
        log(f"{label}: {result.get('status')} - {result.get('summary')}")

asyncio.run(main())
