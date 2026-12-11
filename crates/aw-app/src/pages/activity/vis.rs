//! Dynamic Activity view rendering and editing.
//!
//! Mirrors upstream `ActivityView.vue` and `SelectableVisualization.vue`: a
//! view is a stable id/name plus an ordered list of visualization elements.
//! Edit mode works on the draft in `State.views`; Save writes the complete
//! array to the server's `views` setting and Cancel restores the confirmed
//! baseline.

use std::collections::HashMap;

use aw_models::Event;
use chrono::Local;
use rune::tok::TextStyle;
use rune::{
    Align, Color, Cursor, El, LineCap, NativeView, Shape, TextEdit, Tx, canvas, col, el, hairline,
    row, spacer, text, text_input,
};
use rune_kit::{ControlSize, Kit, Select, SelectAppearance, SelectOption, SelectState};
use serde_json::{Value, json};

use crate::AppState;
use crate::model::{CoreData, Usage, data_string, event_seconds, format_duration};
use crate::pages::timeline::viz::{color_from_string, short_bucket_label, title_for_event};
use crate::routes::Route;
use crate::theme::awtype as type_;
use crate::theme::{AwTheme, rgb};

use super::bars::{Bars, summary_bars};
use super::categorize::{ClassRule, color_for_category, score_for_category};
use super::transform::Categorized;
use super::tree::{CatNode, category_tree, sunburst};
use super::views::{self, View, ViewElement};
use super::{
    browser_events, category_period_barchart, editor_events, hourly_barchart, keyed_usage,
    last_path_component, missing_watcher_note, query_events, query_usage, vis_title,
};

const META_SMALL: TextStyle = TextStyle::new(12.0, 400.0).lh(16.0);

pub fn ensure_views_loaded(s: &mut AppState) {
    if s.pages.activity.views_loaded {
        return;
    }
    let loaded = s
        .core_ready()
        .map(|core| views::load_views(&core.settings))
        .unwrap_or_else(views::default_views);
    let state = &mut s.pages.activity;
    state.confirmed_views = loaded.clone();
    state.views = loaded;
    state.views_loaded = true;
}

/// The view list to display. Server settings are authoritative outside edit
/// mode; `prefer_local_views` only bridges the small window between a
/// successful synchronous POST and the app's next ten-second core refresh.
pub fn effective_views(state: &super::State, core: &CoreData) -> Vec<View> {
    let server_views = views::load_views(&core.settings);
    if state.editing || state.views_dirty {
        return state.views.clone();
    }
    if state.prefer_local_views.get() {
        let fresh_write = state
            .prefer_local_views_since
            .get()
            .is_some_and(|instant| instant.elapsed() < std::time::Duration::from_secs(2));
        if server_views == state.views || !fresh_write {
            state.prefer_local_views.set(false);
            state.prefer_local_views_since.set(None);
            server_views
        } else {
            state.views.clone()
        }
    } else {
        server_views
    }
}

fn mark_views_dirty(s: &mut AppState) {
    ensure_views_loaded(s);
    s.pages.activity.views_dirty = true;
}

/// Which editing flow started a views-save mutation. The answer carries it
/// back so central polling can apply the matching success/rollback semantics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ViewsSaveKind {
    /// Edit-mode Save: on success edit mode closes; errors land in
    /// `save_error` with the draft untouched.
    Edit,
    /// New-view Create: on success the modal closes and resets; errors roll
    /// back only the added view (by id) and land in `new_view_error`.
    CreateView(String),
}

/// Answer of the background views-save mutation: the exact draft snapshot
/// written to the server (the staleness key), the originating flow, and the
/// transport outcome. Stored in `State::views_save_loader`.
pub(crate) type ViewsSaveAnswer = (Vec<View>, ViewsSaveKind, Result<(), String>);

/// Answer of the background settings reload behind edit-mode Cancel: the id
/// of the view being edited when Cancel was pressed (for the upstream
/// missing-after-reload redirect, `None` when no redirect applies) and the
/// fetched settings value. Stored in `State::views_reload_loader`.
pub(crate) type ViewsReloadAnswer = (Option<String>, Result<Value, String>);

/// Persist the complete draft array in a background worker. The snapshot and
/// its serialized value are cheap and captured synchronously so the worker
/// closure only performs network IO. This deliberately writes only the
/// `views` key, like upstream `settingsStore.update({ views: draft })`; the
/// answer carries the snapshot and flow back so stale or failed writes apply
/// the same semantics the synchronous write did.
fn start_save_views(s: &mut AppState, kind: ViewsSaveKind) {
    ensure_views_loaded(s);
    if s.pages.activity.saving {
        return;
    }
    let snapshot = s.pages.activity.views.clone();
    let value = views::views_to_value(&snapshot);
    s.pages.activity.saving = true;
    s.pages.activity.views_save_loader.request(
        (s.server_url.clone(), value, snapshot, kind),
        |(server_url, value, snapshot, kind)| {
            let result = crate::api::client_for(&server_url).and_then(|client| {
                client
                    .set_setting("views", &value)
                    .map_err(|err| err.to_string())
            });
            (snapshot, kind, result)
        },
    );
}

/// Reload the server-side settings behind edit-mode Cancel in a background
/// worker, matching upstream `discard()`, which honors external changes made
/// while editing instead of restoring a stale local baseline.
fn start_reload_views(s: &mut AppState, edited_view_id: Option<String>) {
    ensure_views_loaded(s);
    if s.pages.activity.saving {
        return;
    }
    s.pages.activity.saving = true;
    s.pages.activity.views_reload_loader.request(
        (s.server_url.clone(), edited_view_id),
        |(server_url, edited_view_id)| {
            let result = crate::api::client_for(&server_url).and_then(|client| {
                client
                    .get_settings()
                    .map_err(|err| err.to_string())
                    .and_then(|settings| {
                        serde_json::to_value(settings).map_err(|err| err.to_string())
                    })
            });
            (edited_view_id, result)
        },
    );
}

/// Consume a finished views-save answer in central polling. A successful save
/// may already have reached the server even when the answer is stale (the
/// draft changed while the write was in flight), so the confirmed baseline
/// always advances to the written snapshot while edit mode only closes when
/// the draft is unchanged. A failed save is not a rollback either: the write
/// may still have reached the server, exactly like upstream's rejected await.
pub(crate) fn apply_views_save_answer(
    s: &mut AppState,
    snapshot: Vec<View>,
    kind: ViewsSaveKind,
    result: Result<(), String>,
) {
    let mut refresh = false;
    {
        let state = &mut s.pages.activity;
        state.saving = false;
        state.new_view_saving = false;
        match result {
            Ok(()) => {
                let stale = state.views != snapshot;
                state.confirmed_views = snapshot;
                if stale {
                    // The write reached the server but the draft moved on while
                    // it was in flight: the server now holds the snapshot, so
                    // keep the newer draft dirty and edit mode open instead of
                    // confirming edits the server never saw.
                    state.views_dirty = true;
                } else {
                    state.views_dirty = false;
                    state.save_error.clear();
                    state.prefer_local_views.set(true);
                    state
                        .prefer_local_views_since
                        .set(Some(std::time::Instant::now()));
                    match kind {
                        ViewsSaveKind::Edit => {
                            state.editing = false;
                            state.confirm_remove = false;
                        }
                        ViewsSaveKind::CreateView(_) => {
                            state.new_view_error.clear();
                            state.new_view_open = false;
                            state.new_view_id.replace_text("");
                            state.new_view_name.replace_text("");
                            // Upstream only closes the modal here; it does not
                            // navigate away from the currently selected view.
                        }
                    }
                    refresh = true;
                }
            }
            Err(err) => match kind {
                ViewsSaveKind::Edit => state.save_error = err,
                ViewsSaveKind::CreateView(id) => {
                    // Match upstream: remove only the view this form just added,
                    // preserving any pre-existing layout draft.
                    views::remove_view(&mut state.views, &id);
                    state.new_view_error = err;
                }
            },
        }
    }
    if refresh {
        s.force_refresh = true;
    }
}

/// Consume a finished settings-reload answer in central polling. Success
/// replaces the draft and baseline with the reloaded views and closes edit
/// mode; failure matches upstream `discard()` by leaving edit mode open and
/// surfacing the error instead of discarding to a stale baseline.
pub(crate) fn apply_views_reload_answer(
    s: &mut AppState,
    edited_view_id: Option<String>,
    result: Result<Value, String>,
) {
    let mut refresh = false;
    let mut redirect_to_default = false;
    {
        let state = &mut s.pages.activity;
        state.saving = false;
        match result {
            Ok(settings) => {
                // Upstream Cancel reloads the server-side settings, so
                // external changes made while editing are honored too.
                let loaded = views::load_views(&settings);
                redirect_to_default = edited_view_id
                    .as_ref()
                    .is_some_and(|id| !loaded.iter().any(|view| &view.id == id));
                state.confirmed_views = loaded.clone();
                state.views = loaded;
                state.views_loaded = true;
                state.views_dirty = false;
                state.editing = false;
                state.confirm_remove = false;
                state.save_error.clear();
                state.prefer_local_views.set(false);
                state.prefer_local_views_since.set(None);
                refresh = true;
            }
            Err(err) => state.save_error = err,
        }
    }
    if redirect_to_default {
        if let Route::Activity { view_id, .. } = &mut s.route {
            *view_id = Some("default".into());
        }
    }
    if refresh {
        s.force_refresh = true;
    }
}

/// Small busy label shown while a views save/reload worker is in flight; the
/// `saving` flag already inertly guards every conflicting control, matching
/// how upstream's awaited save/discard blocks further editing.
fn busy_text(state: &super::State, locale: &str, t: AwTheme) -> El {
    let label = if state.views_save_loader.is_pending() {
        crate::i18n::tr(locale, "activityView.saving")
    } else if state.views_reload_loader.is_pending() {
        crate::i18n::tr(locale, "activityView.reloading")
    } else {
        ""
    };
    text(label).font(type_::LABEL).color(t.text_muted)
}

fn danger(message: impl Into<String>, _t: AwTheme) -> El {
    col()
        .w_full()
        .radius(4.0)
        .border(1.0, rgb(245, 194, 199))
        .fill(rgb(248, 215, 218))
        .px(10.0)
        .py(7.0)
        .child(
            text(message.into())
                .font(type_::BODY)
                .color(rgb(114, 28, 36)),
        )
}

fn info(message: impl Into<String>, t: AwTheme) -> El {
    col()
        .w_full()
        .radius(4.0)
        .border(1.0, t.border)
        .fill(t.surface_muted)
        .px(10.0)
        .py(7.0)
        .child(
            text(message.into())
                .font(type_::BODY)
                .color(t.text)
                .wrap()
                .w_full(),
        )
}

