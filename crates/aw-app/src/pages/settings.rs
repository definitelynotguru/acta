pub mod categories;

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use crate::sync_integration::{
    SyncDirSource, SyncIntegration, SyncIntegrationOptions, SyncPeerLayout, SyncStatus,
};
use crate::theme::awtype as type_;
use rune::{Color, Cursor, Cx, El, TextEdit, Tx, col, el, icon, row, spacer, text, text_input};
use serde_json::{Value, json};

use crate::AppState;
use crate::pages::query::controls::AW_CLOCK;
use crate::pages::settings::categories::{
    category_editor, effective, effective_bool, effective_str, nested, toggle_switch, write_nested,
    write_setting,
};
use crate::routes::{Route, SettingsGroup};
use crate::shell::page_card;
use crate::theme::AwTheme;
use crate::ui;

pub struct NotifyRow {
    pub label: TextEdit,
    pub category: TextEdit,
    pub thresholds: TextEdit,
    pub positive: bool,
}

fn notify_row(label: &str, category: &str, thresholds: &str, positive: bool) -> NotifyRow {
    NotifyRow {
        label: TextEdit::new(label),
        category: TextEdit::new(category),
        thresholds: TextEdit::new(thresholds),
        positive,
    }
}

fn default_notify_rows() -> Vec<NotifyRow> {
    vec![
        notify_row("All", "All", "60, 240, 480", false),
        notify_row("💼 Work", "Work", "60, 120, 240", true),
    ]
}

fn parse_notify_thresholds(input: &str) -> Option<Vec<i64>> {
    let mut values = Vec::new();
    for part in input.split([',', '،']) {
        let part = part.trim();
        if part.is_empty() || !part.chars().all(|ch| ch.is_ascii_digit()) {
            return None;
        }
        let value = part.parse::<i64>().ok()?;
        if value <= 0 {
            return None;
        }
        values.push(value);
    }
    (!values.is_empty()).then_some(values)
}

fn valid_notify_alert(value: &Value) -> bool {
    let Some(object) = value.as_object() else {
        return false;
    };
    let label_valid = object
        .get("label")
        .is_some_and(|label| label.is_string() || label.is_null());
    let thresholds_valid = object
        .get("thresholds_minutes")
        .and_then(Value::as_array)
        .is_some_and(|items| {
            !items.is_empty()
                && items
                    .iter()
                    .all(|minutes| minutes.as_i64().is_some_and(|minutes| minutes > 0))
        });
    object.get("category").is_some_and(Value::is_string)
        && label_valid
        && thresholds_valid
        && object.get("positive").is_some_and(Value::is_boolean)
}

fn notify_row_from_dto(alert: &Value) -> NotifyRow {
    notify_row(
        alert.get("label").and_then(Value::as_str).unwrap_or(""),
        alert.get("category").and_then(Value::as_str).unwrap_or(""),
        &alert
            .get("thresholds_minutes")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_i64)
                    .map(|minutes| minutes.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default(),
        alert
            .get("positive")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    )
}

fn parse_notify_config(value: &Value) -> Option<(bool, Vec<NotifyRow>, Value)> {
    if let Some(object) = value.as_object() {
        let alerts = object.get("alerts")?.as_array()?;
        if !alerts.iter().all(valid_notify_alert) {
            return None;
        }
        for key in [
            "hourly_checkins",
            "new_day_greetings",
            "server_monitoring",
            "productivity_score",
        ] {
            if object.get(key).is_some_and(|value| !value.is_boolean()) {
                return None;
            }
        }
        if object.get("http_port").is_some_and(|value| {
            value
                .as_i64()
                .is_none_or(|port| !(0..=65535).contains(&port))
        }) {
            return None;
        }
        let enabled = object
            .get("enabled")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        return Some((
            enabled,
            alerts.iter().map(notify_row_from_dto).collect(),
            value.clone(),
        ));
    }

    // Android's brief legacy array schema is migrated to the canonical object
    // shape exactly like upstream parseAwNotifyConfig.
    let legacy = value.as_array()?;
    let mut migrated = Vec::new();
    for alert in legacy {
        let category = alert.get("category");
        let label = alert.get("label").and_then(Value::as_str);
        let thresholds = alert.get("thresholdMinutes").and_then(Value::as_array);
        let positive = alert.get("positive").and_then(Value::as_bool);
        let (Some(label), Some(thresholds), Some(positive)) = (label, thresholds, positive) else {
            return None;
        };
        if thresholds.is_empty()
            || !thresholds
                .iter()
                .all(|minutes| minutes.as_i64().is_some_and(|minutes| minutes > 0))
            || !(category.is_some_and(Value::is_string) || category.is_some_and(Value::is_null))
        {
            return None;
        }
        migrated.push(json!({
            "category": category.and_then(Value::as_str).unwrap_or("All"),
            "label": if label.is_empty() { Value::Null } else { json!(label) },
            "thresholds_minutes": thresholds,
            "positive": positive,
        }));
    }
    let config = json!({ "alerts": migrated });
    let rows = config
        .get("alerts")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .map(notify_row_from_dto)
        .collect();
    Some((false, rows, config))
}

fn notify_payload(
    config: Option<&Value>,
    enabled: bool,
    rows: &[NotifyRow],
) -> Result<Value, &'static str> {
    let mut payload = config
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let alerts = if enabled {
        let mut alerts = Vec::new();
        for row in rows {
            let Some(thresholds) = parse_notify_thresholds(&row.thresholds.text) else {
                return Err("Thresholds must be comma-separated positive whole minutes.");
            };
            alerts.push(json!({
                "label": if row.label.text.trim().is_empty() { Value::Null } else { json!(row.label.text.trim()) },
                "category": if row.category.text.trim().is_empty() { "All" } else { row.category.text.trim() },
                "thresholds_minutes": thresholds,
                "positive": row.positive,
            }));
        }
        Value::Array(alerts)
    } else {
        config
            .and_then(|config| config.get("alerts").cloned())
            .unwrap_or_else(|| Value::Array(Vec::new()))
    };
    payload.insert("enabled".into(), json!(enabled));
    payload.insert("alerts".into(), alerts);
    Ok(Value::Object(payload))
}

pub struct State {
    /// Optimistic local copies of settings written this session; the server
    /// round-trip is async and the core reloads every ten seconds.
    pub overrides: HashMap<String, Value>,
    /// Which inline select dropdown is open, keyed by its settings key.
    pub open_select: Option<&'static str>,
    /// Text inputs that the user has edited; clean inputs may remount and
    /// follow late-arriving server values.
    pub dirty_inputs: HashSet<String>,
    pub in_start_of_day: TextEdit,
    pub in_granularity: TextEdit,
    pub in_min_total: TextEdit,
    pub in_min_share: TextEdit,
    pub in_text_size: TextEdit,
    pub in_content_width: TextEdit,
    pub layout_automatic_width: bool,
    pub layout_status: String,
    pub layout_saved: bool,
    pub in_active_pattern: TextEdit,
    pub in_request_timeout: TextEdit,
    pub in_privacy: TextEdit,
    pub privacy_saved: String,
    pub privacy_dirty: bool,
    pub privacy_status: String,
    pub notify_rows: Option<Vec<NotifyRow>>,
    pub notify_enabled: bool,
    /// Last parsed canonical config, including unknown aw-notify keys that
    /// upstream preserves by spreading `config` into the save payload.
    pub notify_config: Option<Value>,
    pub notify_status: String,
    pub notify_saving: bool,
    pub notify_success: bool,
    pub supporter_status: String,
    /// Whether the inline Category Builder collapse is open, matching
    /// CategorizationSettings.builderOpen upstream.
    pub builder_open: bool,
    /// Once opened the embedded builder stays mounted even if the collapse is
    /// closed again, matching upstream's builderMounted flag.
    pub builder_mounted: bool,
    /// Deep-linked `?builder=open` scrolls the freshly mounted builder section
    /// into view once, like upstream's scrollIntoView in mounted().
    pub builder_scroll_pending: bool,
    /// Lazily discovered upstream sync controller. Keeping it in page state
    /// preserves the running child process when users leave and re-enter
    /// Settings; `OnceLock` also lets the immutable view bind its live labels.
    pub sync: OnceLock<SyncIntegration>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            overrides: HashMap::new(),
            open_select: None,
            dirty_inputs: HashSet::new(),
            in_start_of_day: TextEdit::new(""),
            in_granularity: TextEdit::new(""),
            in_min_total: TextEdit::new(""),
            in_min_share: TextEdit::new(""),
            in_text_size: TextEdit::new(""),
            in_content_width: TextEdit::new(""),
            layout_automatic_width: true,
            layout_status: String::new(),
            layout_saved: false,
            in_active_pattern: TextEdit::new(""),
            in_request_timeout: TextEdit::new(""),
            in_privacy: TextEdit::new(""),
            privacy_saved: String::new(),
            privacy_dirty: false,
            privacy_status: String::new(),
            notify_rows: None,
            notify_enabled: false,
            notify_config: None,
            notify_status: String::new(),
            notify_saving: false,
            notify_success: false,
            supporter_status: String::new(),
            builder_open: false,
            builder_mounted: false,
            builder_scroll_pending: false,
            sync: OnceLock::new(),
        }
    }
}

// ---------------------------------------------------------------------------
// Control primitives
// ---------------------------------------------------------------------------

fn row_layout(title: impl Into<String>, help: impl Into<String>, control: El, t: AwTheme) -> El {
    row_layout_with_title_margin(title, help, control, t, 0.0)
}

fn row_layout_h5mt(
    title: impl Into<String>,
    help: impl Into<String>,
    control: El,
    t: AwTheme,
) -> El {
    row_layout_with_title_margin(title, help, control, t, 4.0)
}

fn row_layout_with_title_margin(
    title: impl Into<String>,
    help: impl Into<String>,
    control: El,
    t: AwTheme,
    title_margin: f32,
) -> El {
    col()
        .w_full()
        .gap(3.0)
        .child(
            row()
                .w_full()
                .items_start()
                .justify_between()
                .child(
                    text(title.into())
                        .font(crate::theme::awtype::h5())
                        .color(t.text)
                        .mt(title_margin),
                )
                .child(control),
        )
        .child(
            text(help.into())
                .font(type_::label())
                .color(t.text_muted)
                .w_full()
                .wrap(),
        )
}

fn weekday_label(locale: &str, weekday: &str) -> String {
    match weekday {
        "Saturday" => crate::i18n::tr(locale, "settings.daystart.saturday").to_string(),
        "Sunday" => crate::i18n::tr(locale, "settings.daystart.sunday").to_string(),
        "Monday" => crate::i18n::tr(locale, "settings.daystart.monday").to_string(),
        other => other.to_string(),
    }
}

fn layout_invalid_status(s: &AppState) -> String {
    crate::i18n::tr(&crate::effective_locale(s), "settings.layout.invalid").to_string()
}

fn nav_item(
    key: &'static str,
    label: &'static str,
    group: SettingsGroup,
    active: bool,
    t: AwTheme,
) -> El {
    row()
        .key(key)
        .role("link")
        .label(label)
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .center_y()
        .min_h(32.0)
        .px(10.0)
        .py(6.0)
        .w(180.0)
        .radius(ui::RADIUS_CONTROL)
        .fill(if active {
            t.primary
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(if active {
            t.primary.alpha(0.9)
        } else {
            t.recess
        })
        .press_fill(if active {
            t.primary.alpha(0.82)
        } else {
            t.recess
        })
        .focus_ring(2.0, 2.0, t.primary)
        .child(text(label).font(type_::nav()).color(if active {
            t.on_selection
        } else {
            t.text_muted
        }))
        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
            s.set_route(Route::Settings {
                group: group.clone(),
                builder_open: false,
            });
        })
}

/// Inline-expanding select. Reads live; writes optimistic override + server.
fn select_control(
    sync_key: &'static str,
    current_label: String,
    current_value: Value,
    options: Vec<(Value, String)>,
    s: &AppState,
    t: AwTheme,
) -> El {
    let open = s.pages.settings.open_select == Some(sync_key);
    let label = format!("{current_label} ⌄");
    // Bootstrap selects shrink to their configured upstream widths rather
    // than filling a uniform wide column.
    let width = match sync_key {
        "locale" => 155.0,
        "startOfWeek" => 96.0,
        "durationDefault" => 79.0,
        "landingpage" => 175.0,
        _ => 180.0,
    };
    let mut control = col().w(width).child(
        el().key(format!("select-{sync_key}"))
            .role("button")
            .label(label.clone())
            .focusable(true)
            .focus_on_press()
            .press_on_return()
            .cursor(Cursor::Pointer)
            .w_full()
            .h(32.0)
            .px(10.0)
            .center_y()
            .radius(ui::RADIUS_CONTROL)
            .fill(t.surface)
            .border(1.0, t.border)
            .hover_fill(t.surface_muted)
            .press_fill(t.recess)
            .focus_ring(2.0, 2.0, t.primary)
            .child(
                row()
                    .w_full()
                    .center_y()
                    .justify_between()
                    .child(
                        text(current_label)
                            .font(type_::control())
                            .color(t.text_muted),
                    )
                    .child(icon(&ui::icons::CHEVRON_DOWN, 13.0).color(t.quiet)),
            )
            .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                let st = &mut s.pages.settings;
                st.open_select = if st.open_select == Some(sync_key) {
                    None
                } else {
                    Some(sync_key)
                };
            }),
    );
    if open {
        let mut list = col()
            .w_full()
            .radius(ui::RADIUS_OVERLAY)
            .fill(t.surface)
            .border(1.0, t.border)
            .mt(2.0)
            .py(2.0);
        for (index, (value, option_label)) in options.into_iter().enumerate() {
            let selected = value == current_value;
            list = list.child(
                row()
                    .key(format!("opt-{sync_key}-{index}"))
                    .role("option")
                    .label(option_label.clone())
                    .checked(selected)
                    .focusable(true)
                    .focus_on_press()
                    .press_on_return()
                    .cursor(Cursor::Pointer)
                    .w_full()
                    .min_h(30.0)
                    .px(10.0)
                    .py(5.0)
                    .center_y()
                    .focus_ring(2.0, 2.0, t.primary)
                    .fill(if selected {
                        t.primary_soft
                    } else {
                        Color::TRANSPARENT
                    })
                    .hover_fill(t.surface_muted)
                    .child(text(option_label).font(type_::body()).color(t.text))
                    .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                        write_setting(s, sync_key, value.clone());
                        s.pages.settings.open_select = None;
                    }),
            );
        }
        control = control.child(list);
    }
    control
}

