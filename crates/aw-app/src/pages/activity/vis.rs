//! Dynamic Activity view rendering and editing.
//!
//! Mirrors upstream `ActivityView.vue` and `SelectableVisualization.vue`: a
//! view is a stable id/name plus an ordered list of visualization elements.
//! Edit mode works on the draft in `State.views`; Save writes the complete
//! array to the server's `views` setting and Cancel restores the confirmed
//! baseline.

use std::collections::HashMap;

use aw_models::Event;
use chrono::{DateTime, Local, Offset as _, TimeZone as _, Timelike, Utc};
use regex::Regex;
use rune::tok::TextStyle;
use rune::{
    Align, Color, Cursor, El, LineCap, NativeView, Shape, TextEdit, Tx, canvas, col, el, hairline,
    row, spacer, text, text_input,
};
use rune_kit::{ControlSize, Kit, Select, SelectAppearance, SelectOption, SelectState};
use serde_json::{Value, json};

use crate::AppState;
use crate::model::{
    CoreData, Usage, buckets_afk, buckets_window, data_string, event_seconds, format_duration,
};
use crate::pages::timeline::viz::{color_from_string, friendly_duration};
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

fn validate_or_alert_new_view(s: &mut AppState) -> bool {
    ensure_views_loaded(s);
    let locale = crate::effective_locale(s);
    let state = &mut s.pages.activity;
    let valid = views::validate_new_view(
        &locale,
        &state.views,
        &state.new_view_id.text,
        &state.new_view_name.text,
    );
    match valid {
        Ok(()) => true,
        Err(error) => {
            state.new_view_error.clear();
            crate::browser_alert(error);
            false
        }
    }
}

fn restore_default_views(s: &mut AppState) {
    mark_views_dirty(s);
    let redirect = !s.route.path().contains("default");
    let locale = crate::effective_locale(s);
    let state = &mut s.pages.activity;
    state.views = views::default_views();
    state.views_dirty = true;
    state.confirm_remove = false;
    if redirect && let Route::Activity { view_id, .. } = &mut s.route {
        *view_id = Some("default".into());
    }
    crate::browser_alert(crate::i18n::tr(&locale, "activityView.restoreAlert"));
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
    let label = if state.views_save_loader.is_busy() {
        crate::i18n::tr(locale, "activityView.saving")
    } else if state.views_reload_loader.is_busy() {
        crate::i18n::tr(locale, "activityView.reloading")
    } else {
        ""
    };
    text(label).font(type_::label()).color(t.text_muted)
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
                .font(type_::body())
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
                .font(type_::body())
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
                .font(type_::label())
                .color(crate::theme::rgb(133, 100, 4))
                .wrap()
                .w_full(),
        )
}

/// BootstrapVue's default non-centered modal layer used by the New view and
/// custom visualization dialogs. Its dialog sits 1.75rem below the viewport
/// top; the pinned scrim keeps the rest of the dashboard visually inactive.
pub fn modal_overlay(key: &'static str, content: El) -> El {
    el().key(key)
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.45,
        })
        .child(
            row()
                .w_full()
                .h_full()
                .px(8.0)
                .justify_center()
                .pt(28.0)
                .child(content),
        )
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
        .child(text(label).font(type_::label()).color(foreground))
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
                .font(type_::label())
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
            text_input(edit, type_::body())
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

fn browser_limit(state: &crate::pages::activity::State, kind: &str) -> usize {
    match kind {
        "top_domains" => state.limit_browser_domains,
        "top_urls" => state.limit_browser_urls,
        _ => state.limit_browser_titles,
    }
}

fn browser_limit_mut<'a>(
    state: &'a mut crate::pages::activity::State,
    kind: &str,
) -> &'a mut usize {
    match kind {
        "top_domains" => &mut state.limit_browser_domains,
        "top_urls" => &mut state.limit_browser_urls,
        _ => &mut state.limit_browser_titles,
    }
}

fn editor_limit(state: &crate::pages::activity::State, kind: &str) -> usize {
    match kind {
        "top_editor_files" => state.limit_editor_files,
        "top_editor_projects" => state.limit_editor_projects,
        _ => state.limit_editor_languages,
    }
}

fn editor_limit_mut<'a>(state: &'a mut crate::pages::activity::State, kind: &str) -> &'a mut usize {
    match kind {
        "top_editor_files" => &mut state.limit_editor_files,
        "top_editor_projects" => &mut state.limit_editor_projects,
        _ => &mut state.limit_editor_languages,
    }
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
            .font(type_::body())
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
            .font(type_::label())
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
            .font(type_::label())
            .color(t.text_muted)
            .align(Align::Center)
            .w_full(),
        );
    }
    out = out.child(hairline(t.border_light).w_full()).child(
        text(crate::i18n::tr(data.locale, "ui.score.topProductive"))
            .font(type_::label())
            .color(t.text),
    );
    if productive.is_empty() {
        out = out.child(
            text(crate::i18n::tr(data.locale, "ui.score.noProductive"))
                .font(type_::label())
                .color(t.text_muted),
        );
    }
    for (usage, path, _, total) in productive {
        out = out.child(score_row(data.locale, &path, total, true, usage.seconds, t));
    }
    out = out.child(hairline(t.border_light).w_full()).child(
        text(crate::i18n::tr(data.locale, "ui.score.topDistracting"))
            .font(type_::label())
            .color(t.text),
    );
    if distracting.is_empty() {
        out = out.child(
            text(crate::i18n::tr(data.locale, "ui.score.noDistracting"))
                .font(type_::label())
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
                    .font(type_::body())
                    .color(t.text),
                )
                .child(
                    text(crate::model::format_duration_locale(seconds, locale))
                        .font(META_SMALL)
                        .color(t.text_muted),
                ),
        )
        .child(spacer())
        .child(
            text(format!("{}{:.1}", if positive { "+" } else { "" }, score))
                .font(type_::h5())
                .color(if positive {
                    rgb(25, 135, 84)
                } else {
                    rgb(220, 53, 69)
                }),
        )
}

#[derive(Clone)]
struct ColorClass {
    name: Vec<String>,
    regex: Option<Regex>,
    rank: i64,
    select_keys: Vec<String>,
    color: Option<Color>,
}

fn parse_hex_color(value: &str) -> Option<Color> {
    let hex = value.strip_prefix('#')?;
    let hex = if hex.len() == 3 {
        hex.chars().map(|c| format!("{c}{c}")).collect::<String>()
    } else {
        hex.to_string()
    };
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(rgb(r, g, b))
}

fn migrated_default_color<'a>(name: &[String], color: &'a str) -> &'a str {
    match (name.join(">").as_str(), color.to_ascii_uppercase().as_str()) {
        ("Work", "#0F0") => "#4ADE80",
        ("Media", "#F33") => "#F87171",
        ("Media>Games", "#F80") => "#FB923C",
        ("Media>Video", "#F33") => "#F87171",
        ("Media>Social Media", "#FCC400") => "#FACC15",
        ("Media>Music", "#A8FC00") => "#A3E635",
        ("Comms", "#9FF") => "#67E8F9",
        _ => color,
    }
}

fn class_rule_regex(rule: &Value) -> Option<Regex> {
    if rule.get("type").and_then(Value::as_str) != Some("regex") {
        return None;
    }
    let pattern = rule
        .get("regex")
        .and_then(Value::as_str)
        .filter(|pattern| !pattern.is_empty())?;
    let ignore_case = rule
        .get("ignore_case")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let source = if ignore_case {
        format!("(?im){pattern}")
    } else {
        format!("(?m){pattern}")
    };
    Regex::new(&source).ok()
}

fn normalize_select_keys(rule: &Value) -> Vec<String> {
    let mut keys = Vec::new();
    if let Some(values) = rule.get("select_keys").and_then(Value::as_array) {
        for value in values.iter().filter_map(Value::as_str) {
            if !value.is_empty() && !keys.iter().any(|key| key == value) {
                keys.push(value.to_string());
            }
        }
    }
    keys
}

fn integer_rule_rank(rule: &Value) -> Option<i64> {
    rule.get("priority")
        .or_else(|| rule.get("weight"))
        .and_then(Value::as_i64)
}

fn parse_color_class(value: &Value) -> Option<ColorClass> {
    let name = match value.get("name") {
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(|part| part.as_str().map(str::to_string))
            .collect::<Vec<_>>(),
        Some(Value::String(part)) => vec![part.clone()],
        _ => return None,
    };
    if name.is_empty() {
        return None;
    }
    let empty = Value::Null;
    let rule = value.get("rule").unwrap_or(&empty);
    let explicit_rank = integer_rule_rank(rule);
    let color = value
        .get("data")
        .and_then(|data| data.get("color"))
        .and_then(Value::as_str)
        .map(|color| migrated_default_color(&name, color))
        .and_then(parse_hex_color);
    Some(ColorClass {
        rank: explicit_rank.unwrap_or(name.len() as i64 * 10),
        regex: class_rule_regex(rule),
        select_keys: normalize_select_keys(rule),
        name,
        color,
    })
}

fn create_missing_color_parents(classes: &mut Vec<ColorClass>) {
    let mut index = 0;
    while index < classes.len() {
        let name = classes[index].name.clone();
        for depth in 1..name.len() {
            let prefix = name[..depth].to_vec();
            if !classes.iter().any(|class| class.name == prefix) {
                classes.push(ColorClass {
                    rank: prefix.len() as i64 * 10,
                    regex: None,
                    select_keys: Vec::new(),
                    name: prefix,
                    color: None,
                });
            }
        }
        index += 1;
    }
}

/// Category matcher used by VisTimeline and SunburstClock. It keeps the
/// priority/select-keys semantics from upstream `matchString` over the
/// effective category sets, falling back to install defaults only when no
/// legacy class list has ever been stored.
fn color_classes(settings: &Value) -> Vec<ColorClass> {
    let mut classes: Vec<ColorClass> =
        crate::pages::activity::categorize::effective_category_entries(settings)
            .iter()
            .filter_map(parse_color_class)
            .collect();
    create_missing_color_parents(&mut classes);
    classes
}

