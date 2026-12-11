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
        let bid_window = crate::model::buckets_window(&core.buckets, &hostname)
            .first()
            .cloned()
            .unwrap_or_else(|| format!("aw-watcher-window_{hostname}"));
        let bid_afk = crate::model::buckets_afk(&core.buckets, &hostname)
            .first()
            .cloned()
            .unwrap_or_else(|| format!("aw-watcher-afk_{hostname}"));
        let params = crate::canonical_queries::DesktopQueryParams {
            bid_window,
            bid_afk,
            filter_afk: s.pages.graph.filter_afk,
            always_active_pattern: core
                .settings
                .get("always_active_pattern")
                .or_else(|| core.settings.get("alwaysActivePattern"))
                .and_then(serde_json::Value::as_str)
                .filter(|pattern| !pattern.is_empty())
                .map(str::to_string),
            base: crate::canonical_queries::BaseQueryParams {
                categories: Some(classes),
                filter_categories,
                bid_browsers_omitted: true,
                ..Default::default()
            },
        };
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
    s.pages.graph.events.clear();
    s.pages.graph.nodes.clear();
    s.pages.graph.links.clear();
    s.pages.graph.error = None;
    s.pages.graph.generated = false;
    s.pages.graph.loader.request(
        (
            s.server_url.clone(),
            query,
            start,
            stop,
            cats,
            max_depth,
            exclude_uncategorized,
        ),
        |(server_url, query, start, stop, cats, max_depth, exclude_uncategorized)| {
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
                    Some(if err.is_empty() {
                        "The request failed.".into()
                    } else {
                        err
                    }),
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
    let links = link_map
        .into_iter()
        .map(|((source, target), value)| GLink {
            source,
            target,
            value,
        })
        .collect::<Vec<_>>();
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

fn layout_graph(nodes: &mut [GNode], links: &[GLink], width: f32) {
    const H: f32 = 400.0;
    let w = width;
    let n = nodes.len();
    if n == 0 {
        return;
    }
    for (i, node) in nodes.iter_mut().enumerate() {
        let angle = i as f32 / n as f32 * std::f32::consts::TAU;
        node.x = 150.0 * angle.cos();
        node.y = 115.0 * angle.sin();
    }
    for _ in 0..220 {
        let mut fx = vec![0.0f32; n];
        let mut fy = vec![0.0f32; n];
        for i in 0..n {
            for j in (i + 1)..n {
                let mut dx = nodes[j].x - nodes[i].x;
                let mut dy = nodes[j].y - nodes[i].y;
                let mut dist = (dx * dx + dy * dy).sqrt().max(4.0);
                if dist > 260.0 {
                    continue;
                }
                let overlap = nodes[i].radius + nodes[j].radius + 8.0 - dist;
                let repulse =
                    900.0 / (dist * dist) + if overlap > 0.0 { overlap * 0.08 } else { 0.0 };
                if dist == 0.0 {
                    dist = 1.0;
                    dx = 1.0;
                    dy = 0.0;
                }
                let ux = dx / dist;
                let uy = dy / dist;
                fx[i] -= ux * repulse;
                fy[i] -= uy * repulse;
                fx[j] += ux * repulse;
                fy[j] += uy * repulse;
            }
            fx[i] += -nodes[i].x * 0.025;
            fy[i] += -nodes[i].y * 0.025;
        }
        for link in links {
            let a = link.source;
            let b = link.target;
            if a >= n || b >= n {
                continue;
            }
            let dx = nodes[b].x - nodes[a].x;
            let dy = nodes[b].y - nodes[a].y;
            let dist = (dx * dx + dy * dy).sqrt().max(1.0);
            let desired = 80.0;
            let strength = if link.value < 10 {
                0.01
            } else {
                (1.0 / (2.0 + link.value as f32)).sqrt()
            };
            let force = (dist - desired) * strength * 0.08;
            fx[a] += dx / dist * force;
            fy[a] += dy / dist * force;
            fx[b] -= dx / dist * force;
            fy[b] -= dy / dist * force;
        }
        for i in 0..n {
            nodes[i].x =
                (nodes[i].x + fx[i].clamp(-8.0, 8.0)).clamp(-w / 2.0 + 35.0, w / 2.0 - 35.0);
            nodes[i].y =
                (nodes[i].y + fy[i].clamp(-8.0, 8.0)).clamp(-H / 2.0 + 24.0, H / 2.0 - 24.0);
        }
    }
}

fn force_graph(nodes: &[GNode], links: &[GLink], width: f32, t: AwTheme) -> El {
    const H: f32 = 400.0;
    let w = width.clamp(240.0, 640.0);
    let laid_out = nodes.to_vec();
    let mut shape = Shape::new();
    shape = shape.rect([0.0, 0.0, w, H], t.surface);
    for link in links {
        if link.source >= laid_out.len() || link.target >= laid_out.len() {
            continue;
        }
        let a = &laid_out[link.source];
        let b = &laid_out[link.target];
        shape = shape.line(
            [w / 2.0 + a.x, H / 2.0 + a.y],
            [w / 2.0 + b.x, H / 2.0 + b.y],
            1.5 * (link.value as f32).sqrt(),
            LineCap::Round,
            rgb(153, 153, 153).alpha(0.6),
        );
    }
    for node in &laid_out {
        let cx = w / 2.0 + node.x;
        let cy = H / 2.0 + node.y;
        shape = shape.fill(circle_points(cx, cy, node.radius), node.color);
        shape = shape.stroke_with(
            circle_points(cx, cy, node.radius),
            true,
            1.5,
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
    for node in &laid_out {
        let cx = w / 2.0 + node.x;
        let cy = H / 2.0 + node.y;
        let left = cx
            + if node.x > 0.0 {
                -(node.radius + 3.0) - 74.0
            } else {
                node.radius + 3.0
            };
        root = root.child(
            text(node.label.clone())
                .font(rune::tok::TextStyle::new(10.0, 400.0).lh(12.0))
                .color(t.text)
                .absolute(left.max(2.0), cy - 6.0)
                .w(74.0)
                .truncate()
                .label(node.title.clone()),
        );
    }
    // d3-drag pins nodes while they are dragged. Rune has no physics engine here, but
    // direct dragging still preserves the user's manual arrangement in the snapshot.
    for (index, node) in laid_out.iter().enumerate() {
        let radius = node.radius + 5.0;
        let cx = w / 2.0 + node.x;
        let cy = H / 2.0 + node.y;
        root = root.child(
            el().key(format!("graph-node-drag-{index}"))
                .role("button")
                .label(format!("Drag {}", node.title))
                .cursor(rune::Cursor::Pointer)
                .size(radius * 2.0, radius * 2.0)
                .absolute(cx - radius, cy - radius)
                .on_drag(
                    move |s: &mut AppState, drag: &mut rune::Drag, tx: &mut Tx| match drag.phase {
                        rune::Phase::Down => {
                            if let Some(node) = s.pages.graph.nodes.get(index) {
                                s.pages.graph.drag_origin = Some((index, node.x, node.y));
                            }
                        }
                        rune::Phase::Move => {
                            if let Some((origin_index, origin_x, origin_y)) =
                                s.pages.graph.drag_origin
                                && origin_index == index
                                && let Some(node) = s.pages.graph.nodes.get_mut(index)
                            {
                                let x = origin_x + drag.dx;
                                let y = origin_y + drag.dy;
                                node.x = x.clamp(-w / 2.0 + node.radius, w / 2.0 - node.radius);
                                node.y = y.clamp(-H / 2.0 + node.radius, H / 2.0 - node.radius);
                                tx.instant();
                            }
                        }
                        rune::Phase::Up => {
                            if drag.cancelled()
                                && let Some((origin_index, origin_x, origin_y)) =
                                    s.pages.graph.drag_origin
                                && origin_index == index
                                && let Some(node) = s.pages.graph.nodes.get_mut(index)
                            {
                                node.x = origin_x;
                                node.y = origin_y;
                            }
                            s.pages.graph.drag_origin = None;
                        }
                    },
                ),
        );
    }
    root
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
    let Some(core) = (match &s.core {
        Load::Ready(core) => Some(core),
        _ => None,
    }) else {
        return page_card("page-graph", t)
            .child(page_title("Graph", t))
            .child(
                text("Loading...")
                    .font(type_::SECTION)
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
        .child(page_title("Graph", t))
        .child(warning_alert("This feature is still in early development.", t).mt(8.0))
        .child(
            text("Displays a graph of categories and their transitions.")
                .font(type_::BODY)
                .color(t.text)
                .mt(18.0),
        )
        .child(if let Some(error) = &state.error {
            danger_alert(error.clone(), t).mt(10.0)
        } else {
            el().h(0.0)
        })
        .child(
            text("Max category depth")
                .font(type_::BODY)
                .color(t.text)
                .mt(18.0)
                .mb(6.0),
        )
        .child(input_shell(
            text_input(&state.max_depth_edit, type_::BODY)
                .key("graph-max-depth")
                .label("Max category depth")
                .single_line()
                .color(t.text)
                .on_edit(|s: &mut AppState| &mut s.pages.graph.max_depth_edit),
            t,
        ))
        .child(
            text("Exclude uncategorized")
                .font(type_::BODY)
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
                    .label("Generate")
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
                            .child(text("Generate").font(type_::BODY).color(Color::WHITE)),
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
                    text(format!("Hostname: {hostname}"))
                        .font(type_::SMALL)
                        .color(t.text_muted),
                )
                .child(spacer())
                .child(
                    el().key("graph-show-options")
                        .role("button")
                        .label(if state.show_options {
                            "Hide options"
                        } else {
                            "Show options"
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
                                        "Hide options"
                                    } else {
                                        "Show options"
                                    })
                                    .font(type_::LABEL)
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
            .child(section_title("Options", t))
            .child(
                row()
                    .center_y()
                    .gap(8.0)
                    .child(text("Hostname").font(type_::BODY).color(t.text).w(90.0))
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
            .child(text("Start").font(type_::BODY).color(t.text))
            .child(input_shell(
                text_input(&state.start_edit, type_::BODY)
                    .key("graph-start-date")
                    .label("Start date")
                    .single_line()
                    .color(t.text)
                    .on_edit(|s: &mut AppState| &mut s.pages.graph.start_edit),
                t,
            ))
            .child(text("End").font(type_::BODY).color(t.text))
            .child(input_shell(
                text_input(&state.stop_edit, type_::BODY)
                    .key("graph-stop-date")
                    .label("End date")
                    .single_line()
                    .color(t.text)
                    .on_edit(|s: &mut AppState| &mut s.pages.graph.stop_edit),
                t,
            ))
            .child(text("Toggles").font(type_::BODY).color(t.text))
            .child(checkbox_row(
                "graph-filter-afk",
                "Exclude time away from computer",
                state.filter_afk,
                t,
                |s, _| {
                    s.pages.graph.filter_afk = !s.pages.graph.filter_afk;
                },
            ));
        root = root.child(options);
    }

    if state.loader.is_pending() {
        root = root.child(
            row()
                .center_y()
                .gap(8.0)
                .mt(16.0)
                .child(text("◌").font(type_::BODY).color(t.text_muted))
                .child(
                    text("Generating graph…")
                        .font(type_::LABEL)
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
            text(format!(
                "Found {} events in {:.3} seconds",
                events.len(),
                state.query_time_seconds
            ))
            .font(type_::BODY)
            .color(t.text)
            .mb(10.0),
        );
        if nodes.is_empty() {
            root = root.child(
                text("No results found.")
                    .font(type_::BODY)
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
                .child(force_graph(&nodes, &links, width, t))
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
                    text("Didn't find what you were looking for?")
                        .font(type_::BODY)
                        .color(t.text),
                )
                .child(
                    text("Add a week to the search:")
                        .font(type_::BODY)
                        .color(t.text),
                )
                .child(button_dark(
                    "graph-add-week",
                    "+1 week",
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
}
