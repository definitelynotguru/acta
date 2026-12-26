use std::cell::{Cell, RefCell};

use crate::theme::awtype as type_;
use chrono::{Local, TimeZone};
use rune::{Cx, El, Latest, TextEdit, col, icon, row, text};
use serde_json::json;

use crate::AppState;
use crate::api::client_for;
use crate::model::event_seconds;
use crate::theme::AwTheme;
use crate::ui;

#[path = "stopwatch/productivity_ui.rs"]
mod productivity_ui;
use crate::pages::query::controls::AW_TRASH;
use crate::pages::settings::categories::toggle_switch;
use productivity_ui::{alert, button, input_fill, number_input, select_menu_fill_md};

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct AlertGoal {
    name: String,
    category: Vec<String>,
    goal: f64,
}

pub(crate) type AlertCheckAnswer = (String, Result<Vec<(Vec<String>, f64)>, String>);
pub(crate) type AlertSaveAnswer = (u64, Vec<AlertGoal>, bool, Result<(), String>);

pub struct State {
    alerts: RefCell<Vec<AlertGoal>>,
    alert_times: RefCell<Vec<(Vec<String>, f64)>>,
    error: RefCell<String>,
    initialized: Cell<bool>,
    pub check_loader: Latest<AlertCheckAnswer>,
    pub save_loader: Latest<AlertSaveAnswer>,
    pub check_key: RefCell<Option<String>>,
    pub save_generation: u64,
    pub save_backup: Option<Vec<AlertGoal>>,
    pub saving: bool,
    pub autorefresh: bool,
    last_updated: RefCell<String>,
    last_check_unix: Cell<f64>,
    pub name: TextEdit,
    pub goal: TextEdit,
    pub category_index: usize,
}

impl Default for State {
    fn default() -> Self {
        Self {
            alerts: RefCell::new(Vec::new()),
            alert_times: RefCell::new(Vec::new()),
            error: RefCell::new(String::new()),
            initialized: Cell::new(false),
            check_loader: Latest::default(),
            save_loader: Latest::default(),
            check_key: RefCell::new(None),
            save_generation: 0,
            save_backup: None,
            saving: false,
            autorefresh: false,
            last_updated: RefCell::new(String::new()),
            last_check_unix: Cell::new(0.0),
            name: TextEdit::default(),
            goal: TextEdit::default(),
            category_index: 0,
        }
    }
}

fn default_goals() -> Vec<AlertGoal> {
    vec![
        AlertGoal {
            name: "Work".into(),
            category: vec!["Work".into()],
            goal: 100.0,
        },
        AlertGoal {
            name: "Media".into(),
            category: vec!["Media".into()],
            goal: 10.0,
        },
    ]
}

fn clean_alert_goal(value: &serde_json::Value) -> Option<AlertGoal> {
    let name = value.get("name")?.as_str()?.trim().to_string();
    if name.is_empty() {
        return None;
    }
    let category = value
        .get("category")?
        .as_array()?
        .iter()
        .map(|segment| segment.as_str().map(str::to_string))
        .collect::<Option<Vec<_>>>()?;
    if category.is_empty() {
        return None;
    }
    let goal = match value.get("goal")? {
        serde_json::Value::Number(number) => number.as_f64()?,
        serde_json::Value::String(text) => text.trim().parse::<f64>().ok()?,
        _ => return None,
    };
    if !goal.is_finite() || goal < 0.0 {
        return None;
    }
    Some(AlertGoal {
        name,
        category,
        goal,
    })
}

fn clean_alert_goals(value: &serde_json::Value) -> Vec<AlertGoal> {
    value
        .as_array()
        .map(|items| items.iter().filter_map(clean_alert_goal).collect())
        .unwrap_or_default()
}

fn initialize(s: &AppState) {
    let state = &s.pages.alerts;
    if state.initialized.get() {
        return;
    }
    let Some(core) = s.core_ready() else {
        return;
    };
    let stored = core.settings.get("alerts").cloned();
    *state.alerts.borrow_mut() = stored
        .map(|value| clean_alert_goals(&value))
        .unwrap_or_else(default_goals);
    state.initialized.set(true);
}

fn category_paths(settings: &serde_json::Value) -> Vec<Vec<String>> {
    let mut paths = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (parts, _) in crate::api::effective_categories_from_settings(settings) {
        for len in 1..=parts.len() {
            let path = parts[..len].to_vec();
            let key = serde_json::to_string(&path).unwrap_or_default();
            if seen.insert(key) {
                paths.push(path);
            }
        }
    }
    paths
}

