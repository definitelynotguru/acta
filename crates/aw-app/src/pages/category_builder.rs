use std::collections::HashMap;

use crate::theme::awtype as type_;
use rune::{Cursor, Cx, El, Latest, TextEdit, Tx, col, el, row, spacer, text, text_input};
use rune_kit::{
    ControlSize, DateField, DateFieldState, DateOrder, Kit, Select, SelectAppearance, SelectOption,
    SelectState, Spinner,
};
use serde_json::json;

use crate::AppState;
use crate::api::client_for;
use crate::canonical_queries::{
    AndroidQueryParams, BaseQueryParams, CanonicalQueryParams, Categories, DesktopQueryParams,
    canonical_events,
};
use crate::model::{buckets_afk, buckets_android, buckets_window, data_string, event_seconds};
use crate::pages::query::{date_value, naive_date};
use crate::pages::settings::categories::{
    EditorState, default_classes, effective, parse_classes, regex_is_broad, save_classes,
    valid_rule_regex, write_setting,
};
use crate::shell::{page_card, page_title};
use crate::theme::{AwTheme, rgb};

pub struct State {
    pub editor: EditorState,
    /// Pagination of the words list, like upstream's `visible_count`.
    pub visible_count: usize,
    pub show_ignored: bool,
    /// Word whose example events are expanded, if any.
    pub showing_word: Option<String>,
    /// Which word's append-category modal is open.
    pub append_open: Option<String>,
    /// Editable regex draft in the append modal (upstream pre-fills it with
    /// the escaped phrase but lets the user refine it before saving).
    pub append_draft: TextEdit,
    /// Category key chosen in the append modal; saving requires a choice.
    pub append_category: Option<String>,
    /// Word currently being edited in the New rule modal.
    pub creating_word: Option<String>,
    pub show_options: bool,
    /// Upstream QueryOptions state. Dates are local date-picker values, then
    /// parsed as date-only JavaScript strings (UTC midnight) when queried.
    pub hostname: String,
    pub host_select_state: SelectState,
    pub startdate: DateFieldState,
    pub stopdate: DateFieldState,
    pub filter_afk: bool,
    /// Latest canonical uncategorized-event request. `requested_key` is the
    /// newest input fingerprint; `words_key` is the newest settled answer.
    pub words_loader: Latest<WordsAnswer>,
    pub requested_key: Option<String>,
    pub words_key: Option<String>,
    pub events: Vec<aw_models::Event>,
    pub load_error: Option<String>,
    pub no_activity_buckets: bool,
}

impl Default for State {
    fn default() -> Self {
        let today = chrono::Local::now().date_naive();
        Self {
            editor: EditorState::default(),
            visible_count: 10,
            show_ignored: false,
            showing_word: None,
            append_open: None,
            append_draft: TextEdit::default(),
            append_category: None,
            creating_word: None,
            show_options: false,
            hostname: String::new(),
            host_select_state: SelectState::default(),
            startdate: DateFieldState::new(date_value(today - chrono::Duration::days(1))),
            stopdate: DateFieldState::new(date_value(today + chrono::Duration::days(1))),
            filter_afk: true,
            words_loader: Latest::default(),
            requested_key: None,
            words_key: None,
            events: Vec::new(),
            load_error: None,
            no_activity_buckets: false,
        }
    }
}

pub type WordsAnswer = (String, Result<Vec<aw_models::Event>, String>);

#[derive(Clone)]
struct WordsRequest {
    key: String,
    server_url: String,
    query: String,
    start: chrono::DateTime<chrono::Utc>,
    stop: chrono::DateTime<chrono::Utc>,
}

enum WordsPlan {
    Query(WordsRequest),
    NoActivityBuckets,
}

struct WordEntry {
    word: String,
    seconds: f64,
    examples: Vec<(String, String, f64)>,
}

fn effective_classes(s: &AppState) -> Vec<crate::pages::settings::categories::CatEdit> {
    let classes = parse_classes(&effective(s, "classes"));
    if classes.is_empty() {
        default_classes()
    } else {
        classes
    }
}

fn classes_for_query(s: &AppState) -> Categories {
    effective_classes(s)
        .into_iter()
        .map(|class| {
            let value = class.to_json();
            let name = value
                .get("name")
                .and_then(serde_json::Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| item.as_str().map(str::to_string))
                        .collect::<Vec<_>>()
                })
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| vec!["Uncategorized".to_string()]);
            let rule = value
                .get("rule")
                .cloned()
                .unwrap_or_else(|| json!({"type":"none"}));
            (name, rule)
        })
        .collect()
}

fn prefer_known_hostnames(hosts: &[String]) -> Vec<String> {
    let known = hosts
        .iter()
        .filter(|host| host.as_str() != "unknown")
        .cloned()
        .collect::<Vec<_>>();
    if known.is_empty() {
        hosts.to_vec()
    } else {
        known
            .into_iter()
            .chain(
                hosts
                    .iter()
                    .filter(|host| host.as_str() == "unknown")
                    .cloned(),
            )
            .collect()
    }
}

fn sole_or_only_hostname(hosts: &[String]) -> Option<String> {
    let known = hosts
        .iter()
        .filter(|host| !host.is_empty() && host.as_str() != "unknown")
        .collect::<Vec<_>>();
    if known.len() == 1 {
        return Some((*known[0]).clone());
    }
    if hosts.len() == 1 {
        hosts.first().cloned()
    } else {
        None
    }
}

/// HTML date inputs produce `YYYY-MM-DD` strings upstream, and `new Date(str)`
/// parses that date-only form as UTC midnight rather than local midnight.
fn utc_date_field(value: Option<rune_kit::DateValue>) -> Option<chrono::DateTime<chrono::Utc>> {
    naive_date(value?)
        .and_then(|date| date.and_hms_opt(0, 0, 0))
        .map(|dt| dt.and_utc())
}