/// Bordered frame shared by real and not-yet-mirrored text inputs.
fn input_frame(key: String, width: f32, t: AwTheme, inner: El) -> El {
    el().key(key)
        .w(width)
        .px(8.0)
        .py(4.0)
        .radius(ui::RADIUS_CONTROL)
        .fill(t.surface)
        .border(1.0, t.border)
        .focus_within_ring(2.0, 2.0, t.primary)
        .border_layout()
        .child(inner)
}

/// A text input setting. `sync_clean_inputs` reconciles clean fields after
/// asynchronous settings reloads; once dirty, a field keeps its in-progress
/// text and caret without server refreshes overwriting it.
#[allow(clippy::too_many_arguments)]
fn settings_text_mut<'a>(st: &'a mut State, key: &str) -> &'a mut TextEdit {
    match key {
        "startOfDay" => &mut st.in_start_of_day,
        "timelineGroupGranularity" => &mut st.in_granularity,
        "minTotal" => &mut st.in_min_total,
        "minShare" => &mut st.in_min_share,
        "textSize" => &mut st.in_text_size,
        "contentWidth" => &mut st.in_content_width,
        "always_active_pattern" => &mut st.in_active_pattern,
        "requestTimeout" => &mut st.in_request_timeout,
        _ => &mut st.in_privacy,
    }
}

fn numeric_setting_key(key: &str) -> bool {
    matches!(
        key,
        "timelineGroupGranularity" | "minTotal" | "minShare" | "requestTimeout"
    )
}

fn shape_numeric_setting(s: &mut AppState, key: &str) {
    let st = &mut s.pages.settings;
    let shaped = {
        let edit = settings_text_mut(st, key);
        crate::number_input::shape_number_text(&edit.text)
    };
    settings_text_mut(st, key).amend_text(shaped);
}

fn text_setting(
    dom_key: &'static str,
    width: f32,
    edit: &TextEdit,
    server_value: String,
    _s: &AppState,
    t: AwTheme,
) -> El {
    input_frame(
        format!("in-{dom_key}"),
        width,
        t,
        text_input(edit, type_::label())
            .color(t.text)
            .key(format!("field-{dom_key}"))
            .label(dom_key)
            .single_line()
            .on_edit(rune::edit_access(move |s: &mut AppState| {
                commit_text(s, dom_key);
                settings_text_mut(&mut s.pages.settings, dom_key)
            }))
            .on_input_change(move |s: &mut AppState, _| {
                if numeric_setting_key(dom_key) {
                    shape_numeric_setting(s, dom_key);
                }
            }),
    )
    .on_mount({
        let server_value = server_value.clone();
        move |s: &mut AppState, _tx: &mut Tx| {
            mirror_text_input(s, dom_key, &server_value);
        }
    })
}

/// Copy the server value into a clean text input.
fn mirror_text_input(s: &mut AppState, dom_key: &'static str, server_value: &str) {
    let st = &mut s.pages.settings;
    if st.dirty_inputs.contains(dom_key) {
        return;
    }
    let target: &mut TextEdit = match dom_key {
        "startOfDay" => &mut st.in_start_of_day,
        "timelineGroupGranularity" => &mut st.in_granularity,
        "minTotal" => &mut st.in_min_total,
        "minShare" => &mut st.in_min_share,
        "textSize" => &mut st.in_text_size,
        "contentWidth" => &mut st.in_content_width,
        "always_active_pattern" => &mut st.in_active_pattern,
        "requestTimeout" => &mut st.in_request_timeout,
        _ => return,
    };
    target.replace_text(server_value);
}

// ---------------------------------------------------------------------------
// Group sections
// ---------------------------------------------------------------------------

fn nested_input_row(label: &'static str, description: &'static str, control: El, t: AwTheme) -> El {
    // Bootstrap's `label-cols-md=4` form-group layout: the label occupies
    // the first third and both the control and its description occupy the
    // remaining two thirds.
    col()
        .w_full()
        .gap(2.0)
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    col()
                        .w(282.656)
                        .shrink()
                        .child(text(label).font(type_::label()).color(t.text_muted).wrap()),
                )
                .child(control),
        )
        .child(
            row().w_full().child(spacer().w(282.656).h(0.0)).child(
                text(description)
                    .font(type_::label())
                    .color(t.text_muted)
                    .wrap()
                    .w(555.343),
            ),
        )
}

// ---------------------------------------------------------------------------
// Synchronization
// ---------------------------------------------------------------------------

fn server_url_target(server_url: &str) -> (String, Option<u16>) {
    let fallback = format!("http://{server_url}");
    for candidate in [server_url, fallback.as_str()] {
        if let Ok(url) = url::Url::parse(candidate) {
            if url.host_str().is_some() {
                return (
                    url.host_str().unwrap_or(CLIENT_LOOPBACK).to_string(),
                    url.port_or_known_default(),
                );
            }
        }
    }
    (CLIENT_LOOPBACK.into(), None)
}

const CLIENT_LOOPBACK: &str = "127.0.0.1";

fn sync_options_for_server_url(
    server_url: &str,
    own_device_id: Option<String>,
) -> SyncIntegrationOptions {
    let (host, port) = server_url_target(server_url);
    SyncIntegrationOptions {
        profile: crate::app_profile::current_profile(),
        host,
        port,
        own_device_id,
        ..Default::default()
    }
}

fn sync_controller(s: &AppState) -> SyncIntegration {
    s.pages
        .settings
        .sync
        .get_or_init(|| {
            let own_device_id = s.core_ready().map(|core| core.device_id.clone());
            SyncIntegration::discover(sync_options_for_server_url(&s.server_url, own_device_id))
        })
        .clone()
}

fn sync_dir_source_label(source: SyncDirSource) -> &'static str {
    match source {
        SyncDirSource::Override => "configured path",
        SyncDirSource::Environment => "AW_SYNC_DIR",
        SyncDirSource::Default => "default",
    }
}

fn format_sync_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.1} GiB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

fn sync_fact(label: &'static str, value: String, t: AwTheme) -> El {
    row()
        .w_full()
        .items_start()
        .child(
            col()
                .w(150.0)
                .shrink()
                .child(text(label).font(type_::small()).color(t.text_muted).wrap()),
        )
        .child(
            text(value)
                .font(type_::small())
                .color(t.text)
                .w(500.0)
                .wrap(),
        )
}

fn sync_button_chrome(key: &'static str, fill: Color, border: Option<Color>, child: El) -> El {
    let button = el()
        .key(key)
        .role("button")
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        // Completion is published off-thread through live fills/text without a
        // view rebuild, so the cursor cannot truthfully track a momentary
        // disabled appearance. Keep the action affordance stable; handlers
        // still reject disabled or overlapping runs using fresh state.
        .cursor(Cursor::Pointer)
        .h(30.0)
        .px(10.0)
        .center()
        .radius(4.0)
        .fill(fill)
        .child(child);
    if let Some(border) = border {
        button.border(1.0, border)
    } else {
        button
    }
}

fn sync_peer_line(peer: &crate::sync_integration::SyncPeer) -> String {
    let layout = match peer.layout {
        SyncPeerLayout::ThreeLevel => "3-level",
        SyncPeerLayout::TwoLevel => "2-level",
    };
    let host = if peer.hostname.is_empty() {
        "unknown host".to_string()
    } else {
        peer.hostname.clone()
    };
    let mut line = format!(
        "{} / {} — {}, {} ({layout})",
        host,
        peer.device_id,
        format_sync_size(peer.size),
        if peer.selected { "selected" } else { "skipped" }
    );
    if let Some(reason) = &peer.skip_reason {
        line.push_str(&format!(" — {reason}"));
    }
    line
}

fn sync_settings_section(s: &AppState, t: AwTheme) -> El {
    let locale = crate::effective_locale(s);
    let integration = sync_controller(s);
    let configuration = integration.configuration();
    let state = integration.state();
    let live = integration.live();
    let status_fill = live.status_fill.get();
    let status_text = live.status.get().to_string();
    let detail_text = live.detail.get().to_string();
    let action_text = live.primary_action.get().to_string();

    let mut root = col()
        .w_full()
        .gap(10.0)
        .child(
            row()
                .w_full()
                .items_start()
                .justify_between()
                .child(
                    col()
                        .w(560.0)
                        .gap(3.0)
                        .child(
                            text(crate::i18n::tr(&locale, "nav.syncSettings"))
                                .font(crate::theme::awtype::h5())
                                .color(t.text),
                        )
                        .child(
                            text("Upstream aw-sync exchanges events through a shared folder. Use Syncthing, Dropbox, Drive, rsync or another file sync tool for transport; ActivityWatch does not transport the folder itself.")
                                .font(type_::small())
                                .color(t.text_muted)
                                .wrap(),
                        ),
                )
                .child(
                    el()
                        .px(9.0)
                        .py(3.0)
                        .radius(10.0)
                        .fill(status_fill)
                        .live_fill(&live.status_fill)
                        .child(
                            text(status_text)
                                .font(type_::small())
                                .color(crate::theme::ink_on(status_fill))
                                .live_text_reflow(&live.status),
                        ),
                ),
        )
        .child(
            text(detail_text)
                .font(type_::small())
                .color(if state.status == SyncStatus::Error {
                    t.danger
                } else {
                    t.text_muted
                })
                .w_full()
                .wrap()
                .live_text_reflow(&live.detail),
        );

    let sync_fill = live.primary_fill.get();
    let check_fill = live.check_fill.get();
    let cancel_fill = live.cancel_fill.get();

    let buttons = row()
        .gap(8.0)
        .flex_wrap()
        .child(
            sync_button_chrome(
                "sync-now",
                sync_fill,
                None,
                text(action_text)
                    .font(type_::label())
                    .color(crate::theme::ink_on(sync_fill))
                    .live_text_reflow(&live.primary_action),
            )
            .live_fill(&live.primary_fill)
            .label("Run one upstream aw-sync pass now")
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                let integration = sync_controller(s);
                let current = integration.state();
                if current.status == SyncStatus::Running || current.status == SyncStatus::Disabled {
                    return;
                }
                let _ = integration.sync_now();
                tx.instant();
            }),
        )
        .child(
            sync_button_chrome(
                "sync-status-check",
                check_fill,
                Some(t.border),
                text("Check status").font(type_::label()).color(t.text),
            )
            .live_fill(&live.check_fill)
            .label("Run the read-only upstream aw-sync status doctor")
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                let integration = sync_controller(s);
                if integration.state().status != SyncStatus::Running {
                    let _ = integration.check_status();
                    tx.instant();
                }
            }),
        )
        .child(
            sync_button_chrome(
                "sync-cancel",
                cancel_fill,
                None,
                text(crate::i18n::tr(&locale, "common.cancel"))
                    .font(type_::label())
                    .color(crate::theme::ink_on(cancel_fill)),
            )
            .live_fill(&live.cancel_fill)
            .label("Cancel the running sync or status check")
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                let integration = sync_controller(s);
                if integration.cancel() {
                    tx.instant();
                }
            }),
        )
        .child(
            sync_button_chrome(
                "sync-rescan",
                t.surface,
                Some(t.border),
                text("Rescan").font(type_::label()).color(t.text),
            )
            .label("Re-read sync configuration and peer databases")
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                let integration = sync_controller(s);
                integration.reload();
                tx.instant();
            }),
        );
    root = root.child(buttons);

    root = root
        .child(crate::shell::divider(t))
        .child(sync_fact(
            "Shared folder",
            format!(
                "{} ({}, {})",
                configuration.sync_dir.display(),
                sync_dir_source_label(configuration.sync_dir_source),
                if configuration.sync_dir_exists {
                    "present"
                } else {
                    "not present yet"
                }
            ),
            t,
        ))
        .child(sync_fact(
            "Server",
            format!(
                "{}:{} — profile {}, authentication {}",
                configuration.server_host,
                configuration.server_port,
                configuration.profile,
                if configuration.server_api_key_configured {
                    "configured"
                } else {
                    "not configured"
                }
            ),
            t,
        ))
        .child(sync_fact(
            "aw-sync executable",
            configuration
                .executable
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| "not found beside the app or on PATH".into()),
            t,
        ))
        .child(sync_fact(
            "Daemon config",
            format!(
                "{} — pull={}; one-shot Sync now always pulls and pushes",
                configuration.sync_config_path.display(),
                configuration.daemon_pull
            ),
            t,
        ))
        .child(sync_fact(
            "Last report",
            configuration
                .last_report_path
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| "unavailable".into()),
            t,
        ));

    let selected = configuration.selected_peer_count();
    let total = configuration.peers.len();
    root = root.child(sync_fact(
        "Peer databases",
        if total == 0 {
            "none visible yet".into()
        } else {
            format!("{selected} selected of {total} visible")
        },
        t,
    ));
    if configuration.peers.is_empty() {
        root = root.child(
            text("No peer databases are visible. This is normal before another device has written to the shared folder.")
                .font(type_::small())
                .color(t.text_muted)
                .w_full()
                .wrap(),
        );
    } else {
        let mut peers = col().w_full().gap(2.0);
        for peer in configuration.peers.iter().take(6) {
            peers = peers.child(
                text(sync_peer_line(peer))
                    .font(type_::mono_caption())
                    .color(if peer.selected {
                        t.text_muted
                    } else {
                        t.warning
                    })
                    .w_full()
                    .wrap(),
            );
        }
        if total > 6 {
            peers = peers.child(
                text(format!("…and {} more", total - 6))
                    .font(type_::small())
                    .color(t.text_muted),
            );
        }
        root = root.child(peers);
    }

    root.child(
        text("Sync mirrors events, not settings, categories, privacy filters or deletions. Each device writes only its own database in the shared folder; other devices import it read-only. Keep the folder private because activity data can be sensitive.")
            .font(type_::small())
            .color(t.text_muted)
            .w_full()
            .wrap(),
    )
}