fn warning(message: impl Into<String>, t: AwTheme) -> El {
    let _ = t;
    col()
        .w_full()
        .radius(4.0)
        .border(1.0, crate::theme::rgb(255, 238, 186))
        .fill(crate::theme::rgb(255, 243, 205))
        .px(8.0)
        .py(4.0)
        .child(
            text(message.into())
                .font(type_::LABEL)
                .color(crate::theme::rgb(133, 100, 4))
                .wrap()
                .w_full(),
        )
}

/// Centered Bootstrap-like modal layer used by the New view and custom
/// visualization dialogs. The pinned scrim keeps the rest of the dashboard
/// visible but visually inactive, as upstream's modal does.
pub fn modal_overlay(key: &'static str, content: El) -> El {
    el().key(key)
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.45,
        })
        .center()
        .child(content)
}

fn action_button(
    key: impl Into<String>,
    label: impl Into<String>,
    fill: Color,
    foreground: Color,
    border: Color,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let label = label.into();
    let key = key.into();
    el().key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .h(31.0)
        .px(11.0)
        .center()
        .radius(4.0)
        .fill(fill)
        .hover_fill(fill.alpha((fill.a * 0.88).max(0.0)))
        .border(1.0, border)
        .child(text(label).font(type_::LABEL).color(foreground))
        .on_press(on_press)
}

fn mini_button(
    key: impl Into<String>,
    label: &'static str,
    enabled: bool,
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let key = key.into();
    el().key(key)
        .role("button")
        .label(label)
        .focusable(enabled)
        .focus_on_press()
        .press_on_return()
        .cursor(if enabled {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .size(22.0, 22.0)
        .center()
        .radius(3.0)
        .fill(if enabled { t.surface } else { t.surface_muted })
        .hover_fill(if enabled {
            t.surface_muted
        } else {
            t.surface_muted
        })
        .border(1.0, t.border)
        .child(
            text(label)
                .font(type_::LABEL)
                .color(if enabled { t.text } else { t.text_muted }),
        )
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if enabled {
                on_press(s, tx);
            }
        })
}

fn input_box(
    key: String,
    edit: &TextEdit,
    placeholder: &'static str,
    width: f32,
    t: AwTheme,
    access: impl for<'a> Fn(&'a mut AppState) -> &'a mut TextEdit + 'static,
) -> El {
    el().key(format!("{key}-box"))
        .w(width)
        .px(7.0)
        .py(4.0)
        .radius(4.0)
        .fill(t.surface)
        .border(1.0, t.border)
        .child(
            text_input(edit, type_::BODY)
                .key(key)
                .label(placeholder)
                .placeholder(placeholder, t.text_muted)
                .single_line()
                .color(t.text)
                .on_edit(access),
        )
}

fn select_state(state: &super::State, key: &str) -> SelectState {
    state
        .select_states
        .borrow()
        .get(key)
        .copied()
        .unwrap_or_default()
}

fn select_access(key: String) -> impl for<'a> Fn(&'a mut AppState) -> &'a mut SelectState {
    move |s: &mut AppState| {
        s.pages
            .activity
            .select_states
            .get_mut()
            .entry(key.clone())
            .or_default()
    }
}

fn update_element_props(
    s: &mut AppState,
    view_id: &str,
    index: usize,
    update: impl FnOnce(&mut ViewElement),
) {
    mark_views_dirty(s);
    if let Some(view) = s
        .pages
        .activity
        .views
        .iter_mut()
        .find(|view| view.id == view_id)
    {
        if let Some(element) = view.elements.get_mut(index) {
            update(element);
        }
    }
}

pub struct ActivityData<'a> {
    pub locale: &'a str,
    pub core: &'a CoreData,
    pub server_url: &'a str,
    pub host: &'a str,
    pub period: &'a str,
    pub classes: &'a [ClassRule],
    pub app_usage: &'a [Usage],
    pub app_cats: &'a HashMap<String, Vec<String>>,
    pub title_usage: &'a [Usage],
    pub title_cats: &'a HashMap<String, Vec<String>>,
    pub category_usage: &'a [(Usage, Vec<String>)],
    pub cat_nodes: &'a [CatNode],
    pub category_events: &'a [Event],
    pub categorized: &'a [Categorized<'a>],
    pub start_hour: i64,
}

fn browser_usage(data: &ActivityData<'_>, kind: &str) -> Option<Vec<Usage>> {
    let events = browser_events(data.core, data.host);
    if events.is_empty() {
        return None;
    }
    let (section, field, fallback): (&str, &str, fn(&Event) -> Option<String>) = match kind {
        "top_domains" => ("domains", "$domain", |event| super::domain_of(event)),
        "top_urls" => ("urls", "url", |event| {
            data_string(event, "url").map(str::to_string)
        }),
        _ => ("titles", "title", |event| {
            data_string(event, "title").map(str::to_string)
        }),
    };
    let canonical = query_usage(&query_events(data.core, "browser", section), field);
    if !canonical.is_empty() {
        Some(canonical)
    } else {
        Some(keyed_usage(&events, fallback))
    }
}

fn editor_usage(data: &ActivityData<'_>, kind: &str) -> Option<Vec<Usage>> {
    let events = editor_events(data.core, data.host);
    if events.is_empty() {
        return None;
    }
    let (field, key, basename): (&str, &str, bool) = match kind {
        "top_editor_files" => ("files", "file", true),
        "top_editor_projects" => ("projects", "project", true),
        _ => ("languages", "language", false),
    };
    let canonical = query_usage(&super::editor_query_events(data.core, field), key)
        .into_iter()
        .map(|mut usage| {
            if basename {
                usage.key = last_path_component(&usage.key).to_string();
            }
            usage
        })
        .collect::<Vec<_>>();
    if !canonical.is_empty() {
        return Some(canonical);
    }
    Some(keyed_usage(&events, move |event| {
        data_string(event, key)
            .map(|value| {
                if basename {
                    last_path_component(value).to_string()
                } else {
                    value.to_string()
                }
            })
            .or_else(|| (!basename).then(|| "unknown".to_string()))
    }))
}

fn stopwatch_usage(data: &ActivityData<'_>) -> Option<Vec<Usage>> {
    let canonical = query_usage(
        &query_events(data.core, "stopwatch", "stopwatch_events"),
        "label",
    );
    if !canonical.is_empty() {
        return Some(canonical);
    }
    let events = data.core.events_of_type("general.stopwatch");
    if events.is_empty()
        && !data
            .core
            .buckets
            .values()
            .any(|bucket| bucket._type == "general.stopwatch")
    {
        return None;
    }
    Some(keyed_usage(&events, |event| {
        data_string(event, "label").map(str::to_string)
    }))
}

fn bundle_id_usage(data: &ActivityData<'_>) -> Option<Vec<Usage>> {
    let mut events = Vec::new();
    for bucket in data.core.buckets.values() {
        if bucket.id.starts_with("aw-import-screentime") {
            events.extend(data.core.bucket_events(&bucket.id).iter().cloned());
        }
    }
    if events.is_empty() {
        None
    } else {
        Some(keyed_usage(&events, |event| {
            data_string(event, "classname")
                .map(str::to_string)
                .or_else(|| data_string(event, "title").map(str::to_string))
        }))
    }
}

fn usage_colors_for(
    usage: &[Usage],
    key_categories: &HashMap<String, Vec<String>>,
    classes: &[ClassRule],
    t: AwTheme,
) -> Vec<Color> {
    usage
        .iter()
        .map(|usage| {
            let path = key_categories
                .get(&usage.key)
                .cloned()
                .unwrap_or_else(|| vec![usage.key.clone()]);
            color_for_category(classes, &path, t.uncategorized)
        })
        .collect()
}

fn simple_bars(
    key: String,
    usage: &[Usage],
    colors: Vec<Color>,
    limit: usize,
    locale: &str,
    t: AwTheme,
    more: impl Fn(&mut AppState, &mut Tx) + 'static,
    less: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    summary_bars(
        Bars {
            key: &key,
            usage,
            colors,
            limit,
            with_limit: true,
        },
        locale,
        t,
        more,
        less,
    )
}

fn category_bars(data: &ActivityData<'_>, state: &super::State, t: AwTheme) -> El {
    let usage: Vec<Usage> = data
        .category_usage
        .iter()
        .map(|(usage, path)| {
            let mut usage = usage.clone();
            // Category identity remains the stored English path; upstream
            // translates only this read-only summary label.
            usage.key = super::categorize::category_path_label(data.locale, path);
            usage
        })
        .collect();
    let colors = data
        .category_usage
        .iter()
        .map(|(_, path)| color_for_category(data.classes, path, t.uncategorized))
        .collect();
    simple_bars(
        format!("vis-top-categories-{}", usage.len()),
        &usage,
        colors,
        state.limit_categories,
        data.locale,
        t,
        |s: &mut AppState, _tx: &mut Tx| s.pages.activity.limit_categories += 5,
        |s: &mut AppState, _tx: &mut Tx| s.pages.activity.limit_categories = 5,
    )
}

