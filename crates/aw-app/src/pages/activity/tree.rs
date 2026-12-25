//! Ports of `visualizations/CategoryTree.vue` and
//! `visualizations/SunburstClock.vue` driven by real categorized event data.

use std::collections::HashMap;

use crate::theme::awtype as type_;
use rune::tok::TextStyle;
use rune::{Align, Color, Cursor, El, Icon, Shape, Tx, canvas, col, el, hairline, icon, row, text};

use crate::AppState;
use crate::model::format_duration;
use crate::theme::AwTheme;
use crate::ui;

use super::categorize::{ClassRule, color_for_category};
use super::transform::Categorized;

pub(crate) static PLUS_SQUARE_ICON: Icon = Icon::svg(
    "regular/plus-square",
    r#"<svg viewBox="0 0 448 512"><path d="M352 240v32c0 6.6-5.4 12-12 12h-88v88c0 6.6-5.4 12-12 12h-32c-6.6 0-12-5.4-12-12v-88h-88c-6.6 0-12-5.4-12-12v-32c0-6.6 5.4-12 12-12h88v-88c0-6.6 5.4-12 12-12h32c6.6 0 12 5.4 12 12v88h88c6.6 0 12 5.4 12 12zM448 80v352c0 26.5-21.5 48-48 48h-352c-26.5 0-48-21.5-48-48v-352c0-26.5 21.5-48 48-48h352c26.5 0 48 21.5 48 48zM400 426v-340c0-3.3-2.7-6-6-6h-340c-3.3 0-6 2.7-6 6v340c0 3.3 2.7 6 6 6h340c3.3 0 6-2.7 6-6z" fill="currentColor"/></svg>"#,
);
pub(crate) static MINUS_SQUARE_ICON: Icon = Icon::svg(
    "regular/minus-square",
    r#"<svg viewBox="0 0 448 512"><path d="M108 284c-6.6 0-12-5.4-12-12v-32c0-6.6 5.4-12 12-12h232c6.6 0 12 5.4 12 12v32c0 6.6-5.4 12-12 12h-232zM448 80v352c0 26.5-21.5 48-48 48h-352c-26.5 0-48-21.5-48-48v-352c0-26.5 21.5-48 48-48h352c26.5 0 48 21.5 48 48zM400 426v-340c0-3.3-2.7-6-6-6h-340c-3.3 0-6 2.7-6 6v340c0 3.3 2.7 6 6 6h340c3.3 0 6-2.7 6-6z" fill="currentColor"/></svg>"#,
);
pub(crate) static CIRCLE_ICON: Icon = Icon::svg(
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
    let box_el = el()
        .size(16.0, 16.0)
        .radius(2.0)
        .border(1.0, if checked { t.primary } else { t.border })
        .fill(if checked { t.primary } else { t.surface })
        .center();
    if checked {
        box_el.child(icon(&ui::icons::CHECK, 12.0).color(t.on_selection))
    } else {
        box_el
    }
}

/// The Category Tree visualization: expandable rows per category with
/// durations, and a working "Show percent" checkbox.
pub fn category_tree(
    nodes: &[CatNode],
    show_percent: bool,
    expanded: &[String],
    locale: &str,
    t: AwTheme,
) -> El {
    let total = nodes.iter().map(|n| n.seconds).sum::<f64>().max(1.0);
    let mut list = col().w_full();
    if nodes.is_empty() {
        list = list.child(
            text(crate::i18n::tr(locale, "visualizations.noData"))
                .font(type_::body())
                .color(t.text_muted)
                .py(6.0),
        );
    }
    for node in nodes {
        list = render_node(list, node, 0, total, show_percent, expanded, locale, t);
    }
    list.child(ui::soft_rule(t).mt(12.0))
        .child(
            row()
                .key("cat-tree-show-percent")
                .role("checkbox")
                .label(crate::i18n::tr(locale, "ui.categoryTree.showPercent"))
                .checked(show_percent)
                .gap(8.0)
                .mt(12.0)
                .py(4.0)
                .center_y()
                .focusable(true)
                .focus_on_press()
                .press_on_return()
                .cursor(Cursor::Pointer)
                .focus_ring(2.0, 2.0, t.primary)
                .radius(2.0)
                .child(checkbox(show_percent, t))
                .child(
                    text(crate::i18n::tr(locale, "ui.categoryTree.showPercent"))
                        .font(type_::body())
                        .color(t.text),
                )
                .on_press(|s: &mut AppState, _tx: &mut Tx| {
                    s.pages.activity.show_percent = !s.pages.activity.show_percent;
                }),
        )
}

