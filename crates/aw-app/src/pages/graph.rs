use std::collections::HashMap;

use crate::theme::awtype as type_;
use aw_models::Event;
use chrono::{Local, NaiveDate, TimeZone, Utc};
use rune::{
    Color, Cx, El, Latest, LineCap, Shape, TextEdit, Tx, canvas, col, el, icon, row, spacer, text,
    text_input,
};

use crate::AppState;
use crate::model::{Load, event_seconds};
use crate::pages::timeline::viz::{
    ANGLE_DOUBLE_DOWN_ICON, ANGLE_DOUBLE_UP_ICON, SEARCH_ICON, button_dark, category_color,
    checkbox_row, danger_alert, select_menu, warning_alert,
};
use crate::shell::{page_card, page_title, section_title};
use crate::theme::{AwTheme, rgb};

pub struct State {
    pub max_depth_edit: TextEdit,
    pub exclude_uncategorized: bool,
    pub show_options: bool,
    pub generated: bool,
    pub host_index: usize,
    pub start_edit: TextEdit,
    pub stop_edit: TextEdit,
    pub filter_afk: bool,
    pub graph_width: f32,
    /// Result snapshot produced by the last Generate press. Inputs do not re-query or
    /// re-render the graph by themselves, matching Graph.vue's snapshot semantics.
    pub events: Vec<Event>,
    pub nodes: Vec<GNode>,
    pub links: Vec<GLink>,
    pub query_time_seconds: f64,
    pub error: Option<String>,
    pub drag_origin: Option<(usize, f32, f32)>,
    /// Current force-simulation energy. Kept outside the worker snapshot so input handlers can
    /// reheat the already-rendered arrangement exactly like d3's `alphaTarget(0.3).restart()`.
    pub physics_alpha: f32,
    pub zoom: f32,
    pub pan_x: f32,
    pub pan_y: f32,
    pub pan_origin: Option<(f32, f32)>,
    pub loader: Latest<(Vec<Event>, Vec<GNode>, Vec<GLink>, f64, Option<String>)>,
}

impl Default for State {
    fn default() -> Self {
        let today = Local::now().date_naive();
        Self {
            max_depth_edit: TextEdit::new("3"),
            exclude_uncategorized: false,
            show_options: false,
            generated: false,
            host_index: 0,
            start_edit: TextEdit::new(
                (today - chrono::Duration::days(1))
                    .format("%Y-%m-%d")
                    .to_string(),
            ),
            stop_edit: TextEdit::new(
                (today + chrono::Duration::days(1))
                    .format("%Y-%m-%d")
                    .to_string(),
            ),
            filter_afk: true,
            graph_width: 0.0,
            events: Vec::new(),
            nodes: Vec::new(),
            links: Vec::new(),
            query_time_seconds: 0.0,
            error: None,
            drag_origin: None,
            physics_alpha: 0.0,
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
            pan_origin: None,
            loader: Latest::default(),
        }
    }
}

#[derive(Clone)]
pub struct GNode {
    label: String,
    title: String,
    color: Color,
    seconds: f64,
    radius: f32,
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
}

#[derive(Clone)]
pub struct GLink {
    source: usize,
    target: usize,
    value: usize,
}

fn parse_date(value: &str, _end: bool) -> Option<chrono::DateTime<Utc>> {
    let date = NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d").ok()?;
    // HTML date inputs produce midnight at the typed date; the upstream stop date is
    // tomorrow midnight by default rather than end-of-day.
    let naive = date.and_hms_opt(0, 0, 0)?;
    Some(
        Local
            .from_local_datetime(&naive)
            .single()?
            .with_timezone(&Utc),
    )
}

fn graph_hosts(core: &crate::model::CoreData) -> Vec<String> {
    // QueryOptions.vue applies preferKnownHostnames to bucketsStore.hosts: the
    // upstream ranked host order, with unknown moved behind every real host.
    let mut hosts = core.hostnames();
    if hosts.iter().any(|host| host != "unknown") {
        let unknowns = hosts
            .iter()
            .filter(|host| *host == "unknown")
            .cloned()
            .collect::<Vec<_>>();
        hosts.retain(|host| host != "unknown");
        hosts.extend(unknowns);
    }
    hosts
}

fn event_category(event: &Event) -> Vec<String> {
    event
        .data
        .get("$category")
        .and_then(serde_json::Value::as_array)
        .map(|parts| {
            parts
                .iter()
                .filter_map(|part| part.as_str().map(str::to_string))
                .collect::<Vec<_>>()
        })
        .filter(|parts| !parts.is_empty())
        .unwrap_or_else(|| vec!["Uncategorized".into()])
}

fn graph_desktop_params(
    core: &crate::model::CoreData,
    hostname: &str,
    filter_afk: bool,
    classes: Vec<(Vec<String>, serde_json::Value)>,
    filter_categories: Vec<Vec<String>>,
) -> crate::canonical_queries::DesktopQueryParams {
    let bid_window = crate::model::buckets_window(&core.buckets, hostname)
        .first()
        .cloned()
        .unwrap_or_else(|| format!("aw-watcher-window_{hostname}"));
    let bid_afk = crate::model::buckets_afk(&core.buckets, hostname)
        .first()
        .cloned()
        .unwrap_or_else(|| format!("aw-watcher-afk_{hostname}"));
    crate::canonical_queries::DesktopQueryParams {
        bid_window,
        bid_afk,
        filter_afk,
        // Graph.vue calls canonicalEvents directly and, unlike Activity, does
        // not pass the settings' always-active pattern.
        always_active_pattern: None,
        base: crate::canonical_queries::BaseQueryParams {
            categories: Some(classes),
            filter_categories,
            bid_browsers_omitted: true,
            ..Default::default()
        },
    }
}