fn score_body(data: &ActivityData<'_>, t: AwTheme) -> El {
    if data.category_usage.is_empty() {
        return text(crate::i18n::tr(data.locale, "visualizations.noData"))
            .font(type_::BODY)
            .color(t.text_muted)
            .py(6.0);
    }
    let rows = data
        .category_usage
        .iter()
        .map(|(usage, path)| {
            let score = score_for_category(data.classes, path);
            (
                usage.clone(),
                path.clone(),
                score,
                usage.seconds / 3600.0 * score,
            )
        })
        .collect::<Vec<_>>();
    let total_score = rows.iter().map(|(_, _, _, total)| *total).sum::<f64>();
    let total_time = rows
        .iter()
        .map(|(usage, _, _, _)| usage.seconds)
        .sum::<f64>();
    let productive_time = rows
        .iter()
        .filter(|(_, _, _, total)| *total > 0.0)
        .map(|(usage, _, _, _)| usage.seconds)
        .sum::<f64>();
    let mut productive = rows
        .iter()
        .filter(|(_, _, _, total)| *total > 0.1)
        .cloned()
        .collect::<Vec<_>>();
    productive.sort_by(|a, b| b.3.total_cmp(&a.3));
    let mut distracting = rows
        .iter()
        .filter(|(_, _, _, total)| *total < -0.1)
        .cloned()
        .collect::<Vec<_>>();
    distracting.sort_by(|a, b| a.3.total_cmp(&b.3));
    let mut out = col()
        .w_full()
        .gap(8.0)
        .child(
            text(format!(
                "{} selected period",
                crate::i18n::tr(data.locale, "ui.score.for")
            ))
            .font(type_::LABEL)
            .color(t.text_muted)
            .align(Align::Center)
            .w_full(),
        )
        .child(
            text(format!(
                "{}{:.1}",
                if total_score >= 0.0 { "+" } else { "" },
                total_score
            ))
            .font(TextStyle::new(32.0, 650.0).lh(36.0))
            .color(if total_score >= 0.0 {
                rgb(25, 135, 84)
            } else {
                rgb(220, 53, 69)
            })
            .align(Align::Center)
            .w_full(),
        );
    if total_time > 0.0 {
        out = out.child(
            text(format!(
                "{:.1}% {}",
                productive_time / total_time * 100.0,
                crate::i18n::tr(data.locale, "ui.score.productive")
            ))
            .font(type_::LABEL)
            .color(t.text_muted)
            .align(Align::Center)
            .w_full(),
        );
    }
    out = out.child(hairline(t.border_light).w_full()).child(
        text(crate::i18n::tr(data.locale, "ui.score.topProductive"))
            .font(type_::LABEL)
            .color(t.text),
    );
    if productive.is_empty() {
        out = out.child(
            text(crate::i18n::tr(data.locale, "ui.score.noProductive"))
                .font(type_::LABEL)
                .color(t.text_muted),
        );
    }
    for (usage, path, _, total) in productive {
        out = out.child(score_row(data.locale, &path, total, true, usage.seconds, t));
    }
    out = out.child(hairline(t.border_light).w_full()).child(
        text(crate::i18n::tr(data.locale, "ui.score.topDistracting"))
            .font(type_::LABEL)
            .color(t.text),
    );
    if distracting.is_empty() {
        out = out.child(
            text(crate::i18n::tr(data.locale, "ui.score.noDistracting"))
                .font(type_::LABEL)
                .color(t.text_muted),
        );
    }
    for (usage, path, _, total) in distracting {
        out = out.child(score_row(
            data.locale,
            &path,
            total,
            false,
            usage.seconds,
            t,
        ));
    }
    out
}

fn score_row(
    locale: &str,
    path: &[String],
    score: f64,
    positive: bool,
    seconds: f64,
    t: AwTheme,
) -> El {
    row()
        .w_full()
        .center_y()
        .child(
            col()
                .child(
                    text(path.last().map_or_else(
                        || crate::i18n::tr(locale, "common.uncategorized").to_string(),
                        |segment| super::categorize::category_segment_label(locale, segment),
                    ))
                    .font(type_::BODY)
                    .color(t.text),
                )
                .child(
                    text(format_duration(seconds))
                        .font(META_SMALL)
                        .color(t.text_muted),
                ),
        )
        .child(spacer())
        .child(
            text(format!("{}{:.1}", if positive { "+" } else { "" }, score))
                .font(type_::H5)
                .color(if positive {
                    rgb(25, 135, 84)
                } else {
                    rgb(220, 53, 69)
                }),
        )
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
    let steps = 24;
    for i in 0..=steps {
        let angle = (start_deg + (end_deg - start_deg) * i as f32 / steps as f32).to_radians();
        let point = [cx + angle.cos() * outer, cy + angle.sin() * outer];
        path = if i == 0 {
            path.move_to(point)
        } else {
            path.line_to(point)
        };
    }
    for i in (0..=steps).rev() {
        let angle = (start_deg + (end_deg - start_deg) * i as f32 / steps as f32).to_radians();
        path = path.line_to([cx + angle.cos() * inner, cy + angle.sin() * inner]);
    }
    path.close()
}

fn sunburst_clock_body(data: &ActivityData<'_>, t: AwTheme) -> El {
    if data.period != "day" {
        return warning(
            crate::i18n::tr(data.locale, "visualizations.unsupportedPeriod"),
            t,
        );
    }
    if data.category_events.is_empty() {
        return missing_watcher_note(data.locale, t);
    }
    const SIZE: f32 = 560.0;
    const CENTER: f32 = SIZE / 2.0;
    let day_start = data.core.day_start.with_timezone(&Local);
    let mut shape = Shape::new();
    for hour in 0..24 {
        let angle = hour as f32 * 15.0 - 90.0;
        let rad = angle.to_radians();
        shape = shape.line(
            [CENTER + rad.cos() * 205.0, CENTER + rad.sin() * 205.0],
            [CENTER + rad.cos() * 214.0, CENTER + rad.sin() * 214.0],
            1.0,
            LineCap::Butt,
            t.border,
        );
    }
    for categorized in data.categorized {
        let start = categorized.event.timestamp.with_timezone(&Local);
        let end = (categorized.event.timestamp + categorized.event.duration).with_timezone(&Local);
        let start_seconds = (start - day_start).num_seconds().clamp(0, 86_400) as f32;
        let end_seconds = (end - day_start).num_seconds().clamp(0, 86_400) as f32;
        if end_seconds <= start_seconds {
            continue;
        }
        let a0 = start_seconds / 86_400.0 * 360.0 - 90.0;
        let a1 = end_seconds / 86_400.0 * 360.0 - 90.0;
        let color = color_for_category(data.classes, &categorized.path, t.uncategorized);
        let path = ring_segment(CENTER, CENTER, 205.0, 120.0, a0, a1.max(a0 + 0.25));
        shape = shape
            .fill_path(&path, color)
            .stroke_path(&path, 0.7, LineCap::Butt, Color::WHITE);
    }
    col()
        .w_full()
        .h(610.0)
        .center()
        .child(canvas(shape.view_box(SIZE, SIZE)).size(SIZE, SIZE))
        .child(
            text(crate::i18n::tr(
                data.locale,
                "ui.sunburstClock.windowActivityByTimeOfDay",
            ))
            .font(type_::LABEL)
            .color(t.text_muted)
            .align(Align::Center)
            .w_full(),
        )
}

fn daily_timeline_body(data: &ActivityData<'_>, t: AwTheme) -> El {
    if data.period != "day" {
        return warning(
            crate::i18n::tr(data.locale, "visualizations.unsupportedPeriod"),
            t,
        );
    }
    let lanes = data
        .core
        .buckets
        .values()
        .filter_map(|bucket| {
            let events = data.core.bucket_events(&bucket.id);
            (!events.is_empty()).then(|| (bucket.id.clone(), bucket._type.clone(), events))
        })
        .collect::<Vec<_>>();
    if lanes.is_empty() {
        return missing_watcher_note(data.locale, t);
    }
    const LABEL_W: f32 = 170.0;
    const WIDTH: f32 = 1080.0;
    const LANE_H: f32 = 24.0;
    const TOP: f32 = 18.0;
    let height = TOP + lanes.len() as f32 * (LANE_H + 5.0) + 20.0;
    let day_start = data.core.day_start.with_timezone(&Local);
    let mut shape = Shape::new();
    let mut labels = el().key("vis-timeline-labels").size(WIDTH, height);
    for hour in 0..=24 {
        let x = LABEL_W + (WIDTH - LABEL_W - 10.0) * hour as f32 / 24.0;
        shape = shape.line(
            [x, 8.0],
            [x, height - 18.0],
            0.6,
            LineCap::Butt,
            t.border_light,
        );
        if hour % 3 == 0 {
            labels = labels.child(
                text(hour.to_string())
                    .font(META_SMALL)
                    .color(t.text_muted)
                    .w(22.0)
                    .align(Align::Center)
                    .absolute(x - 11.0, height - 17.0),
            );
        }
    }
    for (lane, (bucket_id, bucket_type, events)) in lanes.iter().enumerate() {
        let y = TOP + lane as f32 * (LANE_H + 5.0);
        labels = labels.child(
            text(short_bucket_label(bucket_id))
                .font(META_SMALL)
                .color(t.text_muted)
                .w(LABEL_W - 8.0)
                .truncate()
                .absolute(0.0, y + 4.0),
        );
        shape = shape.fill(
            super::rect(LABEL_W, y, WIDTH - LABEL_W - 10.0, LANE_H),
            t.surface_muted.alpha(0.45),
        );
        for event in events.iter().take(600) {
            let start = event.timestamp.with_timezone(&Local);
            let end = (event.timestamp + event.duration).with_timezone(&Local);
            let s = (start - day_start).num_seconds().clamp(0, 86_400) as f32 / 86_400.0;
            let e = (end - day_start).num_seconds().clamp(0, 86_400) as f32 / 86_400.0;
            if e <= s {
                continue;
            }
            let x = LABEL_W + s * (WIDTH - LABEL_W - 10.0);
            let w = ((e - s) * (WIDTH - LABEL_W - 10.0)).max(1.0);
            let title = title_for_event(bucket_type, event);
            shape = shape.fill(
                super::rect(x, y + 2.0, w, LANE_H - 4.0),
                color_from_string(&title),
            );
        }
    }
    labels.child(
        canvas(shape.view_box(WIDTH, height))
            .size(WIDTH, height)
            .absolute(0.0, 0.0),
    )
}

fn format_bucket_value(value: Option<Value>) -> String {
    match value {
        None | Some(Value::Null) => "Unknown".into(),
        Some(Value::Array(values)) => values
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| value.to_string())
            })
            .collect::<Vec<_>>()
            .join(" > "),
        Some(Value::String(value)) => value,
        Some(value @ Value::Object(_)) => value.to_string(),
        Some(value) => value.to_string(),
    }
}

fn bucket_value_identity(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => "[\"unknown\"]".into(),
        Some(Value::Array(values)) => format!(
            "[\"array\",[{}]]",
            values
                .iter()
                .map(|value| bucket_value_identity(Some(value)))
                .collect::<Vec<_>>()
                .join(",")
        ),
        Some(Value::Object(object)) => {
            let mut keys = object.keys().collect::<Vec<_>>();
            keys.sort();
            format!(
                "[\"object\",[{}]]",
                keys.into_iter()
                    .map(|key| format!(
                        "[{},{}]",
                        serde_json::to_string(key).unwrap_or_else(|_| "\"\"".into()),
                        bucket_value_identity(object.get(key))
                    ))
                    .collect::<Vec<_>>()
                    .join(",")
            )
        }
        Some(Value::String(value)) => format!(
            "[\"string\",{}]",
            serde_json::to_string(value).unwrap_or_else(|_| "\"\"".into())
        ),
        Some(Value::Bool(value)) => format!("[\"boolean\",{value}]"),
        Some(Value::Number(value)) => format!("[\"number\",{value}]"),
    }
}

fn bucket_value_type(value: Option<&Value>) -> &'static str {
    match value {
        None | Some(Value::Null) => "unknown",
        Some(Value::Array(_)) => "array",
        Some(Value::Object(_)) => "object",
        Some(Value::String(_)) => "string",
        Some(Value::Number(_)) => "number",
        Some(Value::Bool(_)) => "boolean",
    }
}