fn general_group(s: &AppState, t: AwTheme) -> El {
    let st = &s.pages.settings;
    let hostnames = s
        .core_ready()
        .map(|core| core.hostnames())
        .unwrap_or_default();

    // Upstream initializes the interface locale from the browser/platform
    // language when no valid explicit setting exists. Native rendering is
    // incrementally localized, but the setting/catalog contract is complete.
    let locale = crate::effective_locale(s);
    let language_options = crate::i18n::SUPPORTED_LOCALES
        .iter()
        .map(|(id, name)| (json!(id), (*name).to_string()))
        .collect();
    let language = select_control(
        "locale",
        crate::i18n::language_name(&locale).to_string(),
        json!(locale),
        language_options,
        s,
        t,
    );

    let start_of_day_input = text_setting(
        "startOfDay",
        117.688,
        &st.in_start_of_day,
        effective_str(s, "startOfDay", "04:00"),
        s,
        t,
    );
    let start_of_day = el().w(117.688).h(31.0).child(start_of_day_input).child(
        rune::icon(&AW_CLOCK, 10.0)
            .color(t.text_muted)
            .absolute(98.688, 9.0),
    );

    let week = effective_str(s, "startOfWeek", "Monday");
    let start_of_week = select_control(
        "startOfWeek",
        weekday_label(&locale, &week),
        json!(week),
        vec![
            (json!("Saturday"), weekday_label(&locale, "Saturday")),
            (json!("Sunday"), weekday_label(&locale, "Sunday")),
            (json!("Monday"), weekday_label(&locale, "Monday")),
        ],
        s,
        t,
    );

    let duration = effective_f64(s, "durationDefault", 4.0 * 3600.0) as i64;
    let duration_label = |seconds: i64| {
        if seconds % 3600 == 0 {
            format!("{}h", seconds / 3600)
        } else {
            format!("{}min", seconds / 60)
        }
    };
    let duration_options: Vec<(Value, String)> =
        [900i64, 1800, 3600, 7200, 14400, 21600, 43200, 86400]
            .into_iter()
            .map(|seconds| (json!(seconds), duration_label(seconds)))
            .collect();
    let duration_select = select_control(
        "durationDefault",
        duration_label(duration),
        json!(duration),
        duration_options,
        s,
        t,
    );

    let granularity = text_setting(
        "timelineGroupGranularity",
        128.0,
        &st.in_granularity,
        format!(
            "{}",
            effective_f64(s, "timelineGroupGranularity", 0.0) as i64
        ),
        s,
        t,
    );

    let landing = effective_str(s, "landingpage", "/home");
    let home_label = crate::i18n::tr(&locale, "settings.landingPage.home").to_string();
    let timeline_label = crate::i18n::tr(&locale, "settings.landingPage.timeline").to_string();
    let activity_template = crate::i18n::tr(&locale, "settings.landingPage.activity");
    let mut landing_options: Vec<(Value, String)> = vec![(json!("/home"), home_label.clone())];
    for host in &hostnames {
        landing_options.push((
            json!(format!("/activity/{host}/view/")),
            crate::i18n::interpolate(activity_template, &[("hostname", host)]),
        ));
    }
    if hostnames.len() > 1 {
        landing_options.push((
            json!("/activity/@all/view/"),
            crate::i18n::interpolate(activity_template, &[("hostname", "@all")]),
        ));
    }
    landing_options.push((json!("/timeline"), timeline_label.clone()));
    let landing_label = if landing == "/home" {
        home_label
    } else if landing == "/timeline" {
        timeline_label
    } else if let Some(host) = landing
        .strip_prefix("/activity/")
        .and_then(|rest| rest.strip_suffix("/view/"))
    {
        crate::i18n::interpolate(activity_template, &[("hostname", host)])
    } else {
        landing.clone()
    };
    let landing_select = select_control(
        "landingpage",
        landing_label,
        json!(landing),
        landing_options,
        s,
        t,
    );

    let hint_enabled = nested(s, "uncategorizedNotificationData", "isEnabled")
        .as_bool()
        .unwrap_or(true);
    let hint_toggle = toggle_switch(
        "uncat-hint",
        hint_enabled,
        t,
        |s: &mut AppState, _tx: &mut Tx| {
            let current = nested(s, "uncategorizedNotificationData", "isEnabled")
                .as_bool()
                .unwrap_or(true);
            write_nested(
                s,
                "uncategorizedNotificationData",
                "isEnabled",
                json!(!current),
            );
        },
    );

    let mut section = col().w_full().gap(20.0).child(row_layout_h5mt(
        crate::i18n::tr(&locale, "settings.language.title"),
        crate::i18n::tr(&locale, "settings.language.help"),
        language,
        t,
    ));
    if locale != "en" {
        section = section.child(
            row()
                .gap(4.0)
                .child(
                    text(crate::i18n::tr(
                        &locale,
                        "settings.language.machineTranslatedNote",
                    ))
                    .font(type_::small())
                    .color(t.text_muted),
                )
                .child(
                    text(crate::i18n::tr(
                        &locale,
                        "settings.language.contributeTranslation",
                    ))
                    .font(type_::small())
                    .color(t.primary)
                    .role("link")
                    .focusable(true)
                    .focus_on_press()
                    .press_on_return()
                    .cursor(rune::Cursor::Pointer)
                    .on_press(|_s: &mut AppState, tx: &mut rune::Tx| {
                        let _ = tx.open_url("https://github.com/ActivityWatch/aw-webui/issues");
                    }),
                ),
        );
    }
    section = section
        .child(row_layout_h5mt(
            crate::i18n::tr(&locale, "settings.daystart.startOfDay"),
            crate::i18n::tr(&locale, "settings.daystart.startOfDayHelp"),
            start_of_day,
            t,
        ))
        .child(
            row_layout_h5mt(
                crate::i18n::tr(&locale, "settings.daystart.startOfWeek"),
                crate::i18n::tr(&locale, "settings.daystart.startOfWeekHelp"),
                start_of_week,
                t,
            )
            .mt(-4.0),
        )
        .child(row_layout(
            crate::i18n::tr(&locale, "settings.timelineDuration.title"),
            crate::i18n::tr(&locale, "settings.timelineDuration.help"),
            duration_select,
            t,
        ))
        .child(
            row_layout(
                crate::i18n::tr(&locale, "settings.timelineDuration.groupGranularity"),
                crate::i18n::tr(&locale, "settings.timelineDuration.groupGranularityHelp"),
                granularity,
                t,
            )
            .mt(-4.0),
        )
        .child(
            row_layout_h5mt(
                crate::i18n::tr(&locale, "settings.landingPage.title"),
                crate::i18n::tr(&locale, "settings.landingPage.help"),
                landing_select,
                t,
            )
            .mt(3.0),
        )
        .child(row_layout(
            crate::i18n::tr(&locale, "settings.uncategorizedHint.title"),
            crate::i18n::tr(&locale, "settings.uncategorizedHint.help"),
            hint_toggle,
            t,
        ));

    if hint_enabled {
        let min_total = text_setting(
            "minTotal",
            555.343,
            &st.in_min_total,
            format!(
                "{}",
                (nested(s, "uncategorizedNotificationData", "minTotalSeconds")
                    .as_f64()
                    .unwrap_or(3600.0)
                    / 60.0)
                    .round() as i64
            ),
            s,
            t,
        );
        let min_share = text_setting(
            "minShare",
            500.343,
            &st.in_min_share,
            format!(
                "{}",
                (nested(s, "uncategorizedNotificationData", "minRatio")
                    .as_f64()
                    .unwrap_or(0.3)
                    * 100.0)
                    .round() as i64
            ),
            s,
            t,
        );
        let min_share_group = row().center_y().child(min_share).child(
            el().w(55.0)
                .h(32.0)
                .center()
                .fill(t.surface_muted)
                .border(1.0, t.border)
                .child(text("%").font(type_::small()).color(t.text_muted)),
        );
        section = section
            .child(nested_input_row(
                crate::i18n::tr(&locale, "settings.uncategorizedHint.minimumTotalTime"),
                crate::i18n::tr(&locale, "settings.uncategorizedHint.minimumTotalTimeHelp"),
                min_total,
                t,
            ))
            .child(
                nested_input_row(
                    crate::i18n::tr(&locale, "settings.uncategorizedHint.minimumShare"),
                    crate::i18n::tr(&locale, "settings.uncategorizedHint.minimumShareHelp"),
                    min_share_group,
                    t,
                )
                .mt(-20.0),
            );
    }

    // The pre-server-storage honor-system flag remains visible in the switch
    // until the user makes an explicit server-backed choice, as upstream does.
    let legacy_supporter = rune::prefs::Prefs::open("net.activitywatch.rune")
        .get::<bool>("aw-supporter")
        .unwrap_or(false);
    let supporter = effective_bool(s, "supporter", false) || legacy_supporter;
    section = section.child(
        row_layout(
            crate::i18n::tr(&locale, "settings.supporter.title"),
            crate::i18n::tr(&locale, "settings.supporter.help"),
            toggle_switch(
                "supporter",
                supporter,
                t,
                |s: &mut AppState, _tx: &mut Tx| {
                    let current = effective_bool(s, "supporter", false)
                        || rune::prefs::Prefs::open("net.activitywatch.rune")
                            .get::<bool>("aw-supporter")
                            .unwrap_or(false);
                    let next = !current;
                    let value = json!(next);
                    match crate::api::client_for(&s.server_url).and_then(|client| {
                        client
                            .set_setting("supporter", &value)
                            .map_err(|err| err.to_string())
                    }) {
                        Ok(()) => {
                            s.pages.settings.overrides.insert("supporter".into(), value);
                            // Retire the legacy affirmative flag only after the explicit
                            // server choice is durable; false is equivalent to removal for
                            // the legacy getter.
                            {
                                let _ = rune::prefs::Prefs::open("net.activitywatch.rune")
                                    .set("aw-supporter", &false);
                            }
                            s.pages.settings.supporter_status.clear();
                        }
                        Err(err) => {
                            s.pages.settings.overrides.remove("supporter");
                            let locale = crate::effective_locale(s);
                            s.pages.settings.supporter_status = crate::i18n::interpolate(
                                crate::i18n::tr(&locale, "settings.notifications.saveFailed"),
                                &[("error", err.as_str())],
                            );
                        }
                    }
                },
            ),
            t,
        )
        .mt(2.0),
    );
    if !s.pages.settings.supporter_status.is_empty() {
        section = section.child(
            text(s.pages.settings.supporter_status.clone())
                .font(type_::label())
                .color(t.danger)
                .w_full()
                .wrap(),
        );
    }

    let release_enabled = nested(s, "newReleaseCheckData", "isEnabled")
        .as_bool()
        .unwrap_or(true);
    section = section.child(
        row_layout(
            crate::i18n::tr(&locale, "settings.releaseNotification.title"),
            crate::i18n::tr(&locale, "settings.releaseNotification.help"),
            toggle_switch(
                "release-check",
                release_enabled,
                t,
                |s: &mut AppState, _tx: &mut Tx| {
                    let current = nested(s, "newReleaseCheckData", "isEnabled")
                        .as_bool()
                        .unwrap_or(true);
                    write_nested(s, "newReleaseCheckData", "isEnabled", json!(!current));
                },
            ),
            t,
        )
        .mt(3.0),
    );
    section
        .child(crate::shell::divider(t).mt(4.0))
        .child(sync_settings_section(s, t))
}

fn valid_text_size(value: i64) -> bool {
    (80..=150).contains(&value)
}

fn valid_content_width(value: i64) -> bool {
    value == 0 || (600..=2400).contains(&value)
}

fn write_setting_sync(s: &AppState, key: &str, value: &Value) -> Result<(), String> {
    crate::api::client_for(&s.server_url).and_then(|client| {
        client
            .set_setting(key, value)
            .map_err(|err| err.to_string())
    })
}

fn save_layout_draft(s: &mut AppState) {
    let text_size = s
        .pages
        .settings
        .in_text_size
        .text
        .trim()
        .parse::<i64>()
        .unwrap_or(-1);
    let content_width = s
        .pages
        .settings
        .in_content_width
        .text
        .trim()
        .parse::<i64>()
        .unwrap_or(-1);
    let automatic = s.pages.settings.layout_automatic_width;
    if !valid_text_size(text_size) || (!automatic && !valid_content_width(content_width)) {
        s.pages.settings.layout_status = layout_invalid_status(s);
        s.pages.settings.layout_saved = false;
        return;
    }
    match persist_layout(s, text_size, automatic, content_width) {
        Ok(()) => {
            let st = &mut s.pages.settings;
            st.dirty_inputs.remove("textSize");
            st.dirty_inputs.remove("contentWidth");
            st.layout_status.clear();
            st.layout_saved = true;
        }
        Err(err) => {
            s.pages.settings.layout_status = if err == "invalid" {
                layout_invalid_status(s)
            } else {
                crate::i18n::tr(&crate::effective_locale(s), "settings.layout.saveFailed")
                    .to_string()
            };
            s.pages.settings.layout_saved = false;
        }
    }
}

/// Persist the two appearance layout preferences as an explicit draft save.
/// On a transport failure the optimistic values are rolled back locally, like
/// upstream `settingsStore.update()`. A partial server-side write is not hidden:
/// the error tells the user to retry, matching upstream's retry-key behavior in
/// spirit while keeping the local draft untouched for correction.
fn persist_layout(
    s: &mut AppState,
    text_size: i64,
    automatic_width: bool,
    content_width: i64,
) -> Result<(), String> {
    let width_value = if automatic_width { 0 } else { content_width };
    if !valid_text_size(text_size)
        || !valid_content_width(width_value)
        || (!automatic_width && width_value == 0)
    {
        return Err("invalid".into());
    }
    let writes = [
        ("textSize", json!(text_size)),
        ("contentWidth", json!(width_value)),
    ];
    let previous = writes
        .iter()
        .map(|(key, _)| ((*key).to_string(), effective(s, key)))
        .collect::<Vec<_>>();
    for (key, value) in &writes {
        if let Err(err) = write_setting_sync(s, key, value) {
            for (old_key, old_value) in previous {
                if old_value.is_null() {
                    s.pages.settings.overrides.remove(&old_key);
                } else {
                    s.pages.settings.overrides.insert(old_key, old_value);
                }
            }
            return Err(format!("Failed to save settings: {err}"));
        }
        s.pages
            .settings
            .overrides
            .insert((*key).to_string(), value.clone());
    }
    Ok(())
}