/// Execute Graph.vue's canonical-events query for the selected arbitrary date range and
/// snapshot the resulting graph. CoreData only carries the current Activity day, so the
/// graph cannot correctly use that cache for its user-selected range.
pub fn generate_graph_query(s: &mut AppState) {
    let prepared = {
        let Some(core) = (match &s.core {
            Load::Ready(core) => Some(core),
            _ => None,
        }) else {
            s.pages.graph.loader.cancel();
            s.pages.graph.error = Some("Activity data is still loading.".into());
            return;
        };
        let hosts = graph_hosts(core);
        let hostname = hosts
            .get(s.pages.graph.host_index)
            .or_else(|| hosts.first())
            .cloned()
            .unwrap_or_else(|| core.hostname.clone());
        let (Some(start), Some(stop)) = (
            parse_date(&s.pages.graph.start_edit.text, false),
            parse_date(&s.pages.graph.stop_edit.text, true),
        ) else {
            s.pages.graph.loader.cancel();
            s.pages.graph.error = Some("Invalid date range".into());
            return;
        };
        let classes = crate::api::classes_for_query_from_settings(&core.settings);
        let filter_categories = if s.pages.graph.exclude_uncategorized {
            classes.iter().map(|(path, _)| path.clone()).collect()
        } else {
            Vec::new()
        };
        let params = graph_desktop_params(
            core,
            &hostname,
            s.pages.graph.filter_afk,
            classes,
            filter_categories,
        );
        let code = format!(
            "{}; RETURN = events;",
            crate::canonical_queries::canonical_events(
                crate::canonical_queries::CanonicalQueryParams::Desktop(&params)
            )
        );
        let query = crate::canonical_queries::querystr_to_array(&code)
            .iter()
            .map(|statement| statement.replace('\n', " "))
            .collect::<Vec<_>>()
            .join("\n");
        let cats = crate::pages::timeline::viz::categories(&core.settings);
        let max_depth = s
            .pages
            .graph
            .max_depth_edit
            .text
            .trim()
            .parse::<usize>()
            .unwrap_or(3)
            .max(1);
        (query, start, stop, cats, max_depth)
    };
    let (query, start, stop, cats, max_depth) = prepared;
    let exclude_uncategorized = s.pages.graph.exclude_uncategorized;
    let request_failed =
        crate::i18n::tr(&crate::effective_locale(s), "common.requestFailed").to_string();
    // Graph.vue leaves the previous events/graphdata in place while a
    // replacement request is searching; only its answer replaces or clears them.
    s.pages.graph.error = None;
    s.pages.graph.zoom = 1.0;
    s.pages.graph.pan_x = 0.0;
    s.pages.graph.pan_y = 0.0;
    s.pages.graph.pan_origin = None;
    s.pages.graph.loader.request(
        (
            s.server_url.clone(),
            query,
            start,
            stop,
            cats,
            max_depth,
            exclude_uncategorized,
            request_failed,
        ),
        |(
            server_url,
            query,
            start,
            stop,
            cats,
            max_depth,
            exclude_uncategorized,
            request_failed,
        )| {
            let query_started = std::time::Instant::now();
            match crate::api::query(&server_url, &query, vec![(start, stop)]) {
                Ok(mut results) => {
                    let result = if results.is_empty() {
                        serde_json::Value::Array(Vec::new())
                    } else {
                        results.remove(0)
                    };
                    let mut events = result
                        .as_array()
                        .map(|items| {
                            items
                                .iter()
                                .filter_map(|item| {
                                    serde_json::from_value::<Event>(item.clone()).ok()
                                })
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    events.sort_by_key(|event| event.timestamp);
                    events.reverse();
                    let categorized = events
                        .iter()
                        .cloned()
                        .map(|event| {
                            let category = event_category(&event);
                            (event, category)
                        })
                        .collect::<Vec<_>>();
                    let (mut nodes, links) =
                        generate_graph(&categorized, max_depth, exclude_uncategorized, &cats);
                    // ForceGraph.vue's simulation is live, but the final rendered geometry is a
                    // stable node layout. Bake one canonical 640px-wide layout into the snapshot
                    // so drag edits persist across unrelated frame rebuilds.
                    layout_graph(&mut nodes, &links, 640.0);
                    (
                        events,
                        nodes,
                        links,
                        query_started.elapsed().as_secs_f64(),
                        None,
                    )
                }
                Err(err) => (
                    Vec::new(),
                    Vec::new(),
                    Vec::new(),
                    query_started.elapsed().as_secs_f64(),
                    Some(if err.is_empty() { request_failed } else { err }),
                ),
            }
        },
    );
}

fn generate_graph(
    events: &[(Event, Vec<String>)],
    max_depth: usize,
    exclude_uncat: bool,
    cats: &[crate::pages::timeline::viz::CategoryDef],
) -> (Vec<GNode>, Vec<GLink>) {
    let mut clipped = Vec::new();
    for (event, category) in events {
        let mut category = category.clone();
        category.truncate(max_depth.max(1));
        if category.is_empty() {
            category.push("Uncategorized".into());
        }
        if exclude_uncat && category.first().is_some_and(|part| part == "Uncategorized") {
            continue;
        }
        // Upstream calls get_category_color after depth truncation, so a deep child
        // clipped to its parent takes the parent's color rather than the child's.
        let color = category_color(&category, cats);
        clipped.push((event.clone(), category, color));
    }

    let mut indexes = HashMap::<String, usize>::new();
    let mut nodes = Vec::<GNode>::new();
    for (_event, category, color) in &clipped {
        let id = serde_json::to_string(category).unwrap_or_else(|_| category.join(" > "));
        if indexes.contains_key(&id) {
            continue;
        }
        let index = nodes.len();
        indexes.insert(id.clone(), index);
        nodes.push(GNode {
            label: category.last().cloned().unwrap_or_default(),
            title: category.join(" > "),
            color: *color,
            seconds: 0.0,
            radius: 4.0,
            x: 0.0,
            y: 0.0,
            vx: 0.0,
            vy: 0.0,
        });
    }
    for (event, category, _color) in &clipped {
        let id = serde_json::to_string(category).unwrap_or_else(|_| category.join(" > "));
        if let Some(index) = indexes.get(&id) {
            nodes[*index].seconds += event_seconds(event);
        }
    }
    for node in &mut nodes {
        node.radius = 4.0 + 5.0 * (node.seconds / 3600.0).max(0.0).sqrt() as f32;
    }

    let mut link_map = HashMap::<(usize, usize), usize>::new();
    for pair in clipped.windows(2) {
        let (e1, c1, _) = &pair[0];
        let (_, c2, _) = &pair[1];
        let _ = e1;
        if c1 == c2 {
            continue;
        }
        let id1 = serde_json::to_string(c1).unwrap_or_else(|_| c1.join(" > "));
        let id2 = serde_json::to_string(c2).unwrap_or_else(|_| c2.join(" > "));
        let (Some(a), Some(b)) = (indexes.get(&id1), indexes.get(&id2)) else {
            continue;
        };
        *link_map.entry((*a, *b)).or_insert(0) += 1;
    }
    // HashMap iteration order is randomized per process. Sorting the edge list makes both
    // floating-point force accumulation and the rendered snapshot deterministic.
    let mut links = link_map
        .into_iter()
        .map(|((source, target), value)| GLink {
            source,
            target,
            value,
        })
        .collect::<Vec<_>>();
    links.sort_by_key(|link| (link.source, link.target, link.value));
    (nodes, links)
}

fn circle_points(cx: f32, cy: f32, radius: f32) -> Vec<[f32; 2]> {
    (0..32)
        .map(|i| {
            let angle = i as f32 / 32.0 * std::f32::consts::TAU;
            [cx + radius * angle.cos(), cy + radius * angle.sin()]
        })
        .collect()
}

const ALPHA_MIN: f32 = 0.001;
// d3-force's default decay reaches alphaMin after 300 ticks.
const ALPHA_DECAY: f32 = 0.022_762_78;
const VELOCITY_DECAY: f32 = 0.6;
const MANY_BODY_STRENGTH: f32 = -30.0;
const LINK_DISTANCE: f32 = 30.0;
const COLLISION_STRENGTH: f32 = 1.0;

/// d3-force's deterministic phyllotactic starting positions. Unlike random placement this
/// makes a regenerated graph stable across frames, platforms, and process restarts.
fn phyllotaxis_position(index: usize) -> (f32, f32) {
    const INITIAL_RADIUS: f32 = 10.0;
    const GOLDEN_ANGLE: f32 = 2.399_963_1;
    let radius = INITIAL_RADIUS * (index as f32 + 0.5).sqrt();
    let angle = index as f32 * GOLDEN_ANGLE;
    (radius * angle.cos(), radius * angle.sin())
}

fn upstream_link_strength(value: usize) -> f32 {
    // ForceGraph.vue: low-value links push apart, high-value links pull together.
    if value < 10 {
        0.01
    } else {
        (1.0 / (2.0 + value as f32)).sqrt()
    }
}

/// Advance the local d3-like force model by one tick and return the cooled alpha.
///
/// The implementation intentionally keeps the upstream force parameters rather than the old
/// ad-hoc 80px springs: negative many-body charge, 30px links, centering, collision radii,
/// velocity decay, and d3's alpha decay. All-pairs charge is exact for these small category
/// graphs where d3 otherwise uses a Barnes-Hut approximation.
fn simulation_tick(nodes: &mut [GNode], links: &[GLink], pinned: Option<usize>, alpha: f32) -> f32 {
    let n = nodes.len();
    if n == 0 || alpha < ALPHA_MIN {
        return 0.0;
    }
    let pinned_position = pinned.and_then(|index| nodes.get(index).map(|node| (node.x, node.y)));

    // d3 first advances alpha toward its target. While a node is pinned upstream's drag handler
    // uses alphaTarget(0.3); after release the target returns to zero.
    let target = if pinned.is_some() { 0.3 } else { 0.0 };
    let alpha = alpha + (target - alpha) * ALPHA_DECAY;

    // Link force. This follows d3-force/src/link.js including its use of position+velocity,
    // degree bias, 30px default distance, and velocity (not positional) updates.
    let mut degree = vec![0usize; n];
    for link in links {
        if link.source < n && link.target < n {
            degree[link.source] += 1;
            degree[link.target] += 1;
        }
    }
    for link in links {
        let a = link.source;
        let b = link.target;
        if a >= n || b >= n || a == b {
            continue;
        }
        let (mut dx, mut dy) = {
            let source = &nodes[a];
            let target_node = &nodes[b];
            (
                target_node.x + target_node.vx - source.x - source.vx,
                target_node.y + target_node.vy - source.y - source.vy,
            )
        };
        if dx == 0.0 && dy == 0.0 {
            let angle = (a * 31 + b * 17) as f32 * 0.618_034;
            dx = angle.cos() * 0.01;
            dy = angle.sin() * 0.01;
        }
        let dist = (dx * dx + dy * dy).sqrt().max(0.000_1);
        let strength = upstream_link_strength(link.value);
        let force = (dist - LINK_DISTANCE) / dist * alpha * strength;
        dx *= force;
        dy *= force;
        let target_bias = degree[a] as f32 / (degree[a] + degree[b]).max(1) as f32;
        nodes[b].vx -= dx * target_bias;
        nodes[b].vy -= dy * target_bias;
        nodes[a].vx += dx * (1.0 - target_bias);
        nodes[a].vy += dy * (1.0 - target_bias);
    }

    // Negative many-body charge. Exact pairwise evaluation is used instead of Barnes-Hut;
    // category graphs are small and exact evaluation is deterministic. As in d3, the vector is
    // divided by squared distance, so acceleration magnitude falls off as 1/distance.
    for i in 0..n {
        for j in (i + 1)..n {
            let mut dx = nodes[j].x - nodes[i].x;
            let mut dy = nodes[j].y - nodes[i].y;
            if dx == 0.0 && dy == 0.0 {
                let angle = (i * 31 + j * 17) as f32 * 0.618_034;
                dx = angle.cos() * 0.01;
                dy = angle.sin() * 0.01;
            }
            let mut dist2 = dx * dx + dy * dy;
            if dist2 < 1.0 {
                dist2 = dist2.sqrt();
            }
            let force = MANY_BODY_STRENGTH * alpha / dist2.max(0.000_1);
            nodes[i].vx += dx * force;
            nodes[i].vy += dy * force;
            nodes[j].vx -= dx * force;
            nodes[j].vy -= dy * force;
        }
    }

    // forceCenter translates the whole cloud by its mean offset every tick. It intentionally
    // does not scale by alpha in d3.
    let mean_x = nodes.iter().map(|node| node.x).sum::<f32>() / n as f32;
    let mean_y = nodes.iter().map(|node| node.y).sum::<f32>() / n as f32;
    for node in nodes.iter_mut() {
        node.x -= mean_x;
        node.y -= mean_y;
    }

    // forceCollide with strength 1 and one iteration. It also updates velocities, using each
    // node's predicted position (`x + vx`) and inverse-radius-squared weights.
    for i in 0..n {
        for j in (i + 1)..n {
            let ri = nodes[i].radius;
            let rj = nodes[j].radius;
            let radius_sum = ri + rj;
            let xi = nodes[i].x + nodes[i].vx;
            let yi = nodes[i].y + nodes[i].vy;
            let xj = nodes[j].x + nodes[j].vx;
            let yj = nodes[j].y + nodes[j].vy;
            let mut dx = xi - xj;
            let mut dy = yi - yj;
            if dx == 0.0 && dy == 0.0 {
                let angle = (i * 31 + j * 17) as f32 * 0.618_034;
                dx = angle.cos() * 0.01;
                dy = angle.sin() * 0.01;
            }
            let dist = (dx * dx + dy * dy).sqrt();
            if dist >= radius_sum || dist == 0.0 {
                continue;
            }
            let force = (radius_sum - dist) / dist * COLLISION_STRENGTH;
            dx *= force;
            dy *= force;
            let ri2 = ri * ri;
            let rj2 = rj * rj;
            let weight_i = rj2 / (ri2 + rj2);
            nodes[i].vx += dx * weight_i;
            nodes[i].vy += dy * weight_i;
            nodes[j].vx -= dx * (1.0 - weight_i);
            nodes[j].vy -= dy * (1.0 - weight_i);
        }
    }

    // Position integration happens only after all forces. `fx/fy` pinning is enforced here in
    // d3 too, after the center force has had its usual effect on every other node.
    for i in 0..n {
        if pinned == Some(i)
            && let Some((x, y)) = pinned_position
        {
            nodes[i].x = x;
            nodes[i].y = y;
            nodes[i].vx = 0.0;
            nodes[i].vy = 0.0;
            continue;
        }
        nodes[i].vx *= VELOCITY_DECAY;
        nodes[i].vy *= VELOCITY_DECAY;
        nodes[i].x += nodes[i].vx;
        nodes[i].y += nodes[i].vy;
    }
    alpha
}

fn reheat_physics(
    nodes: &mut [GNode],
    links: &[GLink],
    pinned: Option<usize>,
    alpha: &mut f32,
    steps: usize,
) {
    *alpha = alpha.max(0.3);
    for _ in 0..steps {
        *alpha = simulation_tick(nodes, links, pinned, *alpha);
    }
}

/// Central-poll integration point for live reheating. A central owner can call this every
/// poll; it advances one frame and rearms a 60 Hz wake while the simulation is warm.
pub fn poll_graph_physics(s: &mut AppState, tx: &mut Tx) -> bool {
    let state = &mut s.pages.graph;
    if state.nodes.is_empty() || state.physics_alpha < ALPHA_MIN {
        return false;
    }
    let pinned = state.drag_origin.map(|(index, _, _)| index);
    state.physics_alpha =
        simulation_tick(&mut state.nodes, &state.links, pinned, state.physics_alpha);
    if state.physics_alpha >= ALPHA_MIN {
        tx.wake_after(std::time::Duration::from_millis(16));
    }
    tx.instant();
    true
}

fn layout_graph(nodes: &mut [GNode], links: &[GLink], _width: f32) {
    if nodes.is_empty() {
        return;
    }
    for (index, node) in nodes.iter_mut().enumerate() {
        let (x, y) = phyllotaxis_position(index);
        node.x = x;
        node.y = y;
        node.vx = 0.0;
        node.vy = 0.0;
    }
    let mut alpha = 1.0;
    // Bake the same 300-tick cool-down d3 reaches by default. Input can later reheat this
    // deterministic snapshot instead of restarting from random positions.
    for _ in 0..300 {
        alpha = simulation_tick(nodes, links, None, alpha);
    }
}

fn zoom_camera(
    zoom: f32,
    pan_x: f32,
    pan_y: f32,
    pointer_x: f32,
    pointer_y: f32,
    center_x: f32,
    center_y: f32,
    factor: f32,
) -> (f32, f32, f32) {
    let old_zoom = zoom.max(f32::EPSILON);
    let zoom = (zoom * factor).clamp(0.35, 4.0);
    // Keep the graph-space point beneath the pointer stationary, the standard canvas zoom.
    let world_x = (pointer_x - center_x - pan_x) / old_zoom;
    let world_y = (pointer_y - center_y - pan_y) / old_zoom;
    (
        zoom,
        pointer_x - center_x - world_x * zoom,
        pointer_y - center_y - world_y * zoom,
    )
}

fn force_graph(
    nodes: &[GNode],
    links: &[GLink],
    width: f32,
    zoom: f32,
    pan_x: f32,
    pan_y: f32,
    t: AwTheme,
) -> El {
    const H: f32 = 400.0;
    let w = width.clamp(240.0, 640.0);
    let laid_out = nodes.to_vec();
    let zoom = zoom.clamp(0.35, 4.0);
    let screen_x = |x: f32| w / 2.0 + pan_x + x * zoom;
    let screen_y = |y: f32| H / 2.0 + pan_y + y * zoom;
    let mut shape = Shape::new();
    shape = shape.rect([0.0, 0.0, w, H], t.surface);
    for link in links {
        if link.source >= laid_out.len() || link.target >= laid_out.len() {
            continue;
        }
        let a = &laid_out[link.source];
        let b = &laid_out[link.target];
        shape = shape.line(
            [screen_x(a.x), screen_y(a.y)],
            [screen_x(b.x), screen_y(b.y)],
            1.5 * (link.value as f32).sqrt() * zoom.clamp(0.55, 2.0),
            LineCap::Round,
            rgb(153, 153, 153).alpha(0.6),
        );
    }
    for node in &laid_out {
        let cx = screen_x(node.x);
        let cy = screen_y(node.y);
        let radius = node.radius * zoom;
        shape = shape.fill(circle_points(cx, cy, radius), node.color);
        shape = shape.stroke_with(
            circle_points(cx, cy, radius),
            true,
            1.5 * zoom.clamp(0.55, 1.8),
            LineCap::Round,
            Color::WHITE,
        );
    }

    let mut root = el()
        .key("force-graph")
        .w(w)
        .h(H)
        .border(1.0, rgb(85, 85, 85));
    root = root.child(canvas(shape.view_box(w, H)).size(w, H).absolute(0.0, 0.0));

    // Empty-graph drags pan the viewport. Node handles are later siblings and therefore win
    // their hit areas, while labels remain non-interactive as upstream's pointer-events:none.
    root = root.child(
        el().key("graph-pan-surface")
            .absolute(0.0, 0.0)
            .size(w, H)
            .hit()
            .cursor(rune::Cursor::Grab)
            .on_drag(
                move |s: &mut AppState, drag: &mut rune::Drag, tx: &mut Tx| match drag.phase {
                    rune::Phase::Down => {
                        s.pages.graph.pan_origin = Some((s.pages.graph.pan_x, s.pages.graph.pan_y));
                    }
                    rune::Phase::Move => {
                        if let Some((origin_x, origin_y)) = s.pages.graph.pan_origin {
                            s.pages.graph.pan_x = origin_x + drag.dx;
                            s.pages.graph.pan_y = origin_y + drag.dy;
                            tx.instant();
                        }
                    }
                    rune::Phase::Up => {
                        s.pages.graph.pan_origin = None;
                    }
                },
            ),
    );

    for node in &laid_out {
        let cx = screen_x(node.x);
        let cy = screen_y(node.y);
        let radius = node.radius * zoom;
        let label_width = 74.0;
        let left = cx
            + if node.x > 0.0 {
                -(radius + 3.0) - label_width
            } else {
                radius + 3.0
            };
        root = root.child(
            text(node.label.clone())
                .font(
                    rune::tok::TextStyle::new(10.0 * zoom.sqrt().clamp(0.85, 1.5), 400.0).lh(12.0),
                )
                .color(t.text)
                .absolute(left.max(2.0), cy - 6.0)
                .w(label_width)
                .truncate()
                .label(node.title.clone()),
        );
    }

    // d3-drag pins the subject while dragged, reheats the simulation to 0.3, and releases the
    // pin at the end. Each input move advances a small synchronous burst so neighbors visibly
    // react even in hosts where central animation polling is not wired yet.
    for (index, node) in laid_out.iter().enumerate() {
        let radius = node.radius * zoom + 5.0;
        let cx = screen_x(node.x);
        let cy = screen_y(node.y);
        root = root.child(
            el().key(format!("graph-node-drag-{index}"))
                .role("button")
                .label(format!("Drag {}", node.title))
                .help(node.title.clone())
                .cursor(rune::Cursor::Pointer)
                .size(radius * 2.0, radius * 2.0)
                .absolute(cx - radius, cy - radius)
                .on_drag(
                    move |s: &mut AppState, drag: &mut rune::Drag, tx: &mut Tx| match drag.phase {
                        rune::Phase::Down => {
                            if let Some(node) = s.pages.graph.nodes.get(index) {
                                s.pages.graph.drag_origin = Some((index, node.x, node.y));
                                s.pages.graph.physics_alpha = s.pages.graph.physics_alpha.max(0.3);
                                tx.instant();
                            }
                        }
                        rune::Phase::Move => {
                            let state = &mut s.pages.graph;
                            if let Some((origin_index, origin_x, origin_y)) = state.drag_origin
                                && origin_index == index
                            {
                                if let Some(node) = state.nodes.get_mut(index) {
                                    node.x = origin_x + drag.dx / zoom;
                                    node.y = origin_y + drag.dy / zoom;
                                    node.vx = 0.0;
                                    node.vy = 0.0;
                                }
                                reheat_physics(
                                    &mut state.nodes,
                                    &state.links,
                                    Some(index),
                                    &mut state.physics_alpha,
                                    2,
                                );
                                tx.instant();
                                tx.wake_after(std::time::Duration::from_millis(16));
                                tx.request_poll();
                            }
                        }
                        rune::Phase::Up => {
                            let state = &mut s.pages.graph;
                            if drag.cancelled()
                                && let Some((origin_index, origin_x, origin_y)) = state.drag_origin
                                && origin_index == index
                                && let Some(node) = state.nodes.get_mut(index)
                            {
                                node.x = origin_x;
                                node.y = origin_y;
                                node.vx = 0.0;
                                node.vy = 0.0;
                                state.physics_alpha = 0.0;
                            } else {
                                // A release removes the pin but leaves alpha warm. The short burst
                                // gives immediate neighbor separation; `poll_graph_physics` can
                                // continue the same state at frame rate when centrally wired.
                                reheat_physics(
                                    &mut state.nodes,
                                    &state.links,
                                    None,
                                    &mut state.physics_alpha,
                                    8,
                                );
                                tx.wake_after(std::time::Duration::from_millis(16));
                                tx.request_poll();
                            }
                            state.drag_origin = None;
                            tx.instant();
                        }
                    },
                ),
        );
    }
    root.on_wheel(move |s: &mut AppState, ev, tx: &mut Tx| {
        let factor = if ev.dy < 0.0 { 1.18 } else { 0.86 };
        let state = &mut s.pages.graph;
        let (next_zoom, next_pan_x, next_pan_y) = zoom_camera(
            state.zoom,
            state.pan_x,
            state.pan_y,
            ev.x,
            ev.y,
            w / 2.0,
            H / 2.0,
            factor,
        );
        state.zoom = next_zoom;
        state.pan_x = next_pan_x;
        state.pan_y = next_pan_y;
        tx.instant();
        true
    })
}

fn input_shell(child: El, t: AwTheme) -> El {
    el().w_full()
        .h(38.0)
        .px(11.0)
        .center_y()
        .radius(4.0)
        .fill(t.surface)
        .border(1.0, rgb(206, 212, 218))
        .child(child)
}

pub fn view(s: &AppState, _cx: &mut Cx<AppState>, t: AwTheme) -> El {
    let locale = crate::effective_locale(s);
    let Some(core) = (match &s.core {
        Load::Ready(core) => Some(core),
        _ => None,
    }) else {
        return page_card("page-graph", t)
            .child(page_title(crate::i18n::tr(&locale, "nav.graph"), t))
            .child(
                text(crate::i18n::tr(&locale, "common.loading"))
                    .font(type_::section())
                    .color(t.text_muted)
                    .mt(20.0),
            );
    };
    let state = &s.pages.graph;
    let hosts = graph_hosts(core);
    let hostname = hosts
        .get(state.host_index)
        .or_else(|| hosts.first())
        .cloned()
        .unwrap_or_else(|| core.hostname.clone());
    let mut root = page_card("page-graph", t)
        .child(page_title(crate::i18n::tr(&locale, "nav.graph"), t))
        .child(warning_alert(crate::i18n::tr(&locale, "ui.graph.earlyDev"), t).mt(8.0))
        .child(
            text(crate::i18n::tr(&locale, "ui.graph.description"))
                .font(type_::body())
                .color(t.text)
                .mt(18.0),
        )
        .child(if let Some(error) = &state.error {
            danger_alert(error.clone(), t).mt(10.0)
        } else {
            el().h(0.0)
        })
        .child(
            text(crate::i18n::tr(&locale, "ui.graph.maxDepth"))
                .font(type_::body())
                .color(t.text)
                .mt(18.0)
                .mb(6.0),
        )
        .child(input_shell(
            text_input(&state.max_depth_edit, type_::body())
                .key("graph-max-depth")
                .label(crate::i18n::tr(&locale, "ui.graph.maxDepth"))
                .single_line()
                .color(t.text)
                .on_edit(|s: &mut AppState| &mut s.pages.graph.max_depth_edit)
                .on_input_change(|s: &mut AppState, _| {
                    let shaped =
                        crate::number_input::shape_number_text(&s.pages.graph.max_depth_edit.text);
                    s.pages.graph.max_depth_edit.amend_text(shaped);
                }),
            t,
        ))
        .child(
            text(crate::i18n::tr(&locale, "ui.graph.excludeUncategorized"))
                .font(type_::body())
                .color(t.text)
                .mt(18.0)
                .mb(6.0),
        )
        .child(checkbox_row(
            "graph-exclude-uncat",
            "",
            state.exclude_uncategorized,
            t,
            |s, _| {
                s.pages.graph.exclude_uncategorized = !s.pages.graph.exclude_uncategorized;
            },
        ))
        .child(
            row().w_full().mt(16.0).justify_end().child(
                el().key("graph-generate")
                    .role("button")
                    .label(crate::i18n::tr(&locale, "report.generate"))
                    .focusable(true)
                    .focus_on_press()
                    .press_on_return()
                    .cursor(rune::Cursor::Pointer)
                    .h(38.0)
                    .px(12.0)
                    .center_y()
                    .radius(4.0)
                    .fill(rgb(40, 167, 69))
                    .child(
                        row()
                            .center_y()
                            .gap(8.0)
                            .child(icon(&SEARCH_ICON, 15.0).color(Color::WHITE))
                            .child(
                                text(crate::i18n::tr(&locale, "report.generate"))
                                    .font(type_::body())
                                    .color(Color::WHITE),
                            ),
                    )
                    .on_press(|s: &mut AppState, _: &mut Tx| {
                        generate_graph_query(s);
                    }),
            ),
        )
        .child(
            row()
                .w_full()
                .mt(4.0)
                .center_y()
                .child(
                    text(format!(
                        "{}: {hostname}",
                        crate::i18n::tr(&locale, "ui.search.hostname")
                    ))
                    .font(type_::small())
                    .color(t.text_muted),
                )
                .child(spacer())
                .child(
                    el().key("graph-show-options")
                        .role("button")
                        .label(if state.show_options {
                            crate::i18n::tr(&locale, "ui.search.hideOptions")
                        } else {
                            crate::i18n::tr(&locale, "ui.search.showOptions")
                        })
                        .focusable(true)
                        .focus_on_press()
                        .press_on_return()
                        .cursor(rune::Cursor::Pointer)
                        .h(31.0)
                        .px(8.0)
                        .center_y()
                        .fill(Color::TRANSPARENT)
                        .child(
                            row()
                                .center_y()
                                .gap(5.0)
                                .child(
                                    icon(
                                        if state.show_options {
                                            &ANGLE_DOUBLE_UP_ICON
                                        } else {
                                            &ANGLE_DOUBLE_DOWN_ICON
                                        },
                                        10.0,
                                    )
                                    .color(rgb(52, 58, 64)),
                                )
                                .child(
                                    text(if state.show_options {
                                        crate::i18n::tr(&locale, "ui.search.hideOptions")
                                    } else {
                                        crate::i18n::tr(&locale, "ui.search.showOptions")
                                    })
                                    .font(type_::label())
                                    .color(rgb(52, 58, 64)),
                                ),
                        )
                        .on_press(|s: &mut AppState, _tx: &mut Tx| {
                            s.pages.graph.show_options = !s.pages.graph.show_options;
                        }),
                ),
        );

    if state.show_options {
        let host_options = hosts
            .iter()
            .enumerate()
            .map(|(index, host)| (index.to_string(), host.clone()))
            .collect::<Vec<_>>();
        let options = col()
            .key("graph-options")
            .w_full()
            .mt(12.0)
            .gap(8.0)
            .child(section_title(crate::i18n::tr(&locale, "report.options"), t))
            .child(
                row()
                    .center_y()
                    .gap(8.0)
                    .child(
                        text(crate::i18n::tr(&locale, "ui.queryOptions.hostname"))
                            .font(type_::body())
                            .color(t.text)
                            .w(90.0),
                    )
                    .child(select_menu(
                        "graph-host-select",
                        hostname.clone(),
                        220.0,
                        host_options,
                        state.host_index.to_string(),
                        t,
                        |s, picked, _tx| {
                            if let Some(index) = picked.and_then(|id| id.parse::<usize>().ok()) {
                                s.pages.graph.host_index = index;
                            }
                        },
                    )),
            )
            .child(
                text(crate::i18n::tr(&locale, "query.start"))
                    .font(type_::body())
                    .color(t.text),
            )
            .child(input_shell(
                text_input(&state.start_edit, type_::body())
                    .key("graph-start-date")
                    .label(crate::i18n::tr(&locale, "query.start"))
                    .single_line()
                    .color(t.text)
                    .on_edit(|s: &mut AppState| &mut s.pages.graph.start_edit),
                t,
            ))
            .child(
                text(crate::i18n::tr(&locale, "query.end"))
                    .font(type_::body())
                    .color(t.text),
            )
            .child(input_shell(
                text_input(&state.stop_edit, type_::body())
                    .key("graph-stop-date")
                    .label(crate::i18n::tr(&locale, "query.end"))
                    .single_line()
                    .color(t.text)
                    .on_edit(|s: &mut AppState| &mut s.pages.graph.stop_edit),
                t,
            ))
            .child(
                text(crate::i18n::tr(&locale, "ui.queryOptions.toggles"))
                    .font(type_::body())
                    .color(t.text),
            )
            .child(checkbox_row(
                "graph-filter-afk",
                crate::i18n::tr(&locale, "ui.queryOptions.excludeAfkHelp"),
                state.filter_afk,
                t,
                |s, _| {
                    s.pages.graph.filter_afk = !s.pages.graph.filter_afk;
                },
            ));
        root = root.child(options);
    }

    if state.loader.is_busy() {
        root = root.child(
            row()
                .center_y()
                .gap(8.0)
                .mt(16.0)
                .child(text("◌").font(type_::body()).color(t.text_muted))
                .child(
                    text(crate::i18n::tr(&locale, "ui.search.searching"))
                        .font(type_::label())
                        .color(t.text_muted),
                ),
        );
    }

    if state.generated && state.error.is_none() {
        let events = &state.events;
        let nodes = &state.nodes;
        let links = &state.links;
        root = root.child(crate::shell::divider(t).w_full().mt(16.0).mb(12.0));
        root = root.child(
            text({
                let count = events.len().to_string();
                let seconds = format!("{:.3}", state.query_time_seconds);
                crate::i18n::interpolate(
                    crate::i18n::tr(&locale, "report.foundEvents"),
                    &[("count", &count), ("seconds", &seconds)],
                )
            })
            .font(type_::body())
            .color(t.text)
            .mb(10.0),
        );
        if nodes.is_empty() {
            root = root.child(
                text(crate::i18n::tr(&locale, "extraViews.search.noResults"))
                    .font(type_::body())
                    .color(t.text_muted),
            );
        } else {
            let width = if state.graph_width > 10.0 {
                state.graph_width.min(640.0)
            } else {
                640.0
            };
            let graph_frame = el()
                .key("graph-width-frame")
                .w_full()
                .child(force_graph(
                    &nodes,
                    &links,
                    width,
                    state.zoom,
                    state.pan_x,
                    state.pan_y,
                    t,
                ))
                .on_layout(|s: &mut AppState, [_x, _y, w, _h]| {
                    if (s.pages.graph.graph_width - w).abs() > 0.5 {
                        s.pages.graph.graph_width = w;
                    }
                });
            root = root.child(graph_frame);
        }
        root = root.child(crate::shell::divider(t).w_full().mt(16.0).mb(12.0));
        root = root.child(
            row()
                .center_y()
                .gap(5.0)
                .child(
                    text(crate::i18n::tr(&locale, "search.notFound"))
                        .font(type_::body())
                        .color(t.text),
                )
                .child(
                    text(crate::i18n::tr(&locale, "search.addWeek"))
                        .font(type_::body())
                        .color(t.text),
                )
                .child(button_dark(
                    "graph-add-week",
                    crate::i18n::tr(&locale, "search.addWeekBtn"),
                    false,
                    t,
                    |s, _| {
                        if let Some(start) = parse_date(&s.pages.graph.start_edit.text, false) {
                            let shifted = start - chrono::Duration::days(7);
                            s.pages.graph.start_edit.text =
                                shifted.with_timezone(&Local).format("%Y-%m-%d").to_string();
                        }
                        generate_graph_query(s);
                    },
                )),
        );
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::DateTime;

    fn event_at(second: i64, seconds: i64) -> Event {
        Event {
            id: Some(second),
            timestamp: DateTime::from_timestamp(1_700_000_000 + second, 0).unwrap(),
            duration: chrono::Duration::seconds(seconds),
            data: serde_json::Map::new(),
        }
    }

    #[test]
    fn starting_generation_keeps_prior_graph_visible_until_answer() {
        let mut app = crate::AppState::new("http://server".into());
        app.core = crate::model::Load::Ready(crate::fixtures::core_fixture());
        app.pages.graph.events.push(aw_models::Event::new(
            Utc::now(),
            chrono::Duration::seconds(1),
            serde_json::Map::new(),
        ));
        super::generate_graph_query(&mut app);
        assert_eq!(app.pages.graph.events.len(), 1);
    }

    #[test]
    fn graph_query_omits_always_active_pattern_like_upstream() {
        let mut core = crate::fixtures::core_fixture();
        core.settings["always_active_pattern"] = serde_json::json!("Zoom");
        let params = super::graph_desktop_params(
            &core,
            "oracle-host",
            true,
            vec![(vec!["Work".into()], serde_json::json!({"type":"none"}))],
            Vec::new(),
        );
        assert_eq!(params.always_active_pattern, None);
    }

    #[test]
    fn graph_clips_categories_and_ignores_transitions_within_same_clipped_node() {
        let events = vec![
            (
                event_at(0, 60),
                vec!["Work".into(), "Editor".into(), "Rust".into()],
            ),
            (
                event_at(60, 30),
                vec!["Work".into(), "Editor".into(), "Vim".into()],
            ),
            (event_at(90, 30), vec!["Media".into(), "Video".into()]),
        ];
        let (nodes, links) = generate_graph(&events, 2, false, &[]);
        assert_eq!(nodes.len(), 2);
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].value, 1);
        let work = nodes
            .iter()
            .find(|node| node.title == "Work > Editor")
            .unwrap();
        assert_eq!(work.seconds, 90.0);
    }

    #[test]
    fn graph_counts_directed_transitions_and_excludes_uncategorized() {
        let events = vec![
            (event_at(0, 10), vec!["A".into()]),
            (event_at(10, 10), vec!["B".into()]),
            (event_at(20, 10), vec!["A".into()]),
            (event_at(30, 10), vec!["Uncategorized".into()]),
        ];
        let (nodes, links) = generate_graph(&events, 3, true, &[]);
        assert_eq!(nodes.len(), 2);
        assert_eq!(links.len(), 2);
        assert!(links.iter().all(|link| link.value == 1));
    }

    fn physics_node(x: f32, y: f32, radius: f32) -> GNode {
        GNode {
            label: "node".into(),
            title: "node".into(),
            color: Color::WHITE,
            seconds: 0.0,
            radius,
            x,
            y,
            vx: 0.0,
            vy: 0.0,
        }
    }

    #[test]
    fn phyllotaxis_and_baked_layout_are_deterministic() {
        assert_eq!(phyllotaxis_position(0), phyllotaxis_position(0));
        assert_ne!(phyllotaxis_position(0), phyllotaxis_position(1));

        let events = vec![
            (event_at(0, 10), vec!["A".into()]),
            (event_at(10, 10), vec!["B".into()]),
            (event_at(20, 10), vec!["C".into()]),
            (event_at(30, 10), vec!["A".into()]),
        ];
        let (mut a_nodes, a_links) = generate_graph(&events, 3, false, &[]);
        let (mut b_nodes, b_links) = generate_graph(&events, 3, false, &[]);
        layout_graph(&mut a_nodes, &a_links, 640.0);
        layout_graph(&mut b_nodes, &b_links, 640.0);
        for (a, b) in a_nodes.iter().zip(&b_nodes) {
            assert_eq!(a.x.to_bits(), b.x.to_bits());
            assert_eq!(a.y.to_bits(), b.y.to_bits());
        }
    }

    #[test]
    fn reheated_link_moves_neighbor_but_not_pinned_node() {
        let mut nodes = vec![physics_node(0.0, 0.0, 2.0), physics_node(100.0, 0.0, 2.0)];
        let links = vec![GLink {
            source: 0,
            target: 1,
            value: 20,
        }];
        let before = nodes[1].x;
        let mut alpha = 0.3;
        alpha = simulation_tick(&mut nodes, &links, Some(0), alpha);
        assert_eq!(nodes[0].x, 0.0);
        assert_eq!(nodes[0].y, 0.0);
        assert!(
            nodes[1].vx < 0.0 || nodes[1].x < before,
            "neighbor did not react: x={} vx={}",
            nodes[1].x,
            nodes[1].vx
        );
        assert!((alpha - 0.3).abs() < 0.0001);
    }

    #[test]
    fn collision_overlap_pushes_unpinned_neighbor() {
        let mut nodes = vec![physics_node(0.0, 0.0, 10.0), physics_node(10.0, 0.0, 10.0)];
        let before = nodes[1].x;
        simulation_tick(&mut nodes, &[], Some(0), 0.3);
        assert!(
            nodes[1].vx > 0.0 || nodes[1].x > before,
            "collision did not push neighbor: x={} vx={}",
            nodes[1].x,
            nodes[1].vx
        );
        assert_eq!((nodes[0].x, nodes[0].y), (0.0, 0.0));
    }

    #[test]
    fn zoom_camera_keeps_world_point_under_pointer() {
        let pointer = [210.0, 130.0];
        let center = [320.0, 200.0];
        let (z0, px0, py0) = (1.4, 30.0, -20.0);
        let world_x = (pointer[0] - center[0] - px0) / z0;
        let world_y = (pointer[1] - center[1] - py0) / z0;
        let (z1, px1, py1) = zoom_camera(
            z0, px0, py0, pointer[0], pointer[1], center[0], center[1], 1.2,
        );
        assert!((center[0] + px1 + world_x * z1 - pointer[0]).abs() < 0.001);
        assert!((center[1] + py1 + world_y * z1 - pointer[1]).abs() < 0.001);
    }

    #[test]
    fn upstream_link_strength_matches_transition_threshold() {
        assert_eq!(upstream_link_strength(1), 0.01);
        assert_eq!(upstream_link_strength(9), 0.01);
        assert!((upstream_link_strength(10) - (1.0f32 / 12.0).sqrt()).abs() < 0.0001);
        assert!(upstream_link_strength(100) < upstream_link_strength(10));
    }
}