fn event_field_value(event: &Event, field: &str) -> Option<Value> {
    let trimmed = field.trim().trim_start_matches("data.");
    if trimmed.is_empty() {
        return None;
    }
    let mut current: Option<&Value> = None;
    for (offset, part) in trimmed.split('.').enumerate() {
        current = if offset == 0 {
            event.data.get(part)
        } else {
            current.and_then(|value| value.get(part))
        };
        current?;
    }
    current.cloned()
}

fn bucket_data_body(
    element: &ViewElement,
    view_id: &str,
    index: usize,
    data: &ActivityData<'_>,
    state: &super::State,
    t: AwTheme,
    kit: &Kit,
    overlays: &mut Vec<El>,
) -> El {
    let mut buckets = data.core.buckets.values().collect::<Vec<_>>();
    buckets.sort_by(|a, b| a.id.cmp(&b.id));
    let configured_bucket = views::prop_string(element, "bucketId").unwrap_or("");
    let bucket_id =
        if !configured_bucket.is_empty() && data.core.buckets.contains_key(configured_bucket) {
            configured_bucket.to_string()
        } else {
            buckets
                .iter()
                .find(|bucket| bucket.hostname == data.host)
                .or_else(|| buckets.first())
                .map(|bucket| bucket.id.clone())
                .unwrap_or_default()
        };
    if bucket_id.is_empty() {
        return info(
            crate::i18n::tr(data.locale, "ui.topBucket.selectWatcher"),
            t,
        );
    }
    let events = data.core.bucket_events(&bucket_id);
    let mut fields = Vec::new();
    for event in events.iter().take(100) {
        for key in event.data.keys() {
            if !fields.contains(key) {
                fields.push(key.clone());
            }
        }
    }
    fields.sort();
    let configured_field = views::prop_string(element, "field").unwrap_or("");
    let field = if !configured_field.is_empty() {
        configured_field.to_string()
    } else {
        fields.first().cloned().unwrap_or_else(|| "__custom".into())
    };
    let custom_field = views::prop_string(element, "customField")
        .unwrap_or("")
        .to_string();
    let effective_field = if field == "__custom" {
        custom_field.clone()
    } else {
        field.clone()
    };

    let bucket_options = buckets
        .iter()
        .map(|bucket| {
            SelectOption::new(
                bucket.id.clone(),
                format!("{} ({})", bucket.id, bucket._type),
            )
        })
        .collect::<Vec<_>>();
    let bucket_key = format!("bucket-select-{view_id}-{index}");
    let bucket_select_state = select_state(state, &bucket_key);
    let selected_bucket = bucket_id.clone();
    let view_for_bucket = view_id.to_string();
    let bucket_select = Select::options(bucket_key.clone(), bucket_options)
        .current(Some(&selected_bucket))
        .label(crate::i18n::tr(data.locale, "ui.topBucket.bucket"))
        .appearance(SelectAppearance::Field)
        .control_size(ControlSize::Small)
        .fill()
        .open_state(&bucket_select_state, select_access(bucket_key))
        .on_choose(move |s: &mut AppState, id, _tx| {
            let id = id.to_string();
            update_element_props(s, &view_for_bucket, index, |element| {
                views::set_prop(element, "bucketId", json!(id));
                views::set_prop(element, "field", json!(""));
            });
        })
        .build(kit, overlays);

    let mut field_options = fields
        .iter()
        .map(|field| SelectOption::new(field.clone(), field.clone()))
        .collect::<Vec<_>>();
    field_options.push(SelectOption::new(
        "__custom",
        crate::i18n::tr(data.locale, "ui.topBucket.customField"),
    ));
    let field_key = format!("bucket-field-select-{view_id}-{index}");
    let field_select_state = select_state(state, &field_key);
    let view_for_field = view_id.to_string();
    let field_select = Select::options(field_key.clone(), field_options)
        .current(Some(&field))
        .label(crate::i18n::tr(data.locale, "ui.topBucket.field"))
        .appearance(SelectAppearance::Field)
        .control_size(ControlSize::Small)
        .fill()
        .open_state(&field_select_state, select_access(field_key))
        .on_choose(move |s: &mut AppState, id, _tx| {
            let id = id.to_string();
            update_element_props(s, &view_for_field, index, |element| {
                views::set_prop(element, "field", json!(id));
            });
        })
        .build(kit, overlays);

    let mut out = col().w_full().gap(8.0).child(
        row()
            .w_full()
            .gap(8.0)
            .child(
                col()
                    .w_full()
                    .gap(3.0)
                    .child(
                        text(crate::i18n::tr(data.locale, "ui.topBucket.bucket"))
                            .font(META_SMALL)
                            .color(t.text_muted),
                    )
                    .child(bucket_select),
            )
            .child(
                col()
                    .w_full()
                    .gap(3.0)
                    .child(
                        text(crate::i18n::tr(data.locale, "ui.topBucket.field"))
                            .font(META_SMALL)
                            .color(t.text_muted),
                    )
                    .child(field_select),
            ),
    );

    if field == "__custom" || fields.is_empty() {
        let edit_key = format!("bucket-custom-field-{view_id}-{index}");
        let edit_snapshot = {
            let mut edits = state.top_bucket_custom_fields.borrow_mut();
            edits
                .entry(edit_key.clone())
                .or_insert_with(|| TextEdit::new(&custom_field))
                .clone()
        };
        let access_key = edit_key.clone();
        let view_for_custom = view_id.to_string();
        out = out.child(
            el().w_full()
                .px(7.0)
                .py(4.0)
                .radius(4.0)
                .fill(t.surface)
                .border(1.0, t.border)
                .child(
                    text_input(&edit_snapshot, type_::BODY)
                        .key(edit_key)
                        .label(crate::i18n::tr(data.locale, "ui.topBucket.customField"))
                        .placeholder(
                            crate::i18n::tr(data.locale, "ui.topBucket.fieldPlaceholder"),
                            t.text_muted,
                        )
                        .single_line()
                        .color(t.text)
                        .on_edit(move |s: &mut AppState| {
                            s.pages
                                .activity
                                .top_bucket_custom_fields
                                .get_mut()
                                .entry(access_key.clone())
                                .or_insert_with(|| TextEdit::new(""))
                        })
                        .on_input_change(move |s: &mut AppState, _tx: &mut Tx| {
                            let key = format!("bucket-custom-field-{view_for_custom}-{index}");
                            let value = s
                                .pages
                                .activity
                                .top_bucket_custom_fields
                                .get_mut()
                                .get(&key)
                                .map(|edit| edit.text.clone())
                                .unwrap_or_default();
                            update_element_props(s, &view_for_custom, index, |element| {
                                views::set_prop(element, "field", json!("__custom"));
                                views::set_prop(element, "customField", json!(value));
                            });
                        }),
                ),
        );
    }

    if effective_field.trim().is_empty() {
        return out.child(info(
            crate::i18n::tr(data.locale, "ui.topBucket.pickField"),
            t,
        ));
    }
    struct BucketRow {
        display: String,
        raw: Option<Value>,
        seconds: f64,
        events_count: usize,
    }

    let mut totals: HashMap<String, BucketRow> = HashMap::new();
    for event in events {
        let raw = event_field_value(event, &effective_field);
        let identity = bucket_value_identity(raw.as_ref());
        let entry = totals.entry(identity).or_insert_with(|| BucketRow {
            display: format_bucket_value(raw.clone()),
            raw,
            seconds: 0.0,
            events_count: 0,
        });
        entry.seconds += event_seconds(event);
        entry.events_count += 1;
    }
    let mut rows = totals.into_values().collect::<Vec<_>>();

    // Upstream keeps JSON-like value identity separate from presentation. If
    // two distinct non-string values format to the same label, annotate them
    // with their type (and collision suffixes) rather than merging them.
    let mut label_counts: HashMap<String, usize> = HashMap::new();
    for row in &rows {
        *label_counts.entry(row.display.clone()).or_default() += 1;
    }
    let mut used_labels = rows
        .iter()
        .map(|row| row.display.clone())
        .collect::<std::collections::HashSet<_>>();
    for row in &mut rows {
        if label_counts.get(&row.display).copied().unwrap_or(0) < 2
            || matches!(row.raw.as_ref(), Some(Value::String(_)))
        {
            continue;
        }
        let type_name = bucket_value_type(row.raw.as_ref());
        let text = match &row.raw {
            Some(value @ Value::Array(_)) => value.to_string(),
            _ => row.display.clone(),
        };
        let base = format!("{text} ({type_name})");
        let mut label = base.clone();
        let mut suffix = 2usize;
        while used_labels.contains(&label) {
            label = format!("{base} #{suffix}");
            suffix += 1;
        }
        used_labels.insert(label.clone());
        row.display = label;
    }

    rows.sort_by(|a, b| b.seconds.total_cmp(&a.seconds));
    let usage = rows
        .into_iter()
        .map(|row| Usage {
            key: row.display,
            seconds: row.seconds,
            events: row.events_count,
        })
        .collect::<Vec<_>>();
    if usage.is_empty() {
        return out.child(warning(
            crate::i18n::tr(data.locale, "ui.topBucket.noEvents"),
            t,
        ));
    }
    let colors = usage
        .iter()
        .map(|item| color_from_string(&item.key))
        .collect();
    out.child(simple_bars(
        format!("top-bucket-{view_id}-{index}"),
        &usage,
        colors,
        state.limit_bucket_data,
        data.locale,
        t,
        |s: &mut AppState, _tx: &mut Tx| s.pages.activity.limit_bucket_data += 5,
        |s: &mut AppState, _tx: &mut Tx| s.pages.activity.limit_bucket_data = 5,
    ))
}

pub(crate) struct CustomVisSurface {
    native_view: NativeView,
    loaded_url: String,
    #[cfg(target_os = "macos")]
    webview: Option<objc2::rc::Retained<objc2_web_kit::WKWebView>>,
}

impl CustomVisSurface {
    pub(crate) fn new() -> Self {
        Self {
            native_view: NativeView::new(),
            loaded_url: String::new(),
            #[cfg(target_os = "macos")]
            webview: None,
        }
    }

    fn native_view(&self) -> NativeView {
        self.native_view.clone()
    }

    #[cfg(target_os = "macos")]
    fn has_webview(&self) -> bool {
        self.webview.is_some()
    }

    #[cfg(not(target_os = "macos"))]
    fn has_webview(&self) -> bool {
        false
    }