fn appearance_group(s: &AppState, t: AwTheme) -> El {
    let st = &s.pages.settings;
    let locale = crate::effective_locale(s);

    // Theme: a three-way button group like upstream's b-button-group.
    let theme_value = effective_str(s, "theme", "auto");
    let mut theme_row = row().gap(0.0);
    for (value, label) in [
        ("auto", crate::i18n::tr(&locale, "settings.theme.auto")),
        ("light", crate::i18n::tr(&locale, "settings.theme.light")),
        ("dark", crate::i18n::tr(&locale, "settings.theme.dark")),
    ] {
        let selected = theme_value == value;
        theme_row = theme_row.child(
            el().key(format!("theme-{value}"))
                .role("button")
                .focusable(true)
                .focus_on_press()
                .press_on_return()
                .cursor(Cursor::Pointer)
                .h(28.0)
                .px(10.0)
                .center()
                .fill(if selected { t.surface_muted } else { t.surface })
                .hover_fill(t.surface_muted)
                .border(1.0, t.border)
                .child(text(label).font(type_::label()).color(if selected {
                    t.primary
                } else {
                    t.text
                }))
                .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                    write_setting(s, "theme", json!(value));
                }),
        );
    }

    // Layout preferences are drafts in upstream, with explicit Save and Reset
    // actions. They deliberately do not write on every keystroke.
    let text_size = input_frame(
        "in-layout-text-size".into(),
        90.0,
        t,
        text_input(&st.in_text_size, type_::body())
            .color(t.text)
            .key("field-layout-text-size")
            .label(crate::i18n::tr(&locale, "settings.layout.textSize"))
            .single_line()
            .on_edit(rune::edit_access(|s: &mut AppState| {
                let st = &mut s.pages.settings;
                st.dirty_inputs.insert("textSize".into());
                st.layout_saved = false;
                st.layout_status.clear();
                &mut st.in_text_size
            }))
            .on_input_change(|s: &mut AppState, _| {
                shape_numeric_setting(s, "textSize");
            })
            .on_submit(|s: &mut AppState, _tx: &mut Tx| save_layout_draft(s)),
    );
    let width_editor = if st.layout_automatic_width {
        input_frame(
            "in-layout-width-disabled".into(),
            90.0,
            t,
            el().w_full()
                .h_full()
                .px(8.0)
                .center_y()
                .fill(t.surface_muted)
                .child(
                    text(if st.in_content_width.text.is_empty() {
                        "1200".to_string()
                    } else {
                        st.in_content_width.text.clone()
                    })
                    .font(type_::body())
                    .color(t.text_muted),
                ),
        )
    } else {
        input_frame(
            "in-layout-content-width".into(),
            90.0,
            t,
            text_input(&st.in_content_width, type_::body())
                .color(t.text)
                .key("field-layout-content-width")
                .label(crate::i18n::tr(&locale, "settings.layout.contentWidth"))
                .single_line()
                .on_edit(rune::edit_access(|s: &mut AppState| {
                    let st = &mut s.pages.settings;
                    st.dirty_inputs.insert("contentWidth".into());
                    st.layout_saved = false;
                    st.layout_status.clear();
                    &mut st.in_content_width
                }))
                .on_input_change(|s: &mut AppState, _| {
                    shape_numeric_setting(s, "contentWidth");
                })
                .on_submit(|s: &mut AppState, _tx: &mut Tx| save_layout_draft(s)),
        )
    };
    let automatic = st.layout_automatic_width;
    let width_control = col()
        .gap(4.0)
        .child(
            row()
                .gap(6.0)
                .center_y()
                .child(toggle_switch(
                    "layout-automatic-width",
                    automatic,
                    t,
                    |s: &mut AppState, _tx: &mut Tx| {
                        let st = &mut s.pages.settings;
                        st.layout_automatic_width = !st.layout_automatic_width;
                        if st.in_content_width.text.trim().is_empty()
                            || st.in_content_width.text.trim() == "0"
                        {
                            st.in_content_width.replace_text("1200");
                        }
                        st.layout_saved = false;
                        st.layout_status.clear();
                    },
                ))
                .child(
                    text(crate::i18n::tr(&locale, "settings.layout.automaticWidth"))
                        .font(type_::label())
                        .color(t.text),
                ),
        )
        .child(width_editor);
    let layout_buttons = row()
        .gap(8.0)
        .child(
            el().key("layout-save")
                .role("button")
                .label(crate::i18n::tr(&locale, "settings.layout.save"))
                .focusable(true)
                .focus_on_press()
                .press_on_return()
                .cursor(Cursor::Pointer)
                .h(30.0)
                .px(10.0)
                .center()
                .radius(4.0)
                .fill(t.primary)
                .child(
                    text(crate::i18n::tr(&locale, "settings.layout.save"))
                        .font(type_::label())
                        .color(t.on_selection),
                )
                .on_press(|s: &mut AppState, _tx: &mut Tx| save_layout_draft(s)),
        )
        .child(
            el().key("layout-reset")
                .role("button")
                .label(crate::i18n::tr(&locale, "settings.layout.reset"))
                .focusable(true)
                .focus_on_press()
                .press_on_return()
                .cursor(Cursor::Pointer)
                .h(30.0)
                .px(10.0)
                .center()
                .radius(4.0)
                .border(1.0, t.border)
                .child(
                    text(crate::i18n::tr(&locale, "settings.layout.reset"))
                        .font(type_::label())
                        .color(t.text),
                )
                .on_press(|s: &mut AppState, _tx: &mut Tx| {
                    s.pages.settings.in_text_size.replace_text("100");
                    s.pages.settings.in_content_width.replace_text("1200");
                    s.pages.settings.layout_automatic_width = true;
                    match persist_layout(s, 100, true, 1200) {
                        Ok(()) => {
                            let st = &mut s.pages.settings;
                            st.dirty_inputs.remove("textSize");
                            st.dirty_inputs.remove("contentWidth");
                            st.layout_status.clear();
                            st.layout_saved = true;
                        }
                        Err(err) => {
                            s.pages.settings.layout_status = if err == "invalid" {
                                layout_invalid_status(s)
                            } else {
                                crate::i18n::tr(
                                    &crate::effective_locale(s),
                                    "settings.layout.saveFailed",
                                )
                                .to_string()
                            };
                            s.pages.settings.layout_saved = false;
                        }
                    }
                }),
        );

    let fallback = effective_bool(s, "useColorFallback", false);

    let mut section = col()
        .w_full()
        .gap(18.0)
        .child(row_layout(
            crate::i18n::tr(&locale, "settings.theme.title"),
            crate::i18n::tr(&locale, "settings.theme.help"),
            theme_row,
            t,
        ))
        .child(row_layout(
            crate::i18n::tr(&locale, "settings.layout.textSize"),
            crate::i18n::tr(&locale, "settings.layout.textHelp"),
            text_size,
            t,
        ))
        .child(row_layout(
            crate::i18n::tr(&locale, "settings.layout.contentWidth"),
            crate::i18n::tr(&locale, "settings.layout.widthHelp"),
            width_control,
            t,
        ))
        .child(row_layout(
            crate::i18n::tr(&locale, "settings.layout.title"),
            crate::i18n::tr(&locale, "settings.layout.help"),
            layout_buttons,
            t,
        ))
        .child(row_layout(
            crate::i18n::tr(&locale, "settings.color.title"),
            crate::i18n::tr(&locale, "settings.color.help"),
            toggle_switch(
                "color-fallback",
                fallback,
                t,
                |s: &mut AppState, _tx: &mut Tx| {
                    let current = effective_bool(s, "useColorFallback", false);
                    write_setting(s, "useColorFallback", json!(!current));
                },
            ),
            t,
        ));
    if !s.pages.settings.layout_status.is_empty() {
        section = section.child(
            text(s.pages.settings.layout_status.clone())
                .font(type_::label())
                .color(t.danger)
                .w_full()
                .wrap(),
        );
    } else if s.pages.settings.layout_saved {
        section = section.child(
            text(crate::i18n::tr(&locale, "settings.layout.saved"))
                .font(type_::label())
                .color(t.success),
        );
    }
    section
}

fn builder_section(s: &AppState, cx: &mut Cx<AppState>, t: AwTheme) -> El {
    let locale = crate::effective_locale(s);
    let st = &s.pages.settings;
    let toggle_label = if st.builder_open {
        crate::i18n::tr(&locale, "settings.categorization.hideBuilder")
    } else {
        crate::i18n::tr(&locale, "settings.categorization.openBuilder")
    };
    let scroll_ready = st.builder_scroll_pending && matches!(s.core, crate::model::Load::Ready(_));
    let mut section = col()
        .key("settings-builder-section")
        .w_full()
        .gap(8.0)
        .mt(8.0)
        .child(
            row()
                .w_full()
                .center_y()
                .flex_wrap()
                .gap(8.0)
                .child(
                    text(crate::i18n::tr(
                        &locale,
                        "settings.categorization.builderTitle",
                    ))
                    .font(type_::h5())
                    .color(t.text),
                )
                .child(
                    text(crate::i18n::tr(
                        &locale,
                        "settings.categorization.builderSubtitle",
                    ))
                    .font(type_::label())
                    .color(t.text_muted),
                )
                .child(spacer())
                .child(crate::pages::settings::categories::outline_button(
                    "settings-builder-full-page".into(),
                    crate::i18n::tr(&locale, "settings.categorization.openBuilderFullPage"),
                    t,
                    |s: &mut AppState, _tx: &mut Tx| {
                        s.set_route(Route::CategoryBuilder);
                    },
                ))
                .child(
                    crate::pages::settings::categories::outline_button(
                        "settings-builder-toggle".into(),
                        toggle_label,
                        t,
                        |s: &mut AppState, _tx: &mut Tx| {
                            let open = !s.pages.settings.builder_open;
                            s.pages.settings.builder_open = open;
                            if open {
                                s.pages.settings.builder_mounted = true;
                            }
                        },
                    )
                    .expanded(st.builder_open),
                ),
        )
        .on_layout_tx(|s: &mut AppState, _rect, tx: &mut Tx| {
            if s.pages.settings.builder_scroll_pending
                && matches!(s.core, crate::model::Load::Ready(_))
            {
                s.pages.settings.builder_scroll_pending = false;
                tx.scroll_into_view_in("main-scroll", "settings-builder-section");
            }
        });
    if scroll_ready {
        section = section.child(
            el().key("settings-builder-scroll-anchor")
                .absolute(0.0, 0.0)
                .size(0.0, 0.0)
                .on_layout_tx(|s: &mut AppState, _rect, tx: &mut Tx| {
                    if s.pages.settings.builder_scroll_pending {
                        s.pages.settings.builder_scroll_pending = false;
                        tx.scroll_into_view_in("main-scroll", "settings-builder-section");
                    }
                }),
        );
    }
    if st.builder_open && st.builder_mounted {
        section = section.child(
            el().mt(8.0)
                .child(crate::pages::category_builder::embedded_view(s, cx, t)),
        );
    }
    section
}

fn categorization_group(s: &AppState, cx: &mut Cx<AppState>, t: AwTheme) -> El {
    let st = &s.pages.settings;
    let locale = crate::effective_locale(s);
    let active_pattern = text_setting(
        "always_active_pattern",
        220.0,
        &st.in_active_pattern,
        effective_str(s, "always_active_pattern", ""),
        s,
        t,
    );
    let active_pattern_text = if st.dirty_inputs.contains("always_active_pattern") {
        st.in_active_pattern.text.clone()
    } else {
        effective_str(s, "always_active_pattern", "")
    };
    let active_pattern_enabled = !active_pattern_text.is_empty();
    let active_pattern_valid = regex::Regex::new(&active_pattern_text).is_ok();
    let (active_status, active_status_color) = if active_pattern_enabled && active_pattern_valid {
        (crate::i18n::tr(&locale, "common.enabled"), t.success)
    } else if active_pattern_enabled {
        (
            crate::i18n::tr(&locale, "settings.activePattern.invalid"),
            t.danger,
        )
    } else {
        (crate::i18n::tr(&locale, "common.disabled"), t.text_muted)
    };
    let mut active_control = col()
        .w(220.0)
        .items_end()
        .gap(2.0)
        .child(active_pattern)
        .child(
            text(active_status)
                .font(type_::small())
                .color(active_status_color),
        );
    if active_pattern_enabled
        && active_pattern_valid
        && crate::pages::settings::categories::regex_is_broad(&active_pattern_text)
    {
        active_control = active_control.child(
            text(crate::i18n::tr(&locale, "settings.activePattern.tooBroad"))
                .font(type_::small())
                .color(t.danger),
        );
    }

    col()
        .w_full()
        .gap(14.0)
        .child(crate::pages::settings::categories::category_intro(s, t))
        .child(crate::pages::settings::categories::category_set_panel(s, t))
        .child(category_editor(s, t))
        .child(builder_section(s, cx, t))
        .child(crate::shell::divider(t))
        .child(row_layout(
            crate::i18n::tr(&locale, "settings.activePattern.title"),
            format!(
                "{} {} {} Zoom Meeting|Google Meet|Microsoft Teams",
                crate::i18n::tr(&locale, "settings.activePattern.help1"),
                crate::i18n::tr(&locale, "settings.activePattern.help2"),
                crate::i18n::tr(&locale, "settings.activePattern.example")
            ),
            active_control,
            t,
        ))
}