fn words_plan(
    core: &crate::model::CoreData,
    state: &State,
    server_url: &str,
    categories: Categories,
) -> Option<WordsPlan> {
    let start = utc_date_field(state.startdate.value())?;
    let stop = utc_date_field(state.stopdate.value())?;
    let host = state.hostname.as_str();
    let window_ids = buckets_window(&core.buckets, host);
    let afk_ids = buckets_afk(&core.buckets, host);
    let android_ids = buckets_android(&core.buckets, host);
    let base = BaseQueryParams {
        categories: Some(categories),
        filter_categories: vec![vec!["Uncategorized".to_string()]],
        bid_browsers_omitted: true,
        ..BaseQueryParams::default()
    };
    let canonical = if !window_ids.is_empty() && !afk_ids.is_empty() {
        let params = DesktopQueryParams {
            bid_window: window_ids[0].clone(),
            bid_afk: afk_ids[0].clone(),
            filter_afk: state.filter_afk,
            always_active_pattern: None,
            base,
        };
        canonical_events(CanonicalQueryParams::Desktop(&params))
    } else if !android_ids.is_empty() {
        let screentime = android_ids
            .iter()
            .find(|id| id.starts_with("aw-import-screentime"));
        let params = AndroidQueryParams {
            bid_android: screentime.unwrap_or(&android_ids[0]).clone(),
            is_ios: screentime.is_some(),
            keep_event_timestamps: false,
            base,
        };
        canonical_events(CanonicalQueryParams::Android(&params))
    } else {
        return Some(WordsPlan::NoActivityBuckets);
    };
    let query = format!(
        "{canonical}
RETURN = limit_events(sort_by_duration(events), 1000);"
    );
    let key = format!(
        "{server_url}|{}|{}|{query}",
        start.timestamp_millis(),
        stop.timestamp_millis()
    );
    Some(WordsPlan::Query(WordsRequest {
        key,
        server_url: server_url.to_string(),
        query,
        start,
        stop,
    }))
}

fn clear_words_request(state: &mut State, no_activity_buckets: bool) {
    state.words_loader.cancel();
    state.requested_key = None;
    state.words_key = None;
    state.events.clear();
    state.load_error = None;
    state.no_activity_buckets = no_activity_buckets;
}

/// Keep the canonical CategoryBuilder query on a worker. Inputs are part of
/// the request key, so control edits naturally invalidate the prior answer in
/// the same deep-watch manner as upstream's `queryOptions` watcher.
pub fn ensure_words(s: &mut AppState) {
    if !matches!(s.route, crate::routes::Route::CategoryBuilder) {
        return;
    }
    if s.pages.category_builder.hostname.is_empty() {
        let sole = s
            .core_ready()
            .map(|core| sole_or_only_hostname(&core.hostnames()))
            .flatten();
        if let Some(sole) = sole {
            s.pages.category_builder.hostname = sole;
        }
    }
    let Some(core) = s.core_ready() else {
        return;
    };
    if s.pages.category_builder.hostname.is_empty() {
        clear_words_request(&mut s.pages.category_builder, false);
        return;
    }
    let categories = classes_for_query(s);
    let Some(plan) = words_plan(core, &s.pages.category_builder, &s.server_url, categories) else {
        clear_words_request(&mut s.pages.category_builder, false);
        return;
    };
    let request = match plan {
        WordsPlan::NoActivityBuckets => {
            clear_words_request(&mut s.pages.category_builder, true);
            return;
        }
        WordsPlan::Query(request) => request,
    };
    if s.pages.category_builder.requested_key.as_deref() == Some(request.key.as_str()) {
        return;
    }
    let state = &mut s.pages.category_builder;
    state.no_activity_buckets = false;
    state.load_error = None;
    state.visible_count = 10;
    state.showing_word = None;
    state.requested_key = Some(request.key.clone());
    state.words_loader.request(request, |request| {
        let key = request.key.clone();
        let result = client_for(&request.server_url)
            .map_err(|err| err.to_string())
            .and_then(|client| {
                client
                    .query(&request.query, vec![(request.start, request.stop)])
                    .map_err(|err| err.to_string())
            })
            .and_then(|mut results| {
                results
                    .pop()
                    .ok_or_else(|| "query returned no timeperiods".to_string())
            })
            .and_then(|value| {
                serde_json::from_value::<Vec<aw_models::Event>>(value)
                    .map_err(|err| err.to_string())
            });
        (key, result)
    });
}

pub fn apply_words_answer(
    s: &mut AppState,
    key: String,
    result: Result<Vec<aw_models::Event>, String>,
) {
    let state = &mut s.pages.category_builder;
    if state.requested_key.as_deref() != Some(key.as_str()) {
        return;
    }
    state.words_key = Some(key);
    match result {
        Ok(events) => {
            state.events = events;
            state.load_error = None;
        }
        Err(_error) => {
            state.events.clear();
            // Upstream intentionally collapses all query failures into this
            // fixed retry prompt rather than exposing transport/parser details.
            state.load_error =
                Some("Could not load uncategorized words. Please try again.".to_string());
        }
    }
}

pub fn retry_words(s: &mut AppState) {
    let state = &mut s.pages.category_builder;
    state.requested_key = None;
    state.words_key = None;
    ensure_words(s);
}