fn category_paths_for_core(core: Option<&crate::model::CoreData>) -> Vec<Vec<String>> {
    let settings = core
        .map(|core| core.settings.clone())
        .unwrap_or_else(|| serde_json::json!({}));
    category_paths(&settings)
}

/// Upstream `categoryStore.category_select(true)`: the first `null` option is
/// represented as an empty path here, which the same upstream validation
/// rejects until a concrete category is chosen.
fn categories(core: Option<&crate::model::CoreData>) -> Vec<Vec<String>> {
    let mut result = vec![Vec::new(), vec!["Uncategorized".to_string()]];
    result.extend(category_paths_for_core(core));
    result
}

fn host_buckets(core: &crate::model::CoreData, host: &str) -> Option<(String, String)> {
    let mut window = None;
    let mut afk = None;
    for bucket in core.buckets.values() {
        if bucket.hostname == host {
            if bucket._type == "currentwindow" && !bucket.id.starts_with("aw-watcher-android") {
                window.get_or_insert_with(|| bucket.id.clone());
            }
            if bucket._type == "afkstatus" {
                afk.get_or_insert_with(|| bucket.id.clone());
            }
        }
    }
    Some((window?, afk?))
}

fn supported_hostnames(core: &crate::model::CoreData) -> Vec<String> {
    core.hostnames()
        .into_iter()
        .filter(|host| host_buckets(core, host).is_some())
        .collect()
}

fn start_of_day_boundary(settings: &serde_json::Value) -> chrono::DateTime<chrono::Utc> {
    let now_local = crate::clock::now_local();
    let text = settings
        .get("startOfDay")
        .and_then(|value| value.as_str())
        .unwrap_or("04:00");
    let mut parts = text.split(':');
    let hours = parts
        .next()
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(4);
    let minutes = parts
        .next()
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(0);
    let mut date = now_local.date_naive();
    let naive = date.and_hms_opt(hours.min(23), minutes.min(59), 0);
    let mut start = naive
        .and_then(|naive| chrono::Local.from_local_datetime(&naive).single())
        .unwrap_or(now_local);
    if start > now_local {
        date -= chrono::Duration::days(1);
        if let Some(naive) = date.and_hms_opt(hours.min(23), minutes.min(59), 0) {
            if let Some(previous) = chrono::Local.from_local_datetime(&naive).single() {
                start = previous;
            }
        }
    }
    start.with_timezone(&chrono::Utc)
}

fn classes_for_query(settings: &serde_json::Value) -> serde_json::Value {
    serde_json::to_value(crate::api::classes_for_query_from_settings(settings))
        .unwrap_or_else(|_| serde_json::Value::Array(Vec::new()))
}
fn query_totals(results: Vec<serde_json::Value>) -> Vec<(Vec<String>, f64)> {
    let events = results
        .into_iter()
        .next()
        .and_then(|v| serde_json::from_value::<Vec<aw_models::Event>>(v).ok())
        .unwrap_or_default();
    let mut totals: Vec<(Vec<String>, f64)> = Vec::new();
    for event in &events {
        let Some(parts) = event.data.get("$category").and_then(|v| v.as_array()) else {
            continue;
        };
        let category: Vec<String> = parts
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect();
        if category.is_empty() {
            continue;
        }
        if let Some((_, duration)) = totals
            .iter_mut()
            .find(|(candidate, _)| *candidate == category)
        {
            *duration += event_seconds(event);
        } else {
            totals.push((category, event_seconds(event)));
        }
    }
    totals
}

struct CheckInput {
    key: String,
    server_url: String,
    query: String,
    start: chrono::DateTime<chrono::Utc>,
    end: chrono::DateTime<chrono::Utc>,
}

fn fail_check_before_request(state: &State, message: &str) {
    // A change in buckets/settings can invalidate inputs while an older request
    // is still running. Cancel it so that answer cannot overwrite the newer
    // validation state.
    state.check_loader.cancel();
    state.check_key.borrow_mut().take();
    *state.error.borrow_mut() = message.into();
}