    #[cfg(target_os = "macos")]
    #[allow(unsafe_code)]
    fn sync_webview(&mut self, url: &str) {
        use objc2::rc::Retained;
        use objc2::{ClassType, MainThreadMarker};
        use objc2_core_foundation::{CGPoint, CGRect, CGSize};
        use objc2_foundation::{NSString, NSURL, NSURLRequest};
        use objc2_web_kit::{WKWebView, WKWebViewConfiguration};
        use rune::raw_window_handle::{HasWindowHandle, RawWindowHandle};

        if self.webview.is_none() {
            let Some(mtm) = MainThreadMarker::new() else {
                return;
            };
            if !self.native_view.is_backed() {
                return;
            }
            let Ok(handle) = self.native_view.window_handle() else {
                return;
            };
            let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
                return;
            };
            // SAFETY: `NativeView` owns a live NSView container on the main
            // thread. Retaining it only for the addSubview call keeps that
            // ownership with Rune rather than transferring it here.
            let Some(container) = (unsafe {
                Retained::retain(appkit.ns_view.as_ptr().cast::<objc2_app_kit::NSView>())
            }) else {
                return;
            };
            // SAFETY: main-thread WebKit object construction, verified by the
            // MainThreadMarker required by these APIs.
            let configuration = unsafe { WKWebViewConfiguration::new(mtm) };
            let frame = CGRect {
                origin: CGPoint { x: 0.0, y: 0.0 },
                size: CGSize {
                    width: 300.0,
                    height: 150.0,
                },
            };
            // SAFETY: `configuration` is a live main-thread object and the
            // resulting webview is retained in Acta state until surface drop.
            let webview = unsafe {
                WKWebView::initWithFrame_configuration(mtm.alloc(), frame, &configuration)
            };
            container.addSubview(webview.as_super());
            self.webview = Some(webview);
        }
        if self.loaded_url == url {
            return;
        }
        let Some(webview) = &self.webview else {
            return;
        };
        let Some(nsurl) = NSURL::URLWithString(&NSString::from_str(url)) else {
            return;
        };
        let request = NSURLRequest::requestWithURL(&nsurl);
        // SAFETY: the webview and request are live main-thread objects. The
        // returned navigation token is owned by WebKit for the load itself.
        let _navigation = unsafe { webview.loadRequest(&request) };
        self.loaded_url = url.to_string();
    }

    #[cfg(not(target_os = "macos"))]
    fn sync_webview(&mut self, _url: &str) {}
}

fn server_base_without_query(server_url: &str) -> String {
    url::Url::parse(server_url)
        .map(|mut url| {
            url.set_query(None);
            url.set_fragment(None);
            url.as_str().trim_end_matches('/').to_string()
        })
        .unwrap_or_else(|_| server_url.trim_end_matches('/').to_string())
}

fn custom_vis_body(
    element: &ViewElement,
    view_id: &str,
    index: usize,
    data: &ActivityData<'_>,
    state: &super::State,
    t: AwTheme,
) -> El {
    let watcher = views::prop_string(element, "visname").unwrap_or("aw-watcher-");
    let title = views::prop_string(element, "title")
        .unwrap_or(crate::i18n::tr(data.locale, "visualizations.customVis"));
    let start = data.core.day_start.to_rfc3339();
    let end = data.core.day_end.to_rfc3339();
    let base = server_base_without_query(data.server_url);
    let link = format!(
        "{base}/pages/{watcher}/?hostname={}&start={}&end={}&title={}",
        url::form_urlencoded::byte_serialize(data.host.as_bytes()).collect::<String>(),
        url::form_urlencoded::byte_serialize(start.as_bytes()).collect::<String>(),
        url::form_urlencoded::byte_serialize(end.as_bytes()).collect::<String>(),
        url::form_urlencoded::byte_serialize(title.as_bytes()).collect::<String>(),
    );
    let key = format!("{view_id}-{index}");
    let embedded = {
        let mut surfaces = state.custom_vis_surfaces.borrow_mut();
        let surface = surfaces.entry(key).or_insert_with(CustomVisSurface::new);
        surface.sync_webview(&link);
        surface.has_webview().then(|| surface.native_view())
    };
    if let Some(native_view) = embedded {
        // HTML iframes default to 300×150 CSS pixels; upstream applies no
        // additional sizing to custom visualizations.
        return el()
            .key(format!("custom-vis-frame-{view_id}-{index}"))
            .size(300.0, 150.0)
            .native_view(&native_view);
    }

    // Non-macOS targets do not yet have a backed HTML native view in Rune.
    // Keep the exact endpoint visible and externally reachable rather than
    // silently rendering unrelated data.
    col()
        .w_full()
        .gap(6.0)
        .child(
            text(crate::i18n::interpolate(
                crate::i18n::tr(data.locale, "ui.activity.customVisualizationWatcher"),
                &[("watcher", watcher)],
            ))
            .font(type_::BODY)
            .color(t.text_muted),
        )
        .child(warning(
            crate::i18n::tr(data.locale, "ui.activity.customVisualizationIframeNote"),
            t,
        ))
        .child({
            let open_link = link.clone();
            let open_label = crate::i18n::tr(data.locale, "ui.activity.openCustomVisualization");
            text(open_label)
                .font(type_::BODY)
                .color(t.primary)
                .role("link")
                .label(open_label)
                .focusable(true)
                .focus_on_press()
                .press_on_return()
                .cursor(Cursor::Pointer)
                .on_press(move |_s: &mut AppState, tx: &mut Tx| {
                    let _ = tx.open_url(&open_link);
                })
        })
        .child(
            text(link)
                .font(META_SMALL)
                .color(t.text_muted)
                .wrap()
                .w_full(),
        )
}

fn missing(kind: &str, locale: &str, t: AwTheme) -> El {
    let _ = kind;
    missing_watcher_note(locale, t)
}

fn visualization_body(
    element: &ViewElement,
    view_id: &str,
    index: usize,
    data: &ActivityData<'_>,
    state: &super::State,
    t: AwTheme,
    kit: &Kit,
    overlays: &mut Vec<El>,
) -> El {
    let empty: HashMap<String, Vec<String>> = HashMap::new();
    match element.kind.as_str() {
        "top_apps" => simple_bars(
            format!("top-apps-{view_id}-{index}"),
            data.app_usage,
            usage_colors_for(data.app_usage, data.app_cats, data.classes, t),
            state.limit_apps,
            data.locale,
            t,
            |s: &mut AppState, _tx: &mut Tx| s.pages.activity.limit_apps += 5,
            |s: &mut AppState, _tx: &mut Tx| s.pages.activity.limit_apps = 5,
        ),
        "top_titles" => simple_bars(
            format!("top-titles-{view_id}-{index}"),
            data.title_usage,
            usage_colors_for(data.title_usage, data.title_cats, data.classes, t),
            state.limit_titles,
            data.locale,
            t,
            |s: &mut AppState, _tx: &mut Tx| s.pages.activity.limit_titles += 5,
            |s: &mut AppState, _tx: &mut Tx| s.pages.activity.limit_titles = 5,
        ),
        "top_bundle_ids" => bundle_id_usage(data)
            .map(|usage| {
                simple_bars(
                    format!("bundle-ids-{view_id}-{index}"),
                    &usage,
                    usage_colors_for(&usage, &empty, data.classes, t),
                    state.limit_bundle_ids,
                    data.locale,
                    t,
                    |s: &mut AppState, _tx: &mut Tx| s.pages.activity.limit_bundle_ids += 5,
                    |s: &mut AppState, _tx: &mut Tx| s.pages.activity.limit_bundle_ids = 5,
                )
            })
            .unwrap_or_else(|| missing(&element.kind, data.locale, t)),
        "top_domains" | "top_urls" | "top_browser_titles" => browser_usage(data, &element.kind)
            .map(|usage| {
                simple_bars(
                    format!("browser-{}-{view_id}-{index}", element.kind),
                    &usage,
                    usage_colors_for(&usage, &empty, data.classes, t),
                    state.limit_browser,
                    data.locale,
                    t,
                    |s: &mut AppState, _tx: &mut Tx| s.pages.activity.limit_browser += 5,
                    |s: &mut AppState, _tx: &mut Tx| s.pages.activity.limit_browser = 5,
                )
            })
            .unwrap_or_else(|| missing(&element.kind, data.locale, t)),
        "top_editor_files" | "top_editor_projects" | "top_editor_languages" => {
            editor_usage(data, &element.kind)
                .map(|usage| {
                    simple_bars(
                        format!("editor-{}-{view_id}-{index}", element.kind),
                        &usage,
                        usage_colors_for(&usage, &empty, data.classes, t),
                        state.limit_editor,
                        data.locale,
                        t,
                        |s: &mut AppState, _tx: &mut Tx| s.pages.activity.limit_editor += 5,
                        |s: &mut AppState, _tx: &mut Tx| s.pages.activity.limit_editor = 5,
                    )
                })
                .unwrap_or_else(|| missing(&element.kind, data.locale, t))
        }
        "top_categories" => category_bars(data, state, t),
        "category_tree" => category_tree(
            data.cat_nodes,
            state.show_percent,
            &state.expanded_categories,
            data.locale,
            t,
        ),
        "category_sunburst" => sunburst(data.cat_nodes, data.classes, data.locale, t),
        "timeline_barchart" => {
            if data.core.category_by_period.is_empty() {
                hourly_barchart(
                    data.category_events,
                    data.classes,
                    data.start_hour,
                    data.locale,
                    t,
                )
            } else {
                category_period_barchart(data.core, data.classes, data.locale, t)
            }
        }
        "sunburst_clock" => sunburst_clock_body(data, t),
        "custom_vis" => custom_vis_body(element, view_id, index, data, state, t),
        "vis_timeline" => daily_timeline_body(data, t),
        "score" => score_body(data, t),
        "top_stopwatches" => stopwatch_usage(data)
            .map(|usage| {
                simple_bars(
                    format!("stopwatches-{view_id}-{index}"),
                    &usage,
                    usage_colors_for(&usage, &empty, data.classes, t),
                    state.limit_stopwatches,
                    data.locale,
                    t,
                    |s: &mut AppState, _tx: &mut Tx| s.pages.activity.limit_stopwatches += 5,
                    |s: &mut AppState, _tx: &mut Tx| s.pages.activity.limit_stopwatches = 5,
                )
            })
            .unwrap_or_else(|| missing(&element.kind, data.locale, t)),
        "top_bucket_data" => {
            bucket_data_body(element, view_id, index, data, state, t, kit, overlays)
        }
        _ => warning(
            crate::i18n::interpolate(
                crate::i18n::tr(data.locale, "ui.activity.unknownVisualization"),
                &[("type", element.kind.as_str())],
            ),
            t,
        ),
    }
}