fn render_node(
    mut list: El,
    node: &CatNode,
    depth: usize,
    total: f64,
    show_percent: bool,
    expanded: &[String],
    locale: &str,
    t: AwTheme,
) -> El {
    let path_key = node.path.join(">");
    let is_expanded = expanded.iter().any(|p| p == &path_key);
    let has_children = !node.children.is_empty();
    let value = if show_percent {
        format!("{:.0}%", node.seconds / total * 100.0)
    } else {
        crate::model::format_duration_locale(node.seconds, locale)
    };
    let key = format!("cat-tree-{path_key}");
    let display_name = super::categorize::category_segment_label(locale, &node.name);
    let mut label = row()
        .items_start()
        .gap(6.0)
        .grow(1.0)
        .shrink()
        .min_w(0.0);
    if has_children {
        label = label.child(
            icon(
                if is_expanded {
                    &ui::icons::CHEVRON_DOWN
                } else {
                    &ui::icons::CHEVRON_RIGHT
                },
                12.0,
            )
            .color(t.text_muted)
            .mt(3.0),
        );
    } else {
        label = label.child(
            el().w(12.0).child(
                el().size(4.0, 4.0).fill(t.quiet).mt(7.0).ml(4.0),
            ),
        );
    }
    label = label.child(
        text(display_name.clone())
            .font(type_::body())
            .color(t.text)
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .wrap(),
    );
    let mut category_row = row()
        .w_full()
        .min_h(32.0)
        .items_start()
        .py(5.0)
        .justify_between()
        .gap(12.0)
        .pl(depth as f32 * 16.0)
        .pr(2.0)
        .key(key)
        .role(if has_children { "button" } else { "text" })
        .label(display_name)
        .focusable(has_children)
        .focus_on_press()
        .press_on_return()
        .radius(2.0)
        .focus_ring(2.0, 2.0, t.primary)
        .cursor(if has_children {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .child(label)
        .child(
            text(value)
                .font(type_::figure_small())
                .color(t.text)
                .align(Align::End),
        );
    if has_children {
        category_row = category_row.on_press(move |s: &mut AppState, _tx: &mut Tx| {
            let expanded = &mut s.pages.activity.expanded_categories;
            if let Some(pos) = expanded.iter().position(|p| p == &path_key) {
                expanded.remove(pos);
            } else {
                expanded.push(path_key.clone());
            }
        });
    }
    list = list.child(category_row);
    if is_expanded {
        for child in &node.children {
            list = render_node(
                list,
                child,
                depth + 1,
                total,
                show_percent,
                expanded,
                locale,
                t,
            );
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

#[derive(Clone, Debug, PartialEq)]
struct SunburstLabel {
    text: String,
    x: f32,
    y: f32,
    width: f32,
    font_px: f32,
    rotate_deg: f32,
    ink: Color,
}

fn sunburst_label_font_px(relative_depth: usize) -> f32 {
    match relative_depth {
        1 => 11.0,
        2 => 10.0,
        3 => 9.0,
        _ => 8.0,
    }
}

fn sunburst_text_width(text: &str, font_px: f32) -> f32 {
    rune::text::measure(text, &[], TextStyle::new(font_px, 400.0), None).0
}

/// Port of upstream `fitLabel`: keep the full label when it fits the radial
/// space, otherwise the longest prefix plus an ellipsis. `None` means the
/// library would have clipped away even the first glyph.
fn fit_label(text: &str, max_width: f32, font_px: f32) -> Option<String> {
    if sunburst_text_width(text, font_px) <= max_width {
        return Some(text.to_string());
    }
    let chars = text.chars().collect::<Vec<_>>();
    let truncated = |len: usize| {
        let mut candidate = chars[..len].iter().collect::<String>();
        while candidate.ends_with(char::is_whitespace) {
            candidate.pop();
        }
        candidate.push('…');
        candidate
    };
    let mut lo = 0usize;
    let mut hi = chars.len().saturating_sub(1);
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if sunburst_text_width(&truncated(mid), font_px) <= max_width {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    (lo > 0).then(|| truncated(lo))
}

fn collect_sunburst_labels(
    nodes: &[CatNode],
    total: f64,
    depth: usize,
    partition_depth: usize,
    start_deg: f32,
    classes: &[ClassRule],
    inherited: Color,
    out: &mut Vec<SunburstLabel>,
) -> f32 {
    const CX: f32 = 170.0;
    const CY: f32 = 160.0;
    const RADIUS: f32 = 125.0;
    const MAX_LABEL_OVERFLOW: f32 = 45.0;
    let mut angle = start_deg;
    for node in nodes {
        let node_color = color_for_category(classes, &node.path, inherited);
        let sweep = (node.seconds / total) as f32 * 360.0;
        let rings = partition_depth as f32;
        let inner = RADIUS * (depth as f32 / rings).sqrt();
        let outer = RADIUS * ((depth + 1) as f32 / rings).sqrt();
        if sweep > 0.3 {
            let overflow = if node.children.is_empty() {
                MAX_LABEL_OVERFLOW
            } else {
                0.0
            };
            let max_width = outer - inner + overflow - 6.0;
            let font_px = sunburst_label_font_px(depth);
            if let Some(label) = fit_label(&node.name, max_width, font_px) {
                let mid = (angle + angle + sweep) * 0.5;
                let radians = mid.to_radians();
                // vue-d3-sunburst anchors radial labels 5px outside the ring's
                // inner edge. Rotating about the label centre is the closest
                // retained-mode equivalent of its SVG transform.
                let radial = inner + 5.0 + (outer - inner).max(0.0) * 0.5;
                let width = sunburst_text_width(&label, font_px);
                let cx = CX + radians.cos() * radial;
                let cy = CY + radians.sin() * radial;
                let rotate_deg = if (mid.rem_euclid(360.0)) < 90.0 || mid.rem_euclid(360.0) > 270.0
                {
                    mid
                } else {
                    mid + 180.0
                };
                out.push(SunburstLabel {
                    text: label,
                    x: cx - width * 0.5,
                    y: cy - font_px * 0.65,
                    width,
                    font_px,
                    rotate_deg,
                    ink: crate::theme::ink_on(node_color),
                });
            }
        }
        collect_sunburst_labels(
            &node.children,
            total,
            depth + 1,
            partition_depth,
            angle,
            classes,
            node_color,
            out,
        );
        angle += sweep;
    }
    angle
}

/// Data-driven port of `vue-d3-sunburst`: proportional arcs on a square-root
/// radial scale, including the hidden white "All" root that leaves the central
/// hole and the radially-oriented fitted category labels.
pub fn sunburst(nodes: &[CatNode], classes: &[ClassRule], locale: &str, t: AwTheme) -> El {
    if nodes.is_empty() {
        return col().key("cat-sunburst").w_full().child(
            text(crate::i18n::tr(locale, "visualizations.noData"))
                .font(type_::body())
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
        separator: Color,
    ) -> (Shape, f32) {
        const CX: f32 = 170.0;
        const CY: f32 = 160.0;
        const RADIUS: f32 = 125.0;
        let sweep = (node.seconds / total) as f32 * 360.0;
        let rings = max_depth as f32;
        // vue-d3-sunburst uses d3.scaleSqrt over the normalized partition
        // depth. The hidden root consumes the first band; for the fixture's
        // four partition bands this gives radii 62.5 / 88.4 / 108.3 / 125,
        // including the central hole left by the white "All" root.
        let inner = RADIUS * (depth as f32 / rings).sqrt();
        let outer = RADIUS * ((depth + 1) as f32 / rings).sqrt();
        let color = color_for_category(classes, &node.path, inherited);
        if sweep > 0.286 {
            let path = ring_segment(CX, CY, outer, inner, start_deg, start_deg + sweep);
            shape = shape.fill_path(&path, color);
            shape = shape.stroke_path(&path, 1.5, rune::LineCap::Butt, separator);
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
                separator,
            );
            shape = next_shape;
            child_start = child_end;
        }
        (shape, start_deg + sweep)
    }

    let total = nodes.iter().map(|n| n.seconds).sum::<f64>().max(1.0);
    let depth = max_depth(nodes);
    let partition_depth = depth + 1;
    let mut shape = Shape::new();
    let mut angle = -90.0;
    for node in nodes {
        let (next_shape, end) = draw_node(
            shape,
            node,
            1,
            partition_depth,
            angle,
            total,
            t.uncategorized,
            classes,
            t.surface,
        );
        shape = next_shape;
        angle = end;
    }
    let mut labels = Vec::new();
    collect_sunburst_labels(
        nodes,
        total,
        1,
        partition_depth,
        -90.0,
        classes,
        t.uncategorized,
        &mut labels,
    );
    let mut chart = el()
        .size(340.0, 320.0)
        .child(canvas(shape.view_box(340.0, 320.0)).size(340.0, 320.0));
    for label in labels {
        chart = chart.child(
            text(label.text)
                .font(TextStyle::new(label.font_px, 500.0).lh(label.font_px * 1.2))
                .color(label.ink)
                .w(label.width.max(1.0))
                .h(label.font_px * 1.2)
                .align(Align::Center)
                .rotate(label.rotate_deg.to_radians())
                .absolute(label.x, label.y),
        );
    }
    col().key("cat-sunburst").w_full().items_center().child(chart)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sunburst_labels_use_real_font_metrics() {
        assert!(sunburst_text_width("iiii", 11.0) < sunburst_text_width("mmmm", 11.0));
    }

    #[test]
    fn sunburst_labels_fit_like_upstream() {
        assert_eq!(fit_label("Work", 40.0, 11.0).as_deref(), Some("Work"));
        assert_eq!(fit_label("Programming", 5.0, 11.0), None);
        let fitted = fit_label("ActivityWatch", 40.0, 11.0).unwrap();
        assert!(fitted.ends_with('…'));
        assert!(sunburst_text_width(&fitted, 11.0) <= 40.0);
    }

    #[test]
    fn sunburst_first_ring_uses_hidden_root_band() {
        let nodes = vec![CatNode {
            name: "Work".into(),
            path: vec!["Work".into()],
            seconds: 60.0,
            children: vec![CatNode {
                name: "Programming".into(),
                path: vec!["Work".into(), "Programming".into()],
                seconds: 60.0,
                children: Vec::new(),
            }],
        }];
        let mut labels = Vec::new();
        collect_sunburst_labels(&nodes, 60.0, 1, 3, -90.0, &[], crate::theme::rgb(204, 204, 204), &mut labels);
        assert_eq!(labels.len(), 2);
        assert_eq!(labels[0].font_px, 11.0);
        assert_eq!(labels[1].font_px, 10.0);
    }
}