fn match_color_class<'a>(
    classes: &'a [ColorClass],
    subject: &str,
    event: &Event,
) -> Option<&'a ColorClass> {
    let mut best: Option<&ColorClass> = None;
    for class in classes.iter().filter(|class| class.regex.is_some()) {
        let Some(regex) = &class.regex else { continue };
        let matches = if class.select_keys.is_empty() {
            regex.is_match(subject)
        } else {
            class.select_keys.iter().any(|key| {
                event
                    .data
                    .get(key)
                    .and_then(Value::as_str)
                    .is_some_and(|value| regex.is_match(value))
            })
        };
        if matches && best.is_none_or(|current| class.rank > current.rank) {
            best = Some(class);
        }
    }
    best
}

fn inherited_class_color(classes: &[ColorClass], class: &ColorClass) -> Color {
    if let Some(color) = class.color {
        return color;
    }
    if class.name.len() > 1 {
        let parent = class.name[..class.name.len() - 1].to_vec();
        if let Some(parent) = classes.iter().find(|candidate| candidate.name == parent) {
            return inherited_class_color(classes, parent);
        }
    }
    rgb(204, 204, 204)
}

fn js_string(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(value)) => value.clone(),
        Some(Value::Null) | None => "undefined".into(),
        Some(Value::Bool(value)) => value.to_string(),
        Some(Value::Number(value)) => value.to_string(),
        Some(value @ (Value::Array(_) | Value::Object(_))) => value.to_string(),
    }
}

fn categorization_subject(bucket_type: &str, event: &Event) -> Option<String> {
    match bucket_type {
        "currentwindow" => Some(format!(
            "{}\n{}",
            js_string(event.data.get("app")),
            js_string(event.data.get("title"))
        )),
        "web.tab.current" => Some(format!(
            "{}\n{}",
            js_string(event.data.get("title")),
            js_string(event.data.get("url"))
        )),
        kind if kind.starts_with("app.editor") => Some(js_string(event.data.get("file"))),
        kind if kind.starts_with("general.stopwatch") => Some(js_string(event.data.get("label"))),
        _ => None,
    }
}

/// Port of upstream `getCategoryColorFromEvent`, including the default-off
/// uncategorized-color fallback setting.
fn timeline_event_color(
    bucket_type: &str,
    event: &Event,
    classes: &[ColorClass],
    settings: &Value,
) -> Color {
    if let Some(subject) = categorization_subject(bucket_type, event) {
        if let Some(class) = match_color_class(classes, &subject, event) {
            return inherited_class_color(classes, class);
        }
        let fallback_enabled = settings
            .get("useColorFallback")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        return if fallback_enabled {
            color_from_string(&subject)
        } else {
            rgb(204, 204, 204)
        };
    }
    if bucket_type == "afkstatus" {
        return color_from_string(data_string(event, "status").unwrap_or(""));
    }
    color_from_string(&timeline_title_attr(bucket_type, event))
}

fn utf16_prefix(value: &str, units: usize) -> String {
    String::from_utf16_lossy(&value.encode_utf16().take(units).collect::<Vec<_>>())
}

/// Exact `getTitleAttr` presentation key from upstream `util/color.ts`.
fn timeline_title_attr(bucket_type: &str, event: &Event) -> String {
    match bucket_type {
        "currentwindow" => data_string(event, "app").unwrap_or("").to_string(),
        "web.tab.current" => {
            let url = data_string(event, "url").unwrap_or("");
            let re = Regex::new(r"^.+://(?:www.)?([^/]+)").expect("domain regex");
            re.captures(url)
                .and_then(|captures| captures.get(1))
                .map(|domain| domain.as_str().to_string())
                .unwrap_or_else(|| url.to_string())
        }
        "afkstatus" => data_string(event, "status").unwrap_or("").to_string(),
        kind if kind.starts_with("app.editor") => data_string(event, "file")
            .and_then(|file| file.rsplit('/').next())
            .unwrap_or("")
            .to_string(),
        kind if kind.starts_with("general.stopwatch") => {
            data_string(event, "label").unwrap_or("").to_string()
        }
        _ => {
            if let Some(title) = data_string(event, "title") {
                return title.to_string();
            }
            if event.data.len() == 1
                && let Some(value) = event.data.values().next().and_then(Value::as_str)
            {
                return utf16_prefix(value, 50);
            }
            String::new()
        }
    }
}