fn type_select(
    element: &ViewElement,
    view_id: &str,
    index: usize,
    data: &ActivityData<'_>,
    state: &super::State,
    saving: bool,
    kit: &Kit,
    overlays: &mut Vec<El>,
) -> El {
    let options = views::VISUALIZATION_TYPES
        .iter()
        .map(|kind| {
            let title = views::visualization_title(data.locale, kind);
            let label = if visualization_available(kind, data) {
                title.to_string()
            } else {
                format!(
                    "{title} {}",
                    crate::i18n::tr(data.locale, "visualizations.noData")
                )
            };
            SelectOption::new(*kind, label)
        })
        .collect::<Vec<_>>();
    let key = format!("vis-type-{view_id}-{index}");
    let select_state = select_state(state, &key);
    let view_id_owned = view_id.to_string();
    Select::options(key.clone(), options)
        .current(Some(element.kind.as_str()))
        // Upstream exposes the type menu behind a compact cog at the card's
        // right edge rather than a full-width select field.
        .current_label(Some("⚙"))
        .label("Visualization type")
        .appearance(SelectAppearance::Inline)
        .control_size(ControlSize::Small)
        .disabled(saving)
        .open_state(&select_state, select_access(key))
        .on_choose(move |s: &mut AppState, id, _tx| {
            if s.pages.activity.saving {
                return;
            }
            let kind = id.to_string();
            if kind == "custom_vis" {
                ensure_views_loaded(s);
                let st = &mut s.pages.activity;
                st.custom_vis_pending_element = Some(index);
                st.custom_vis_watcher.replace_text("aw-watcher-");
                st.custom_vis_title.replace_text("");
                st.custom_vis_error.clear();
                st.custom_vis_open = true;
                return;
            }
            mark_views_dirty(s);
            views::edit_element(
                &mut s.pages.activity.views,
                &view_id_owned,
                index,
                kind,
                Some(json!({})),
            );
        })
        .build(kit, overlays)
}

fn visualization_card(
    element: &ViewElement,
    view_id: &str,
    index: usize,
    element_count: usize,
    editing: bool,
    data: &ActivityData<'_>,
    state: &super::State,
    t: AwTheme,
    kit: &Kit,
    overlays: &mut Vec<El>,
) -> El {
    let large = views::is_large(&element.kind);
    let mut title_row = row().w_full().center_y().gap(5.0);
    if editing {
        title_row = title_row.child(text("☰").font(type_::BODY).color(t.text_muted));
    }
    title_row = title_row.child(vis_title(
        views::visualization_title(data.locale, &element.kind),
        t,
    ));
    title_row = title_row.child(spacer());
    if editing {
        let view_prev = view_id.to_string();
        let view_next = view_id.to_string();
        let view_remove = view_id.to_string();
        title_row = title_row.child(type_select(
            element,
            view_id,
            index,
            data,
            state,
            state.saving,
            kit,
            overlays,
        ));
        title_row = title_row.child(mini_button(
            format!("vis-move-left-{view_id}-{index}"),
            "←",
            index > 0 && !state.saving,
            t,
            move |s: &mut AppState, _tx: &mut Tx| {
                mark_views_dirty(s);
                views::move_visualization(&mut s.pages.activity.views, &view_prev, index, -1);
            },
        ));
        title_row = title_row.child(mini_button(
            format!("vis-move-right-{view_id}-{index}"),
            "→",
            index + 1 < element_count && !state.saving,
            t,
            move |s: &mut AppState, _tx: &mut Tx| {
                mark_views_dirty(s);
                views::move_visualization(&mut s.pages.activity.views, &view_next, index, 1);
            },
        ));
        title_row = title_row.child(mini_button(
            format!("vis-remove-{view_id}-{index}"),
            "×",
            !state.saving,
            t,
            move |s: &mut AppState, _tx: &mut Tx| {
                mark_views_dirty(s);
                views::remove_visualization(&mut s.pages.activity.views, &view_remove, index);
            },
        ));
    }
    let mut card = col()
        .key(format!("vis-{view_id}-{index}-{}", element.kind))
        .gap(8.0);
    // Bootstrap's visualization columns occupy the full row for large
    // visualizations and one third for small ones. The fixed desktop width is
    // retained, but small cards may shrink once wrapping has put them alone
    // on a narrow row.
    if large {
        card = card.w_full();
    } else {
        card = card.w(340.0).shrink().min_w(240.0);
    }
    card.child(title_row).child(visualization_body(
        element, view_id, index, data, state, t, kit, overlays,
    ))
}

fn visualization_available(kind: &str, data: &ActivityData<'_>) -> bool {
    let availability = &data.core.availability;
    match kind {
        "top_apps" => availability.window || availability.android,
        "top_titles" => availability.window,
        "top_bundle_ids" => data
            .core
            .buckets
            .keys()
            .any(|bucket_id| bucket_id.starts_with("aw-import-screentime")),
        "top_domains" | "top_urls" | "top_browser_titles" => availability.browser,
        "top_editor_files" | "top_editor_languages" | "top_editor_projects" => availability.editor,
        "top_categories" | "category_tree" | "category_sunburst" | "score" => availability.category,
        "sunburst_clock" => availability.window,
        "top_stopwatches" => availability.stopwatch,
        "timeline_barchart" | "vis_timeline" | "custom_vis" | "top_bucket_data" => true,
        _ => true,
    }
}

pub fn render_activity_view(
    view: &View,
    editing: bool,
    data: &ActivityData<'_>,
    state: &super::State,
    t: AwTheme,
    kit: &Kit,
    overlays: &mut Vec<El>,
) -> El {
    let mut out = col()
        .key(format!("activity-view-{}", view.id))
        .w_full()
        .gap(0.0);
    if !state.save_error.is_empty() {
        out = out.child(danger(state.save_error.clone(), t).mb(8.0));
    }
    if view.elements.is_empty() {
        out = out.child(
            text(crate::i18n::interpolate(
                crate::i18n::tr(
                    data.locale,
                    if editing {
                        "activity.emptyViewEdit"
                    } else {
                        "activity.emptyViewView"
                    },
                ),
                &[("name", view.name.as_str())],
            ))
            .font(type_::BODY)
            .color(t.text_muted)
            .py(8.0),
        );
    }
    let hide_unsupported = data
        .core
        .settings
        .get("hideUnsupportedVisualizations")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mut current_row = row().w_full().items_start().gap(32.0).flex_wrap();
    let mut columns = 0usize;
    let mut row_count = 0usize;
    for (index, element) in view.elements.iter().enumerate() {
        if !editing && hide_unsupported && !visualization_available(&element.kind, data) {
            continue;
        }
        let large = views::is_large(&element.kind);
        if columns == 3 || (large && columns > 0) {
            out = out.child(current_row);
            out = out.child(el().h(45.0));
            current_row = row().w_full().items_start().gap(32.0).flex_wrap();
            columns = 0;
            row_count += 1;
        }
        let card = visualization_card(
            element,
            &view.id,
            index,
            view.elements.len(),
            editing,
            data,
            state,
            t,
            kit,
            overlays,
        );
        if large {
            out = out.child(current_row);
            out = out.child(el().h(if columns == 0 && row_count == 0 {
                0.0
            } else {
                20.0
            }));
            out = out.child(card);
            out = out.child(el().h(25.0));
            current_row = row().w_full().items_start().gap(32.0).flex_wrap();
            columns = 0;
        } else {
            current_row = current_row.child(card);
            columns += 1;
        }
    }
    if columns > 0 {
        out = out.child(current_row);
    }

    if editing {
        let view_add = view.id.clone();
        out = out.child(
            action_button(
                format!("add-visualization-{}", view.id),
                format!(
                    "+  {}",
                    crate::i18n::tr(data.locale, "activityView.addVisualization")
                ),
                t.surface,
                t.text,
                outline_color_dark(),
                move |s: &mut AppState, _tx: &mut Tx| {
                    if s.pages.activity.saving {
                        return;
                    }
                    mark_views_dirty(s);
                    views::add_visualization(&mut s.pages.activity.views, &view_add, "top_apps");
                },
            )
            .w_full()
            .h(52.0)
            .mt(12.0),
        );
    }
    out
}

fn outline_color_dark() -> Color {
    rgb(33, 37, 41)
}

pub fn missing_view_panel(view_id: &str, locale: &str, t: AwTheme) -> El {
    col()
        .key("activity-missing-view")
        .w_full()
        .mt(12.0)
        .radius(4.0)
        .border(1.0, t.warning)
        .fill(t.info)
        .px(12.0)
        .py(9.0)
        .gap(5.0)
        .child(
            text(crate::i18n::interpolate(
                crate::i18n::tr(locale, "ui.activity.missingView"),
                &[("view", view_id)],
            ))
            .font(type_::BODY)
            .color(t.text)
            .wrap()
            .w_full(),
        )
        .child(
            text(crate::i18n::tr(locale, "ui.activity.goDefault"))
                .font(type_::BODY)
                .color(t.primary)
                .key("activity-go-default-view")
                .role("link")
                .label(crate::i18n::tr(locale, "ui.activity.goDefault"))
                .focusable(true)
                .focus_on_press()
                .press_on_return()
                .cursor(Cursor::Pointer)
                .on_press(|s: &mut AppState, _tx: &mut Tx| {
                    if let Route::Activity { view_id, .. } = &mut s.route {
                        *view_id = Some("default".into());
                    }
                }),
        )
}

/// Edit controls for the upstream edge case where the draft's final view was
/// removed: the visualization grid is absent, but Save/Cancel/Restore remain
/// available so the empty array can be persisted or discarded.
pub fn empty_edit_controls(state: &super::State, locale: &str, t: AwTheme) -> El {
    let mut out = col().w_full().mt(12.0).gap(8.0);
    if !state.save_error.is_empty() {
        out = out.child(danger(state.save_error.clone(), t));
    }
    let buttons = row()
        .w_full()
        .center_y()
        .gap(8.0)
        .child(spacer())
        .child(busy_text(state, locale, t))
        .child(action_button(
            "empty-view-save",
            crate::i18n::tr(locale, "activityView.save"),
            rgb(25, 135, 84),
            Color::WHITE,
            rgb(25, 135, 84),
            |s: &mut AppState, _tx: &mut Tx| {
                if s.pages.activity.saving {
                    return;
                }
                start_save_views(s, ViewsSaveKind::Edit);
            },
        ))
        .child(action_button(
            "empty-view-cancel",
            crate::i18n::tr(locale, "activityView.cancel"),
            t.surface,
            t.text,
            outline_color_dark(),
            |s: &mut AppState, _tx: &mut Tx| {
                if s.pages.activity.saving {
                    return;
                }
                start_reload_views(s, None);
            },
        ))
        .child(action_button(
            "empty-view-restore-defaults",
            crate::i18n::tr(locale, "activityView.restoreDefaults"),
            rgb(255, 193, 7),
            rgb(33, 37, 41),
            rgb(255, 193, 7),
            |s: &mut AppState, _tx: &mut Tx| {
                if s.pages.activity.saving {
                    return;
                }
                mark_views_dirty(s);
                s.pages.activity.views = views::default_views();
                s.pages.activity.views_dirty = true;
                s.pages.activity.confirm_remove = false;
                if let Route::Activity { view_id, .. } = &mut s.route {
                    *view_id = Some("default".into());
                }
            },
        ));
    out.child(buttons).child(
        text(crate::i18n::tr(locale, "activityView.restoreUnsavedNote"))
            .font(META_SMALL)
            .color(t.text_muted),
    )
}

