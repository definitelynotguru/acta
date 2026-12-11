use std::cell::{Cell, RefCell};

use crate::theme::awtype as type_;
use chrono::{Local, TimeZone};
use rune::{Cx, El, TextEdit, col, el, icon, row, text};
use serde_json::json;

use crate::AppState;
use crate::api::client_for;
use crate::model::{event_seconds, format_duration};
use crate::shell::{page_card, page_title, section_title};
use crate::theme::AwTheme;

#[path = "stopwatch/productivity_ui.rs"]
mod productivity_ui;
use crate::pages::query::controls::AW_TRASH;
use crate::pages::settings::categories::toggle_switch;
use productivity_ui::{alert, button, hairline_el, input, select_menu};

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct AlertGoal {
    name: String,
    category: Vec<String>,
    goal: f64,
}

pub struct State {
    alerts: RefCell<Vec<AlertGoal>>,
    alert_times: RefCell<Vec<(Vec<String>, f64)>>,
    error: RefCell<String>,
    initialized: Cell<bool>,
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
    let stored = s
        .core_ready()
        .and_then(|core| core.settings.get("alerts").cloned());
    *state.alerts.borrow_mut() = stored
        .map(|value| clean_alert_goals(&value))
        .unwrap_or_else(default_goals);
    state.initialized.set(true);
}

fn categories(core: Option<&crate::model::CoreData>) -> Vec<Vec<String>> {
    let mut result = vec![vec!["Work".to_string()], vec!["Media".to_string()]];
    if let Some(core) = core {
        if let Some(classes) = core.settings.get("classes").and_then(|v| v.as_array()) {
            result = classes
                .iter()
                .filter_map(|class| {
                    class.get("name")?.as_array().map(|parts| {
                        parts
                            .iter()
                            .filter_map(|v| v.as_str().map(str::to_string))
                            .collect::<Vec<_>>()
                    })
                })
                .filter(|parts| !parts.is_empty())
                .collect();
        }
    }
    if result.is_empty() {
        result.push(vec!["Work".into()]);
    }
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
    let now_local = Local::now();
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
    let classes = settings
        .get("classes")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    serde_json::Value::Array(
        classes
            .into_iter()
            .map(|class| {
                json!([
                    class
                        .get("name")
                        .cloned()
                        .unwrap_or_else(|| json!(["Uncategorized"])),
                    class
                        .get("rule")
                        .cloned()
                        .unwrap_or_else(|| json!({"type":"none"}))
                ])
            })
            .collect(),
    )
}

fn check(s: &AppState) {
    let state = &s.pages.alerts;
    state.error.borrow_mut().clear();
    let result = (|| -> Result<Vec<(Vec<String>, f64)>, String> {
        let core = s
            .core_ready()
            .ok_or_else(|| "The request failed.".to_string())?;
        let host = supported_hostnames(core)
            .first()
            .cloned()
            .ok_or_else(|| "The request failed.".to_string())?;
        let (window, afk) =
            host_buckets(core, &host).ok_or_else(|| "The request failed.".to_string())?;
        let categories = classes_for_query(&core.settings)
            .to_string()
            .replace("\\\\", "\\");
        let query = format!(
            "events = flood(query_bucket({window:?}));\nnot_afk = flood(query_bucket({afk:?}));\nnot_afk = filter_keyvals(not_afk, \"status\", [\"not-afk\"]);\nevents = filter_period_intersect(events, not_afk);\nevents = categorize(events, {categories});\nRETURN = events;"
        );
        let start = start_of_day_boundary(&core.settings);
        let end = chrono::Utc::now();
        let results = client_for(&s.server_url)?
            .query(&query, vec![(start, end)])
            .map_err(|err| err.to_string())?;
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
        Ok(totals)
    })();
    match result {
        Ok(totals) => {
            *state.alert_times.borrow_mut() = totals;
            *state.last_updated.borrow_mut() = Local::now().format("%H:%M:%S").to_string();
            state
                .last_check_unix
                .set(chrono::Utc::now().timestamp() as f64);
        }
        Err(err) => *state.error.borrow_mut() = err,
    }
}