fn check(s: &AppState) {
    let locale = crate::effective_locale(s);
    let state = &s.pages.alerts;
    let input = (|| -> Result<CheckInput, String> {
        let core = s
            .core_ready()
            .ok_or_else(|| crate::i18n::tr(&locale, "common.requestFailed").to_string())?;
        let host = supported_hostnames(core)
            .first()
            .cloned()
            .ok_or_else(|| crate::i18n::tr(&locale, "common.requestFailed").to_string())?;
        let (window, afk) = host_buckets(core, &host)
            .ok_or_else(|| crate::i18n::tr(&locale, "common.requestFailed").to_string())?;
        let categories = classes_for_query(&core.settings)
            .to_string()
            .replace("\\\\", "\\");
        let query = format!(
            "events = flood(query_bucket({window:?}));\nnot_afk = flood(query_bucket({afk:?}));\nnot_afk = filter_keyvals(not_afk, \"status\", [\"not-afk\"]);\nevents = filter_period_intersect(events, not_afk);\nevents = categorize(events, {categories});\nRETURN = events;"
        );
        let start = start_of_day_boundary(&core.settings);
        let end = crate::clock::now_utc();
        let key = format!(
            "{host}\u{0}{window}\u{0}{afk}\u{0}{}\u{0}{}\u{0}{categories}",
            start.timestamp_millis(),
            end.timestamp_millis()
        );
        Ok(CheckInput {
            key,
            server_url: s.server_url.clone(),
            query,
            start,
            end,
        })
    })();
    let input = match input {
        Ok(input) => input,
        Err(error) => {
            fail_check_before_request(state, &error);
            return;
        }
    };
    // Refresh attempts are spaced from their start, including failed attempts;
    // `last_updated` below remains success-only, as upstream's display is.
    state
        .last_check_unix
        .set(crate::clock::now_utc().timestamp() as f64);
    *state.check_key.borrow_mut() = Some(input.key.clone());
    state.check_loader.request(input, |input| {
        let result = client_for(&input.server_url).and_then(|client| {
            client
                .query(&input.query, vec![(input.start, input.end)])
                .map_err(|err| err.to_string())
        });
        (input.key, result.map(query_totals))
    });
}

pub(crate) fn apply_check_answer(state: &mut State, answer: AlertCheckAnswer) -> bool {
    let (key, result) = answer;
    if state.check_key.borrow().as_deref() != Some(key.as_str()) {
        return false;
    }
    match result {
        Ok(totals) => {
            *state.alert_times.borrow_mut() = totals;
            state.error.borrow_mut().clear();
            *state.last_updated.borrow_mut() =
                crate::clock::now_local().format("%H:%M:%S").to_string();
            state
                .last_check_unix
                .set(crate::clock::now_utc().timestamp() as f64);
        }
        Err(err) => *state.error.borrow_mut() = err,
    }
    true
}

struct SaveInput {
    generation: u64,
    server_url: String,
    alerts: Vec<AlertGoal>,
    value: serde_json::Value,
    clear_inputs: bool,
}

fn persist_alerts(s: &mut AppState, alerts: Vec<AlertGoal>, clear_inputs: bool) {
    let state = &mut s.pages.alerts;
    if state.saving {
        return;
    }
    let previous = state.alerts.borrow().clone();
    *state.alerts.borrow_mut() = alerts.clone();
    state.save_backup = Some(previous);
    state.saving = true;
    state.save_generation = state.save_generation.wrapping_add(1);
    let value = serde_json::to_value(&alerts).unwrap_or_else(|_| json!([]));
    let input = SaveInput {
        generation: state.save_generation,
        server_url: s.server_url.clone(),
        alerts,
        value,
        clear_inputs,
    };
    state.save_loader.request(input, |input| {
        let result = client_for(&input.server_url).and_then(|client| {
            client
                .set_setting("alerts", &input.value)
                .map_err(|err| err.to_string())
        });
        (input.generation, input.alerts, input.clear_inputs, result)
    });
}

pub(crate) fn apply_save_answer(state: &mut State, answer: AlertSaveAnswer) -> bool {
    let (generation, _alerts, clear_inputs, result) = answer;
    if generation != state.save_generation {
        return false;
    }
    state.saving = false;
    match result {
        Ok(()) => {
            state.save_backup = None;
            state.error.borrow_mut().clear();
            if clear_inputs {
                state.name.replace_text("");
                state.goal.replace_text("");
                state.category_index = 0;
            }
        }
        Err(_err) => {
            // Only an explicit server answer rolls back the optimistic local
            // edit. Latest cancellation is not an answer: the mutation may
            // already have reached the server, so silence must not revert it.
            if let Some(previous) = state.save_backup.take() {
                *state.alerts.borrow_mut() = previous;
            }
            *state.error.borrow_mut() = "Failed to save alert goals. Please try again.".into();
        }
    }
    true
}

