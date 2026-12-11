//! Ports of `visualizations/CategoryTree.vue` and
//! `visualizations/SunburstClock.vue` driven by real categorized event data.

use std::collections::HashMap;

use crate::theme::awtype as type_;
use rune::tok::TextStyle;
use rune::{Align, Color, Cursor, El, Icon, Shape, Tx, canvas, col, el, hairline, icon, row, text};

use crate::AppState;
use crate::model::format_duration;
use crate::theme::AwTheme;

use super::categorize::{ClassRule, color_for_category};
use super::transform::Categorized;

const TREE_TEXT: TextStyle = TextStyle::new(14.4, 400.0).lh(21.6);

static PLUS_SQUARE_ICON: Icon = Icon::svg(
    "regular/plus-square",
    r#"<svg viewBox="0 0 448 512"><path d="M352 240v32c0 6.6-5.4 12-12 12h-88v88c0 6.6-5.4 12-12 12h-32c-6.6 0-12-5.4-12-12v-88h-88c-6.6 0-12-5.4-12-12v-32c0-6.6 5.4-12 12-12h88v-88c0-6.6 5.4-12 12-12h32c6.6 0 12 5.4 12 12v88h88c6.6 0 12 5.4 12 12zM448 80v352c0 26.5-21.5 48-48 48h-352c-26.5 0-48-21.5-48-48v-352c0-26.5 21.5-48 48-48h352c26.5 0 48 21.5 48 48zM400 426v-340c0-3.3-2.7-6-6-6h-340c-3.3 0-6 2.7-6 6v340c0 3.3 2.7 6 6 6h340c3.3 0 6-2.7 6-6z" fill="currentColor"/></svg>"#,
);
static MINUS_SQUARE_ICON: Icon = Icon::svg(
    "regular/minus-square",
    r#"<svg viewBox="0 0 448 512"><path d="M108 284c-6.6 0-12-5.4-12-12v-32c0-6.6 5.4-12 12-12h232c6.6 0 12 5.4 12 12v32c0 6.6-5.4 12-12 12h-232zM448 80v352c0 26.5-21.5 48-48 48h-352c-26.5 0-48-21.5-48-48v-352c0-26.5 21.5-48 48-48h352c26.5 0 48 21.5 48 48zM400 426v-340c0-3.3-2.7-6-6-6h-340c-3.3 0-6 2.7-6 6v340c0 3.3 2.7 6 6 6h340c3.3 0 6-2.7 6-6z" fill="currentColor"/></svg>"#,
);
static CIRCLE_ICON: Icon = Icon::svg(
    "circle",
    r#"<svg viewBox="0 0 512 512"><path d="M256 8c137 0 248 111 248 248s-111 248-248 248-248-111-248-248 111-248 248-248z" fill="currentColor"/></svg>"#,
);

pub struct CatNode {
    pub name: String,
    pub path: Vec<String>,
    pub seconds: f64,
    pub children: Vec<CatNode>,
}