fn notifications_group(s: &AppState, t: AwTheme) -> El {
    let locale = crate::effective_locale(s);
    // aw-notify config, mirrors AwNotifySettings.vue: rows of label/category/
    // thresholds/type plus add/remove, saved as the `aw-notify` setting.
    // Rows mirror the server config when the section first mounts.
    let empty: Vec<NotifyRow> = Vec::new();
    let rows = s.pages.settings.notify_rows.as_ref().unwrap_or(&empty);

    let mut list = col().w_full().gap(10.0);
    if rows.is_empty() {
        list = list.child(
            text(crate::i18n::tr(&locale, "settings.notifications.noAlerts"))
                .font(type_::body())
                .color(t.text_muted),
        );
    }
    for (index, alert) in rows.iter().enumerate() {
        let mut card = col()
            .w_full()
            .gap(6.0)
            .padding(10.0)
            .radius(5.0)
            .fill(t.surface_muted);
        card = card.child(
            row()
                .center_y()
                .gap(8.0)
                .child(
                    text(crate::i18n::tr(&locale, "settings.notifications.label"))
                        .font(type_::label())
                        .color(t.text_muted)
                        .w(70.0),
                )
                .child(input_frame(
                    format!("notify-label-{index}"),
                    200.0,
                    t,
                    text_input(&alert.label, type_::body())
                        .key(format!("notify-label-field-{index}"))
                        .label(crate::i18n::tr(&locale, "settings.notifications.label"))
                        .single_line()
                        .on_edit(rune::edit_access(move |s: &mut AppState| {
                            &mut s.pages.settings.notify_rows.as_mut().unwrap()[index].label
                        })),
                )),
        );
        card = card.child(
            row()
                .center_y()
                .gap(8.0)
                .child(
                    text(crate::i18n::tr(&locale, "settings.notifications.category"))
                        .font(type_::label())
                        .color(t.text_muted)
                        .w(70.0),
                )
                .child(input_frame(
                    format!("notify-cat-{index}"),
                    200.0,
                    t,
                    text_input(&alert.category, type_::body())
                        .key(format!("notify-cat-field-{index}"))
                        .label(crate::i18n::tr(&locale, "settings.notifications.category"))
                        .single_line()
                        .on_edit(rune::edit_access(move |s: &mut AppState| {
                            &mut s.pages.settings.notify_rows.as_mut().unwrap()[index].category
                        })),
                ))
                .child(
                    text(crate::i18n::tr(
                        &locale,
                        "settings.notifications.categoryHelp",
                    ))
                    .font(type_::mono_caption())
                    .color(t.text_muted),
                ),
        );
        card = card.child(
            row()
                .center_y()
                .gap(8.0)
                .child(
                    text(crate::i18n::tr(
                        &locale,
                        "settings.notifications.thresholds",
                    ))
                    .font(type_::label())
                    .color(t.text_muted)
                    .w(70.0),
                )
                .child(input_frame(
                    format!("notify-thr-{index}"),
                    200.0,
                    t,
                    text_input(&alert.thresholds, type_::body())
                        .key(format!("notify-thr-field-{index}"))
                        .label(crate::i18n::tr(
                            &locale,
                            "settings.notifications.thresholds",
                        ))
                        .single_line()
                        .on_edit(rune::edit_access(move |s: &mut AppState| {
                            &mut s.pages.settings.notify_rows.as_mut().unwrap()[index].thresholds
                        })),
                ))
                .child(
                    text(crate::i18n::tr(
                        &locale,
                        "settings.notifications.thresholdsHelp",
                    ))
                    .font(type_::mono_caption())
                    .color(t.text_muted),
                ),
        );
        card = card.child(
            row()
                .center_y()
                .gap(8.0)
                .child(
                    text(crate::i18n::tr(&locale, "settings.notifications.type"))
                        .font(type_::label())
                        .color(t.text_muted)
                        .w(70.0),
                )
                .child({
                    let positive = alert.positive;
                    toggle_switch(
                        format!("notify-type-{index}"),
                        positive,
                        t,
                        move |s: &mut AppState, _tx: &mut Tx| {
                            if let Some(rows) = &mut s.pages.settings.notify_rows {
                                rows[index].positive = !rows[index].positive;
                            }
                        },
                    )
                })
                .child(
                    text(if alert.positive {
                        crate::i18n::tr(&locale, "settings.notifications.goalReached")
                    } else {
                        crate::i18n::tr(&locale, "settings.notifications.goalWarning")
                    })
                    .font(type_::label())
                    .color(t.text_muted),
                )
                .child(spacer())
                .child(
                    el().key(format!("notify-remove-{index}"))
                        .cursor(Cursor::Pointer)
                        .h(24.0)
                        .px(8.0)
                        .center()
                        .radius(4.0)
                        .border(1.0, t.danger)
                        .child(
                            text(crate::i18n::tr(
                                &locale,
                                "settings.notifications.removeAlert",
                            ))
                            .font(type_::label())
                            .color(t.danger),
                        )
                        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                            if let Some(rows) = &mut s.pages.settings.notify_rows {
                                if index < rows.len() {
                                    rows.remove(index);
                                }
                            }
                        }),
                ),
        );
        list = list.child(card);
    }

    let status = s.pages.settings.notify_status.clone();
    let enabled = s.pages.settings.notify_enabled;
    let saving = s.pages.settings.notify_saving;
    let success = s.pages.settings.notify_success;
    let mut root = col()
        .w_full()
        .gap(10.0)
        .child(
            row()
                .center_y()
                .gap(8.0)
                .child(toggle_switch(
                    "notify-enabled",
                    enabled,
                    t,
                    |s: &mut AppState, _tx: &mut Tx| {
                        s.pages.settings.notify_enabled = !s.pages.settings.notify_enabled;
                    },
                ))
                .child(
                    text(crate::i18n::tr(&locale, "extraViews.notifications.enabled"))
                        .font(type_::body())
                        .color(t.text),
                )
                .child(
                    text(crate::i18n::tr(
                        &locale,
                        "extraViews.notifications.enabledHelp",
                    ))
                    .font(type_::label())
                    .color(t.text_muted),
                ),
        )
        .on_mount(|s: &mut AppState, _tx: &mut Tx| {
            if s.pages.settings.notify_rows.is_some() {
                return;
            }
            let config = effective(s, "aw-notify");
            if config.is_null() || config.as_str().is_some_and(str::is_empty) {
                s.pages.settings.notify_rows = Some(default_notify_rows());
                s.pages.settings.notify_enabled = false;
                s.pages.settings.notify_config = Some(json!({}));
                return;
            }
            if let Some((enabled, rows, config)) = parse_notify_config(&config) {
                s.pages.settings.notify_rows = Some(rows);
                s.pages.settings.notify_enabled = enabled;
                s.pages.settings.notify_config = Some(config);
            } else {
                let locale = crate::effective_locale(s);
                s.pages.settings.notify_rows = Some(Vec::new());
                s.pages.settings.notify_enabled = false;
                s.pages.settings.notify_config = None;
                s.pages.settings.notify_status = crate::i18n::interpolate(
                    crate::i18n::tr(&locale, "settings.notifications.loadFailed"),
                    &[(
                        "error",
                        "The saved aw-notify setting has an unsupported format.",
                    )],
                )
                .to_string();
            }
        });

    let save_button = el()
        .key("notify-save")
        .cursor(Cursor::Pointer)
        .h(28.0)
        .px(10.0)
        .center()
        .radius(4.0)
        .fill(if saving { t.text_muted } else { t.primary })
        .child(
            text(if saving {
                crate::i18n::tr(&locale, "settings.notifications.saving")
            } else {
                crate::i18n::tr(&locale, "common.save")
            })
            .font(type_::label())
            .color(t.on_selection),
        )
        .on_press(|s: &mut AppState, _tx: &mut Tx| {
            if s.pages.settings.notify_saving {
                return;
            }
            let Some(rows) = &s.pages.settings.notify_rows else {
                return;
            };
            let enabled = s.pages.settings.notify_enabled;
            match notify_payload(s.pages.settings.notify_config.as_ref(), enabled, rows) {
                Ok(payload) => {
                    s.pages.settings.notify_status.clear();
                    s.pages.settings.notify_success = false;
                    s.pages.settings.notify_saving = true;
                    write_setting(s, "aw-notify", payload);
                }
                Err(error) => {
                    s.pages.settings.notify_success = false;
                    s.pages.settings.notify_status = error.into();
                }
            }
        });

    if enabled {
        root = root.child(
            text(crate::i18n::tr(
                &locale,
                "settings.notifications.alertsHelp",
            ))
            .font(type_::label())
            .color(t.text_muted)
            .w_full()
            .wrap(),
        );
        root = root.child(list);
        root = root.child(
            row()
                .gap(8.0)
                .child(
                    el().key("notify-add")
                        .cursor(Cursor::Pointer)
                        .h(28.0)
                        .px(10.0)
                        .center()
                        .radius(4.0)
                        .border(1.0, t.border)
                        .child(
                            text(format!(
                                "+ {}",
                                crate::i18n::tr(&locale, "settings.notifications.addAlert")
                            ))
                            .font(type_::label())
                            .color(t.text),
                        )
                        .on_press(|s: &mut AppState, _tx: &mut Tx| {
                            if let Some(rows) = &mut s.pages.settings.notify_rows {
                                rows.push(notify_row("", "All", "60, 120", false));
                            }
                        }),
                )
                .child(save_button),
        );
    } else {
        root = root.child(row().child(save_button));
    }
    if success {
        root = root.child(
            text(crate::i18n::tr(&locale, "settings.notifications.saved"))
                .font(type_::label())
                .color(t.success),
        );
    }
    if !status.is_empty() {
        root = root.child(text(status).font(type_::label()).color(t.danger));
    }
    root
}

fn privacy_group(s: &AppState, t: AwTheme) -> El {
    let st = &s.pages.settings;
    let locale = crate::effective_locale(s);
    let server_text = {
        let value = effective(s, "privacy_filters");
        if value.as_array().map(|a| a.is_empty()).unwrap_or(true) {
            String::new()
        } else {
            serde_json::to_string_pretty(&value).unwrap_or_default()
        }
    };

    // Upstream derives unsaved state structurally from the editor text and its
    // last confirmed baseline. That means typing a change and then undoing it
    // removes the warning, unlike a one-way dirty flag.
    let dirty = st.in_privacy.text != st.privacy_saved;
    let validation = crate::privacy::validate_privacy_filters_input(&st.in_privacy.text);

    let editor = el()
        .w_full()
        .border(1.0, t.border)
        .radius(2.0)
        .padding(8.0)
        .focus_within_ring(2.0, 2.0, t.primary)
        .child(
            text_input(&st.in_privacy, type_::mono_caption())
                .color(t.text)
                .key("privacy-field")
                .label(crate::i18n::tr(&locale, "settings.privacyFilters.title"))
                .on_edit(rune::edit_access(|s: &mut AppState| {
                    let st = &mut s.pages.settings;
                    st.privacy_dirty = true;
                    &mut st.in_privacy
                })),
        )
        .on_mount(move |s: &mut AppState, _tx: &mut Tx| {
            let st = &mut s.pages.settings;
            if st.privacy_dirty {
                return;
            }
            let value = if server_text.is_empty() {
                "[]".to_string()
            } else {
                server_text.clone()
            };
            st.in_privacy.replace_text(&value);
            st.privacy_saved = value;
        });
    let mut section = col().w_full().gap(10.0).child(
        text(format!(
            "{} {} privacy_filters {} {}",
            crate::i18n::tr(&locale, "settings.privacyFilters.help"),
            crate::i18n::tr(&locale, "settings.privacyFilters.settingHelp"),
            crate::i18n::tr(&locale, "settings.privacyFilters.serverHelp"),
            crate::i18n::tr(&locale, "settings.privacyFilters.disabledHelp")
        ))
        .font(type_::label())
        .color(t.text_muted)
        .w_full()
        .wrap(),
    );
    for error in &validation.errors {
        section = section.child(
            text(error.clone())
                .font(type_::label())
                .color(t.danger)
                .w_full()
                .wrap(),
        );
    }
    if dirty && validation.errors.is_empty() {
        section = section.child(
            text(crate::i18n::tr(
                &locale,
                "settings.privacyFilters.unsavedChanges",
            ))
            .font(type_::label())
            .color(t.warning),
        );
    }
    if !st.privacy_status.is_empty() {
        section = section.child(
            text(st.privacy_status.clone())
                .font(type_::label())
                .color(t.text_muted),
        );
    }
    section = section.child(editor).child(
        row()
            .gap(8.0)
            .child(
                el().key("privacy-discard")
                    .cursor(Cursor::Pointer)
                    .h(32.0)
                    .px(11.0)
                    .center()
                    .radius(2.0)
                    .border(1.0, t.border)
                    .fill(t.surface)
                    .hover_fill(t.surface_muted)
                    .focusable(true)
                    .focus_on_press()
                    .press_on_return()
                    .focus_ring(2.0, 2.0, t.primary)
                    .child(
                        text(crate::i18n::tr(&locale, "settings.privacyFilters.discard"))
                            .font(type_::tab())
                            .color(t.text_muted),
                    )
                    .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                        let value = effective(s, "privacy_filters");
                        let server_text = if value.as_array().map(|a| a.is_empty()).unwrap_or(true)
                        {
                            "[]".to_string()
                        } else {
                            serde_json::to_string_pretty(&value).unwrap_or_default()
                        };
                        let st = &mut s.pages.settings;
                        st.in_privacy.replace_text(&server_text);
                        st.privacy_saved = server_text;
                        st.privacy_dirty = false;
                    }),
            )
            .child(
                el().key("privacy-save")
                    .cursor(Cursor::Pointer)
                    .h(32.0)
                    .px(11.0)
                    .center()
                    .radius(2.0)
                    .fill(t.primary)
                    .focusable(true)
                    .focus_on_press()
                    .press_on_return()
                    .focus_ring(2.0, 2.0, t.primary)
                    .child(
                        text(crate::i18n::tr(&locale, "settings.privacyFilters.save"))
                            .font(type_::tab())
                            .color(t.on_selection),
                    )
                    .on_press(|s: &mut AppState, _tx: &mut Tx| {
                        let submitted_text = s.pages.settings.in_privacy.text.clone();
                        let validation =
                            crate::privacy::validate_privacy_filters_input(&submitted_text);
                        if !validation.errors.is_empty() {
                            s.pages.settings.privacy_status = validation.errors.join("\n");
                            return;
                        }
                        let Some(rules) = validation.rules else {
                            return;
                        };
                        let value = serde_json::to_value(&rules).unwrap_or_else(|_| json!([]));
                        // Save synchronously so a transport failure is shown and
                        // the editor never treats an unconfirmed write as saved.
                        // The server is local-first and this payload is tiny, as in
                        // upstream's awaited settings-store write.
                        match crate::api::client_for(&s.server_url).and_then(|client| {
                            client
                                .set_setting("privacy_filters", &value)
                                .map_err(|err| err.to_string())
                        }) {
                            Ok(()) => {
                                let canonical = if submitted_text.trim().is_empty() {
                                    "[]".to_string()
                                } else {
                                    crate::privacy::format_privacy_filters(&rules)
                                };
                                s.pages
                                    .settings
                                    .overrides
                                    .insert("privacy_filters".into(), value);
                                let locale = crate::effective_locale(s);
                                let st = &mut s.pages.settings;
                                // Upstream canonicalizes the editor after a successful
                                // save when the user has not continued typing meanwhile.
                                if st.in_privacy.text == submitted_text {
                                    st.in_privacy.replace_text(&canonical);
                                }
                                st.privacy_saved = canonical;
                                st.privacy_dirty = false;
                                st.privacy_status =
                                    crate::i18n::tr(&locale, "settings.notifications.saved").into();
                            }
                            Err(err) => {
                                s.pages.settings.overrides.remove("privacy_filters");
                                s.pages.settings.privacy_status =
                                    format!("Failed to save privacy filters: {err}");
                            }
                        }
                    }),
            ),
    );
    section.child(
        text(format!(
            "{} enabled, pattern, action, {} field. {} replacement. {}",
            crate::i18n::tr(&locale, "settings.privacyFilters.ruleHelp"),
            crate::i18n::tr(&locale, "settings.privacyFilters.and"),
            crate::i18n::tr(&locale, "settings.privacyFilters.redactHelp"),
            crate::i18n::tr(&locale, "settings.privacyFilters.regexHelp")
        ))
        .font(type_::mono_caption())
        .color(t.text_muted)
        .w_full()
        .wrap(),
    )
}