fn hsl_darken(color: Color, ratio: f32) -> Color {
    let r = color.r.clamp(0.0, 1.0);
    let g = color.g.clamp(0.0, 1.0);
    let b = color.b.clamp(0.0, 1.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let mut l = (max + min) / 2.0;
    let delta = max - min;
    let (mut h, s) = if delta <= f32::EPSILON {
        (0.0, 0.0)
    } else {
        let s = if l > 0.5 {
            delta / (2.0 - max - min)
        } else {
            delta / (max + min)
        };
        let mut h = if max == r {
            (g - b) / delta + if g < b { 6.0 } else { 0.0 }
        } else if max == g {
            (b - r) / delta + 2.0
        } else {
            (r - g) / delta + 4.0
        };
        h /= 6.0;
        (h, s)
    };
    l *= 1.0 - ratio;
    if s <= f32::EPSILON {
        return Color {
            r: l,
            g: l,
            b: l,
            a: color.a,
        };
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    fn hue_to_rgb(p: f32, q: f32, mut t: f32) -> f32 {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 1.0 / 2.0 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    }
    h = h.fract();
    Color {
        r: hue_to_rgb(p, q, h + 1.0 / 3.0),
        g: hue_to_rgb(p, q, h),
        b: hue_to_rgb(p, q, h - 1.0 / 3.0),
        a: color.a,
    }
}

fn local_clock(ts: DateTime<Utc>) -> String {
    ts.with_timezone(&Local).format("%H:%M:%S").to_string()
}

fn local_datetime(ts: DateTime<Utc>) -> String {
    ts.with_timezone(&Local)
        .format("%Y-%m-%d %H:%M:%S")
        .to_string()
}

/// Plain-text equivalent of upstream `buildTooltip`; Rune's native help rows
/// cannot contain the original HTML table or linkified URL.
fn timeline_tooltip(bucket_type: &str, event: &Event, locale: &str) -> String {
    let start = event.timestamp;
    let stop = event.timestamp + event.duration;
    let same_day =
        start.with_timezone(&Local).date_naive() == stop.with_timezone(&Local).date_naive();
    let (start_text, stop_text) = if same_day {
        (local_clock(start), local_clock(stop))
    } else {
        (local_datetime(start), local_datetime(stop))
    };
    let mut rows = vec![
        format!("Start: {start_text}"),
        format!("Stop: {stop_text}"),
        format!(
            "Duration: {}",
            friendly_duration(event_seconds(event), locale)
        ),
    ];
    match bucket_type {
        "currentwindow" => {
            rows.push(format!("App: {}", data_string(event, "app").unwrap_or("")));
            rows.push(format!(
                "Title: {}",
                data_string(event, "title").unwrap_or("")
            ));
        }
        "web.tab.current" => {
            rows.push(format!(
                "Title: {}",
                data_string(event, "title").unwrap_or("")
            ));
            rows.push(format!("URL: {}", data_string(event, "url").unwrap_or("")));
        }
        kind if kind.starts_with("app.editor") => {
            let file = data_string(event, "file").unwrap_or("");
            rows.push(format!(
                "Filename: {}",
                file.rsplit('/').next().unwrap_or("")
            ));
            rows.push(format!("Path: {file}"));
            rows.push(format!(
                "Language: {}",
                data_string(event, "language").unwrap_or("")
            ));
        }
        kind if kind.starts_with("general.stopwatch") => {
            rows.push(format!(
                "Label: {}",
                data_string(event, "label").unwrap_or("")
            ));
        }
        _ => rows.push(format!(
            "Data: {}",
            serde_json::to_string(&event.data).unwrap_or_else(|_| "{}".into())
        )),
    }
    rows.join("\n")
}

fn sunburst_help(event: &Event, title: &str, locale: &str) -> String {
    let start = event.timestamp.with_timezone(&Local);
    format!(
        "{}\n{}\n{}\n{}\n{}",
        start.format("%Y-%m-%d"),
        title,
        start.format("%H:%M:%S"),
        friendly_duration(event_seconds(event), locale),
        data_string(event, "title").unwrap_or("")
    )
}

#[derive(Clone)]
struct SunburstArc {
    depth: usize,
    x0: f64,
    x1: f64,
    event: Event,
    title: String,
    color: Color,
}

fn event_end_ms(event: &Event) -> i64 {
    event.timestamp.timestamp_millis() + event.duration.num_milliseconds()
}

/// aw-transform's five-second `flood`, duplicated at this visualization seam
/// because SunburstClock's upstream query floods both source buckets before
/// building the hierarchy. Zero-duration events are dropped; overlaps resolve
/// in favor of the later event and same-data neighbors merge.
fn flood_events(events: &[Event], pulsetime: chrono::Duration) -> Vec<Event> {
    let mut events = events.to_vec();
    events.sort_by_key(|event| (event.timestamp, event.duration));
    let negative_gap_trim_thres = chrono::Duration::milliseconds(100);
    let zero = chrono::Duration::zero();

    for index in 1..events.len() {
        let (head, tail) = events.split_at_mut(index);
        let first = &mut head[index - 1];
        let second = &mut tail[0];
        let first_end = first.calculate_endtime();
        let second_end = second.calculate_endtime();
        let gap = second.timestamp - first_end;
        if gap < zero && first.data == second.data {
            let start = first.timestamp.min(second.timestamp);
            let end = first_end.max(second_end);
            first.timestamp = start;
            first.duration = end - start;
            second.timestamp = end;
            second.duration = zero;
        } else if gap > -negative_gap_trim_thres && gap <= pulsetime {
            if first.data == second.data {
                if first.duration >= second.duration {
                    first.duration = second_end - first.timestamp;
                    second.timestamp = second_end;
                    second.duration = zero;
                } else {
                    second.timestamp = first.timestamp;
                    second.duration = second_end - second.timestamp;
                    first.duration = zero;
                }
            } else {
                let midpoint = first_end + gap / 2;
                first.duration = midpoint - first.timestamp;
                second.timestamp = midpoint;
                second.duration = second_end - midpoint;
            }
        }
    }

    let mut normalized: Vec<Event> = Vec::with_capacity(events.len());
    for event in events.into_iter().filter(|event| event.duration > zero) {
        let mut merged = false;
        while let Some(previous) = normalized.last_mut() {
            let previous_end = previous.calculate_endtime();
            let same_data = previous.data == event.data;
            if previous_end < event.timestamp || (previous_end == event.timestamp && !same_data) {
                break;
            }
            if same_data {
                let end = previous_end.max(event.calculate_endtime());
                previous.duration = end - previous.timestamp;
                merged = true;
                break;
            }
            previous.duration = event.timestamp - previous.timestamp;
            if previous.duration > zero {
                break;
            }
            normalized.pop();
        }
        if !merged {
            normalized.push(event);
        }
    }
    normalized
}

/// The upstream buildHierarchy scan. Despite the misleading `'desc'` argument
/// in the Vue code, lodash sorts both arrays ascending; boundary touches fall
/// into its catch-all arm and are still attached to the current AFK parent.
fn sunburst_hierarchy(afk_events: &[Event], window_events: &[Event]) -> Vec<(Event, Vec<Event>)> {
    let mut parents = afk_events.to_vec();
    let mut children = window_events.to_vec();
    parents.sort_by_key(|event| event.timestamp);
    children.sort_by_key(|event| event.timestamp);

    let mut result: Vec<(Event, Vec<Event>)> = Vec::new();
    let mut child_index = 0usize;
    for parent in parents {
        let parent_start = parent.timestamp;
        let parent_end = parent.timestamp + parent.duration;
        let mut assigned = Vec::new();
        while child_index < children.len() {
            let child = &children[child_index];
            let child_start = child.timestamp;
            let child_end = child.timestamp + child.duration;
            if child_end < parent_start {
                child_index += 1;
            } else if child_start > parent_start
                && child_end < parent_end
                && child_start < parent_end
            {
                assigned.push(child.clone());
                child_index += 1;
            } else if child_start > parent_end {
                break;
            } else {
                assigned.push(child.clone());
                child_index += 1;
            }
        }
        result.push((parent, assigned));
    }
    result
}

fn local_offset_at_ms(ms: i64) -> i64 {
    DateTime::<Utc>::from_timestamp_millis(ms)
        .unwrap_or_else(|| DateTime::<Utc>::from_timestamp_millis(0).unwrap())
        .with_timezone(&Local)
        .offset()
        .fix()
        .local_minus_utc() as i64
}

/// Millisecond exact port of the upstream DST-transition scan.
fn sunburst_offset_transitions(start: i64, end: i64) -> Vec<i64> {
    let mut transitions = Vec::new();
    let mut from = start;
    while from < end {
        let mut low = from;
        let mut high = (from + 3_600_000).min(end);
        let offset = local_offset_at_ms(low);
        if local_offset_at_ms(high) != offset {
            while high - low > 1 {
                let middle = (low + high) / 2;
                if local_offset_at_ms(middle) == offset {
                    low = middle;
                } else {
                    high = middle;
                }
            }
            if high < end {
                transitions.push(high);
            }
        }
        from += 3_600_000;
    }
    transitions
}

fn wall_clock_angle_ms(ms: i64) -> f64 {
    let local = DateTime::<Utc>::from_timestamp_millis(ms)
        .unwrap_or_else(|| DateTime::<Utc>::from_timestamp_millis(0).unwrap())
        .with_timezone(&Local);
    let seconds = local.hour() as f64 * 3600.0
        + local.minute() as f64 * 60.0
        + local.second() as f64
        + local.timestamp_subsec_millis() as f64 / 1000.0;
    std::f64::consts::TAU * seconds / 86_400.0
}

fn push_sunburst_arcs(
    event: &Event,
    depth: usize,
    title: String,
    color: Color,
    period_start: i64,
    period_end: i64,
    transitions: &[i64],
    out: &mut Vec<SunburstArc>,
) {
    let timestamp = event.timestamp.timestamp_millis();
    let start = timestamp.max(period_start);
    let end = event_end_ms(event).min(period_end);
    // 0.001 radians is about 14 seconds on the fixed 24-hour dial.
    if !(std::f64::consts::TAU * (end - start) as f64 / 86_400_000.0 > 0.001) {
        return;
    }
    let mut bounds = vec![start];
    bounds.extend(
        transitions
            .iter()
            .copied()
            .filter(|transition| *transition > start && *transition < end),
    );
    bounds.push(end);
    for pair in bounds.windows(2) {
        let from = pair[0];
        let to = pair[1];
        if to <= from {
            continue;
        }
        let x0 = wall_clock_angle_ms(from);
        let x1 = x0 + std::f64::consts::TAU * (to - from) as f64 / 86_400_000.0;
        out.push(SunburstArc {
            depth,
            x0,
            x1,
            event: event.clone(),
            title: title.clone(),
            color,
        });
    }
}

fn clock_point(cx: f32, cy: f32, radius: f32, angle: f64) -> [f32; 2] {
    [
        cx + radius * angle.sin() as f32,
        cy - radius * angle.cos() as f32,
    ]
}

fn fmt_point(point: [f32; 2]) -> String {
    format!("{:.3} {:.3}", point[0], point[1])
}

/// SVG annular sector using the same clockwise-from-twelve-o'clock angle
/// convention as d3.arc. Full-circle sectors are split into two half arcs
/// because SVG cannot represent one arc with coincident endpoints.
fn ring_segment_svg(cx: f32, cy: f32, outer: f32, inner: f32, start: f64, end: f64) -> String {
    let sweep = (end - start).max(0.0);
    let outer_start = fmt_point(clock_point(cx, cy, outer, start));
    let outer_end = fmt_point(clock_point(cx, cy, outer, end));
    let inner_end = fmt_point(clock_point(cx, cy, inner, end));
    let inner_start = fmt_point(clock_point(cx, cy, inner, start));
    let large = u8::from(sweep > std::f64::consts::PI);
    if sweep >= std::f64::consts::TAU - 0.000_001 {
        let middle = start + std::f64::consts::PI;
        let outer_mid = fmt_point(clock_point(cx, cy, outer, middle));
        let inner_mid = fmt_point(clock_point(cx, cy, inner, middle));
        format!(
            "M {outer_start} A {outer:.3} {outer:.3} 0 1 1 {outer_mid} A {outer:.3} {outer:.3} 0 1 1 {outer_end} L {inner_end} A {inner:.3} {inner:.3} 0 1 0 {inner_mid} A {inner:.3} {inner:.3} 0 1 0 {inner_start} Z"
        )
    } else {
        format!(
            "M {outer_start} A {outer:.3} {outer:.3} 0 {large} 1 {outer_end} L {inner_end} A {inner:.3} {inner:.3} 0 {large} 0 {inner_start} Z"
        )
    }
}

fn legend_swatch(key: &'static str, label: &'static str, fill: Color) -> El {
    el().key(key)
        .size(75.0, 30.0)
        .radius(3.0)
        .fill(fill)
        .center()
        .child(
            text(label)
                .font(TextStyle::new(12.0, 600.0).lh(14.0))
                .color(Color::WHITE),
        )
}

fn sunburst_clock_body(data: &ActivityData<'_>, t: AwTheme) -> El {
    if data.period != "day" {
        return warning(
            crate::i18n::tr(data.locale, "visualizations.unsupportedPeriod"),
            t,
        );
    }
    let window_bucket = buckets_window(&data.core.buckets, data.host)
        .first()
        .cloned();
    let afk_bucket = buckets_afk(&data.core.buckets, data.host).first().cloned();
    let (Some(window_bucket), Some(afk_bucket)) = (window_bucket, afk_bucket) else {
        return missing_watcher_note(data.locale, t);
    };

    const WIDTH: f32 = 750.0;
    const HEIGHT: f32 = 600.0;
    const CX: f32 = WIDTH / 2.0;
    const CY: f32 = HEIGHT / 2.0;
    const RADIUS: f32 = 300.0;

    let pulse = chrono::Duration::seconds(5);
    let afk_events = flood_events(data.core.bucket_events(&afk_bucket), pulse);
    let window_events = flood_events(data.core.bucket_events(&window_bucket), pulse);
    let has_data = !afk_events.is_empty() && !window_events.is_empty();
    let period_start = data.core.day_start.timestamp_millis();
    let period_end = data.core.day_end.timestamp_millis();
    let transitions = sunburst_offset_transitions(period_start, period_end);
    let classes = color_classes(&data.core.settings);
    let hierarchy = if has_data {
        sunburst_hierarchy(&afk_events, &window_events)
    } else {
        Vec::new()
    };
    let max_depth = if hierarchy.iter().any(|(_, children)| !children.is_empty()) {
        2
    } else {
        1
    };
    let rings = max_depth + 1;
    let radius_at = |depth: usize, outer: bool| {
        let level = depth + usize::from(outer);
        (RADIUS * RADIUS * level as f32 / rings as f32).sqrt()
    };

    let mut shape = Shape::new();
    let mut arcs = Vec::new();
    for (parent, children) in &hierarchy {
        let status = data_string(parent, "status")
            .or_else(|| data_string(parent, "app"))
            .unwrap_or("")
            .to_string();
        push_sunburst_arcs(
            parent,
            1,
            status.clone(),
            color_from_string(&status),
            period_start,
            period_end,
            &transitions,
            &mut arcs,
        );
        for child in children {
            let title = data_string(child, "app")
                .or_else(|| data_string(child, "status"))
                .unwrap_or("")
                .to_string();
            push_sunburst_arcs(
                child,
                2,
                title,
                timeline_event_color("currentwindow", child, &classes, &data.core.settings),
                period_start,
                period_end,
                &transitions,
                &mut arcs,
            );
        }
    }
    for arc in &arcs {
        let outer = radius_at(arc.depth, true);
        let inner = radius_at(arc.depth, false);
        let sector = ring_segment_svg(CX, CY, outer, inner, arc.x0, arc.x1);
        shape = shape.fill_svg(&sector, arc.color).stroke_svg(
            &sector,
            1.0,
            LineCap::Butt,
            Color::WHITE,
        );
    }

    // Quarter-hour labels use upstream's radius-155/170 tick and radius-130/140
    // text placement. Non-midnight startOfDay and in-range Now get the same markers.
    let mut clock_marks: Vec<(f64, String)> = [0.0, 6.0, 12.0, 18.0]
        .into_iter()
        .map(|hour| (hour, format!("{:02}:00", hour as i64)))
        .collect();
    let day_start_local = data.core.day_start.with_timezone(&Local);
    if day_start_local.hour() != 0 || day_start_local.minute() != 0 {
        let hour = day_start_local.hour() as f64 + day_start_local.minute() as f64 / 60.0;
        clock_marks.push((hour, format!("{} ☀", day_start_local.format("%H:%M"))));
    }
    let now = Utc::now();
    if now >= data.core.day_start && now < data.core.day_end {
        let local_now = now.with_timezone(&Local);
        let hour = local_now.hour() as f64 + local_now.minute() as f64 / 60.0;
        clock_marks.push((hour, "Now".into()));
    }
    let mut chart = el().key("sunburst-clock-chart").size(WIDTH, HEIGHT);
    for (hour, _) in &clock_marks {
        let angle = std::f64::consts::TAU * (*hour / 24.0) - std::f64::consts::FRAC_PI_2;
        let (sin, cos) = (angle.sin() as f32, angle.cos() as f32);
        shape = shape.line(
            [CX + 155.0 * cos, CY + 155.0 * sin],
            [CX + 170.0 * cos, CY + 170.0 * sin],
            1.0,
            LineCap::Butt,
            rgb(204, 204, 204),
        );
    }
    chart = chart.child(
        canvas(shape.view_box(WIDTH, HEIGHT))
            .size(WIDTH, HEIGHT)
            .absolute(0.0, 0.0),
    );
    for (hour, label) in &clock_marks {
        let angle = std::f64::consts::TAU * (*hour / 24.0) - std::f64::consts::FRAC_PI_2;
        let x = CX + 130.0 * angle.cos() as f32;
        let y = CY + 5.0 + 140.0 * angle.sin() as f32;
        chart = chart.child(
            text(label.clone())
                .font(TextStyle::new(14.4, 400.0).lh(17.0))
                .color(rgb(153, 153, 153))
                .align(Align::Center)
                .w(64.0)
                .absolute(x - 32.0, y - 8.0),
        );
    }

    // Native rectangular hit targets cannot exactly represent annular hit
    // regions. A compact target on each segment still exposes the same event
    // inspection text through Rune's accessible/help tooltip mechanism.
    for (index, arc) in arcs.iter().enumerate() {
        let outer = radius_at(arc.depth, true);
        let inner = radius_at(arc.depth, false);
        let radius = (outer + inner) / 2.0;
        let angle = (arc.x0 + arc.x1) / 2.0;
        let center = clock_point(CX, CY, radius, angle);
        let width = (outer as f64 * (arc.x1 - arc.x0)).max(8.0).min(110.0) as f32 + 4.0;
        let height = (outer - inner).max(14.0) + 4.0;
        chart = chart.child(
            el().key(format!("sunburst-hit-{index}"))
                .label(arc.title.clone())
                .help(sunburst_help(&arc.event, &arc.title, data.locale))
                .cursor(Cursor::Pointer)
                .absolute(center[0] - width / 2.0, center[1] - height / 2.0)
                .size(width, height),
        );
    }

    let center_key = if has_data {
        "ui.sunburstClock.hoverToInspect"
    } else {
        "visualizations.noData"
    };
    chart = chart.child(
        text(crate::i18n::tr(data.locale, center_key))
            .font(TextStyle::new(24.0, 400.0).lh(28.0))
            .color(rgb(221, 221, 221))
            .align(Align::Center)
            .w(140.0)
            .absolute(CX - 70.0, 260.0),
    );

    let legend = col()
        .key("sunburst-clock-legend")
        .gap(3.0)
        .child(legend_swatch("legend-afk", "afk", color_from_string("afk")))
        .child(legend_swatch(
            "legend-not-afk",
            "not-afk",
            color_from_string("not-afk"),
        ))
        .child(legend_swatch(
            "legend-hibernating",
            "hibernating",
            color_from_string("hibernating"),
        ))
        .absolute(3.0, 10.0);

    el().key("sunburst-clock")
        .w_full()
        .h(620.0)
        .mt(10.0)
        .child(row().w_full().justify_center().child(chart))
        .child(legend)
}

struct DailyTimelineLane {
    id: String,
    label: String,
    bucket_type: String,
    events: Vec<Event>,
}

fn shorten_timeline_bucket_id(bucket_id: &str) -> Option<String> {
    let head = bucket_id.split('_').next().unwrap_or(bucket_id);
    let body = head
        .strip_prefix("aw-watcher-")
        .or_else(|| head.strip_prefix("aw-"))
        .unwrap_or(head);
    if body.is_empty() || body == head {
        None
    } else {
        Some(body.to_string())
    }
}

fn timeline_real_host(bucket: &aw_models::Bucket) -> Option<&str> {
    let host = if !bucket.hostname.is_empty() {
        Some(bucket.hostname.as_str())
    } else {
        bucket.data.get("hostname").and_then(Value::as_str)
    };
    host.filter(|host| !host.is_empty() && *host != "unknown")
}

fn timeline_wrap_opportunities(value: String) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        out.push(ch);
        if matches!(ch, '/' | '_' | '-') {
            out.push('\u{200b}');
        }
    }
    out
}