fn persist_alerts(s: &mut AppState, alerts: Vec<AlertGoal>) -> bool {
    let previous = s.pages.alerts.alerts.borrow().clone();
    *s.pages.alerts.alerts.borrow_mut() = alerts.clone();
    let value = serde_json::to_value(alerts).unwrap_or_else(|_| json!([]));
    let saved = client_for(&s.server_url).and_then(|client| {
        client
            .set_setting("alerts", &value)
            .map_err(|err| err.to_string())
    });
    if saved.is_err() {
        *s.pages.alerts.alerts.borrow_mut() = previous;
        *s.pages.alerts.error.borrow_mut() = "Failed to save alert goals. Please try again.".into();
        false
    } else {
        s.pages.alerts.error.borrow_mut().clear();
        true
    }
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
    initialize(s);
    let state = &s.pages.alerts;
    if state.autorefresh
        && chrono::Utc::now().timestamp() as f64 - state.last_check_unix.get() >= 9.5
    {
        check(s);
    }
    let alerts = state.alerts.borrow().clone();
    let times = state.alert_times.borrow().clone();
    let error = state.error.borrow().clone();
    let cats = categories(s.core_ready());
    let cat_options: Vec<(String, String)> = cats
        .iter()
        .enumerate()
        .map(|(index, category)| (index.to_string(), category.join(" > ")))
        .collect();
    let hostnames = s.core_ready().map(supported_hostnames).unwrap_or_default();

    let mut page = page_card("page-alerts", t)
        .child(page_title("Alerts", t))
        .child(alert(
            "warning",
            "This feature is still in early development.",
            t,
        ));

    if !error.is_empty() {
        page = page.child(alert("danger", error, t));
    }
    if hostnames.is_empty() {
        page = page.child(alert(
            "info",
            "No host with both window and AFK buckets is available, so alerts cannot run yet.",
            t,
        ));
    }

    for goal in &alerts {
        let current = alert_time(&times, &goal.category);
        let done = current >= goal.goal * 60.0;
        let name = goal.name.clone();
        page = page.child(
            el().w_full()
                .radius(4.0)
                .border(1.0, t.border)
                .fill(t.surface)
                .px(12.0)
                .py(8.0)
                .mb(8.0)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(10.0)
                        .child(
                            col()
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0)
                                .child(
                                    text(format!("Goal name: {}", goal.name))
                                        .font(type_::LABEL)
                                        .color(t.text),
                                )
                                .child(
                                    text(format!("Category: {}", goal.category.join(" > ")))
                                        .font(type_::LABEL)
                                        .color(t.text),
                                )
                                .child(
                                    text(format!(
                                        "Current: {} / {} minutes {}",
                                        format_duration(current),
                                        goal.goal,
                                        if done { "✓" } else { "×" }
                                    ))
                                    .font(type_::LABEL)
                                    .color(if done {
                                        t.success
                                    } else {
                                        t.text
                                    }),
                                ),
                        )
                        .child(
                            el().key(format!("delete-alert-{name}"))
                                .role("button")
                                .label(format!("Delete {name}"))
                                .focusable(true)
                                .focus_on_press()
                                .press_on_return()
                                .cursor(rune::Cursor::Pointer)
                                .w(34.0)
                                .h(31.0)
                                .center()
                                .radius(4.0)
                                .border(1.0, t.danger)
                                .fill(t.surface)
                                .child(icon(&AW_TRASH, 12.0).color(t.danger))
                                .on_press(move |s: &mut AppState, _tx: &mut rune::Tx| {
                                    let next = s
                                        .pages
                                        .alerts
                                        .alerts
                                        .borrow()
                                        .iter()
                                        .filter(|goal| goal.name != name)
                                        .cloned()
                                        .collect();
                                    persist_alerts(s, next);
                                }),
                        ),
                ),
        );
    }

    page = page.child(
        row()
            .center_y()
            .gap(12.0)
            .mt(12.0)
            .child(button(
                "alerts-check",
                "Check",
                t.success,
                !hostnames.is_empty(),
                t,
                |s: &mut AppState, _tx| {
                    check(s);
                    if s.pages.alerts.autorefresh {
                        s.force_refresh = true;
                    }
                },
            ))
            .child(
                row()
                    .center_y()
                    .gap(7.0)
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
                        text("Auto-refresh every 10s")
                            .font(type_::LABEL)
                            .color(t.text),
                    ),
            ),
    );
    if !state.last_updated.borrow().is_empty() {
        page = page.child(
            text(format!("Last updated {}", state.last_updated.borrow()))
                .font(type_::LABEL)
                .color(t.text_muted)
                .mt(5.0),
        );
    }

    page = page.child(hairline_el(t))
        .child(section_title("New alert", t).mb(4.0))
        .child(col().w_full().gap(10.0)
            .child(row().w_full().center_y()
                .child(text("Name").font(type_::BODY).color(t.text).w(145.0))
                .child(input("alert-name", &state.name, "", 720.0, t, |s: &mut AppState| &mut s.pages.alerts.name)))
            .child(row().w_full().center_y()
                .child(text("Category").font(type_::BODY).color(t.text).w(145.0))
                .child(select_menu(
                    "alert-category-select",
                    "",
                    720.0,
                    cat_options,
                    state.category_index.to_string(),
                    t,
                    |s: &mut AppState, picked, _tx| {
                        if let Some(index) = picked.and_then(|id| id.parse::<usize>().ok()) {
                            s.pages.alerts.category_index = index;
                        }
                    },
                )))
            .child(row().w_full().center_y()
                .child(text("Goal").font(type_::BODY).color(t.text).w(145.0))
                .child(input("alert-goal", &state.goal, "", 655.0, t, |s: &mut AppState| &mut s.pages.alerts.goal))
                .child(el().w(65.0).h(38.0).center().border(1.0, t.border).fill(t.surface_muted).child(text("minutes").font(type_::LABEL).color(t.text_muted))))
            .child(row().child(button("alert-add", "+ Add alert", t.success, true, t, |s: &mut AppState, _tx| {
                let name = s.pages.alerts.name.text.trim().to_string();
                let goal = s.pages.alerts.goal.text.trim().parse::<f64>().unwrap_or(-1.0);
                let cats_now = categories(s.core_ready());
                let category = cats_now.get(s.pages.alerts.category_index).cloned().unwrap_or_default();
                if name.is_empty() || category.is_empty() || goal < 0.0 {
                    *s.pages.alerts.error.borrow_mut() = "A goal needs a name, a category, and a positive number of minutes.".into();
                    return;
                }
                let mut next = s.pages.alerts.alerts.borrow().clone();
                next.push(AlertGoal { name, category, goal });
                if persist_alerts(s, next) {
                    s.pages.alerts.name.replace_text("");
                    s.pages.alerts.goal.replace_text("");
                }
            }))));
    page
}

#[cfg(test)]
mod tests {
    use super::{alert_time, clean_alert_goal, clean_alert_goals};
    use serde_json::json;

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
    fn zero_goal_is_valid_and_negative_is_not() {
        assert!(clean_alert_goal(&json!({"name":"Zero","category":["Work"],"goal":0})).is_some());
        assert!(
            clean_alert_goal(&json!({"name":"Negative","category":["Work"],"goal":-0.1})).is_none()
        );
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