fn developer_group(s: &AppState, t: AwTheme) -> El {
    let st = &s.pages.settings;
    let locale = crate::effective_locale(s);
    let devmode = effective_bool(s, "devmode", false);
    let hide_unsupported = effective_bool(s, "hideUnsupportedVisualizations", false);
    let timeout = text_setting(
        "requestTimeout",
        90.0,
        &st.in_request_timeout,
        effective_request_timeout_text(s),
        s,
        t,
    );

    col()
        .w_full()
        .gap(18.0)
        .child(
            text(format!(
                "{} {}",
                crate::i18n::tr(&locale, "settings.developer.note"),
                crate::i18n::tr(&locale, "settings.developer.noteBody")
            ))
            .font(type_::label())
            .color(t.text_muted)
            .w_full()
            .wrap(),
        )
        .child(row_layout(
            crate::i18n::tr(&locale, "settings.developer.forceDevmode"),
            crate::i18n::tr(&locale, "settings.developer.forceDevmodeHelp"),
            toggle_switch("devmode", devmode, t, |s: &mut AppState, _tx: &mut Tx| {
                let current = effective_bool(s, "devmode", false);
                write_setting(s, "devmode", json!(!current));
            }),
            t,
        ))
        .child(row_layout(
            crate::i18n::tr(&locale, "settings.developer.requestTimeout"),
            crate::i18n::tr(&locale, "settings.developer.requestTimeoutHelp"),
            timeout,
            t,
        ))
        .child(row_layout(
            crate::i18n::tr(&locale, "settings.developer.hideUnsupported"),
            crate::i18n::tr(&locale, "settings.developer.hideUnsupportedHelp"),
            toggle_switch(
                "hide-unsupported",
                hide_unsupported,
                t,
                |s: &mut AppState, _tx: &mut Tx| {
                    let current = effective_bool(s, "hideUnsupportedVisualizations", false);
                    write_setting(s, "hideUnsupportedVisualizations", json!(!current));
                },
            ),
            t,
        ))
        .child(
            text(format!(
                "{} {}",
                crate::i18n::tr(&locale, "settings.developer.commitHash"),
                env!("ACTA_COMMIT_HASH")
            ))
            .font(type_::body())
            .color(t.text)
            .mt(12.0),
        )
}

/// Serialize the request-timeout draft like upstream BootstrapVue's
/// `b-input type="number"`: valid input is the raw string, including zero.
/// A blank field is also emitted upstream as an empty string (which axios
/// numerically coerces to zero). Negative values and exponent overflow are
/// valid HTML number input text too; axios/WebIDL coercion handles them later.
/// Text outside HTML's floating-point character grammar remains an unwritten
/// local draft in Acta's free-form input.
fn request_timeout_input_value(text: &str) -> Option<Value> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Some(json!(""));
    }
    let number_grammar = trimmed
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | '.' | 'e' | 'E'));
    match trimmed.parse::<f64>() {
        Ok(seconds) if number_grammar && !seconds.is_nan() => Some(json!(trimmed)),
        _ => None,
    }
}

fn format_timeout_seconds(seconds: f64) -> String {
    if seconds.fract() == 0.0 && seconds >= i64::MIN as f64 && seconds <= i64::MAX as f64 {
        format!("{}", seconds as i64)
    } else {
        format!("{seconds}")
    }
}

/// Display the value the upstream input would receive. User edits are raw
/// numeric strings, while the store's initial/default value is numeric.
fn effective_request_timeout_text(s: &AppState) -> String {
    match effective(s, "requestTimeout") {
        Value::Number(number) => number
            .as_f64()
            .map(format_timeout_seconds)
            .unwrap_or_else(|| "30".to_string()),
        Value::String(raw) => raw,
        _ => "30".to_string(),
    }
}

/// Validate and persist a text-input setting after each edit, the way the
/// upstream inputs write through the settings store on change. Invalid
/// intermediate input is kept locally and simply not written yet.
fn commit_text(s: &mut AppState, dom_key: &str) {
    s.pages.settings.dirty_inputs.insert(dom_key.to_string());
    let st = &s.pages.settings;
    let text_value = match dom_key {
        "startOfDay" => st.in_start_of_day.text.clone(),
        "timelineGroupGranularity" => st.in_granularity.text.clone(),
        "minTotal" => st.in_min_total.text.clone(),
        "minShare" => st.in_min_share.text.clone(),
        "textSize" => st.in_text_size.text.clone(),
        "contentWidth" => st.in_content_width.text.clone(),
        "always_active_pattern" => st.in_active_pattern.text.clone(),
        "requestTimeout" => st.in_request_timeout.text.clone(),
        _ => return,
    };
    let trimmed = text_value.trim();
    match dom_key {
        "startOfDay" => {
            let valid = regex::Regex::new("^\\d{1,2}:\\d{2}$")
                .unwrap()
                .is_match(trimmed);
            if valid {
                write_setting(s, "startOfDay", json!(trimmed));
            }
        }
        "timelineGroupGranularity" => {
            if let Ok(seconds) = trimmed.parse::<f64>() {
                if seconds >= 0.0 {
                    write_setting(s, "timelineGroupGranularity", json!(seconds));
                }
            }
        }
        "minTotal" => {
            if let Ok(minutes) = trimmed.parse::<f64>() {
                if minutes >= 0.0 {
                    write_nested(
                        s,
                        "uncategorizedNotificationData",
                        "minTotalSeconds",
                        json!(minutes * 60.0),
                    );
                }
            }
        }
        "minShare" => {
            if let Ok(pct) = trimmed.parse::<f64>() {
                if (0.0..=100.0).contains(&pct) {
                    write_nested(
                        s,
                        "uncategorizedNotificationData",
                        "minRatio",
                        json!(pct / 100.0),
                    );
                }
            }
        }
        "textSize" => {
            if let Ok(size) = trimmed.parse::<i64>() {
                if (80..=150).contains(&size) {
                    write_setting(s, "textSize", json!(size));
                }
            }
        }
        "contentWidth" => {
            if let Ok(width) = trimmed.parse::<i64>() {
                if width == 0 || (600..=2400).contains(&width) {
                    write_setting(s, "contentWidth", json!(width));
                }
            }
        }
        "always_active_pattern" => {
            if regex::Regex::new(trimmed).is_ok() {
                write_setting(s, "always_active_pattern", json!(trimmed));
            }
        }
        "requestTimeout" => {
            if let Some(value) = request_timeout_input_value(trimmed) {
                write_setting(s, "requestTimeout", value);
            }
        }
        _ => {}
    }
}

fn effective_f64(s: &AppState, key: &str, default: f64) -> f64 {
    categories::effective_f64(s, key, default)
}

/// Reconcile clean text inputs after asynchronous core/settings reloads.
///
/// `TextEdit` state lives in `AppState`, so no element remount trick is needed:
/// a clean field can simply receive the newly loaded server value. Dirty fields
/// are left untouched so refresh never overwrites in-progress user input.
pub(crate) fn sync_clean_inputs(s: &mut AppState) {
    let stored_content_width = effective_f64(s, "contentWidth", 0.0) as i64;
    if !s.pages.settings.dirty_inputs.contains("contentWidth") {
        s.pages.settings.layout_automatic_width = stored_content_width == 0;
    }
    let displayed_content_width = if stored_content_width == 0 {
        1200
    } else {
        stored_content_width
    };
    let values = [
        ("startOfDay", effective_str(s, "startOfDay", "04:00")),
        (
            "timelineGroupGranularity",
            format!(
                "{}",
                effective_f64(s, "timelineGroupGranularity", 0.0) as i64
            ),
        ),
        (
            "minTotal",
            format!(
                "{}",
                (nested(s, "uncategorizedNotificationData", "minTotalSeconds")
                    .as_f64()
                    .unwrap_or(3600.0)
                    / 60.0)
                    .round() as i64
            ),
        ),
        (
            "minShare",
            format!(
                "{}",
                (nested(s, "uncategorizedNotificationData", "minRatio")
                    .as_f64()
                    .unwrap_or(0.3)
                    * 100.0)
                    .round() as i64
            ),
        ),
        (
            "textSize",
            format!("{}", effective_f64(s, "textSize", 100.0) as i64),
        ),
        ("contentWidth", format!("{displayed_content_width}")),
        (
            "always_active_pattern",
            effective_str(s, "always_active_pattern", ""),
        ),
        ("requestTimeout", effective_request_timeout_text(s)),
    ];
    let privacy_value = effective(s, "privacy_filters");
    let privacy_text = if privacy_value
        .as_array()
        .map(|a| a.is_empty())
        .unwrap_or(true)
    {
        "[]".to_string()
    } else {
        serde_json::to_string_pretty(&privacy_value).unwrap_or_else(|_| "[]".to_string())
    };

    let st = &mut s.pages.settings;
    for (key, value) in values {
        if st.dirty_inputs.contains(key) {
            continue;
        }
        let target = match key {
            "startOfDay" => &mut st.in_start_of_day,
            "timelineGroupGranularity" => &mut st.in_granularity,
            "minTotal" => &mut st.in_min_total,
            "minShare" => &mut st.in_min_share,
            "textSize" => &mut st.in_text_size,
            "contentWidth" => &mut st.in_content_width,
            "always_active_pattern" => &mut st.in_active_pattern,
            "requestTimeout" => &mut st.in_request_timeout,
            _ => continue,
        };
        if target.text != value {
            target.replace_text(&value);
        }
    }
    if !st.privacy_dirty && st.in_privacy.text != privacy_text {
        st.in_privacy.replace_text(&privacy_text);
        st.privacy_saved = privacy_text;
    }
}

// ---------------------------------------------------------------------------
// Page
// ---------------------------------------------------------------------------

pub fn view(s: &AppState, cx: &mut Cx<AppState>, t: AwTheme) -> El {
    let locale = crate::effective_locale(s);
    let group = match &s.route {
        Route::Settings { group, .. } => group.clone(),
        _ => SettingsGroup::General,
    };

    let nav = col()
        .w(220.0)
        .gap(2.0)
        .child(nav_item(
            "sg-general",
            crate::i18n::tr(&locale, "settings.groups.general"),
            SettingsGroup::General,
            group == SettingsGroup::General,
            t,
        ))
        .child(nav_item(
            "sg-appearance",
            crate::i18n::tr(&locale, "settings.groups.appearance"),
            SettingsGroup::Appearance,
            group == SettingsGroup::Appearance,
            t,
        ))
        .child(nav_item(
            "sg-categorization",
            crate::i18n::tr(&locale, "settings.groups.categorization"),
            SettingsGroup::Categorization,
            group == SettingsGroup::Categorization,
            t,
        ))
        .child(nav_item(
            "sg-notifications",
            crate::i18n::tr(&locale, "settings.notifications.title"),
            SettingsGroup::Notifications,
            group == SettingsGroup::Notifications,
            t,
        ))
        .child(nav_item(
            "sg-privacy",
            crate::i18n::tr(&locale, "settings.groups.privacy"),
            SettingsGroup::Privacy,
            group == SettingsGroup::Privacy,
            t,
        ))
        .child(nav_item(
            "sg-developer",
            crate::i18n::tr(&locale, "settings.groups.developer"),
            SettingsGroup::Developer,
            group == SettingsGroup::Developer,
            t,
        ));

    let (title, help, content) = match group {
        SettingsGroup::General => (
            crate::i18n::tr(&locale, "settings.groups.general"),
            crate::i18n::tr(&locale, "settings.groups.generalHelp"),
            general_group(s, t),
        ),
        SettingsGroup::Appearance => (
            crate::i18n::tr(&locale, "settings.groups.appearance"),
            crate::i18n::tr(&locale, "settings.groups.appearanceHelp"),
            appearance_group(s, t),
        ),
        SettingsGroup::Categorization => (
            crate::i18n::tr(&locale, "settings.groups.categorization"),
            crate::i18n::tr(&locale, "settings.groups.categorizationHelp"),
            categorization_group(s, cx, t),
        ),
        SettingsGroup::Notifications => (
            crate::i18n::tr(&locale, "settings.notifications.title"),
            crate::i18n::tr(&locale, "settings.notifications.help"),
            notifications_group(s, t),
        ),
        SettingsGroup::Privacy => (
            crate::i18n::tr(&locale, "settings.groups.privacy"),
            crate::i18n::tr(&locale, "settings.groups.privacyHelp"),
            privacy_group(s, t),
        ),
        SettingsGroup::Developer => (
            crate::i18n::tr(&locale, "settings.groups.developer"),
            "",
            developer_group(s, t),
        ),
    };

    let mut section = col()
        .w_full()
        .grow(1.0)
        .shrink()
        .min_w(320.0)
        .gap(20.0)
        .child(
            col()
                .w_full()
                .gap(6.0)
                .child(ui::section_head(title, None, t))
                .child(
                    text(help)
                        .font(type_::label())
                        .color(t.text_muted)
                        .w_full()
                        .wrap(),
                ),
        );
    section = section.child(content);
    if matches!(group, SettingsGroup::General) {
        section = section.child(help_about_section(&locale, t));
    }

    page_card("page-settings", t)
        .gap(0.0)
        .child(ui::page_header(
            crate::i18n::tr(&locale, "settings.title"),
            None,
            el(),
            t,
        ))
        .child(
            row()
                .w_full()
                .items_start()
                .flex_wrap()
                .gap(28.0)
                .mt(18.0)
                .child(nav)
                .child(section),
        )
}