/// Port of `util/categorization.ts` `findCommonPhrases`: words and dominant
/// bigrams in uncategorized event titles, weighted by duration.
fn find_common_phrases(events: &[aw_models::Event], ignored: &[String]) -> Vec<WordEntry> {
    let mut events = events.to_vec();
    // Android-style events have an app but no title; upstream falls back to
    // the app field there, which data_string handles per event below.
    events.sort_by_key(|event| event.timestamp);
    let uncategorized: Vec<_> = events;

    let split = regex::Regex::new(r"[\s\-,()\[\]/:]").unwrap();
    let mut words: HashMap<String, (f64, Vec<(String, String, f64)>, usize)> = HashMap::new();
    let mut bigrams: HashMap<String, (f64, usize, Vec<(String, String, f64)>)> = HashMap::new();
    let mut next_order = 0usize;
    for event in &uncategorized {
        let seconds = event_seconds(event);
        let text_of = {
            let title = data_string(event, "title").unwrap_or("");
            if title.is_empty() {
                data_string(event, "app").unwrap_or("").to_string()
            } else {
                title.to_string()
            }
        };
        // Keep empty split fields. Upstream splits on each separator without
        // collapsing runs, so `--` interrupts bigram chaining (`cargo test --workspace`
        // yields the `cargo test` bigram while `workspace` remains a standalone word).
        let parts: Vec<&str> = split.split(&text_of).collect();
        for part in &parts {
            if part.len() <= 2 || ignored.iter().any(|word| word == part) {
                continue;
            }
            let order = next_order;
            let entry = words.entry(part.to_string()).or_insert_with(|| {
                next_order += 1;
                (0.0, Vec::new(), order)
            });
            entry.0 += seconds;
            entry.1.push((
                data_string(event, "app").unwrap_or("").to_string(),
                text_of.clone(),
                seconds,
            ));
        }
        for index in 0..parts.len().saturating_sub(1) {
            let (w1, w2) = (parts[index], parts[index + 1]);
            if w1.len() <= 2 || w2.len() <= 2 {
                continue;
            }
            if ignored.iter().any(|word| word == w1 || word == w2) {
                continue;
            }
            let order = next_order;
            let entry = bigrams.entry(format!("{w1} {w2}")).or_insert_with(|| {
                next_order += 1;
                (0.0, order, Vec::new())
            });
            entry.0 += seconds;
            entry.2.push((
                data_string(event, "app").unwrap_or("").to_string(),
                text_of.clone(),
                seconds,
            ));
        }
    }

    // Promote bigrams dominating both constituent words (>50%).
    let original: HashMap<String, f64> = words.iter().map(|(w, e)| (w.clone(), e.0)).collect();
    for (bigram, (seconds, order, bigram_examples)) in &bigrams {
        let mut parts = bigram.splitn(2, ' ');
        let (w1, w2) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        let (Some(&d1), Some(&d2)) = (original.get(w1), original.get(w2)) else {
            continue;
        };
        if d1 <= 0.0 || d2 <= 0.0 {
            continue;
        }
        if seconds / d1 > 0.5 && seconds / d2 > 0.5 {
            words.insert(bigram.clone(), (*seconds, bigram_examples.clone(), *order));
            if let Some(entry) = words.get_mut(w1) {
                entry.0 -= seconds;
            }
            if let Some(entry) = words.get_mut(w2) {
                entry.0 -= seconds;
            }
        }
    }

    let ranks: HashMap<String, usize> = words
        .iter()
        .map(|(word, (_, _, order))| (word.clone(), *order))
        .collect();
    let mut entries: Vec<WordEntry> = words
        .into_iter()
        .filter(|(_, (seconds, _, _))| *seconds > 60.0)
        .map(|(word, (seconds, examples, _))| WordEntry {
            word,
            seconds,
            examples,
        })
        .collect();
    entries.sort_by(|a, b| {
        b.seconds
            .total_cmp(&a.seconds)
            .then_with(|| ranks.get(&a.word).cmp(&ranks.get(&b.word)))
    });
    entries
}

fn word_button(
    key: String,
    label: impl Into<String>,
    fill: rune::Color,
    border: rune::Color,
    text_color: rune::Color,
    hover_fill: rune::Color,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let label = label.into();
    el().key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .h(31.0)
        .px(8.0)
        .center()
        .radius(4.0)
        .border(1.0, border)
        .fill(fill)
        .hover_fill(hover_fill)
        .child(text(label).font(type_::LABEL).color(text_color))
        .on_press(on_press)
}

fn outline_button(
    key: String,
    label: impl Into<String>,
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    word_button(
        key,
        label,
        t.surface,
        rgb(52, 58, 64),
        rgb(52, 58, 64),
        t.surface_muted,
        on_press,
    )
}

fn modal_frame(title: &'static str, t: AwTheme, body: El, buttons: El) -> El {
    el().key("category-builder-modal-scrim")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(rune::Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.45,
        })
        .center()
        .child(
            col()
                .key("category-builder-modal")
                .w(500.0)
                .radius(6.0)
                .fill(t.surface)
                .border(1.0, t.border)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .justify_between()
                        .px(16.0)
                        .py(12.0)
                        .child(text(title).font(type_::H5).color(t.text))
                        .child(text("×").font(type_::H5).color(t.text_muted)),
                )
                .child(crate::shell::divider(t))
                .child(body)
                .child(crate::shell::divider(t))
                .child(buttons),
        )
}

fn modal_text_field(
    key: &'static str,
    label: &'static str,
    edit: &rune::TextEdit,
    access: impl Fn(&mut AppState) -> &mut rune::TextEdit + Copy + 'static,
    t: AwTheme,
) -> El {
    col()
        .w_full()
        .gap(4.0)
        .child(text(label).font(type_::LABEL).color(t.text))
        .child(
            el().key(key)
                .w_full()
                .radius(4.0)
                .border(1.0, t.border)
                .fill(t.surface)
                .px(8.0)
                .py(4.0)
                .child(
                    text_input(edit, type_::BODY)
                        .color(t.text)
                        .key(format!("{key}-input"))
                        .label(label)
                        .single_line()
                        .on_edit(rune::edit_access(access)),
                ),
        )
}