fn alert_time(times: &[(Vec<String>, f64)], category: &[String]) -> f64 {
    times
        .iter()
        .filter(|(candidate, _)| {
            category
                .iter()
                .enumerate()
                .all(|(index, segment)| candidate.get(index) == Some(segment))
        })
        .map(|(_, seconds)| *seconds)
        .sum()
}

pub fn view(s: &AppState, _cx: &mut Cx<AppState>, t: AwTheme) -> El {
    let locale = crate::effective_locale(s);
    initialize(s);
    let state = &s.pages.alerts;
    let check_busy = state.check_loader.is_busy();
    let saving = state.saving;
    if state.autorefresh
        && !check_busy
        && crate::clock::now_utc().timestamp() as f64 - state.last_check_unix.get() >= 9.5
    {
        check(s);
    }
    let alerts = state.alerts.borrow().clone();
    let times = state.alert_times.borrow().clone();
    let error = state.error.borrow().clone();
    let cats = categories(s.core_ready());
    let invalid_goal = crate::i18n::tr(&locale, "ui.alerts.invalid");
    let cat_options: Vec<(String, String)> = cats
        .iter()
        .enumerate()
        .map(|(index, category)| {
            let label = if index == 0 {
                crate::i18n::tr(&locale, "ui.alerts.selectCategory").to_string()
            } else if index == 1 {
                crate::i18n::tr(&locale, "common.uncategorized").to_string()
            } else {
                category.join(" > ")
            };
            (index.to_string(), label)
        })
        .collect();
    let selected_category_label = cat_options
        .get(state.category_index)
        .map(|(_, label)| label.clone())
        .unwrap_or_default();
    let hostnames = s.core_ready().map(supported_hostnames).unwrap_or_default();

    let check_label = if check_busy {
        crate::i18n::tr(&locale, "ui.alerts.checking").to_string()
    } else {
        crate::i18n::tr(&locale, "ui.alerts.check").to_string()
    };
    let refresh_control = row()
        .center_y()
        .gap(8.0)
        .child(toggle_switch(
            "alerts-autorefresh",
            state.autorefresh,
            t,
            |s: &mut AppState, _tx: &mut rune::Tx| {
                s.pages.alerts.autorefresh = !s.pages.alerts.autorefresh;
                s.force_refresh = s.pages.alerts.autorefresh;
            },
        ))
        .child(
            text(crate::i18n::tr(&locale, "ui.alerts.autoRefresh"))
                .font(type_::label())
                .color(t.text_muted),
        );
    let header_controls = row()
        .center_y()
        .gap(12.0)
        .flex_wrap()
        .child(refresh_control)
        .child(button(
            "alerts-check",
            check_label,
            t.primary,
            !hostnames.is_empty() && !check_busy,
            t,
            |s: &mut AppState, _tx| {
                check(s);
                if s.pages.alerts.autorefresh {
                    s.force_refresh = true;
                }
            },
        ));
    let mut page = crate::shell::page_card("page-alerts", t)
        .gap(0.0)
        .child(ui::page_header(
            crate::i18n::tr(&locale, "nav.alerts"),
            None,
            header_controls,
            t,
        ));
    if !state.last_updated.borrow().is_empty() {
        page = page.child(
            text(format!(
                "{} {}",
                crate::i18n::tr(&locale, "ui.alerts.lastUpdated"),
                state.last_updated.borrow()
            ))
            .font(type_::label())
            .color(t.quiet)
            .mt(8.0),
        );
    }

    page = page.child(row().w_full().mt(10.0).child(ui::notice(
        "alerts-early-dev",
        ui::NoticeTone::Warning,
        crate::i18n::tr(&locale, "ui.alerts.earlyDev").to_string(),
        t,
    )));
    if !error.is_empty() {
        page = page.child(row().w_full().mt(10.0).child(alert("danger", error, t)));
    }
    if hostnames.is_empty() {
        page = page.child(row().w_full().mt(10.0).child(alert(
            "info",
            crate::i18n::tr(&locale, "ui.alerts.noHost"),
            t,
        )));
    }

    let mut goals = col().w_full().gap(0.0).mt(12.0);
    if alerts.is_empty() {
        goals = goals.child(ui::empty_state(
            "alerts-empty",
            crate::i18n::tr(&locale, "ui.alerts.empty"),
            None,
            t,
        ));
    }
    for goal in &alerts {
        let current = alert_time(&times, &goal.category);
        let target = goal.goal * 60.0;
        let done = current >= target;
        let ratio = if target > 0.0 { current / target } else { 1.0 };
        let name = goal.name.clone();
        let name_for_delete = name.clone();
        let delete_button = {
            let mut delete_button =
                ui::pressable(format!("delete-alert-{name}"), format!("Delete {name}"))
                    .w(28.0)
                    .h(28.0)
                    .center()
                    .radius(ui::RADIUS_CONTROL)
                    .fill(rune::Color::TRANSPARENT)
                    .border(1.0, t.border_light)
                    .focus_ring(2.0, 2.0, t.primary)
                    .child(icon(&AW_TRASH, 13.0).color(t.danger));
            if !saving {
                delete_button =
                    delete_button.on_press(move |s: &mut AppState, _tx: &mut rune::Tx| {
                        let next = s
                            .pages
                            .alerts
                            .alerts
                            .borrow()
                            .iter()
                            .filter(|goal| goal.name != name_for_delete)
                            .cloned()
                            .collect();
                        persist_alerts(s, next, false);
                    });
            } else {
                delete_button = delete_button.focusable(false).cursor(rune::Cursor::Default);
            }
            delete_button
        };
        let status = if done {
            ui::badge(
                crate::i18n::tr(&locale, "ui.alerts.done"),
                ui::NoticeTone::Success,
                t,
            )
        } else {
            ui::badge(
                crate::i18n::tr(&locale, "ui.alerts.notDone"),
                ui::NoticeTone::Warning,
                t,
            )
        };
        goals = goals.child(
            row()
                .w_full()
                .key(format!("alert-goal-row-{name}"))
                .items_start()
                .gap(14.0)
                .py(12.0)
                .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light)
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(4.0)
                        .child(
                            row()
                                .w_full()
                                .center_y()
                                .gap(8.0)
                                .child(text(goal.name.clone()).font(type_::h5()).color(t.text))
                                .child(ui::badge(
                                    goal.category.join(" > "),
                                    ui::NoticeTone::Info,
                                    t,
                                ))
                                .child(status),
                        )
                        .child(ui::progress_bar(
                            ratio as f32,
                            if done { t.success } else { t.primary },
                            t,
                        ))
                        .child(
                            text(format!(
                                "{}: {} / {} {}",
                                crate::i18n::tr(&locale, "ui.alerts.current"),
                                crate::model::format_duration_locale(current, &locale),
                                goal.goal,
                                crate::i18n::tr(&locale, "ui.alerts.minutes"),
                            ))
                            .font(type_::label())
                            .color(t.text_muted),
                        ),
                )
                .child(delete_button),
        );
    }
    page = page.child(goals);

    let form = col()
        .w_full()
        .gap(10.0)
        .child(
            row()
                .w_full()
                .items_start()
                .gap(12.0)
                .flex_wrap()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(220.0)
                        .gap(4.0)
                        .child(
                            text(crate::i18n::tr(&locale, "ui.alerts.name"))
                                .font(type_::label())
                                .color(t.text_muted),
                        )
                        .child(input_fill(
                            "alert-name",
                            &state.name,
                            "",
                            t,
                            |s: &mut AppState| &mut s.pages.alerts.name,
                        )),
                )
                .child(
                    col()
                        .w(240.0)
                        .shrink()
                        .gap(4.0)
                        .child(
                            text(crate::i18n::tr(&locale, "ui.alerts.category"))
                                .font(type_::label())
                                .color(t.text_muted),
                        )
                        .child(select_menu_fill_md(
                            "alert-category-select",
                            selected_category_label,
                            cat_options,
                            state.category_index.to_string(),
                            t,
                            |s: &mut AppState, picked, _tx| {
                                if let Some(index) = picked.and_then(|id| id.parse::<usize>().ok())
                                {
                                    s.pages.alerts.category_index = index;
                                }
                            },
                        )),
                ),
        )
        .child(
            row()
                .w_full()
                .items_end()
                .gap(12.0)
                .flex_wrap()
                .child(
                    col()
                        .w(180.0)
                        .shrink()
                        .gap(4.0)
                        .child(
                            text(crate::i18n::tr(&locale, "ui.alerts.goal"))
                                .font(type_::label())
                                .color(t.text_muted),
                        )
                        .child(
                            row()
                                .w_full()
                                .center_y()
                                .child(number_input(
                                    "alert-goal",
                                    &state.goal,
                                    "",
                                    116.0,
                                    t,
                                    |s: &mut AppState| &mut s.pages.alerts.goal,
                                ))
                                .child(
                                    row()
                                        .h(ui::CONTROL_HEIGHT)
                                        .px(8.0)
                                        .center_y()
                                        .fill(t.surface_muted)
                                        .border(1.0, t.border_light)
                                        .child(
                                            text(crate::i18n::tr(&locale, "ui.alerts.minutes"))
                                                .font(type_::label())
                                                .color(t.text_muted),
                                        ),
                                ),
                        ),
                )
                .child(button(
                    "alert-add",
                    if saving {
                        crate::i18n::tr(&locale, "ui.alerts.saving").to_string()
                    } else {
                        format!("+ {}", crate::i18n::tr(&locale, "ui.alerts.add"))
                    },
                    t.primary,
                    !saving,
                    t,
                    |s: &mut AppState, _tx| {
                        let name = s.pages.alerts.name.text.trim().to_string();
                        let goal = s
                            .pages
                            .alerts
                            .goal
                            .text
                            .trim()
                            .parse::<f64>()
                            .unwrap_or(-1.0);
                        let cats_now = categories(s.core_ready());
                        let category = cats_now
                            .get(s.pages.alerts.category_index)
                            .cloned()
                            .unwrap_or_default();
                        if name.is_empty() || category.is_empty() || goal < 0.0 {
                            *s.pages.alerts.error.borrow_mut() = invalid_goal.into();
                            return;
                        }
                        let mut next = s.pages.alerts.alerts.borrow().clone();
                        next.push(AlertGoal {
                            name,
                            category,
                            goal,
                        });
                        persist_alerts(s, next, true);
                    },
                )),
        );

    page = page
        .child(ui::rule(t).mt(16.0).mb(12.0))
        .child(ui::section_head(
            crate::i18n::tr(&locale, "ui.alerts.newAlert"),
            None,
            t,
        ))
        .child(col().w_full().mt(10.0).child(form));
    page
}