fn help_about_section(locale: &str, t: AwTheme) -> El {
    let mut links = col().w_full().gap(2.0).child(
        text(crate::i18n::tr(locale, "settings.help.description"))
            .font(type_::body())
            .color(t.text)
            .wrap()
            .mb(6.0),
    );
    for (label, url) in crate::shell::footer_links() {
        let slug = label.to_lowercase().replace(' ', "-");
        links = links.child(
            ui::pressable(format!("settings-help-{slug}"), label)
                .w_full()
                .min_h(32.0)
                .px(4.0)
                .center_y()
                .gap(8.0)
                .radius(ui::RADIUS_CONTROL)
                .hover_fill(t.surface_muted)
                .press_fill(t.recess)
                .focus_ring(2.0, 2.0, t.primary)
                .child(icon(&ui::icons::EXTERNAL, 13.0).color(t.quiet))
                .child(text(label).font(type_::control()).color(t.primary))
                .child(
                    text(url)
                        .font(type_::micro())
                        .color(t.quiet)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .truncate(),
                )
                .on_press(move |_s: &mut AppState, tx: &mut Tx| {
                    let _ = tx.open_url(url);
                }),
        );
    }
    links.child(ui::soft_rule(t).mt(10.0)).child(
        text(crate::i18n::tr(locale, "settings.help.fonts"))
            .font(type_::label())
            .color(t.text_muted)
            .wrap()
            .mt(8.0),
    )
}