pub fn view(s: &AppState, _cx: &mut Cx<AppState>, t: AwTheme) -> El {
    let locale = crate::effective_locale(s);
    let locale = locale.as_str();
    let tr = |key: &'static str| crate::i18n::tr(locale, key);
    let st = &s.pages.category_builder;
    let ignored: Vec<String> = effective(s, "category_builder_ignored_words")
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|w| w.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let entries = find_common_phrases(&st.events, &ignored);
    let visible = entries.iter().take(st.visible_count).collect::<Vec<_>>();
    let has_more = entries.len() > st.visible_count;

    let hosts = s
        .core_ready()
        .map(|core| prefer_known_hostnames(&core.hostnames()))
        .unwrap_or_default();
    let hostname = if st.hostname.is_empty() {
        tr("ui.categoryBuilder.notSelected").to_string()
    } else {
        st.hostname.clone()
    };
    let date_label = |value: Option<rune_kit::DateValue>| {
        value
            .and_then(naive_date)
            .map(|date| date.format("%Y-%m-%d").to_string())
            .unwrap_or_default()
    };
    let start_label = date_label(st.startdate.value());
    let stop_label = date_label(st.stopdate.value());
    let loading = st.words_loader.is_pending()
        || (st.requested_key.is_some() && st.requested_key != st.words_key);
    let kit = Kit::neutral(false);
    let mut overlays = Vec::new();
    let host_options = hosts
        .iter()
        .map(|host| SelectOption::new(host.clone(), host.clone()))
        .collect::<Vec<_>>();
    let host_select = Select::options("category-builder-host-select", host_options)
        .current((!st.hostname.is_empty()).then_some(st.hostname.as_str()))
        .label(tr("ui.queryOptions.hostname"))
        .appearance(SelectAppearance::Field)
        .control_size(ControlSize::ExtraLarge)
        .width(330.0)
        .open_state(&st.host_select_state, |s: &mut AppState| {
            &mut s.pages.category_builder.host_select_state
        })
        .on_choose(|s: &mut AppState, id, _tx| {
            s.pages.category_builder.hostname = id.to_string();
        })
        .build(&kit, &mut overlays);

    let mut list = col().w_full();
    if entries.is_empty() {
        list = list.child(
            text(tr("ui.categoryBuilder.noWords"))
                .font(type_::BODY)
                .color(t.text)
                .w_full()
                .wrap(),
        );
    }
    for entry in &visible {
        let word = entry.word.clone();
        let word_for_create = entry.word.clone();
        let word_for_ignore = entry.word.clone();
        let word_for_show = entry.word.clone();
        let showing = st.showing_word.as_deref() == Some(entry.word.as_str());

        let mut word_row = row()
            .w_full()
            .center_y()
            .gap(4.0)
            .py(8.0)
            .child(
                text(format!(
                    "{} ({}s)",
                    entry.word,
                    entry.seconds.round() as i64
                ))
                .font(type_::BODY)
                .color(t.text)
                .grow(1.0)
                .shrink()
                .min_w(0.0),
            )
            .child(word_button(
                format!("create-{word}"),
                tr("ui.categoryBuilder.newRule"),
                rgb(40, 167, 69),
                rgb(40, 167, 69),
                rgb(255, 255, 255),
                rgb(33, 136, 56),
                move |s: &mut AppState, _tx: &mut Tx| {
                    let escaped = regex::escape(&word_for_create);
                    let st = &mut s.pages.category_builder;
                    st.editor.edit_name.replace_text(&word_for_create);
                    st.editor.edit_regex.replace_text(&escaped);
                    st.editor.edit_ignore_case = false;
                    st.creating_word = Some(word_for_create.clone());
                },
            ));
        // Append rule opens the same modal-style category picker as upstream.
        let append_control = col().child(word_button(
            format!("append-{word}"),
            tr("ui.categoryBuilder.appendRule"),
            rgb(255, 193, 7),
            rgb(255, 193, 7),
            rgb(33, 37, 41),
            rgb(224, 168, 0),
            {
                let word = word.clone();
                move |s: &mut AppState, _tx: &mut Tx| {
                    let st = &mut s.pages.category_builder;
                    st.append_open = if st.append_open.as_deref() == Some(word.as_str()) {
                        None
                    } else {
                        st.append_draft.replace_text(&regex::escape(&word));
                        st.append_category = None;
                        Some(word.clone())
                    };
                }
            },
        ));
        word_row = word_row.child(append_control);
        word_row = word_row
            .child(word_button(
                format!("ignore-{word}"),
                tr("ui.categoryBuilder.ignore"),
                rgb(108, 117, 125),
                rgb(108, 117, 125),
                rgb(255, 255, 255),
                rgb(90, 98, 104),
                move |s: &mut AppState, _tx: &mut Tx| {
                    let mut current: Vec<String> = effective(s, "category_builder_ignored_words")
                        .as_array()
                        .map(|items| {
                            items
                                .iter()
                                .filter_map(|w| w.as_str().map(str::to_string))
                                .collect()
                        })
                        .unwrap_or_default();
                    if !current.contains(&word_for_ignore) {
                        current.push(word_for_ignore.clone());
                        write_setting(s, "category_builder_ignored_words", json!(current));
                    }
                },
            ))
            .child(outline_button(
                format!("show-{word}"),
                if showing {
                    tr("ui.categoryBuilder.hideEvents")
                } else {
                    tr("ui.categoryBuilder.showEvents")
                },
                t,
                move |s: &mut AppState, _tx: &mut Tx| {
                    let st = &mut s.pages.category_builder;
                    st.showing_word = if st.showing_word.as_deref() == Some(word_for_show.as_str())
                    {
                        None
                    } else {
                        Some(word_for_show.clone())
                    };
                },
            ));
        list = list.child(word_row);

        if showing {
            let mut events_col = col().w_full().pl(4.0).pb(8.0);
            events_col = events_col.child(
                row()
                    .w_full()
                    .py(4.0)
                    .child(
                        text(tr("ui.categoryBuilder.titleColumn"))
                            .font(type_::SMALL)
                            .color(t.text)
                            .grow(1.0),
                    )
                    .child(
                        text(tr("ui.categoryBuilder.duration"))
                            .font(type_::SMALL)
                            .color(t.text),
                    ),
            );
            let mut grouped: HashMap<(String, String), f64> = HashMap::new();
            for (app, title, seconds) in &entry.examples {
                *grouped.entry((app.clone(), title.clone())).or_default() += seconds;
            }
            let mut grouped: Vec<_> = grouped.into_iter().collect();
            grouped.sort_by(|a, b| b.1.total_cmp(&a.1));
            for ((app, title), seconds) in grouped.iter().take(12) {
                let shown = if title.is_empty() {
                    app.clone()
                } else {
                    title.clone()
                };
                events_col = events_col.child(
                    row()
                        .w_full()
                        .py(3.0)
                        .child(
                            text(shown)
                                .font(type_::SMALL)
                                .color(t.text)
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0),
                        )
                        .child(
                            text(format!("{}s", seconds.round() as i64))
                                .font(type_::SMALL)
                                .color(t.text),
                        ),
                );
            }
            list = list.child(events_col).child(crate::shell::divider(t));
        }
    }
    if has_more {
        list = list.child(
            row()
                .w_full()
                .center_y()
                .mt(12.0)
                .child(
                    text(crate::i18n::interpolate(
                        tr("ui.categoryBuilder.showingWords"),
                        &[
                            ("shown", visible.len().to_string().as_str()),
                            ("total", entries.len().to_string().as_str()),
                        ],
                    ))
                    .font(type_::SMALL)
                    .color(t.text_muted)
                    .grow(1.0),
                )
                .child(outline_button(
                    "words-show-more".into(),
                    tr("extraViews.categoryBuilder.showMore"),
                    t,
                    |s: &mut AppState, _tx: &mut Tx| {
                        s.pages.category_builder.visible_count += 10;
                    },
                )),
        );
    }

    let mut page = page_card("page-category_builder", t)
        .gap(10.0)
        .child(page_title(tr("ui.categoryBuilder.title"), t))
        .child(
            text(tr("ui.categoryBuilder.intro"))
                .font(type_::BODY)
                .color(t.text)
                .w_full()
                .wrap(),
        )
        .child(
            row()
                .w_full()
                .items_start()
                .child(
                    col()
                        .grow(1.0)
                        .gap(1.0)
                        .child(
                            text(tr("search.options"))
                                .font(rune::tok::TextStyle::new(12.8, 700.0))
                                .color(t.text),
                        )
                        .child(
                            text(format!("{}: {hostname}", tr("ui.search.hostname")))
                                .font(type_::SMALL)
                                .color(t.text),
                        )
                        .child(
                            text(format!(
                                "{}: {} - {}",
                                tr("extraViews.categoryBuilder.range"),
                                start_label,
                                stop_label
                            ))
                            .font(type_::SMALL)
                            .color(t.text),
                        ),
                )
                .child(outline_button(
                    "category-builder-options".into(),
                    if st.show_options {
                        tr("extraViews.categoryBuilder.hideOptions")
                    } else {
                        tr("extraViews.categoryBuilder.showOptions")
                    },
                    t,
                    |s: &mut AppState, _tx: &mut Tx| {
                        s.pages.category_builder.show_options =
                            !s.pages.category_builder.show_options;
                    },
                )),
        );

    if st.show_options {
        page = page
            .child(crate::shell::divider(t))
            .child(text(tr("search.options")).font(type_::H5).color(t.text))
            .child(
                row()
                    .center_y()
                    .gap(10.0)
                    .child(
                        text(tr("ui.queryOptions.hostname"))
                            .font(type_::LABEL)
                            .color(t.text)
                            .w(90.0),
                    )
                    .child(host_select),
            )
            .child(
                row()
                    .center_y()
                    .gap(10.0)
                    .child(
                        text(tr("query.start"))
                            .font(type_::LABEL)
                            .color(t.text)
                            .w(90.0),
                    )
                    .child(
                        DateField::new(&st.startdate)
                            .key("category-builder-start-date")
                            .label(tr("query.start"))
                            .date_order(DateOrder::Dmy)
                            .width(Some(330.0))
                            .height(38.0)
                            .on_edit(|s: &mut AppState| &mut s.pages.category_builder.startdate)
                            .build(&kit, &mut overlays),
                    ),
            )
            .child(
                row()
                    .center_y()
                    .gap(10.0)
                    .child(
                        text(tr("query.end"))
                            .font(type_::LABEL)
                            .color(t.text)
                            .w(90.0),
                    )
                    .child(
                        DateField::new(&st.stopdate)
                            .key("category-builder-stop-date")
                            .label(tr("query.end"))
                            .date_order(DateOrder::Dmy)
                            .width(Some(330.0))
                            .height(38.0)
                            .on_edit(|s: &mut AppState| &mut s.pages.category_builder.stopdate)
                            .build(&kit, &mut overlays),
                    ),
            )
            .child(
                row()
                    .center_y()
                    .gap(10.0)
                    .child(
                        text(tr("ui.queryOptions.toggles"))
                            .font(type_::LABEL)
                            .color(t.text)
                            .w(90.0),
                    )
                    .child(
                        row()
                            .center_y()
                            .gap(6.0)
                            .key("category-builder-filter-afk")
                            .role("checkbox")
                            .focusable(true)
                            .press_on_return()
                            .cursor(Cursor::Pointer)
                            .child(
                                text(if st.filter_afk { "☑" } else { "☐" })
                                    .font(type_::BODY)
                                    .color(t.text),
                            )
                            .child(
                                text(tr("ui.queryOptions.excludeAfkHelp"))
                                    .font(type_::BODY)
                                    .color(t.text),
                            )
                            .on_press(|s: &mut AppState, _tx: &mut Tx| {
                                s.pages.category_builder.filter_afk =
                                    !s.pages.category_builder.filter_afk;
                            }),
                    ),
            );
    }

    let mut words_body = col().w_full();
    if loading {
        words_body = words_body.child(
            row()
                .center_y()
                .gap(6.0)
                .child(Spinner::new().size(16.0).color(t.text).build(&kit))
                .child(
                    text(tr("common.loading"))
                        .font(type_::BODY)
                        .color(t.text_muted),
                ),
        );
    } else if let Some(error) = &st.load_error {
        words_body = words_body
            .child(
                text(error.clone())
                    .font(type_::BODY)
                    .color(t.danger)
                    .w_full()
                    .wrap(),
            )
            .child(outline_button(
                "category-builder-retry".into(),
                tr("extraViews.categoryBuilder.retry"),
                t,
                |s: &mut AppState, _tx: &mut Tx| retry_words(s),
            ));
    } else if st.no_activity_buckets {
        words_body = words_body.child(
            text(tr("extraViews.categoryBuilder.noActivityBuckets"))
                .font(type_::BODY)
                .color(t.text_muted)
                .w_full()
                .wrap(),
        );
    } else if st.hostname.is_empty() {
        if hosts.iter().all(|host| host.is_empty()) {
            words_body = words_body.child(
                row()
                    .w_full()
                    .center_y()
                    .gap(4.0)
                    .child(
                        text(tr("extraViews.categoryBuilder.noHostPrefix"))
                            .font(type_::BODY)
                            .color(t.text_muted),
                    )
                    .child(
                        text(tr("extraViews.categoryBuilder.watcher"))
                            .font(type_::BODY)
                            .color(t.primary)
                            .cursor(Cursor::Pointer)
                            .key("category-builder-watcher-link")
                            .on_press(|_s: &mut AppState, tx: &mut Tx| {
                                let _ = tx.open_url(
                                    "https://docs.activitywatch.net/en/latest/watchers.html",
                                );
                            }),
                    )
                    .child(
                        text(tr("extraViews.categoryBuilder.noHostSuffix"))
                            .font(type_::BODY)
                            .color(t.text_muted),
                    ),
            );
        } else {
            words_body = words_body.child(
                text(tr("ui.categoryBuilder.selectHost"))
                    .font(type_::BODY)
                    .color(t.text_muted)
                    .w_full()
                    .wrap(),
            );
        }
    } else {
        words_body = words_body.child(list);
    }

    page = page
        .child(crate::shell::divider(t).mt(2.0))
        .child(
            text(crate::i18n::interpolate(
                tr("ui.categoryBuilder.commonWords"),
                &[("category", "Uncategorized")],
            ))
            .font(type_::H5)
            .color(t.text),
        )
        .child(words_body);

    // Upstream only shows the ignored-words controls once at least one word
    // has been ignored; the empty state has no extra chrome.
    if !ignored.is_empty() {
        let mut ignored_section = col().w_full().gap(4.0).mt(6.0);
        ignored_section = ignored_section.child(
            row()
                .center_y()
                .gap(8.0)
                .child(
                    text(crate::i18n::interpolate(
                        tr("extraViews.categoryBuilder.ignoredWords"),
                        &[("count", ignored.len().to_string().as_str())],
                    ))
                    .font(type_::SMALL)
                    .color(t.text_muted),
                )
                .child(
                    text(if st.show_ignored {
                        tr("extraViews.categoryBuilder.hide")
                    } else {
                        tr("extraViews.categoryBuilder.show")
                    })
                    .font(type_::LABEL)
                    .color(t.primary)
                    .key("toggle-ignored")
                    .cursor(Cursor::Pointer)
                    .on_press(|s: &mut AppState, _tx: &mut Tx| {
                        s.pages.category_builder.show_ignored =
                            !s.pages.category_builder.show_ignored;
                    }),
                )
                .child(
                    text(tr("extraViews.categoryBuilder.reset"))
                        .font(type_::LABEL)
                        .color(t.primary)
                        .key("reset-ignored")
                        .cursor(Cursor::Pointer)
                        .on_press(|s: &mut AppState, _tx: &mut Tx| {
                            s.pages.category_builder.show_ignored = false;
                            write_setting(s, "category_builder_ignored_words", json!([]));
                        }),
                ),
        );
        if st.show_ignored {
            for word in &ignored {
                let word = word.clone();
                ignored_section = ignored_section.child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(8.0)
                        .child(text(word.clone()).font(type_::BODY).color(t.text))
                        .child(spacer())
                        .child(outline_button(
                            format!("unignore-{word}"),
                            tr("extraViews.categoryBuilder.unignore"),
                            t,
                            move |s: &mut AppState, _tx: &mut Tx| {
                                let current: Vec<String> =
                                    effective(s, "category_builder_ignored_words")
                                        .as_array()
                                        .map(|items| {
                                            items
                                                .iter()
                                                .filter_map(|w| w.as_str().map(str::to_string))
                                                .collect()
                                        })
                                        .unwrap_or_default();
                                let next: Vec<String> =
                                    current.into_iter().filter(|w| w != &word).collect();
                                write_setting(s, "category_builder_ignored_words", json!(next));
                            },
                        )),
                );
            }
        }
        page = page.child(ignored_section);
    }

    if st.creating_word.is_some() {
        let editor = &st.editor;
        let mut body = col()
            .w_full()
            .gap(12.0)
            .px(16.0)
            .py(14.0)
            .child(modal_text_field(
                "category-builder-name",
                tr("ui.categoryEditor.name"),
                &editor.edit_name,
                |s: &mut AppState| &mut s.pages.category_builder.editor.edit_name,
                t,
            ))
            .child(modal_text_field(
                "category-builder-regex",
                tr("ui.categoryEditor.pattern"),
                &editor.edit_regex,
                |s: &mut AppState| &mut s.pages.category_builder.editor.edit_regex,
                t,
            ))
            .child(
                text(format!(
                    "{} {}",
                    if editor.edit_ignore_case {
                        "☑"
                    } else {
                        "☐"
                    },
                    tr("ui.categoryEditor.caseInsensitive")
                ))
                .font(type_::LABEL)
                .color(t.text)
                .key("category-builder-ignore-case")
                .cursor(Cursor::Pointer)
                .on_press(|s: &mut AppState, _tx: &mut Tx| {
                    let editor = &mut s.pages.category_builder.editor;
                    editor.edit_ignore_case = !editor.edit_ignore_case;
                }),
            );
        let pattern = editor.edit_regex.text.clone();
        if !valid_rule_regex(&pattern) {
            body = body.child(
                text(tr("settings.activePattern.invalid"))
                    .font(type_::SMALL)
                    .color(t.danger),
            );
        } else if regex_is_broad(&pattern) {
            body = body.child(
                text(tr("settings.activePattern.tooBroad"))
                    .font(type_::SMALL)
                    .color(t.warning),
            );
        }
        if !editor.status.is_empty() {
            body = body.child(
                text(editor.status.clone())
                    .font(type_::SMALL)
                    .color(t.danger),
            );
        }
        let buttons = row()
            .w_full()
            .justify_end()
            .gap(8.0)
            .px(16.0)
            .py(12.0)
            .child(outline_button(
                "category-builder-cancel".into(),
                "Cancel",
                t,
                |s: &mut AppState, _tx: &mut Tx| {
                    s.pages.category_builder.creating_word = None;
                },
            ))
            .child(word_button(
                "category-builder-save".into(),
                "Save",
                t.primary,
                t.primary,
                rgb(255, 255, 255),
                t.primary,
                |s: &mut AppState, _tx: &mut Tx| {
                    let locale = crate::effective_locale(s);
                    let server = effective_classes(s);
                    let editor = &mut s.pages.category_builder.editor;
                    let name = editor.edit_name.text.trim().to_string();
                    if name.is_empty() {
                        editor.status = "Name must not be empty".into();
                        return;
                    }
                    if !valid_rule_regex(&editor.edit_regex.text) {
                        editor.status =
                            crate::i18n::tr(&locale, "settings.activePattern.invalid").into();
                        return;
                    }
                    editor.ensure_loaded(server);
                    if let Some(classes) = &mut editor.classes {
                        if classes.iter().any(|cat| cat.name == [name.clone()]) {
                            editor.status = "A category with this name already exists".into();
                            return;
                        }
                        classes.push(crate::pages::settings::categories::CatEdit {
                            name: vec![name],
                            rule_none: false,
                            regex: editor.edit_regex.text.clone(),
                            ignore_case: editor.edit_ignore_case,
                            color: None,
                            extra_rule: serde_json::Map::new(),
                            extra_data: serde_json::Map::new(),
                        });
                        editor.dirty = true;
                        editor.status.clear();
                    }
                    save_classes(s);
                    s.pages.category_builder.creating_word = None;
                },
            ));
        page = page.child(modal_frame(
            tr("ui.categoryEditor.editTitle"),
            t,
            body,
            buttons,
        ));
    }

    if st.append_open.is_some() {
        let draft = st.append_draft.text.clone();
        let draft_valid = valid_rule_regex(&draft) && !draft.trim().is_empty();
        let mut options = col().w_full().gap(2.0);
        for cat in effective_classes(s) {
            let cat_label = cat.name.join(" > ");
            let cat_key = cat.key();
            let selected = st.append_category.as_deref() == Some(cat_key.as_str());
            options = options.child(
                el().key(format!("append-modal-{cat_key}"))
                    .role("button")
                    .label(cat_label.clone())
                    .focusable(true)
                    .focus_on_press()
                    .press_on_return()
                    .w_full()
                    .px(8.0)
                    .py(5.0)
                    .radius(3.0)
                    .cursor(Cursor::Pointer)
                    .fill(if selected { t.surface_muted } else { t.surface })
                    .hover_fill(t.surface_muted)
                    .child(text(cat_label).font(type_::BODY).color(t.text))
                    .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                        s.pages.category_builder.append_category = Some(cat_key.clone());
                    }),
            );
        }
        let mut body = col()
            .w_full()
            .gap(8.0)
            .px(16.0)
            .py(14.0)
            .child(
                text(tr("ui.categoryBuilder.rule"))
                    .font(type_::LABEL)
                    .color(t.text_muted),
            )
            .child(options)
            .child(modal_text_field(
                "category-builder-append-word",
                tr("ui.categoryBuilder.word"),
                &st.append_draft,
                |s: &mut AppState| &mut s.pages.category_builder.append_draft,
                t,
            ));
        if draft_valid {
            body = body.child(
                text(tr("ui.categoryBuilder.valid"))
                    .font(type_::SMALL)
                    .color(t.success),
            );
            if regex_is_broad(&draft) {
                body = body.child(
                    text(tr("extraViews.categoryBuilder.tooBroad"))
                        .font(type_::SMALL)
                        .color(t.warning),
                );
            }
        } else {
            body = body.child(
                text(tr("extraViews.categoryBuilder.invalid"))
                    .font(type_::SMALL)
                    .color(t.danger),
            );
        }
        if st.append_category.is_none() {
            body = body.child(
                text(tr("ui.categoryBuilder.categoryRequired"))
                    .font(type_::SMALL)
                    .color(t.danger),
            );
        }
        if !st.editor.status.is_empty() {
            body = body.child(
                text(st.editor.status.clone())
                    .font(type_::SMALL)
                    .color(t.danger),
            );
        }
        let buttons = row()
            .w_full()
            .justify_end()
            .gap(8.0)
            .px(16.0)
            .py(12.0)
            .child(outline_button(
                "append-modal-cancel".into(),
                "Cancel",
                t,
                |s: &mut AppState, _tx: &mut Tx| {
                    s.pages.category_builder.append_open = None;
                    s.pages.category_builder.append_category = None;
                },
            ))
            .child(word_button(
                "append-modal-save".into(),
                "Save",
                t.primary,
                t.primary,
                rgb(255, 255, 255),
                t.primary,
                |s: &mut AppState, _tx: &mut Tx| {
                    let pattern = s.pages.category_builder.append_draft.text.clone();
                    let selected = s.pages.category_builder.append_category.clone();
                    if pattern.trim().is_empty() || !valid_rule_regex(&pattern) {
                        let invalid = crate::i18n::tr(
                            &crate::effective_locale(s),
                            "extraViews.categoryBuilder.invalid",
                        );
                        s.pages.category_builder.editor.status = invalid.into();
                        return;
                    }
                    let Some(cat_key) = selected else {
                        let required = crate::i18n::tr(
                            &crate::effective_locale(s),
                            "ui.categoryBuilder.categoryRequired",
                        );
                        s.pages.category_builder.editor.status = required.into();
                        return;
                    };
                    let server = effective_classes(s);
                    let editor = &mut s.pages.category_builder.editor;
                    editor.ensure_loaded(server);
                    if let Some(classes) = &mut editor.classes {
                        if let Some(cat) = classes.iter_mut().find(|c| c.key() == cat_key) {
                            if cat.rule_none || cat.regex.is_empty() {
                                cat.rule_none = false;
                                cat.regex = pattern;
                            } else {
                                cat.regex = format!("{}|{}", cat.regex, pattern);
                            }
                            editor.dirty = true;
                            editor.status.clear();
                        }
                    }
                    save_classes(s);
                    s.pages.category_builder.append_open = None;
                    s.pages.category_builder.append_category = None;
                },
            ));
        page = page.child(modal_frame(
            tr("ui.categoryBuilder.appendRule"),
            t,
            body,
            buttons,
        ));
    }

    for overlay in overlays {
        page = page.child(overlay);
    }
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn category_builder_date_inputs_are_utc_midnight_like_upstream_date_strings() {
        let value = date_value(chrono::NaiveDate::from_ymd_opt(2026, 12, 10).unwrap());
        let parsed = utc_date_field(value).unwrap();
        assert_eq!(
            parsed.to_rfc3339(),
            "2026-12-10T00:00:00+00:00",
            "JavaScript parses date-only input strings as UTC midnight"
        );
    }

    #[test]
    fn category_builder_desktop_plan_matches_upstream_canonical_query() {
        let core = crate::fixtures::core_fixture();
        let mut state = State::default();
        state.hostname = "oracle-host".into();
        state.startdate.set_value(date_value(
            chrono::NaiveDate::from_ymd_opt(2026, 12, 9).unwrap(),
        ));
        state.stopdate.set_value(date_value(
            chrono::NaiveDate::from_ymd_opt(2026, 12, 11).unwrap(),
        ));
        let categories = vec![(
            vec!["Work".to_string()],
            json!({"type":"regex","regex":"code","ignore_case":true}),
        )];
        let Some(WordsPlan::Query(request)) =
            words_plan(&core, &state, "http://server", categories)
        else {
            panic!("fixture desktop buckets should produce a query plan");
        };
        assert!(
            request
                .query
                .contains("events = flood(query_bucket(\"aw-watcher-window_oracle-host\"));")
        );
        assert!(
            request
                .query
                .contains("not_afk = flood(query_bucket(\"aw-watcher-afk_oracle-host\"));")
        );
        assert!(
            request
                .query
                .contains("events = filter_period_intersect(events, not_afk);")
        );
        assert!(request.query.contains("events = categorize(events,"));
        assert!(
            request
                .query
                .contains("events = filter_keyvals(events, \"$category\", [[\"Uncategorized\"]]);")
        );
        assert!(
            request
                .query
                .ends_with("RETURN = limit_events(sort_by_duration(events), 1000);")
        );
        assert_eq!(request.start.to_rfc3339(), "2026-12-09T00:00:00+00:00");
        assert_eq!(request.stop.to_rfc3339(), "2026-12-11T00:00:00+00:00");
    }

    #[test]
    fn category_builder_without_activity_buckets_uses_upstream_empty_state() {
        let mut core = crate::fixtures::core_fixture();
        core.buckets.clear();
        let mut state = State::default();
        state.hostname = "oracle-host".into();
        assert!(matches!(
            words_plan(&core, &state, "http://server", Vec::new()),
            Some(WordsPlan::NoActivityBuckets)
        ));
    }

    #[test]
    fn category_builder_android_fallback_uses_screentime_and_title_merge() {
        let mut core = crate::fixtures::core_fixture();
        core.buckets.clear();
        for (id, kind) in [
            ("aw-watcher-android_oracle-host", "currentwindow"),
            ("aw-import-screentime_oracle-host", "app"),
        ] {
            core.buckets.insert(
                id.into(),
                aw_models::Bucket {
                    bid: None,
                    id: id.into(),
                    _type: kind.into(),
                    client: "test".into(),
                    hostname: "oracle-host".into(),
                    created: None,
                    data: serde_json::Map::new(),
                    metadata: aw_models::BucketMetadata::default(),
                    events: None,
                    last_updated: None,
                },
            );
        }
        let mut state = State::default();
        state.hostname = "oracle-host".into();
        let Some(WordsPlan::Query(request)) =
            words_plan(&core, &state, "http://server", Vec::new())
        else {
            panic!("screentime fallback should produce a query plan");
        };
        assert!(
            request
                .query
                .contains("query_bucket(\"aw-import-screentime_oracle-host\")")
        );
        assert!(
            request
                .query
                .contains("merge_events_by_keys(events, [\"app\", \"title\"])")
        );
    }
    #[test]
    fn category_builder_query_failure_uses_upstream_fixed_retry_copy() {
        let mut app = AppState::new("http://server".into());
        app.pages.category_builder.requested_key = Some("key".into());
        apply_words_answer(
            &mut app,
            "key".into(),
            Err("detailed transport failure".into()),
        );
        assert_eq!(
            app.pages.category_builder.load_error.as_deref(),
            Some("Could not load uncategorized words. Please try again.")
        );
    }
}