#[cfg(test)]
mod tests {
    use super::{
        AlertGoal, State, alert_time, apply_check_answer, apply_save_answer, clean_alert_goal,
        clean_alert_goals, initialize, query_totals,
    };
    use serde_json::json;

    fn goal(name: &str) -> AlertGoal {
        AlertGoal {
            name: name.into(),
            category: vec!["Work".into()],
            goal: 10.0,
        }
    }

    #[test]
    fn initialize_waits_for_settings_before_seeding_defaults() {
        let mut app = crate::AppState::default();
        initialize(&app);
        assert!(!app.pages.alerts.initialized.get());
        assert!(app.pages.alerts.alerts.borrow().is_empty());

        let mut core = crate::fixtures::core_fixture();
        core.settings["alerts"] = json!([{"name":"Stored","category":["Work"],"goal":42}]);
        app.core = crate::model::Load::Ready(core);
        initialize(&app);
        assert!(app.pages.alerts.initialized.get());
        assert_eq!(app.pages.alerts.alerts.borrow()[0].name, "Stored");
    }

    #[test]
    fn malformed_stored_goals_are_dropped_not_fatal() {
        let goals = clean_alert_goals(&json!([
            {"name":"Work","category":["Work"],"goal":"100"},
            {"name":"","category":["Work"],"goal":10},
            {"name":"Broken","category":[],"goal":10},
            {"name":"Broken","category":["Work"],"goal":-1}
        ]));
        assert_eq!(goals.len(), 1);
        assert_eq!(goals[0].goal, 100.0);
    }