pub fn edit_controls(view: &View, state: &super::State, locale: &str, t: AwTheme) -> El {
    if state.editing {
        let view_id = view.id.clone();
        let view_for_rename = view.id.clone();
        let view_for_cancel = view.id.clone();
        let view_for_restore = view.id.clone();
        let view_for_live = view_for_rename.clone();
        let name_input = el()
            .key(format!("view-rename-{}-box", view.id))
            .w(250.0)
            .px(7.0)
            .py(4.0)
            .radius(4.0)
            .fill(t.surface)
            .border(1.0, t.border)
            .child(
                text_input(&state.edit_view_name, type_::BODY)
                    .key(format!("view-rename-{}", view.id))
                    .label(crate::i18n::tr(locale, "activity.viewName"))
                    .placeholder(crate::i18n::tr(locale, "activity.viewName"), t.text_muted)
                    .single_line()
                    .color(t.text)
                    .on_edit(|s: &mut AppState| &mut s.pages.activity.edit_view_name)
                    .on_input_change(move |s: &mut AppState, _tx: &mut Tx| {
                        ensure_views_loaded(s);
                        let name = s.pages.activity.edit_view_name.text.clone();
                        if let Some(view) = s
                            .pages
                            .activity
                            .views
                            .iter_mut()
                            .find(|view| view.id == view_for_live)
                        {
                            if view.name != name {
                                view.name = name;
                                s.pages.activity.views_dirty = true;
                            }
                        }
                    }),
            );
        let buttons = row()
            .w_full()
            .mt(12.0)
            .center_y()
            .gap(8.0)
            .child(
                text(crate::i18n::tr(locale, "activity.viewName"))
                    .font(type_::LABEL)
                    .color(t.text_muted),
            )
            .child(name_input)
            .child(spacer())
            .child(busy_text(state, locale, t))
            .child(action_button(
                format!("view-save-{}", view.id),
                crate::i18n::tr(locale, "activityView.save"),
                rgb(25, 135, 84),
                Color::WHITE,
                rgb(25, 135, 84),
                move |s: &mut AppState, _tx: &mut Tx| {
                    if s.pages.activity.saving {
                        return;
                    }
                    ensure_views_loaded(s);
                    let name_empty = s
                        .pages
                        .activity
                        .views
                        .iter()
                        .find(|view| view.id == view_id)
                        .is_some_and(|view| view.name.trim().is_empty());
                    if name_empty {
                        s.pages.activity.save_error =
                            crate::i18n::tr(&crate::effective_locale(s), "activity.errMissingName")
                                .into();
                        return;
                    }
                    start_save_views(s, ViewsSaveKind::Edit);
                },
            ))
            .child(action_button(
                format!("view-cancel-{}", view.id),
                crate::i18n::tr(locale, "activityView.cancel"),
                t.surface,
                t.text,
                outline_color_dark(),
                move |s: &mut AppState, _tx: &mut Tx| {
                    if s.pages.activity.saving {
                        return;
                    }
                    start_reload_views(s, Some(view_for_cancel.clone()));
                },
            ));
        let danger_row = row()
            .w_full()
            .mt(8.0)
            .center_y()
            .gap(8.0)
            .child(spacer())
            .child(action_button(
                format!("view-restore-defaults-{}", view.id),
                crate::i18n::tr(locale, "activityView.restoreDefaults"),
                rgb(255, 193, 7),
                rgb(33, 37, 41),
                rgb(255, 193, 7),
                move |s: &mut AppState, _tx: &mut Tx| {
                    if s.pages.activity.saving {
                        return;
                    }
                    mark_views_dirty(s);
                    s.pages.activity.views = views::default_views();
                    s.pages.activity.views_dirty = true;
                    s.pages.activity.confirm_remove = false;
                    if let Route::Activity { view_id, .. } = &mut s.route {
                        *view_id = Some("default".into());
                    }
                },
            ))
            .child(action_button(
                format!("view-remove-{}", view.id),
                crate::i18n::tr(locale, "activityView.remove"),
                rgb(220, 53, 69),
                Color::WHITE,
                rgb(220, 53, 69),
                move |s: &mut AppState, _tx: &mut Tx| {
                    if !s.pages.activity.saving {
                        s.pages.activity.confirm_remove = true;
                    }
                },
            ));
        let mut out = col().w_full().child(buttons).child(danger_row).child(
            text(crate::i18n::tr(locale, "activityView.unsavedChangesNote"))
                .font(META_SMALL)
                .color(t.text_muted)
                .mt(4.0),
        );
        if state.confirm_remove {
            let view_remove = view_for_restore.clone();
            out = out.child(
                col()
                    .w_full()
                    .label(crate::i18n::tr(locale, "activityView.removeViewTitle"))
                    .mt(8.0)
                    .radius(4.0)
                    .border(1.0, rgb(245, 194, 199))
                    .fill(rgb(248, 215, 218))
                    .px(10.0)
                    .py(8.0)
                    .gap(7.0)
                    .child(
                        text(format!(
                            "{} \"{}\"?",
                            crate::i18n::tr(locale, "activityView.removeViewConfirm"),
                            view.name
                        ))
                        .font(type_::BODY)
                        .color(rgb(114, 28, 36)),
                    )
                    .child(
                        text(format!(
                            "{} {} {}",
                            crate::i18n::tr(locale, "activityView.removeViewHint"),
                            crate::i18n::tr(locale, "activityView.restoreDefaults"),
                            crate::i18n::tr(locale, "activityView.removeViewRestoreHint")
                        ))
                        .font(META_SMALL)
                        .color(rgb(114, 28, 36)),
                    )
                    .child(
                        row()
                            .gap(8.0)
                            .child(action_button(
                                format!("confirm-remove-{}", view.id),
                                crate::i18n::tr(locale, "activityView.removeViewOk"),
                                rgb(220, 53, 69),
                                Color::WHITE,
                                rgb(220, 53, 69),
                                move |s: &mut AppState, _tx: &mut Tx| {
                                    mark_views_dirty(s);
                                    views::remove_view(&mut s.pages.activity.views, &view_remove);
                                    s.pages.activity.confirm_remove = false;
                                    if let Route::Activity { view_id, .. } = &mut s.route {
                                        *view_id = Some("default".into());
                                    }
                                },
                            ))
                            .child(action_button(
                                format!("cancel-remove-{}", view.id),
                                "Cancel",
                                t.surface,
                                t.text,
                                t.border,
                                |s: &mut AppState, _tx: &mut Tx| {
                                    s.pages.activity.confirm_remove = false
                                },
                            )),
                    ),
            );
        }
        out
    } else {
        row().w_full().mt(10.0).child(spacer()).child(action_button(
            format!("edit-view-{}", view.id),
            format!("✎  {}", crate::i18n::tr(locale, "activityView.editView")),
            t.surface,
            t.text,
            outline_color_dark(),
            {
                let name = view.name.clone();
                move |s: &mut AppState, _tx: &mut Tx| {
                    ensure_views_loaded(s);
                    s.pages.activity.editing = true;
                    s.pages.activity.edit_view_name.replace_text(&name);
                    s.pages.activity.save_error.clear();
                    s.pages.activity.confirm_remove = false;
                }
            },
        ))
    }
}

pub fn new_view_panel(state: &super::State, locale: &str, t: AwTheme) -> El {
    let mut panel = col()
        .role("dialog")
        .label(crate::i18n::tr(locale, "activity.newViewTitle"))
        .modal(true, |s: &mut AppState| {
            if !s.pages.activity.new_view_saving {
                s.pages.activity.new_view_open = false;
            }
        })
        .key("new-view-panel")
        .w(430.0)
        .fill(t.surface)
        .mb(14.0)
        .radius(4.0)
        .border(1.0, t.border)
        .px(14.0)
        .py(10.0)
        .gap(8.0)
        .child(vis_title(
            crate::i18n::tr(locale, "activity.newViewTitle"),
            t,
        ));
    if !state.new_view_error.is_empty() {
        panel = panel.child(danger(state.new_view_error.clone(), t));
    }
    panel
        .child(
            row()
                .center_y()
                .gap(8.0)
                .child(
                    text(crate::i18n::tr(locale, "activity.viewId"))
                        .font(type_::LABEL)
                        .color(t.text_muted)
                        .w(50.0),
                )
                .child(input_box(
                    "new-view-id".into(),
                    &state.new_view_id,
                    "my-view",
                    280.0,
                    t,
                    |s: &mut AppState| &mut s.pages.activity.new_view_id,
                )),
        )
        .child(
            row()
                .center_y()
                .gap(8.0)
                .child(
                    text(crate::i18n::tr(locale, "activity.viewName"))
                        .font(type_::LABEL)
                        .color(t.text_muted)
                        .w(50.0),
                )
                .child(input_box(
                    "new-view-name".into(),
                    &state.new_view_name,
                    crate::i18n::tr(locale, "activity.viewNamePlaceholder"),
                    280.0,
                    t,
                    |s: &mut AppState| &mut s.pages.activity.new_view_name,
                )),
        )
        .child(
            row()
                .gap(8.0)
                .child(busy_text(state, locale, t))
                .child(action_button(
                    "new-view-create",
                    crate::i18n::tr(locale, "activity.create"),
                    rgb(25, 135, 84),
                    Color::WHITE,
                    rgb(25, 135, 84),
                    |s: &mut AppState, _tx: &mut Tx| {
                        if s.pages.activity.new_view_saving || s.pages.activity.saving {
                            return;
                        }
                        ensure_views_loaded(s);
                        // Upstream checks the raw input (`=== ''`), so whitespace
                        // is a valid if unusual id/name and is preserved verbatim.
                        let id = s.pages.activity.new_view_id.text.clone();
                        let name = s.pages.activity.new_view_name.text.clone();
                        let effective_locale = crate::effective_locale(s);
                        if let Err(err) = views::validate_new_view(
                            &effective_locale,
                            &s.pages.activity.views,
                            &id,
                            &name,
                        ) {
                            s.pages.activity.new_view_error = err;
                            return;
                        }
                        let added = views::add_view(
                            &effective_locale,
                            &mut s.pages.activity.views,
                            id.clone(),
                            name,
                        );
                        if let Err(err) = added {
                            s.pages.activity.new_view_error = err;
                            return;
                        }
                        s.pages.activity.new_view_saving = true;
                        start_save_views(s, ViewsSaveKind::CreateView(id));
                    },
                ))
                .child(action_button(
                    "new-view-cancel",
                    crate::i18n::tr(locale, "activityView.cancel"),
                    t.surface,
                    t.text,
                    t.border,
                    |s: &mut AppState, _tx: &mut Tx| {
                        s.pages.activity.new_view_open = false;
                        s.pages.activity.new_view_error.clear();
                    },
                )),
        )
}