/// Text form of upstream `formatTimelineBucketLabelHtml`, including synced
/// bucket labels, zero-width break hints and all-or-nothing host
/// disambiguation. The full id is still exposed as the row label's native
/// help text.
fn timeline_bucket_label(bucket: &aw_models::Bucket, hostname_collision: bool) -> String {
    const SYNC_MARKER: &str = "-synced-from-";
    if let Some(index) = bucket.id.find(SYNC_MARKER) {
        let base = &bucket.id[..index];
        let remote = &bucket.id[index + SYNC_MARKER.len()..];
        let watcher = shorten_timeline_bucket_id(base)
            .unwrap_or_else(|| base.split('_').next().unwrap_or(base).to_string());
        return timeline_wrap_opportunities(format!("{watcher} @ {remote}"));
    }
    let short = shorten_timeline_bucket_id(&bucket.id).unwrap_or_else(|| bucket.id.clone());
    timeline_wrap_opportunities(
        if hostname_collision && let Some(host) = timeline_real_host(bucket) {
            format!("{short} @ {host}")
        } else {
            short
        },
    )
}

const TIMELINE_ROW_LABEL_STYLE: TextStyle = TextStyle::new(16.0, 400.0).lh(19.2);
const TIMELINE_ROW_H: f32 = 51.0;

/// (panel width, group height) for vis-timeline's auto-sized row label. The
/// stylesheet caps the inner content at 250px, wraps anywhere, uses
/// line-height 1.2, and pads it by 5px on every side. Item rows are otherwise
/// 10px top margin + 36px item + 5px bottom residual.
fn timeline_row_label_metrics(label: &str) -> (f32, f32) {
    let natural = rune::text::measure(label, &[], TIMELINE_ROW_LABEL_STYLE, None).0;
    let content_width = natural.min(250.0).max(1.0);
    let (_, text_height) = rune::text::measure_with(
        label,
        &[],
        TIMELINE_ROW_LABEL_STYLE,
        Some(content_width),
        rune::text::RichLayoutOptions::new().wrap_anywhere(),
    );
    (
        content_width + 10.0,
        (text_height + 10.0).ceil().max(TIMELINE_ROW_H),
    )
}

fn collect_daily_timeline_lanes(core: &CoreData) -> Vec<DailyTimelineLane> {
    // Upstream decides hostname suffixes over every loaded bucket, before
    // rows without events are hidden.
    let mut label_counts = HashMap::<String, usize>::new();
    for bucket in core.buckets.values() {
        if timeline_real_host(bucket).is_some() {
            let short = shorten_timeline_bucket_id(&bucket.id).unwrap_or_else(|| bucket.id.clone());
            *label_counts.entry(short).or_default() += 1;
        }
    }
    let hostname_collision = label_counts.values().any(|count| *count > 1);

    let mut bucket_ids = core.buckets.keys().collect::<Vec<_>>();
    bucket_ids.sort();
    let mut lanes = Vec::new();
    for bucket_id in bucket_ids {
        let bucket = &core.buckets[bucket_id];
        let mut events = core
            .bucket_events(&bucket.id)
            .iter()
            .filter(|event| {
                // VisTimeline.vue's filterShortEvents drops duration <= 1s before
                // indexing; rows consisting only of those events are hidden.
                event_seconds(event) > 1.0
                    && event.timestamp < core.day_end
                    && event.timestamp + event.duration > core.day_start
            })
            .cloned()
            .collect::<Vec<_>>();
        events.sort_by_key(|event| event.timestamp);
        if events.is_empty() {
            continue;
        }
        lanes.push(DailyTimelineLane {
            id: bucket.id.clone(),
            label: timeline_bucket_label(bucket, hostname_collision),
            bucket_type: bucket._type.clone(),
            events,
        });
    }
    lanes
}