// Re-export helpers used in submodules/tests.
pub use categories::{parse_classes, save_classes};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Load;

    #[test]
    fn weekday_choice_labels_use_upstream_locale_catalogs() {
        assert_eq!(weekday_label("en", "Monday"), "Monday");
        assert_eq!(weekday_label("es", "Monday"), "Lunes");
        assert_eq!(weekday_label("de", "Saturday"), "Samstag");
        assert_eq!(weekday_label("es", "custom weekday"), "custom weekday");
    }

    #[test]
    fn clean_text_inputs_follow_async_server_values_but_dirty_inputs_do_not() {
        let mut s = AppState::new("http://127.0.0.1:5600".into());
        s.core = Load::Ready(crate::fixtures::core_fixture());
        s.pages.settings.in_start_of_day.replace_text("");
        sync_clean_inputs(&mut s);
        assert_eq!(s.pages.settings.in_start_of_day.text, "04:00");

        s.pages.settings.in_start_of_day.replace_text("");
        s.pages.settings.dirty_inputs.insert("startOfDay".into());
        sync_clean_inputs(&mut s);
        assert_eq!(s.pages.settings.in_start_of_day.text, "");
    }

    #[test]
    fn clean_privacy_editor_follows_server_and_dirty_editor_is_preserved() {
        let mut s = AppState::new("http://127.0.0.1:5600".into());
        s.core = Load::Ready(crate::fixtures::core_fixture());
        s.pages.settings.in_privacy.replace_text("");
        sync_clean_inputs(&mut s);
        assert_eq!(s.pages.settings.in_privacy.text, "[]");

        s.pages
            .settings
            .in_privacy
            .replace_text("[{\"enabled\":true}]");
        s.pages.settings.privacy_dirty = true;
        sync_clean_inputs(&mut s);
        assert_eq!(s.pages.settings.in_privacy.text, "[{\"enabled\":true}]");
    }

    #[test]
    fn request_timeout_input_accepts_positive_zero_and_blank_like_upstream() {
        assert_eq!(request_timeout_input_value("1.5"), Some(json!("1.5")));
        assert_eq!(request_timeout_input_value("0"), Some(json!("0")));
        assert_eq!(request_timeout_input_value(""), Some(json!("")));
        assert_eq!(request_timeout_input_value("  "), Some(json!("")));
        assert_eq!(request_timeout_input_value("not-a-number"), None);
        assert_eq!(request_timeout_input_value("-1"), Some(json!("-1")));
        assert_eq!(request_timeout_input_value("1e999"), Some(json!("1e999")));
    }

    #[test]
    fn request_timeout_display_preserves_upstream_numeric_strings() {
        let mut s = AppState::new("http://127.0.0.1:5600".into());
        s.core = Load::Ready(crate::fixtures::core_fixture());
        assert_eq!(effective_request_timeout_text(&s), "30");
        s.pages
            .settings
            .overrides
            .insert("requestTimeout".into(), json!("0"));
        assert_eq!(effective_request_timeout_text(&s), "0");
        s.pages
            .settings
            .overrides
            .insert("requestTimeout".into(), json!(1.5));
        assert_eq!(effective_request_timeout_text(&s), "1.5");
        s.pages
            .settings
            .overrides
            .insert("requestTimeout".into(), json!(-1));
        assert_eq!(effective_request_timeout_text(&s), "-1");
    }

    #[test]
    fn layout_validation_matches_upstream_ranges() {
        assert!(valid_text_size(80));
        assert!(valid_text_size(150));
        assert!(!valid_text_size(79));
        assert!(!valid_text_size(151));
        assert!(valid_content_width(0));
        assert!(valid_content_width(600));
        assert!(valid_content_width(2400));
        assert!(!valid_content_width(599));
        assert!(!valid_content_width(2401));
    }

    #[test]
    fn automatic_content_width_syncs_checkbox_and_1200_draft() {
        let mut s = AppState::new("http://127.0.0.1:5600".into());
        s.core = Load::Ready(crate::fixtures::core_fixture());
        s.pages
            .settings
            .overrides
            .insert("contentWidth".into(), json!(0));
        sync_clean_inputs(&mut s);
        assert!(s.pages.settings.layout_automatic_width);
        assert_eq!(s.pages.settings.in_content_width.text, "1200");
    }

    #[test]
    fn sync_options_use_the_exact_server_url_target() {
        let options = sync_options_for_server_url("http://example.test:5712?token=secret", None);
        assert_eq!(options.host, "example.test");
        assert_eq!(options.port, Some(5712));

        let plain = sync_options_for_server_url("127.0.0.1:5666", None);
        assert_eq!(plain.host, "127.0.0.1");
        assert_eq!(plain.port, Some(5666));

        let named_plain = sync_options_for_server_url("localhost:5600", None);
        assert_eq!(named_plain.host, "localhost");
        assert_eq!(named_plain.port, Some(5600));

        let default_port = sync_options_for_server_url("https://sync.example/", None);
        assert_eq!(default_port.host, "sync.example");
        assert_eq!(default_port.port, Some(443));
    }

    #[test]
    fn sync_peer_lines_expose_layout_size_selection_and_skip_reason() {
        let peer = crate::sync_integration::SyncPeer {
            hostname: "phone".into(),
            device_id: "device-a".into(),
            path: "/sync/phone/device-a/test.db".into(),
            size: 2048,
            layout: SyncPeerLayout::ThreeLevel,
            selected: false,
            skip_reason: Some("duplicate device_id device-a".into()),
        };
        let line = sync_peer_line(&peer);
        assert!(line.contains("phone / device-a"));
        assert!(line.contains("2.0 KiB"));
        assert!(line.contains("skipped"));
        assert!(line.contains("3-level"));
        assert!(line.contains("duplicate device_id"));
    }

    #[test]
    fn open_builder_embeds_category_builder_without_standalone_header() {
        let mut app = crate::AppState::new("http://server".into());
        app.route = crate::routes::Route::Settings {
            group: crate::routes::SettingsGroup::Categorization,
            builder_open: true,
        };
        app.pages.settings.builder_open = true;
        app.pages.settings.builder_mounted = true;
        app.core = crate::model::Load::Ready(crate::fixtures::core_fixture());
        let mut rt = rune::Runtime::new(
            app,
            |s: &crate::AppState, cx: &mut Cx<crate::AppState>| {
                view(s, cx, crate::theme::theme(false))
            },
            (1100.0, 1000.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(0.016);

        assert!(rt.find("embedded-category-builder").is_some());
        let elements = rt.elements();
        assert!(!elements.iter().any(|element| element.text.as_deref()
            == Some(crate::i18n::tr("en", "ui.categoryBuilder.title"))));
        assert!(!elements.iter().any(|element| element.text.as_deref()
            == Some(crate::i18n::tr("en", "ui.categoryBuilder.intro"))));
        let toggle = elements
            .into_iter()
            .find(|element| element.key.as_deref() == Some("settings-builder-toggle"))
            .expect("builder toggle");
        assert_eq!(toggle.expanded, Some(true));
    }

    #[test]
    fn categorization_settings_show_upstream_intro_and_category_set_panel() {
        let mut app = crate::AppState::new("http://server".into());
        app.route = crate::routes::Route::Settings {
            group: crate::routes::SettingsGroup::Categorization,
            builder_open: false,
        };
        let mut core = crate::fixtures::core_fixture();
        core.settings = serde_json::json!({
            "category_sets": [
                {"id": "default", "categories": []},
                {"id": "focus", "categories": []}
            ],
            "active_set_ids": ["default"],
        });
        app.core = crate::model::Load::Ready(core);
        let mut rt = rune::Runtime::new(
            app,
            |s: &crate::AppState, cx: &mut Cx<crate::AppState>| {
                view(s, cx, crate::theme::theme(false))
            },
            (1100.0, 1000.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(0.016);

        assert!(rt.find("category-set-panel").is_some());
        assert!(rt.find("category-set-select").is_some());
        assert!(rt.find("category-set-extra-focus").is_some());
        let elements = rt.elements();
        assert!(elements.iter().any(|element| element.text.as_deref()
            == Some(crate::i18n::tr("en", "settings.categorization.forum"))));
        assert!(elements.iter().any(|element| element.text.as_deref()
            == Some(crate::i18n::tr(
                "en",
                "settings.categorization.documentation"
            ))));
        assert!(elements.iter().any(|element| element.text.as_deref()
            == Some(crate::i18n::tr("en", "settings.categorization.alsoApply"))));
    }

    #[test]
    fn category_set_select_and_extra_checkbox_update_in_memory_store() {
        let mut app = crate::AppState::new("http://server".into());
        app.route = crate::routes::Route::Settings {
            group: crate::routes::SettingsGroup::Categorization,
            builder_open: false,
        };
        let mut core = crate::fixtures::core_fixture();
        core.settings = serde_json::json!({
            "category_sets": [
                {"id": "default", "categories": [{"name": ["Work"], "rule": {"type": "regex", "regex": "work"}}]},
                {"id": "focus", "categories": [{"name": ["Focus"], "rule": {"type": "regex", "regex": "focus"}}]}
            ],
            "active_set_ids": ["default"],
        });
        app.core = crate::model::Load::Ready(core);
        let mut rt = rune::Runtime::new(
            app,
            |s: &crate::AppState, cx: &mut Cx<crate::AppState>| {
                crate::shell::shell(s, cx, crate::theme::theme(false))
            },
            (1100.0, 1000.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(0.016);

        rt.click("category-set-extra-focus");
        rt.frame(0.016);
        assert_eq!(
            rt.state
                .pages
                .category_builder
                .editor
                .active_set_ids
                .as_deref(),
            Some(&["default".to_string(), "focus".to_string()][..])
        );
        assert!(rt.state.pages.category_builder.editor.dirty);

        rt.click("category-set-select");
        rt.frame(0.016);
        rt.click("category-set-option-1");
        rt.frame(0.016);
        assert!(rt.find("category-set-switch-modal").is_some());
        rt.click("category-set-switch-confirm");
        rt.frame(0.016);
        assert_eq!(
            rt.state
                .pages
                .category_builder
                .editor
                .active_set_ids
                .as_deref(),
            Some(&["focus".to_string()][..])
        );
    }

    #[test]
    fn category_set_create_and_delete_modals_follow_upstream_flow() {
        let mut app = crate::AppState::new("http://server".into());
        app.route = crate::routes::Route::Settings {
            group: crate::routes::SettingsGroup::Categorization,
            builder_open: false,
        };
        let mut core = crate::fixtures::core_fixture();
        core.settings = serde_json::json!({
            "category_sets": [{"id": "default", "categories": []}],
            "active_set_ids": ["default"],
        });
        app.core = crate::model::Load::Ready(core);
        let mut rt = rune::Runtime::new(
            app,
            |s: &crate::AppState, cx: &mut Cx<crate::AppState>| {
                crate::shell::shell(s, cx, crate::theme::theme(false))
            },
            (1100.0, 1000.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(0.016);

        rt.click("category-set-new");
        rt.frame(0.016);
        assert!(rt.find("category-set-create-modal").is_some());
        rt.state.pages.category_builder.editor.create_set_name = rune::TextEdit::new("focus");
        rt.click("category-set-create-confirm");
        rt.frame(0.016);
        assert!(rt.find("category-set-create-modal").is_none());
        assert_eq!(
            rt.state
                .pages
                .category_builder
                .editor
                .active_set_ids
                .as_deref(),
            Some(&["focus".to_string()][..])
        );
        assert!(rt.state.pages.category_builder.editor.dirty);

        rt.click("category-set-delete");
        rt.frame(0.016);
        assert!(rt.find("category-set-delete-modal").is_some());
        rt.click("category-set-delete-confirm");
        rt.frame(0.016);
        assert_eq!(
            rt.state
                .pages
                .category_builder
                .editor
                .active_set_ids
                .as_deref(),
            Some(&["default".to_string()][..])
        );
        assert!(
            rt.state
                .pages
                .category_builder
                .editor
                .classes_write_loader
                .is_busy(),
            "upstream immediately saves after deleting a set"
        );
    }

    #[test]
    fn clean_category_tree_save_button_is_disabled_like_upstream() {
        let mut app = crate::AppState::new("http://server".into());
        app.route = crate::routes::Route::Settings {
            group: crate::routes::SettingsGroup::Categorization,
            builder_open: false,
        };
        let mut core = crate::fixtures::core_fixture();
        core.settings = serde_json::json!({});
        app.core = crate::model::Load::Ready(core);
        let source = crate::pages::settings::categories::load_editor_state(&app).classes;
        app.pages.category_builder.editor.ensure_loaded(source);
        let mut rt = rune::Runtime::new(
            app,
            |s: &crate::AppState, cx: &mut Cx<crate::AppState>| {
                view(s, cx, crate::theme::theme(false))
            },
            (1100.0, 1400.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(0.016);

        rt.click("cat-save");
        rt.frame(0.016);

        assert!(
            !rt.state
                .pages
                .category_builder
                .editor
                .classes_write_loader
                .is_busy(),
            "upstream disables Save while classes_unsaved_changes is false"
        );
        assert!(rt.find("cat-discard").is_none());
        let elements = rt.elements();
        let add = elements
            .iter()
            .find(|element| element.key.as_deref() == Some("cat-add"))
            .expect("add category button");
        let save = elements
            .iter()
            .find(|element| element.key.as_deref() == Some("cat-save"))
            .expect("save button");
        assert_eq!(
            add.rect[3], 32.0,
            "bottom actions use Ledger control height"
        );
        assert_eq!(save.rect[3], 32.0);
        assert_eq!(add.fill, crate::theme::theme(false).surface);
    }

    #[test]
    fn category_mutation_loads_upstream_default_classes_when_settings_key_is_missing() {
        let mut app = crate::AppState::new("http://server".into());
        app.route = crate::routes::Route::Settings {
            group: crate::routes::SettingsGroup::Categorization,
            builder_open: false,
        };
        let mut core = crate::fixtures::core_fixture();
        core.settings = serde_json::json!({});
        app.core = crate::model::Load::Ready(core);
        let mut rt = rune::Runtime::new(
            app,
            |s: &crate::AppState, cx: &mut Cx<crate::AppState>| {
                view(s, cx, crate::theme::theme(false))
            },
            (1100.0, 1400.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(0.016);

        rt.click("cat-add");
        rt.frame(0.016);

        let classes = rt
            .state
            .pages
            .category_builder
            .editor
            .classes
            .as_ref()
            .expect("classes loaded");
        assert!(classes.iter().any(|cat| cat.name == vec!["Work"]));
        assert!(classes.iter().any(|cat| cat.name == vec!["New class"]));
    }

    #[test]
    fn category_rows_use_upstream_two_column_rule_layout() {
        let mut app = crate::AppState::new("http://server".into());
        app.route = crate::routes::Route::Settings {
            group: crate::routes::SettingsGroup::Categorization,
            builder_open: false,
        };
        let mut core = crate::fixtures::core_fixture();
        core.settings = serde_json::json!({});
        app.core = crate::model::Load::Ready(core);
        let mut rt = rune::Runtime::new(
            app,
            |s: &crate::AppState, cx: &mut Cx<crate::AppState>| {
                view(s, cx, crate::theme::theme(false))
            },
            (1100.0, 1000.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(0.016);
        let elements = rt.elements();
        let work = elements
            .iter()
            .find(|element| element.text.as_deref() == Some("Work"))
            .expect("Work row");
        let programming_regex = elements
            .iter()
            .find(|element| {
                element.text.as_deref().is_some_and(|text| {
                    text.contains("Rule (regex): GitHub|Stack Overflow|BitBucket")
                })
            })
            .expect("programming rich rule")
            .clone();
        let email_regex = elements
            .iter()
            .find(|element| {
                element
                    .text
                    .as_deref()
                    .is_some_and(|text| text.contains("Rule (regex): Gmail|Thunderbird|mutt"))
            })
            .expect("email rich rule")
            .clone();
        assert!(
            elements.iter().any(|element| {
                element
                    .text
                    .as_deref()
                    .is_some_and(|text| text.contains("Rule (regex): Minecraft|RimWorld"))
            }),
            "label and regex form one rich inline formatting context upstream"
        );
        assert!(
            programming_regex.rect[3] > email_regex.rect[3],
            "long regexes wrap to additional browser inline lines: {} vs {}",
            programming_regex.rect[3],
            email_regex.rect[3]
        );
        assert!(
            elements.iter().any(|element| element
                .text
                .as_deref()
                .is_some_and(|text| text.ends_with("+10"))),
            "stored productivity scores are shown on tree rows upstream"
        );
        let prefix = &programming_regex;
        assert!(
            prefix.rect[0] - work.rect[0] > 180.0,
            "rule column should start in the right two-thirds column, got {} after name at {}",
            prefix.rect[0],
            work.rect[0]
        );
    }

    #[test]
    fn adding_subcategory_expands_collapsed_parent_like_upstream() {
        let mut app = crate::AppState::new("http://server".into());
        app.route = crate::routes::Route::Settings {
            group: crate::routes::SettingsGroup::Categorization,
            builder_open: false,
        };
        let mut core = crate::fixtures::core_fixture();
        core.settings = serde_json::json!({});
        app.core = crate::model::Load::Ready(core);
        let mut rt = rune::Runtime::new(
            app,
            |s: &crate::AppState, cx: &mut Cx<crate::AppState>| {
                view(s, cx, crate::theme::theme(false))
            },
            (1100.0, 1000.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(0.016);
        let child_key = rt
            .elements()
            .into_iter()
            .filter_map(|element| element.key)
            .find(|key| key.starts_with("child-") && key.contains("Work\u{1}Programming"))
            .expect("Programming child button");

        rt.click(&child_key);
        rt.frame(0.016);

        assert!(
            rt.state
                .pages
                .category_builder
                .editor
                .expanded
                .contains("Work\u{1}Programming"),
            "upstream addSubclass sets expanded=true so the new child row is visible"
        );
    }

    #[test]
    fn category_tree_uses_leaf_names_and_upstream_default_expansion() {
        let mut app = crate::AppState::new("http://server".into());
        app.route = crate::routes::Route::Settings {
            group: crate::routes::SettingsGroup::Categorization,
            builder_open: false,
        };
        let mut core = crate::fixtures::core_fixture();
        core.settings = serde_json::json!({});
        app.core = crate::model::Load::Ready(core);
        let mut rt = rune::Runtime::new(
            app,
            |s: &crate::AppState, cx: &mut Cx<crate::AppState>| {
                view(s, cx, crate::theme::theme(false))
            },
            (1100.0, 1000.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(0.016);
        let texts = rt
            .elements()
            .into_iter()
            .filter_map(|element| element.text)
            .collect::<Vec<_>>();

        assert!(texts.iter().any(|text| text == "Work"));
        assert!(texts.iter().any(|text| text == "Programming"));
        assert!(
            !texts.iter().any(|text| text == "ActivityWatch"),
            "grandchildren start collapsed upstream because depth-1 components default expanded=false"
        );
        assert!(
            !texts.iter().any(|text| text == "Work ➤ Programming"),
            "tree rows display only the hierarchy slice at their depth"
        );
    }

    #[test]
    fn builder_deep_link_scrolls_builder_section_into_view_once_mounted() {
        let mut app = crate::AppState::new("http://server".into());
        app.route = crate::routes::Route::Settings {
            group: crate::routes::SettingsGroup::Categorization,
            builder_open: true,
        };
        app.pages.settings.builder_open = true;
        app.pages.settings.builder_mounted = true;
        app.pages.settings.builder_scroll_pending = true;
        app.core = crate::model::Load::Ready(crate::fixtures::core_fixture());
        let mut rt = rune::Runtime::new(
            app,
            |s: &crate::AppState, cx: &mut Cx<crate::AppState>| {
                crate::shell::shell(s, cx, crate::theme::theme(false))
            },
            (1000.0, 200.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(0.016);
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        let settled_y = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("settings-builder-section"))
            .expect("builder section")
            .rect[1];
        assert!(!rt.state.pages.settings.builder_scroll_pending);
        assert!(
            settled_y < 200.0,
            "builder section stayed offscreen at {settled_y}"
        );
    }

    #[test]
    fn builder_deep_link_scroll_waits_for_settings_content_to_load() {
        let mut app = crate::AppState::new("http://server".into());
        app.route = crate::routes::Route::Settings {
            group: crate::routes::SettingsGroup::Categorization,
            builder_open: true,
        };
        app.pages.settings.builder_open = true;
        app.pages.settings.builder_mounted = true;
        app.pages.settings.builder_scroll_pending = true;
        app.core = crate::model::Load::Loading;
        let mut rt = rune::Runtime::new(
            app,
            |s: &crate::AppState, cx: &mut Cx<crate::AppState>| {
                crate::shell::shell(s, cx, crate::theme::theme(false))
            },
            (1000.0, 200.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(0.016);
        assert!(rt.state.pages.settings.builder_scroll_pending);

        rt.update(|s, _| {
            s.core = crate::model::Load::Ready(crate::fixtures::core_fixture());
        });
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        let settled_y = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("settings-builder-section"))
            .expect("builder section")
            .rect[1];
        assert!(!rt.state.pages.settings.builder_scroll_pending);
        assert!(
            settled_y < 200.0,
            "builder section stayed offscreen at {settled_y}"
        );
    }
    #[test]
    fn notifications_initialize_enabled_config_and_render_alert_rows() {
        let mut app = crate::AppState::new("http://server".into());
        app.route = crate::routes::Route::Settings {
            group: crate::routes::SettingsGroup::Notifications,
            builder_open: false,
        };
        let mut core = crate::fixtures::core_fixture();
        core.settings["aw-notify"] = json!({
            "enabled": true,
            "alerts": [{"label":"Work","category":"Work","thresholds_minutes":[60],"positive":true}]
        });
        app.core = crate::model::Load::Ready(core);
        let mut rt = rune::Runtime::new(
            app,
            |s: &crate::AppState, cx: &mut Cx<crate::AppState>| crate::view(s, cx),
            (1000.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(0.016);
        assert!(rt.state.pages.settings.notify_enabled);
        assert!(rt.find("notify-enabled").is_some());
        assert!(rt.find("notify-label-field-0").is_some());
        assert_eq!(
            rt.state.pages.settings.notify_rows.as_ref().unwrap()[0]
                .label
                .text,
            "Work"
        );
    }

    #[test]
    fn failed_notify_save_replaces_stale_success_status() {
        let mut app = crate::AppState::new("http://server".into());
        app.pages.settings.notify_status = "Settings saved.".into();
        let input = categories::SettingWriteInput {
            server_url: "http://server".into(),
            key: "aw-notify".into(),
            value: json!({"enabled": true, "alerts": []}),
            additional_writes: Vec::new(),
            editor_value: None,
        };
        categories::write_setting(&mut app, &input.key, input.value.clone());
        app.pages
            .category_builder
            .editor
            .settings_write_loader
            .cancel();

        categories::apply_settings_write_answer(
            &mut app,
            categories::SettingWriteAnswer {
                input,
                result: Err("offline".into()),
            },
        );

        assert_ne!(app.pages.settings.notify_status, "Settings saved.");
        assert!(
            app.pages
                .settings
                .notify_status
                .contains("Failed to save settings")
        );
    }

    #[test]
    fn notify_payload_preserves_unknown_keys_and_enabled_state() {
        let config = json!({
            "enabled": true,
            "http_port": 57191,
            "future": {"nested": true},
            "alerts": [{"label":"Old","category":"All","thresholds_minutes":[60],"positive":false}]
        });
        let rows = vec![notify_row("  ", " ", "60، 120", true)];
        let payload = notify_payload(Some(&config), true, &rows).expect("payload");
        assert_eq!(payload["enabled"], json!(true));
        assert_eq!(payload["http_port"], json!(57191));
        assert_eq!(payload["future"], json!({"nested": true}));
        assert_eq!(
            payload["alerts"],
            json!([{"label":null,"category":"All","thresholds_minutes":[60,120],"positive":true}])
        );
    }

    #[test]
    fn disabled_notify_save_uses_saved_alerts_and_ignores_invalid_hidden_edits() {
        let config = json!({
            "enabled": true,
            "alerts": [{"label":"Saved","category":"Work","thresholds_minutes":[30],"positive":true}]
        });
        let rows = vec![notify_row("broken", "", "", false)];
        let payload = notify_payload(Some(&config), false, &rows).expect("disabled save");
        assert_eq!(payload["enabled"], json!(false));
        assert_eq!(payload["alerts"], config["alerts"]);
    }

    #[test]
    fn notify_thresholds_match_upstream_validation() {
        assert_eq!(
            parse_notify_thresholds("60, 120،240"),
            Some(vec![60, 120, 240])
        );
        assert_eq!(parse_notify_thresholds(""), None);
        assert_eq!(parse_notify_thresholds("60,"), None);
        assert_eq!(parse_notify_thresholds("0"), None);
        assert_eq!(parse_notify_thresholds("1.5"), None);
    }

    #[test]
    fn legacy_notify_array_migrates_to_canonical_rows_and_config() {
        let legacy = json!([{
            "label":"", "category":null, "thresholdMinutes":[60,120], "positive":false
        }]);
        let (enabled, rows, config) = parse_notify_config(&legacy).expect("legacy parses");
        assert!(!enabled);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].category.text, "All");
        assert_eq!(rows[0].label.text, "");
        assert_eq!(rows[0].thresholds.text, "60, 120");
        assert_eq!(
            config["alerts"],
            json!([{"label":null,"category":"All","thresholds_minutes":[60,120],"positive":false}])
        );
    }
}