    #[test]
    fn alert_goal_settings_shape_is_upstream_json() {
        assert_eq!(
            serde_json::to_value(vec![goal("Work")]).unwrap(),
            json!([{"name":"Work","category":["Work"],"goal":10.0}])
        );
    }

    #[test]
    fn zero_goal_is_valid_and_negative_is_not() {
        assert!(clean_alert_goal(&json!({"name":"Zero","category":["Work"],"goal":0})).is_some());
        assert!(
            clean_alert_goal(&json!({"name":"Negative","category":["Work"],"goal":-0.1})).is_none()
        );
    }

    #[test]
    fn category_select_uses_meta_entries_active_sets_and_parent_paths() {
        let settings = json!({
            "active_set_ids": ["primary"],
            "category_sets": [{"id":"primary","categories":[
                {"name":["Work","Email"],"rule":{"type":"regex","regex":"mail"}},
                {"name":["Media"],"rule":{"type":null}}
            ]}],
            "classes": []
        });
        assert_eq!(
            super::category_paths(&settings),
            vec![
                vec!["Work".to_string()],
                vec!["Work".to_string(), "Email".to_string()],
                vec!["Media".to_string()],
            ]
        );
    }

    #[test]
    fn query_totals_accumulates_matching_categories() {
        let totals = query_totals(vec![json!([
            {"timestamp":"2026-01-01T00:00:00Z","duration":60.0,"data":{"$category":["Work"]}},
            {"timestamp":"2026-01-01T00:01:00Z","duration":30.0,"data":{"$category":["Work"]}},
            {"timestamp":"2026-01-01T00:02:00Z","duration":20.0,"data":{"$category":["Media"]}},
            {"timestamp":"2026-01-01T00:03:00Z","duration":10.0,"data":{}}
        ])]);
        assert_eq!(
            totals,
            vec![(vec!["Work".into()], 90.0), (vec!["Media".into()], 20.0)]
        );
    }