pub fn custom_vis_panel(
    state: &super::State,
    current_view_id: &str,
    locale: &str,
    t: AwTheme,
) -> El {
    let mut panel = col()
        .role("dialog")
        .label(crate::i18n::tr(
            locale,
            "ui.activity.addCustomVisualization",
        ))
        .modal(true, |s: &mut AppState| {
            s.pages.activity.custom_vis_open = false;
            s.pages.activity.custom_vis_error.clear();
            s.pages.activity.custom_vis_pending_element = None;
        })
        .key("custom-vis-panel")
        .w(460.0)
        .fill(t.surface)
        .mt(12.0)
        .radius(4.0)
        .border(1.0, t.border)
        .px(14.0)
        .py(10.0)
        .gap(8.0)
        .child(vis_title(
            crate::i18n::tr(locale, "ui.activity.addCustomVisualization"),
            t,
        ));
    if !state.custom_vis_error.is_empty() {
        panel = panel.child(danger(state.custom_vis_error.clone(), t));
    }
    panel
        .child(
            row()
                .center_y()
                .gap(8.0)
                .child(
                    text(crate::i18n::tr(locale, "ui.activity.watcherName"))
                        .font(type_::LABEL)
                        .color(t.text_muted)
                        .w(120.0),
                )
                .child(input_box(
                    "custom-vis-watcher".into(),
                    &state.custom_vis_watcher,
                    "aw-watcher-",
                    300.0,
                    t,
                    |s: &mut AppState| &mut s.pages.activity.custom_vis_watcher,
                )),
        )
        .child(
            row()
                .center_y()
                .gap(8.0)
                .child(
                    text(crate::i18n::tr(locale, "ui.activity.visualizationTitle"))
                        .font(type_::LABEL)
                        .color(t.text_muted)
                        .w(120.0),
                )
                .child(input_box(
                    "custom-vis-title".into(),
                    &state.custom_vis_title,
                    crate::i18n::tr(locale, "ui.activity.myVisualization"),
                    300.0,
                    t,
                    |s: &mut AppState| &mut s.pages.activity.custom_vis_title,
                )),
        )
        .child(
            row()
                .gap(8.0)
                .child(action_button(
                    "custom-vis-add",
                    crate::i18n::tr(locale, "ui.activity.add"),
                    rgb(25, 135, 84),
                    Color::WHITE,
                    rgb(25, 135, 84),
                    {
                        let view_id = current_view_id.to_string();
                        move |s: &mut AppState, _tx: &mut Tx| {
                            ensure_views_loaded(s);
                            let watcher = s.pages.activity.custom_vis_watcher.text.clone();
                            let title = s.pages.activity.custom_vis_title.text.clone();
                            let Some(index) = s.pages.activity.custom_vis_pending_element else {
                                s.pages.activity.custom_vis_error = crate::i18n::tr(
                                    &crate::effective_locale(s),
                                    "ui.activity.noPendingVisualization",
                                )
                                .into();
                                return;
                            };
                            if watcher.trim().is_empty() || title.trim().is_empty() {
                                let effective_locale = crate::effective_locale(s);
                                s.pages.activity.custom_vis_error = format!(
                                    "{} {}",
                                    crate::i18n::tr(
                                        &effective_locale,
                                        "activityView.promptWatcher"
                                    ),
                                    crate::i18n::tr(&effective_locale, "activityView.promptTitle")
                                );
                                return;
                            }
                            mark_views_dirty(s);
                            let props = json!({"visname": watcher, "title": title});
                            views::edit_element(
                                &mut s.pages.activity.views,
                                &view_id,
                                index,
                                "custom_vis".into(),
                                Some(props),
                            );
                            s.pages.activity.custom_vis_open = false;
                            s.pages.activity.custom_vis_error.clear();
                            s.pages.activity.custom_vis_pending_element = None;
                        }
                    },
                ))
                .child(action_button(
                    "custom-vis-cancel",
                    "Cancel",
                    t.surface,
                    t.text,
                    t.border,
                    |s: &mut AppState, _tx: &mut Tx| {
                        s.pages.activity.custom_vis_open = false;
                        s.pages.activity.custom_vis_error.clear();
                        s.pages.activity.custom_vis_pending_element = None;
                    },
                )),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bucket_identity_canonicalizes_object_keys_and_preserves_types() {
        let a = json!({"z": 1, "a": {"b": true}});
        let b = json!({"a": {"b": true}, "z": 1});
        assert_eq!(
            bucket_value_identity(Some(&a)),
            bucket_value_identity(Some(&b))
        );
        assert_ne!(
            bucket_value_identity(Some(&json!(1))),
            bucket_value_identity(Some(&json!("1")))
        );
    }

    #[test]
    fn custom_vis_base_strips_dashboard_token_query() {
        assert_eq!(
            server_base_without_query("http://127.0.0.1:5600/?token=secret"),
            "http://127.0.0.1:5600"
        );
    }

    fn editing_app() -> AppState {
        let mut s = AppState::default();
        let state = &mut s.pages.activity;
        state.editing = true;
        state.views_dirty = true;
        state.saving = true;
        state.views = vec![View {
            id: "custom".into(),
            name: "Custom".into(),
            elements: vec![ViewElement::new("top_apps")],
        }];
        s
    }

    #[test]
    fn save_answer_success_confirms_snapshot_and_closes_edit_mode() {
        let mut s = editing_app();
        let snapshot = s.pages.activity.views.clone();
        apply_views_save_answer(&mut s, snapshot.clone(), ViewsSaveKind::Edit, Ok(()));
        let state = &s.pages.activity;
        assert!(!state.saving);
        assert!(!state.editing);
        assert!(!state.views_dirty);
        assert_eq!(state.confirmed_views, snapshot);
        assert!(state.save_error.is_empty());
        assert!(state.prefer_local_views.get());
        assert!(s.force_refresh);
    }

    #[test]
    fn save_answer_stale_success_keeps_draft_dirty_and_edit_open() {
        let mut s = editing_app();
        let snapshot = s.pages.activity.views.clone();
        // The draft moved on while the write was in flight; the server now
        // holds the snapshot, not the newer draft.
        s.pages.activity.views[0].name = "Renamed in flight".into();
        apply_views_save_answer(&mut s, snapshot.clone(), ViewsSaveKind::Edit, Ok(()));
        let state = &s.pages.activity;
        assert!(!state.saving);
        assert_eq!(state.confirmed_views, snapshot);
        assert!(state.views_dirty);
        assert!(state.editing);
        assert!(!state.prefer_local_views.get());
        assert!(!s.force_refresh);
    }

    #[test]
    fn save_answer_edit_error_surfaces_and_keeps_draft() {
        let mut s = editing_app();
        let draft = s.pages.activity.views.clone();
        apply_views_save_answer(
            &mut s,
            draft.clone(),
            ViewsSaveKind::Edit,
            Err("connection refused".into()),
        );
        let state = &s.pages.activity;
        assert!(!state.saving);
        assert_eq!(state.save_error, "connection refused");
        assert_eq!(state.views, draft);
        assert!(state.editing);
        assert!(state.views_dirty);
    }

    #[test]
    fn save_answer_create_error_rolls_back_only_added_view() {
        let mut s = editing_app();
        s.pages.activity.new_view_saving = true;
        let mut draft = s.pages.activity.views.clone();
        draft.push(View {
            id: "added".into(),
            name: "Added".into(),
            elements: Vec::new(),
        });
        s.pages.activity.views = draft.clone();
        apply_views_save_answer(
            &mut s,
            draft,
            ViewsSaveKind::CreateView("added".into()),
            Err("server error".into()),
        );
        let state = &s.pages.activity;
        assert!(!state.saving);
        assert!(!state.new_view_saving);
        assert_eq!(state.new_view_error, "server error");
        assert!(state.views.iter().all(|view| view.id != "added"));
        assert_eq!(state.views.len(), 1);
    }

    #[test]
    fn save_answer_create_success_closes_and_resets_modal() {
        let mut s = editing_app();
        s.pages.activity.new_view_saving = true;
        s.pages.activity.new_view_open = true;
        s.pages.activity.new_view_id.replace_text("added");
        s.pages.activity.new_view_name.replace_text("Added");
        let snapshot = s.pages.activity.views.clone();
        apply_views_save_answer(
            &mut s,
            snapshot,
            ViewsSaveKind::CreateView("added".into()),
            Ok(()),
        );
        let state = &s.pages.activity;
        assert!(!state.saving);
        assert!(!state.new_view_open);
        assert!(state.new_view_id.text.is_empty());
        assert!(state.new_view_name.text.is_empty());
        // Creating a view does not leave or close edit mode for other views.
        assert!(state.editing);
    }

    #[test]
    fn reload_answer_success_replaces_views_and_redirects_missing() {
        let mut s = editing_app();
        s.route = Route::Activity {
            host: "host".into(),
            period_length: Some("day".into()),
            date: None,
            view_id: Some("custom".into()),
        };
        let server_views = views::default_views();
        let settings = json!({ "views": views::views_to_value(&server_views) });
        apply_views_reload_answer(&mut s, Some("custom".into()), Ok(settings));
        let state = &s.pages.activity;
        assert!(!state.saving);
        assert!(!state.editing);
        assert_eq!(state.views, server_views);
        assert_eq!(state.confirmed_views, server_views);
        assert!(s.force_refresh);
        if let Route::Activity { view_id, .. } = &s.route {
            assert_eq!(view_id.as_deref(), Some("default"));
        } else {
            panic!("route changed variant");
        }
    }

    #[test]
    fn reload_answer_present_view_keeps_route_and_error_keeps_edit_open() {
        let mut s = editing_app();
        s.route = Route::Activity {
            host: "host".into(),
            period_length: Some("day".into()),
            date: None,
            view_id: Some("custom".into()),
        };
        let server_views = s.pages.activity.views.clone();
        let settings = json!({ "views": views::views_to_value(&server_views) });
        apply_views_reload_answer(&mut s, Some("custom".into()), Ok(settings));
        if let Route::Activity { view_id, .. } = &s.route {
            assert_eq!(view_id.as_deref(), Some("custom"));
        } else {
            panic!("route changed variant");
        }

        let mut s = editing_app();
        apply_views_reload_answer(&mut s, None, Err("offline".into()));
        let state = &s.pages.activity;
        assert!(!state.saving);
        assert_eq!(state.save_error, "offline");
        assert!(state.editing);
        assert!(state.views_dirty);
    }
}