/// Build the category hierarchy with per-node durations (inclusive of
/// children), mirroring upstream `build_category_hierarchy` over the
/// categorized events.
pub fn build_tree(events: &[Categorized<'_>]) -> Vec<CatNode> {
    #[derive(Default)]
    struct Builder {
        seconds: f64,
        children: HashMap<String, Builder>,
    }
    fn insert(node: &mut Builder, path: &[String], seconds: f64) {
        node.seconds += seconds;
        if let Some((head, rest)) = path.split_first() {
            insert(
                node.children.entry(head.clone()).or_default(),
                rest,
                seconds,
            );
        }
    }
    let mut root = Builder::default();
    for event in events {
        insert(&mut root, &event.path, event.seconds);
    }
    fn finish(name: String, path: Vec<String>, builder: Builder) -> CatNode {
        let mut children: Vec<CatNode> = builder
            .children
            .into_iter()
            .map(|(child_name, child)| {
                let mut child_path = path.clone();
                child_path.push(child_name.clone());
                finish(child_name, child_path, child)
            })
            .collect();
        children.sort_by(|a, b| b.seconds.total_cmp(&a.seconds));
        CatNode {
            name,
            path,
            seconds: builder.seconds,
            children,
        }
    }
    let mut roots: Vec<CatNode> = root
        .children
        .into_iter()
        .map(|(name, builder)| {
            let path = vec![name.clone()];
            finish(name, path, builder)
        })
        .collect();
    roots.sort_by(|a, b| b.seconds.total_cmp(&a.seconds));
    roots
}

fn checkbox(checked: bool, t: AwTheme) -> El {
    let box_el = el().size(11.0, 11.0).radius(2.0).border(1.0, t.border);
    if checked {
        box_el.fill(t.primary).child(
            text("✓")
                .font(type_::LABEL)
                .color(Color::WHITE)
                .absolute(1.0, -3.0),
        )
    } else {
        box_el
    }
}

/// The Category Tree visualization: expandable rows per category with
/// durations, and a working "Show percent" checkbox.
pub fn category_tree(nodes: &[CatNode], show_percent: bool, expanded: &[String], t: AwTheme) -> El {
    let total = nodes.iter().map(|n| n.seconds).sum::<f64>().max(1.0);
    let mut list = col().w_full();
    if nodes.is_empty() {
        list = list.child(
            text("No data")
                .font(type_::BODY)
                .color(t.text_muted)
                .py(6.0),
        );
    }
    for node in nodes {
        list = render_node(list, node, 0, total, show_percent, expanded, t);
    }
    list.child(hairline(crate::theme::rgb(229, 229, 229)).w_full().mt(16.0))
        .child(
            row()
                .gap(6.0)
                .mt(16.0)
                .center_y()
                .child(checkbox(show_percent, t))
                .child(
                    text("Show percent")
                        .font(TREE_TEXT)
                        .color(t.text)
                        .key("cat-tree-show-percent")
                        .role("checkbox")
                        .label("Show percent")
                        .focusable(true)
                        .focus_on_press()
                        .press_on_return()
                        .cursor(Cursor::Pointer)
                        .on_press(|s: &mut AppState, _tx: &mut Tx| {
                            s.pages.activity.show_percent = !s.pages.activity.show_percent;
                        }),
                ),
        )
}

fn render_node(
    mut list: El,
    node: &CatNode,
    depth: usize,
    total: f64,
    show_percent: bool,
    expanded: &[String],
    t: AwTheme,
) -> El {
    let path_key = node.path.join(">");
    let is_expanded = expanded.iter().any(|p| p == &path_key);
    let has_children = !node.children.is_empty();
    let value = if show_percent {
        format!("{:.0}%", node.seconds / total * 100.0)
    } else {
        format_duration(node.seconds)
    };
    let key = format!("cat-tree-{path_key}");
    let mut label = row().center_y();
    if has_children {
        label = label
            .child(
                icon(
                    if is_expanded {
                        &MINUS_SQUARE_ICON
                    } else {
                        &PLUS_SQUARE_ICON
                    },
                    11.5,
                )
                .color(t.text.alpha(0.8)),
            )
            .child(el().w(4.0));
    } else {
        // Upstream uses a tiny solid circle with 1em/1.22em side margins,
        // which creates the characteristic leaf indentation.
        label = label
            .child(el().w(14.4))
            .child(icon(&CIRCLE_ICON, 5.8).color(t.text.alpha(0.6)))
            .child(el().w(17.6));
    }
    label = label.child(
        text(node.name.clone())
            .font(TREE_TEXT)
            .color(t.text)
            .truncate(),
    );
    list = list.child(
        row()
            .w_full()
            .h(21.6)
            .center_y()
            .justify_between()
            .pl(depth as f32 * 20.2)
            .key(key)
            .role(if has_children { "button" } else { "text" })
            .label(node.name.clone())
            .focusable(has_children)
            .focus_on_press()
            .press_on_return()
            .cursor(if has_children {
                Cursor::Pointer
            } else {
                Cursor::Default
            })
            .child(label)
            .child(text(value).font(TREE_TEXT).color(t.text).align(Align::End))
            .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                if !has_children {
                    return;
                }
                let expanded = &mut s.pages.activity.expanded_categories;
                if let Some(pos) = expanded.iter().position(|p| p == &path_key) {
                    expanded.remove(pos);
                } else {
                    expanded.push(path_key.clone());
                }
            }),
    );
    if is_expanded {
        for child in &node.children {
            list = render_node(list, child, depth + 1, total, show_percent, expanded, t);
        }
    }
    list
}