/// Round an instant down to the current local wall-clock hour. This matters
/// in half- and quarter-hour time zones, where vis-timeline's hour ticks are
/// not aligned to UTC epoch hours.
fn local_hour_floor_utc(instant: DateTime<Utc>) -> DateTime<Utc> {
    let local = instant.with_timezone(&Local);
    if let Some(naive) = local.date_naive().and_hms_opt(local.hour(), 0, 0)
        && let Some(local_tick) = Local.from_local_datetime(&naive).earliest()
    {
        return local_tick.with_timezone(&Utc);
    }
    instant
}

fn daily_timeline_body(data: &ActivityData<'_>, t: AwTheme) -> El {
    if data.period != "day" {
        return warning(
            crate::i18n::tr(data.locale, "visualizations.unsupportedPeriod"),
            t,
        );
    }
    let lanes = collect_daily_timeline_lanes(data.core);
    const WIDTH: f32 = 1080.0;
    const AXIS_H: f32 = 60.0;
    const ITEM_H: f32 = 36.0;
    let label_metrics = lanes
        .iter()
        .map(|lane| timeline_row_label_metrics(&lane.label))
        .collect::<Vec<_>>();
    let label_w = label_metrics
        .iter()
        .map(|(width, _)| *width)
        .fold(0.0, f32::max);
    let row_heights = label_metrics
        .iter()
        .map(|(_, height)| *height)
        .collect::<Vec<_>>();
    let mut row_tops = Vec::with_capacity(row_heights.len());
    let mut row_top = 0.0;
    for height in &row_heights {
        row_tops.push(row_top);
        row_top += *height;
    }
    let plot_h = if lanes.is_empty() { 31.0 } else { row_top };
    let height = plot_h + AXIS_H;
    let plot_x = label_w;
    let plot_w = WIDTH - label_w - 2.0;
    let start = data.core.day_start;
    let end = data.core.day_end;
    let range_ms = (end - start).num_milliseconds().max(1) as f64;
    let x_for_ms =
        |ms: i64| plot_x + ((ms - start.timestamp_millis()) as f64 / range_ms) as f32 * plot_w;

    let axis_line = rgb(191, 191, 191);
    let minor_grid = rgb(229, 229, 229);
    let axis_text = rgb(77, 77, 77);
    let mut shape = Shape::new().rect([0.0, 0.0, WIDTH, height], t.surface);
    shape = shape.line([0.0, 0.0], [WIDTH, 0.0], 1.0, LineCap::Butt, axis_line);
    shape = shape.line(
        [0.0, height - 1.0],
        [WIDTH, height - 1.0],
        1.0,
        LineCap::Butt,
        axis_line,
    );
    shape = shape.line([0.0, 0.0], [0.0, height], 1.0, LineCap::Butt, axis_line);
    shape = shape.line(
        [WIDTH - 1.0, 0.0],
        [WIDTH - 1.0, height],
        1.0,
        LineCap::Butt,
        axis_line,
    );
    if !lanes.is_empty() {
        shape = shape.line(
            [plot_x, 0.0],
            [plot_x, plot_h],
            0.7,
            LineCap::Butt,
            axis_line,
        );
    }
    for row_index in 1..lanes.len() {
        let y = row_tops[row_index];
        shape = shape.line([0.0, y], [WIDTH, y], 1.0, LineCap::Butt, axis_line);
    }

    // A whole-day window gets vis-timeline's hourly minor grid. The axis uses
    // wall-clock ticks rather than evenly dividing a 23/25-hour DST day.
    let mut first_tick = local_hour_floor_utc(start);
    while first_tick < start {
        first_tick += chrono::Duration::hours(1);
    }
    let mut tick = first_tick;
    while tick <= end + chrono::Duration::hours(1) {
        if tick >= start {
            let x = x_for_ms(tick.timestamp_millis());
            if x <= WIDTH - 1.0 {
                let major = tick.with_timezone(&Local).hour() == 0;
                shape = shape.line(
                    [x, 0.0],
                    [x, height - 1.0],
                    1.0,
                    LineCap::Butt,
                    if major { axis_line } else { minor_grid },
                );
            }
        }
        tick += chrono::Duration::hours(1);
    }
    shape = shape.line(
        [0.0, plot_h],
        [WIDTH, plot_h],
        1.0,
        LineCap::Butt,
        axis_line,
    );

    let classes = color_classes(&data.core.settings);
    for (row_index, lane) in lanes.iter().enumerate() {
        let y = row_tops[row_index] + 10.0;
        for event in &lane.events {
            let event_start = event.timestamp.max(start);
            let event_end = (event.timestamp + event.duration).min(end);
            if event_end <= event_start {
                continue;
            }
            let x = x_for_ms(event_start.timestamp_millis()).max(plot_x);
            let x2 = x_for_ms(event_end.timestamp_millis()).min(plot_x + plot_w);
            let width = (x2 - x).max(2.0);
            let color =
                timeline_event_color(&lane.bucket_type, event, &classes, &data.core.settings);
            let border = hsl_darken(color, 0.3);
            shape = shape
                .rounded_rect([x, y, width, ITEM_H], 2.0, color)
                .stroke_with(
                    vec![
                        [x, y],
                        [x + width, y],
                        [x + width, y + ITEM_H],
                        [x, y + ITEM_H],
                        [x, y],
                    ],
                    true,
                    1.0,
                    LineCap::Butt,
                    border,
                );
        }
    }

    // vis-timeline's default `showCurrentTime` marker is a two-pixel
    // #ff7f6e line when the fixed day contains the current instant.
    let now = Utc::now();
    if now >= start && now < end {
        let x = x_for_ms(now.timestamp_millis());
        shape = shape.line(
            [x, 0.0],
            [x, plot_h],
            2.0,
            LineCap::Butt,
            rgb(255, 127, 110),
        );
    }

    let mut overlay = el()
        .key("vis-timeline-chart")
        .w_full()
        .h(height)
        .label(crate::i18n::tr(data.locale, "visualizations.dailyTimeline"));
    overlay = overlay.child(
        canvas(shape.view_box(WIDTH, height))
            .size(WIDTH, height)
            .absolute(0.0, 0.0),
    );

    for (row_index, lane) in lanes.iter().enumerate() {
        let y = row_tops[row_index];
        overlay = overlay.child(
            text(lane.label.clone())
                .font(TIMELINE_ROW_LABEL_STYLE)
                .color(axis_text)
                .help(lane.id.clone())
                .wrap_anywhere()
                .size(
                    (label_metrics[row_index].0 - 10.0).max(1.0),
                    (row_heights[row_index] - 10.0).max(1.0),
                )
                .absolute(5.0, y + 5.0),
        );
        for (event_index, event) in lane.events.iter().enumerate() {
            let event_start = event.timestamp.max(start);
            let event_end = (event.timestamp + event.duration).min(end);
            if event_end <= event_start {
                continue;
            }
            let x = x_for_ms(event_start.timestamp_millis()).max(plot_x);
            let x2 = x_for_ms(event_end.timestamp_millis()).min(plot_x + plot_w);
            let width = (x2 - x).max(2.0);
            let y = row_tops[row_index] + 10.0;
            let title = timeline_title_attr(&lane.bucket_type, event);
            if width > 12.0 {
                overlay = overlay.child(
                    text(title.clone())
                        .font(type_::body())
                        .color(rgb(26, 26, 26))
                        .size((width - 10.0).max(1.0), 24.0)
                        .absolute(x + 5.0, y + 6.0),
                );
            }
            overlay = overlay.child(
                el().key(format!(
                    "vis-timeline-hit-{}-{}-{}",
                    lane.id,
                    event_index,
                    event.timestamp.timestamp_millis()
                ))
                .role("button")
                .label(if title.is_empty() {
                    lane.label.clone()
                } else {
                    title
                })
                .help(timeline_tooltip(&lane.bucket_type, event, data.locale))
                .focusable(true)
                .focus_on_press()
                .press_on_return()
                .cursor(Cursor::Pointer)
                .absolute(x, y)
                .size(width, ITEM_H),
            );
        }
    }

    // Bottom axis time labels.
    let mut tick = first_tick;
    while tick <= end {
        if tick >= start {
            let x = x_for_ms(tick.timestamp_millis());
            overlay = overlay.child(
                text(tick.with_timezone(&Local).format("%H:%M").to_string())
                    .font(type_::body())
                    .color(axis_text)
                    .absolute(x - 18.0, plot_h + 7.0)
                    .w(42.0),
            );
        }
        tick += chrono::Duration::hours(1);
    }

    // Major date labels at the left edge and at midnight crossings.
    let start_day = start.with_timezone(&Local).date_naive();
    let end_day = (end - chrono::Duration::seconds(1))
        .with_timezone(&Local)
        .date_naive();
    let mut day = start_day;
    while day <= end_day {
        let x = if day == start_day {
            plot_x + 3.0
        } else {
            day.and_hms_opt(0, 0, 0)
                .and_then(|naive| Local.from_local_datetime(&naive).single())
                .map(|midnight| x_for_ms(midnight.with_timezone(&Utc).timestamp_millis()) + 3.0)
                .unwrap_or(f32::NAN)
        };
        if x.is_finite() && x < WIDTH - 20.0 {
            overlay = overlay.child(
                text(day.format("%a %-d %B").to_string())
                    .font(type_::body())
                    .color(axis_text)
                    .absolute(x, plot_h + 36.0),
            );
        }
        day += chrono::Duration::days(1);
    }

    let mut out = col().w_full().child(overlay);
    if data.core.buckets.len() != 1 {
        out = out.child(
            text(crate::i18n::tr(data.locale, "ui.timeline.bucketsNoEvents"))
                .font(type_::small().italic())
                .color(t.text_muted)
                .my(8.0),
        );
    }
    out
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
                    text_input(&edit_snapshot, type_::body())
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

#[cfg(any(target_os = "linux", test))]
fn linux_x11_child_supported(raw: &rune::raw_window_handle::RawWindowHandle) -> bool {
    matches!(raw, rune::raw_window_handle::RawWindowHandle::Xlib(_))
}

pub(crate) struct CustomVisSurface {
    native_view: NativeView,
    loaded_url: String,
    desired_url: String,
    #[cfg(target_os = "macos")]
    webview: Option<objc2::rc::Retained<objc2_web_kit::WKWebView>>,
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    webview: Option<wry::WebView>,
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    webview_failed: bool,
}

/// Shell of a retired surface. Its platform webview is intentionally absent:
/// WebKitGTK must be torn down while the X11 host is still mapped, before Rune
/// hides or destroys that host on its separate X11 connection.
pub(crate) struct CustomVisRetired {
    #[allow(dead_code)]
    native_view: NativeView,
    #[allow(dead_code)]
    loaded_url: String,
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    #[allow(dead_code)]
    webview_failed: bool,
}

impl CustomVisSurface {
    pub(crate) fn new() -> Self {
        Self {
            native_view: NativeView::new(),
            loaded_url: String::new(),
            desired_url: String::new(),
            #[cfg(target_os = "macos")]
            webview: None,
            #[cfg(any(target_os = "windows", target_os = "linux"))]
            webview: None,
            #[cfg(any(target_os = "windows", target_os = "linux"))]
            webview_failed: false,
        }
    }

    fn native_view(&self) -> NativeView {
        self.native_view.clone()
    }

    /// Drop the platform webview before its native host can be unmounted.
    ///
    /// wry's Linux child is a foreign GDK window beneath Rune's X11 container.
    /// If Rune first unmaps or destroys the container, GDK can later operate on
    /// a window that no longer exists, producing a fatal X11 BadWindow error.
    /// Retirement therefore happens in the same view-build turn that removes
    /// the element, while the previous frame's host is still mapped.
    pub(crate) fn retire(mut self) -> CustomVisRetired {
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        {
            self.webview = None;
        }
        #[cfg(target_os = "linux")]
        pump_gtk_events_now();
        CustomVisRetired {
            native_view: self.native_view,
            loaded_url: self.loaded_url,
            #[cfg(any(target_os = "windows", target_os = "linux"))]
            webview_failed: self.webview_failed,
        }
    }

    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    fn mountable_native_view(&self) -> Option<NativeView> {
        #[cfg(any(target_os = "windows", target_os = "linux"))]
        if self.webview_failed {
            return None;
        }
        // Rune attaches the Linux/Windows host only after the element is drawn,
        // so the host must be mounted before the platform webview can exist.
        // Waiting for `webview.is_some()` here deadlocks that bootstrap.
        Some(self.native_view())
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    fn mountable_native_view(&self) -> Option<NativeView> {
        None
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

    #[cfg(target_os = "windows")]
    fn sync_webview(&mut self, url: &str) {
        if self.webview.is_none() {
            if self.webview_failed || !self.native_view.is_backed() {
                return;
            }
            let bounds = wry::Rect {
                position: wry::dpi::LogicalPosition::new(0.0, 0.0).into(),
                size: wry::dpi::LogicalSize::new(300.0, 150.0).into(),
            };
            match wry::WebViewBuilder::new()
                .with_url(url)
                .with_bounds(bounds)
                .build_as_child(&self.native_view)
            {
                Ok(webview) => {
                    self.webview = Some(webview);
                    self.loaded_url = url.to_string();
                }
                Err(_) => {
                    self.webview_failed = true;
                    return;
                }
            }
        }
        if self.loaded_url == url {
            return;
        }
        let Some(webview) = &self.webview else {
            return;
        };
        if webview.load_url(url).is_ok() {
            self.loaded_url = url.to_string();
        }
    }

    #[cfg(target_os = "linux")]
    fn sync_webview(&mut self, url: &str) {
        use rune::raw_window_handle::HasWindowHandle;

        if self.webview.is_none() {
            if self.webview_failed || !self.native_view.is_backed() {
                return;
            }
            let Ok(handle) = self.native_view.window_handle() else {
                return;
            };
            if !linux_x11_child_supported(&handle.as_raw()) {
                // Rune's Wayland native views intentionally cannot host GTK surfaces in
                // upstream v1 because GTK owns a separate wl_display connection.
                self.webview_failed = true;
                return;
            }
            if !gtk::is_initialized() && gtk::init().is_err() {
                self.webview_failed = true;
                return;
            }
            let bounds = wry::Rect {
                position: wry::dpi::LogicalPosition::new(0.0, 0.0).into(),
                size: wry::dpi::LogicalSize::new(300.0, 150.0).into(),
            };
            match wry::WebViewBuilder::new()
                .with_url(url)
                .with_bounds(bounds)
                .build_as_child(&self.native_view)
            {
                Ok(webview) => {
                    self.webview = Some(webview);
                    self.loaded_url = url.to_string();
                }
                Err(_) => {
                    self.webview_failed = true;
                    return;
                }
            }
        }
        if self.loaded_url == url {
            return;
        }
        let Some(webview) = &self.webview else {
            return;
        };
        if webview.load_url(url).is_ok() {
            self.loaded_url = url.to_string();
        }
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    fn sync_webview(&mut self, _url: &str) {}
}

/// Advance WebKitGTK's main-context work after Acta creates an X11 child
/// webview. GTK does not own Rune's event loop, so the app pumps it in short
/// nonblocking slices while a custom visualization is mounted.
#[cfg(target_os = "linux")]
fn pump_gtk_events_now() -> bool {
    if !gtk::is_initialized() {
        return false;
    }
    let mut pumped = false;
    let context = gtk::glib::MainContext::default();
    for _ in 0..16 {
        if !context.pending() {
            break;
        }
        context.iteration(false);
        pumped = true;
    }
    pumped
}

#[cfg(target_os = "linux")]
pub(crate) fn refresh_webviews_after_visibility_restore(s: &crate::AppState) -> bool {
    let refreshed = {
        let surfaces = s.pages.activity.custom_vis_surfaces.borrow();
        let mut refreshed = false;
        for surface in surfaces.values() {
            if let Some(webview) = &surface.webview {
                // wry's X11 handler queues a GTK resize when shown. Use that as
                // a repaint kick after the host window returns from minimization;
                // the child remained mapped beneath the unmapped parent, so this
                // must not depend on X11 map-state transitions.
                refreshed |= webview.set_visible(true).is_ok();
            }
        }
        refreshed
    };
    if refreshed {
        pump_gtk_events_now();
    }
    refreshed
}

#[cfg(target_os = "linux")]
pub(crate) fn pump_custom_visualization_events(s: &crate::AppState) -> (bool, bool) {
    let mut pumped = pump_gtk_events_now();
    let mut changed = false;
    let mut pending_backing = false;

    // NativeView backing appears after the element's first frame, outside Acta's
    // state graph. Poll that transition explicitly; waiting for the periodic
    // Activity refresh made first embedding take about ten seconds and could
    // leave a rare startup stalled indefinitely.
    {
        let mut surfaces = s.pages.activity.custom_vis_surfaces.borrow_mut();
        for surface in surfaces.values_mut() {
            if surface.webview.is_none() && !surface.webview_failed {
                if surface.native_view.is_backed() && !surface.desired_url.is_empty() {
                    let url = surface.desired_url.clone();
                    surface.sync_webview(&url);
                    if surface.webview.is_some() || surface.webview_failed {
                        changed = true;
                    }
                }
                if surface.webview.is_none() && !surface.webview_failed {
                    pending_backing = true;
                }
            }
        }
    }
    if changed {
        pumped |= pump_gtk_events_now();
    }

    // Keep retired hosts alive for a few frames after their webviews have been
    // dropped. Rune owns the remaining X11 containers, so their later teardown
    // cannot race a live GDK foreign-window child.
    const RETIREMENT: std::time::Duration = std::time::Duration::from_millis(750);
    let mut expired = Vec::new();
    {
        let mut retired = s.pages.activity.custom_vis_retired.borrow_mut();
        let mut keep = Vec::with_capacity(retired.len());
        for item in retired.drain(..) {
            if item.0.elapsed() < RETIREMENT {
                keep.push(item);
            } else {
                expired.push(item);
            }
        }
        retired.extend(keep);
    }
    let dropped_expired = !expired.is_empty();
    drop(expired);

    let active = s
        .pages
        .activity
        .custom_vis_surfaces
        .borrow()
        .values()
        .any(|surface| surface.webview.is_some());
    let awake = active
        || pending_backing
        || pumped
        || dropped_expired
        || !s.pages.activity.custom_vis_retired.borrow().is_empty();
    (awake, changed)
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
        surface.desired_url = link.clone();
        surface.sync_webview(&link);
        surface.mountable_native_view()
    };
    if let Some(native_view) = embedded {
        // HTML iframes default to 300×150 CSS pixels; upstream applies no
        // additional sizing to custom visualizations.
        return el()
            .key(format!("custom-vis-frame-{view_id}-{index}"))
            .size(300.0, 150.0)
            .native_view(&native_view);
    }

    // Platforms without a backed HTML native view keep the exact endpoint
    // visible and externally reachable rather than silently rendering
    // unrelated data.
    col()
        .w_full()
        .gap(6.0)
        .child(
            text(crate::i18n::interpolate(
                crate::i18n::tr(data.locale, "ui.activity.customVisualizationWatcher"),
                &[("watcher", watcher)],
            ))
            .font(type_::body())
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
                .font(type_::body())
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
        "top_domains" | "top_urls" | "top_browser_titles" => {
            let kind_more = element.kind.clone();
            let kind_less = element.kind.clone();
            browser_usage(data, &element.kind)
                .map(|usage| {
                    simple_bars(
                        format!("browser-{}-{view_id}-{index}", element.kind),
                        &usage,
                        usage_colors_for(&usage, &empty, data.classes, t),
                        browser_limit(state, &element.kind),
                        data.locale,
                        t,
                        move |s: &mut AppState, _tx: &mut Tx| {
                            *browser_limit_mut(&mut s.pages.activity, &kind_more) += 5;
                        },
                        move |s: &mut AppState, _tx: &mut Tx| {
                            *browser_limit_mut(&mut s.pages.activity, &kind_less) = 5;
                        },
                    )
                })
                .unwrap_or_else(|| missing(&element.kind, data.locale, t))
        }
        "top_editor_files" | "top_editor_projects" | "top_editor_languages" => {
            let kind_more = element.kind.clone();
            let kind_less = element.kind.clone();
            editor_usage(data, &element.kind)
                .map(|usage| {
                    simple_bars(
                        format!("editor-{}-{view_id}-{index}", element.kind),
                        &usage,
                        usage_colors_for(&usage, &empty, data.classes, t),
                        editor_limit(state, &element.kind),
                        data.locale,
                        t,
                        move |s: &mut AppState, _tx: &mut Tx| {
                            *editor_limit_mut(&mut s.pages.activity, &kind_more) += 5;
                        },
                        move |s: &mut AppState, _tx: &mut Tx| {
                            *editor_limit_mut(&mut s.pages.activity, &kind_less) = 5;
                        },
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

fn card_rect_key(view_id: &str, index: usize) -> String {
    format!("vis-card-rect-{view_id}-{index}")
}

fn handle_rect_key(view_id: &str, index: usize) -> String {
    format!("vis-handle-rect-{view_id}-{index}")
}

/// Resolve the array insertion position under a drag pointer in the same
/// before/after-card style as vuedraggable. Small cards are arranged
/// horizontally, large cards vertically.
fn drag_insertion_index(
    rects: &HashMap<String, [f32; 4]>,
    view_id: &str,
    element_count: usize,
    x: f32,
    y: f32,
) -> Option<usize> {
    for index in 0..element_count {
        let Some([rx, ry, rw, rh]) = rects.get(&card_rect_key(view_id, index)).copied() else {
            continue;
        };
        if x >= rx && x <= rx + rw && y >= ry && y <= ry + rh {
            let after = if rw > 600.0 {
                y > ry + rh / 2.0
            } else {
                x > rx + rw / 2.0
            };
            return Some(index + usize::from(after));
        }
    }
    None
}

fn drag_handle(view_id: &str, index: usize, saving: bool, t: AwTheme) -> El {
    let rect_key = handle_rect_key(view_id, index);
    let drag_view = view_id.to_string();
    el().key(format!("vis-drag-handle-{view_id}-{index}"))
        .role("button")
        .label("Drag visualization")
        .focusable(false)
        .cursor(if saving {
            Cursor::Default
        } else {
            Cursor::Grab
        })
        .on_layout(move |s: &mut AppState, rect| {
            s.pages
                .activity
                .vis_handle_rects
                .borrow_mut()
                .insert(rect_key.clone(), rect);
        })
        .on_drag(
            move |s: &mut AppState, drag: &mut rune::Drag, tx: &mut Tx| {
                if s.pages.activity.saving {
                    return;
                }
                match drag.phase {
                    rune::Phase::Down => {
                        let rect = s
                            .pages
                            .activity
                            .vis_handle_rects
                            .borrow()
                            .get(&handle_rect_key(&drag_view, index))
                            .copied()
                            .unwrap_or([0.0; 4]);
                        s.pages.activity.vis_drag = Some((drag_view.clone(), index, rect));
                    }
                    rune::Phase::Move => {
                        tx.instant();
                    }
                    rune::Phase::Up => {
                        let Some((view, source, [hx, hy, _, _])) = s.pages.activity.vis_drag.take()
                        else {
                            return;
                        };
                        let point_x = hx + drag.x;
                        let point_y = hy + drag.y;
                        let element_count = s
                            .pages
                            .activity
                            .views
                            .iter()
                            .find(|candidate| candidate.id == view)
                            .map(|candidate| candidate.elements.len())
                            .unwrap_or(0);
                        if element_count == 0 {
                            return;
                        }
                        let insertion = drag_insertion_index(
                            &s.pages.activity.vis_card_rects.borrow(),
                            &view,
                            element_count,
                            point_x,
                            point_y,
                        );
                        if let Some(insertion) = insertion {
                            let target = if insertion > source {
                                insertion.saturating_sub(1)
                            } else {
                                insertion
                            }
                            .min(element_count - 1);
                            if target != source {
                                mark_views_dirty(s);
                                views::move_visualization_to(
                                    &mut s.pages.activity.views,
                                    &view,
                                    source,
                                    target,
                                );
                            }
                        }
                    }
                }
            },
        )
        .child(text("☰").font(type_::body()).color(t.text_muted))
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
        title_row = title_row.child(drag_handle(view_id, index, state.saving, t));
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
        card = card.w(341.33334).shrink().min_w(240.0);
    }
    let rect_key = card_rect_key(view_id, index);
    card.on_layout(move |s: &mut AppState, rect| {
        s.pages
            .activity
            .vis_card_rects
            .borrow_mut()
            .insert(rect_key.clone(), rect);
    })
    .child(title_row)
    .child(visualization_body(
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
            .font(type_::body())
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
    let mut active_custom_vis_keys = std::collections::HashSet::new();
    for (index, element) in view.elements.iter().enumerate() {
        if !editing && hide_unsupported && !visualization_available(&element.kind, data) {
            continue;
        }
        if element.kind == "custom_vis" {
            active_custom_vis_keys.insert(format!("{}-{index}", view.id));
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
    // A removed or retyped custom visualization unmounts its iframe upstream.
    // Retire the matching native container slot instead of dropping its wry
    // teardown in the same instant that Rune may be destroying the X11 host on
    // a separate connection. The Linux pump drops retired surfaces after GTK
    // has had a short window to consume the resulting destroy events.
    let inactive_keys = {
        let surfaces = state.custom_vis_surfaces.borrow();
        surfaces
            .keys()
            .filter(|key| !active_custom_vis_keys.contains(*key))
            .cloned()
            .collect::<Vec<_>>()
    };
    if !inactive_keys.is_empty() {
        let mut surfaces = state.custom_vis_surfaces.borrow_mut();
        let mut retired = state.custom_vis_retired.borrow_mut();
        for key in inactive_keys {
            if let Some(surface) = surfaces.remove(&key) {
                retired.push((std::time::Instant::now(), surface.retire()));
            }
        }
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
            .font(type_::body())
            .color(t.text)
            .wrap()
            .w_full(),
        )
        .child(
            text(crate::i18n::tr(locale, "ui.activity.goDefault"))
                .font(type_::body())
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
                restore_default_views(s);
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
                text_input(&state.edit_view_name, type_::body())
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
                    .font(type_::label())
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
                    restore_default_views(s);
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
        let out = col().w_full().child(buttons).child(danger_row).child(
            text(crate::i18n::tr(locale, "activityView.unsavedChangesNote"))
                .font(META_SMALL)
                .color(t.text_muted)
                .mt(4.0),
        );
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

/// Centered BootstrapVue remove-view confirmation modal. Removal mutates the
/// unsaved view store exactly like upstream; the user still has to save or
/// cancel the edit session for that mutation to persist or be discarded.
pub fn remove_view_modal(view: &View, locale: &str, t: AwTheme) -> El {
    let view_remove = view.id.clone();
    let body = col()
        .px(16.0)
        .py(16.0)
        .gap(16.0)
        .child(
            text(format!(
                "{} \"{}\"?",
                crate::i18n::tr(locale, "activityView.removeViewConfirm"),
                if view.name.is_empty() {
                    &view.id
                } else {
                    &view.name
                }
            ))
            .font(type_::body())
            .color(t.text)
            .wrap()
            .w_full(),
        )
        .child(
            text(format!(
                "{} {} {}",
                crate::i18n::tr(locale, "activityView.removeViewHint"),
                crate::i18n::tr(locale, "activityView.restoreDefaults"),
                crate::i18n::tr(locale, "activityView.removeViewRestoreHint")
            ))
            .font(type_::body())
            .color(t.text)
            .wrap()
            .w_full(),
        );
    let buttons = row()
        .w_full()
        .justify_end()
        .gap(8.0)
        .px(16.0)
        .py(12.0)
        .child(
            action_button(
                "remove-view-cancel",
                crate::i18n::tr(locale, "activityView.cancel"),
                t.surface,
                t.text,
                t.border,
                |s: &mut AppState, _tx: &mut Tx| {
                    s.pages.activity.confirm_remove = false;
                },
            )
            .autofocus(),
        )
        .child(action_button(
            "remove-view-confirm",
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
        ));
    let dialog = col()
        .key("remove-view-dialog")
        .role("dialog")
        .label(crate::i18n::tr(locale, "activityView.removeViewTitle"))
        .modal(true, |s: &mut AppState| {
            s.pages.activity.confirm_remove = false;
        })
        .w_full()
        .max_w(500.0)
        .radius(6.0)
        .fill(t.surface)
        .border(1.0, t.border_light)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .px(16.0)
                .py(12.0)
                .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light)
                .child(
                    text(crate::i18n::tr(locale, "activityView.removeViewTitle"))
                        .font(type_::h5())
                        .color(t.text),
                )
                .child(
                    text("×")
                        .font(type_::body())
                        .color(t.text_muted)
                        .key("remove-view-close")
                        .role("button")
                        .label("Close")
                        .focusable(true)
                        .focus_on_press()
                        .press_on_return()
                        .cursor(Cursor::Pointer)
                        .on_press(|s: &mut AppState, _tx: &mut Tx| {
                            s.pages.activity.confirm_remove = false;
                        }),
                ),
        )
        .child(body)
        .child(hairline(t.border_light).w_full())
        .child(buttons);

    el().key("remove-view-modal")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.45,
        })
        .child(
            row()
                .w_full()
                .h_full()
                .px(8.0)
                .justify_center()
                .items_center()
                .child(dialog),
        )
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
        .w_full()
        .max_w(500.0)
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
                        .font(type_::label())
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
                        .font(type_::label())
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
                        if !validate_or_alert_new_view(s) {
                            return;
                        }
                        // Upstream checks the raw input (`=== ''`), so whitespace
                        // is a valid if unusual id/name and is preserved verbatim.
                        let id = s.pages.activity.new_view_id.text.clone();
                        let name = s.pages.activity.new_view_name.text.clone();
                        let effective_locale = crate::effective_locale(s);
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
        .w_full()
        .max_w(500.0)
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
                        .font(type_::label())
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
                        .font(type_::label())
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
    fn invalid_new_view_form_uses_blocking_alert_not_inline_error() {
        let mut state = AppState::default();
        state.pages.activity.views = views::default_views();
        state.pages.activity.new_view_error = "stale".into();

        assert!(!validate_or_alert_new_view(&mut state));

        assert_eq!(
            crate::take_browser_alerts(),
            ["Invalid form input: Missing ID, Missing name"]
        );
        assert!(state.pages.activity.new_view_error.is_empty());
    }

    #[test]
    fn restoring_default_views_uses_blocking_upstream_confirmation() {
        let mut state = AppState::default();
        state.route = Route::Activity {
            host: "host".into(),
            period_length: None,
            date: None,
            view_id: Some("custom".into()),
            category: None,
        };
        state.pages.activity.views = vec![View {
            id: "custom".into(),
            name: "Custom".into(),
            elements: Vec::new(),
        }];

        restore_default_views(&mut state);

        assert_eq!(
            crate::take_browser_alerts(),
            [
                "All views have been restored to defaults. Changes won't be saved until you click Save."
            ]
        );
        assert!(state.pages.activity.views_dirty);
        assert_eq!(state.pages.activity.views, views::default_views());
        assert!(matches!(
            state.route,
            Route::Activity {
                view_id: Some(ref id),
                ..
            } if id == "default"
        ));
    }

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
    fn leaving_activity_removes_active_custom_visualization_entries() {
        let mut state = AppState::default();
        state.set_route(Route::Activity {
            host: "oracle-host".into(),
            period_length: None,
            date: None,
            view_id: None,
            category: None,
        });
        state
            .pages
            .activity
            .custom_vis_surfaces
            .borrow_mut()
            .insert("summary-0".into(), CustomVisSurface::new());

        state.set_route(Route::Home);
        assert!(state.pages.activity.custom_vis_surfaces.borrow().is_empty());
    }

    #[test]
    fn leaving_activity_retires_custom_visualization_surfaces_before_drop() {
        let mut state = AppState::default();
        state.set_route(Route::Activity {
            host: "oracle-host".into(),
            period_length: None,
            date: None,
            view_id: None,
            category: None,
        });
        state
            .pages
            .activity
            .custom_vis_surfaces
            .borrow_mut()
            .insert("summary-0".into(), CustomVisSurface::new());

        state.set_route(Route::Home);
        assert!(state.pages.activity.custom_vis_surfaces.borrow().is_empty());
        assert_eq!(state.pages.activity.custom_vis_retired.borrow().len(), 1);
    }

    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    #[test]
    fn custom_vis_mounts_native_host_before_webview_exists() {
        let surface = CustomVisSurface::new();
        assert!(surface.mountable_native_view().is_some());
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
            category: None,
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
            category: None,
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

    fn test_event(second: i64, duration_seconds: i64, key: &str, value: &str) -> Event {
        Event::new(
            DateTime::<Utc>::from_timestamp(second, 0).unwrap(),
            chrono::Duration::seconds(duration_seconds),
            json!({ key: value }).as_object().unwrap().clone(),
        )
    }

    #[test]
    fn flood_splits_short_uncertainty_gaps_at_their_midpoint() {
        let events = vec![
            test_event(0, 2, "status", "not-afk"),
            test_event(4, 2, "status", "afk"),
        ];
        let flooded = flood_events(&events, chrono::Duration::seconds(5));
        assert_eq!(flooded.len(), 2);
        assert_eq!(flooded[0].duration, chrono::Duration::seconds(3));
        assert_eq!(flooded[1].timestamp.timestamp(), 3);
        assert_eq!(flooded[1].duration, chrono::Duration::seconds(3));
    }

    #[test]
    fn sunburst_hierarchy_keeps_upstream_boundary_catchall_behavior() {
        let parent = test_event(10, 10, "status", "not-afk");
        // Touching the parent's start is not strictly `within_parent` upstream,
        // so it falls into the catch-all arm and is still attached.
        let touching = test_event(5, 5, "app", "touching");
        let strictly_before = test_event(2, 2, "app", "before");
        let hierarchy = sunburst_hierarchy(&[parent], &[touching, strictly_before]);
        assert_eq!(hierarchy.len(), 1);
        assert_eq!(hierarchy[0].1.len(), 1);
        assert_eq!(hierarchy[0].1[0].data["app"], "touching");
    }

    fn test_bucket(id: &str, hostname: &str) -> aw_models::Bucket {
        aw_models::Bucket {
            bid: None,
            id: id.into(),
            _type: "currentwindow".into(),
            client: "test".into(),
            hostname: hostname.into(),
            created: None,
            data: Default::default(),
            metadata: Default::default(),
            events: None,
            last_updated: None,
        }
    }

    #[test]
    fn timeline_labels_match_synced_and_host_collision_forms() {
        let synced = test_bucket("aw-watcher-afk_host-synced-from-my_phone", "host");
        assert_eq!(
            timeline_bucket_label(&synced, false),
            "afk @ my_\u{200b}phone"
        );
        let window = test_bucket("aw-watcher-window_host-one", "host-one");
        assert_eq!(
            timeline_bucket_label(&window, true),
            "window @ host-\u{200b}one"
        );
    }

    #[test]
    fn timeline_category_color_honors_priority_select_keys_and_gray_default() {
        let settings = json!({
            "classes": [
                {"name":["Base"],"rule":{"type":"regex","regex":"Editor","priority":1},"data":{"color":"#111111"}},
                {"name":["Base","Specific"],"rule":{"type":"regex","regex":"main.rs","priority":2,"select_keys":["title"]},"data":{"color":"#224466"}}
            ]
        });
        let classes = color_classes(&settings);
        let mut event = test_event(0, 10, "app", "Editor");
        event
            .data
            .insert("title".into(), Value::String("main.rs".into()));
        let color = timeline_event_color("currentwindow", &event, &classes, &settings);
        assert_eq!(color, rgb(34, 68, 102));

        let unmatched = test_event(0, 10, "app", "Unknown");
        assert_eq!(
            timeline_event_color("currentwindow", &unmatched, &classes, &settings),
            rgb(204, 204, 204)
        );
    }

    #[test]
    fn timeline_category_color_uses_active_category_sets() {
        let settings = json!({
            "active_set_ids": ["primary"],
            "category_sets": [{"id":"primary","categories":[
                {"name":["Deep","Work"],"rule":{"type":"regex","regex":"Editor"},"data":{"color":"#123456"}}
            ]}],
            "classes": []
        });
        let classes = color_classes(&settings);
        let event = test_event(0, 10, "app", "Editor");
        assert_eq!(
            timeline_event_color("currentwindow", &event, &classes, &settings),
            rgb(18, 52, 86)
        );
    }

    #[test]
    fn drag_insertion_uses_horizontal_halves_for_small_cards() {
        let mut rects = HashMap::new();
        rects.insert(card_rect_key("summary", 0), [0.0, 0.0, 340.0, 300.0]);
        rects.insert(card_rect_key("summary", 1), [350.0, 0.0, 340.0, 300.0]);

        assert_eq!(
            drag_insertion_index(&rects, "summary", 2, 100.0, 100.0),
            Some(0)
        );
        assert_eq!(
            drag_insertion_index(&rects, "summary", 2, 250.0, 100.0),
            Some(1)
        );
        assert_eq!(
            drag_insertion_index(&rects, "summary", 2, 600.0, 100.0),
            Some(2)
        );
        assert_eq!(
            drag_insertion_index(&rects, "summary", 2, 20.0, 400.0),
            None
        );
    }

    #[test]
    fn drag_insertion_uses_vertical_halves_for_large_cards() {
        let mut rects = HashMap::new();
        rects.insert(card_rect_key("summary", 0), [0.0, 0.0, 1024.0, 300.0]);

        assert_eq!(
            drag_insertion_index(&rects, "summary", 1, 500.0, 80.0),
            Some(0)
        );
        assert_eq!(
            drag_insertion_index(&rects, "summary", 1, 500.0, 250.0),
            Some(1)
        );
    }

    #[test]
    fn linux_custom_visualization_only_embeds_x11_hosts() {
        use rune::raw_window_handle::{RawWindowHandle, XlibWindowHandle};
        use std::num::NonZeroU32;

        assert!(linux_x11_child_supported(&RawWindowHandle::Xlib(
            XlibWindowHandle::new(42)
        )));
        assert!(!linux_x11_child_supported(&RawWindowHandle::Xcb(
            rune::raw_window_handle::XcbWindowHandle::new(NonZeroU32::new(42).unwrap())
        )));
    }

    #[test]
    fn timeline_title_attr_uses_generic_single_key_utf16_truncation() {
        let long_ascii = "x".repeat(60);
        let event = test_event(0, 10, "message", &long_ascii);
        assert_eq!(timeline_title_attr("unknown.type", &event).len(), 50);
        let multi_key = json!({"one":"1","two":"2"}).as_object().unwrap().clone();
        let event = Event::new(
            DateTime::<Utc>::from_timestamp(0, 0).unwrap(),
            chrono::Duration::seconds(10),
            multi_key,
        );
        assert_eq!(timeline_title_attr("unknown.type", &event), "");
    }
}