    #[test]
    fn stale_check_answer_is_discarded() {
        let mut state = State::default();
        *state.check_key.borrow_mut() = Some("new".into());
        assert!(!apply_check_answer(
            &mut state,
            ("old".into(), Ok(vec![(vec!["Work".into()], 60.0)]))
        ));
        assert!(state.alert_times.borrow().is_empty());
    }

    #[test]
    fn matching_check_answer_applies_totals() {
        let mut state = State::default();
        *state.check_key.borrow_mut() = Some("new".into());
        *state.error.borrow_mut() = "older error".into();
        assert!(apply_check_answer(
            &mut state,
            ("new".into(), Ok(vec![(vec!["Work".into()], 60.0)]))
        ));
        assert_eq!(state.alert_times.borrow().len(), 1);
        assert!(state.error.borrow().is_empty());
        assert!(!state.last_updated.borrow().is_empty());
    }

    #[test]
    fn save_error_restores_optimistic_goals() {
        let mut state = State::default();
        let previous = vec![goal("Old")];
        *state.alerts.borrow_mut() = vec![goal("New")];
        state.save_backup = Some(previous);
        state.save_generation = 1;
        state.saving = true;
        assert!(apply_save_answer(
            &mut state,
            (1, vec![goal("New")], false, Err("network".into()))
        ));
        assert!(!state.saving);
        assert_eq!(state.alerts.borrow()[0].name, "Old");
        assert_eq!(
            state.error.borrow().as_str(),
            "Failed to save alert goals. Please try again."
        );
    }

    #[test]
    fn save_success_clears_inputs_only_after_answer() {
        let mut state = State::default();
        state.save_generation = 1;
        state.saving = true;
        state.save_backup = Some(vec![goal("Old")]);
        state.name.replace_text("New");
        state.goal.replace_text("10");
        state.category_index = 2;
        assert!(apply_save_answer(
            &mut state,
            (1, vec![goal("New")], true, Ok(()))
        ));
        assert!(!state.saving);
        assert!(state.save_backup.is_none());
        assert_eq!(state.name.text, "");
        assert_eq!(state.goal.text, "");
        assert_eq!(state.category_index, 0);
    }

    #[test]
    fn stale_save_answer_does_not_finish_newer_mutation() {
        let mut state = State::default();
        state.save_generation = 2;
        state.saving = true;
        assert!(!apply_save_answer(
            &mut state,
            (1, vec![goal("Old")], false, Err("network".into()))
        ));
        assert!(state.saving);
        assert!(state.error.borrow().is_empty());
    }

    #[test]
    fn alert_time_includes_descendant_categories() {
        let times = vec![
            (vec!["Work".into()], 60.0),
            (vec!["Work".into(), "Programming".into()], 30.0),
            (vec!["Media".into()], 20.0),
        ];
        assert_eq!(alert_time(&times, &["Work".into()]), 90.0);
    }
}