fn ring_segment(
    cx: f32,
    cy: f32,
    outer: f32,
    inner: f32,
    start_deg: f32,
    end_deg: f32,
) -> rune::Path {
    let mut path = rune::Path::new();
    let steps = 32;
    for i in 0..=steps {
        let angle = (start_deg + (end_deg - start_deg) * i as f32 / steps as f32).to_radians();
        let p = [cx + angle.cos() * outer, cy + angle.sin() * outer];
        path = if i == 0 {
            path.move_to(p)
        } else {
            path.line_to(p)
        };
    }
    for i in (0..=steps).rev() {
        let angle = (start_deg + (end_deg - start_deg) * i as f32 / steps as f32).to_radians();
        path = path.line_to([cx + angle.cos() * inner, cy + angle.sin() * inner]);
    }
    path.close()
}

/// Data-driven port of `vue-d3-sunburst`: proportional arcs on a square-root
/// radial scale, with 45px horizontal breathing room for overflow labels.
pub fn sunburst(nodes: &[CatNode], classes: &[ClassRule], t: AwTheme) -> El {
    if nodes.is_empty() {
        return col().key("cat-sunburst").child(
            text("No data")
                .font(type_::BODY)
                .color(t.text_muted)
                .py(6.0),
        );
    }
    fn max_depth(nodes: &[CatNode]) -> usize {
        nodes
            .iter()
            .map(|n| 1 + max_depth(&n.children))
            .max()
            .unwrap_or(0)
    }
    fn draw_node(
        mut shape: Shape,
        node: &CatNode,
        depth: usize,
        max_depth: usize,
        start_deg: f32,
        total: f64,
        inherited: Color,
        classes: &[ClassRule],
    ) -> (Shape, f32) {
        const CX: f32 = 170.0;
        const CY: f32 = 160.0;
        const RADIUS: f32 = 125.0;
        let sweep = (node.seconds / total) as f32 * 360.0;
        let rings = (max_depth + 1) as f32;
        // vue-d3-sunburst uses d3.scaleSqrt over the normalized partition
        // depth. For the fixture's four partition bands this gives radii
        // 62.5 / 88.4 / 108.3 / 125, matching the upstream rendering.
        let inner = RADIUS * (depth as f32 / rings).sqrt();
        let outer = RADIUS * ((depth + 1) as f32 / rings).sqrt();
        let color = color_for_category(classes, &node.path, inherited);
        if sweep > 0.05 {
            let path = ring_segment(CX, CY, outer, inner, start_deg, start_deg + sweep);
            shape = shape.fill_path(&path, color);
            shape = shape.stroke_path(&path, 1.0, rune::LineCap::Butt, Color::WHITE);
        }
        let mut child_start = start_deg;
        for child in &node.children {
            let (next_shape, child_end) = draw_node(
                shape,
                child,
                depth + 1,
                max_depth,
                child_start,
                total,
                color,
                classes,
            );
            shape = next_shape;
            child_start = child_end;
        }
        (shape, start_deg + sweep)
    }

    let total = nodes.iter().map(|n| n.seconds).sum::<f64>().max(1.0);
    let depth = max_depth(nodes);
    let mut shape = Shape::new();
    let mut angle = -90.0;
    for node in nodes {
        let (next_shape, end) = draw_node(
            shape,
            node,
            0,
            depth,
            angle,
            total,
            t.uncategorized,
            classes,
        );
        shape = next_shape;
        angle = end;
    }
    col()
        .key("cat-sunburst")
        .w_full()
        .child(canvas(shape.view_box(340.0, 320.0)).size(340.0, 320.0))
}
