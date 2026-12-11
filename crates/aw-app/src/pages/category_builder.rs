use std::collections::HashMap;

use crate::theme::awtype as type_;
use chrono::TimeZone;
use rune::{Cursor, Cx, El, TextEdit, Tx, col, el, row, spacer, text, text_input};
use serde_json::json;

use crate::AppState;
use crate::api::client_for;
use crate::model::{data_string, event_seconds};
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
}

impl Default for State {
    fn default() -> Self {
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
        }
    }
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

fn classes_for_query(s: &AppState) -> serde_json::Value {
    serde_json::Value::Array(
        effective_classes(s)
            .into_iter()
            .map(|class| {
                let value = class.to_json();
                json!([
                    value
                        .get("name")
                        .cloned()
                        .unwrap_or_else(|| json!(["Uncategorized"])),
                    value
                        .get("rule")
                        .cloned()
                        .unwrap_or_else(|| json!({"type":"none"}))
                ])
            })
            .collect(),
    )
}

/// Fetch the same canonical uncategorized events upstream queries: the selected
/// host's window events, AFK-filtered, categorized with the saved rules, and
/// restricted to Uncategorized over the yesterday-through-tomorrow date window.
fn canonical_uncategorized_events(s: &AppState) -> Option<Vec<aw_models::Event>> {
    let core = s.core_ready()?;
    let host = core
        .buckets
        .values()
        .map(|bucket| bucket.hostname.as_str())
        .find(|hostname| !hostname.is_empty() && *hostname != "unknown")?;
    let mut window = None;
    let mut afk = None;
    for bucket in core
        .buckets
        .values()
        .filter(|bucket| bucket.hostname == host)
    {
        if bucket._type == "currentwindow"
            && !bucket.id.starts_with("aw-watcher-android")
            && window.is_none()
        {
            window = Some(bucket.id.clone());
        }
        if bucket._type == "afkstatus" && afk.is_none() {
            afk = Some(bucket.id.clone());
        }
    }
    let window = window?;
    let afk = afk?;
    let today = chrono::Local::now().date_naive();
    let local_start = |date: chrono::NaiveDate| {
        date.and_hms_opt(0, 0, 0)
            .and_then(|naive| chrono::Local.from_local_datetime(&naive).single())
            .map(|dt| dt.with_timezone(&chrono::Utc))
    };
    let start = local_start(today - chrono::Duration::days(1))?;
    let stop = local_start(today + chrono::Duration::days(1))?;
    let categories = classes_for_query(s).to_string().replace("\\\\", "\\");
    let query = format!(
        "events = flood(query_bucket({window:?}));\nnot_afk = flood(query_bucket({afk:?}));\nnot_afk = filter_keyvals(not_afk, \"status\", [\"not-afk\"]);\nevents = filter_period_intersect(events, not_afk);\nevents = categorize(events, {categories});\nevents = filter_keyvals(events, \"$category\", [[\"Uncategorized\"]]);\nRETURN = events;"
    );
    let mut results = client_for(&s.server_url)
        .ok()?
        .query(&query, vec![(start, stop)])
        .ok()?;
    let value = results.pop()?;
    serde_json::from_value::<Vec<aw_models::Event>>(value).ok()
}

/// Port of `util/categorization.ts` `findCommonPhrases`: words and dominant
/// bigrams in uncategorized event titles, weighted by duration.
fn find_common_phrases(s: &AppState, ignored: &[String]) -> Vec<WordEntry> {
    let classes = effective_classes(s);
    let matchers: Vec<(Vec<String>, regex::Regex)> = classes
        .iter()
        .filter(|cat| !cat.rule_none && !cat.regex.is_empty() && cat.name[0] != "Uncategorized")
        .filter_map(|cat| {
            let pattern = if cat.ignore_case {
                format!("(?i){}", cat.regex)
            } else {
                cat.regex.clone()
            };
            regex::Regex::new(&pattern)
                .ok()
                .map(|re| (cat.name.clone(), re))
        })
        .collect();

    let Some(core) = s.core_ready() else {
        return Vec::new();
    };
    let mut events = canonical_uncategorized_events(s).unwrap_or_else(|| core.window_events());
    // Android-style events have an app but no title; upstream falls back to
    // the app field there, which data_string handles per event below.
    events.sort_by_key(|event| event.timestamp);

    // Only uncategorized events: nothing matching any category rule.
    let uncategorized: Vec<_> = events
        .into_iter()
        .filter(|event| {
            let app = data_string(event, "app").unwrap_or("");
            let title = data_string(event, "title").unwrap_or("");
            !matchers
                .iter()
                .any(|(_, re)| re.is_match(app) || re.is_match(title))
        })
        .collect();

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
    let entries = find_common_phrases(s, &ignored);
    let visible = entries.iter().take(st.visible_count).collect::<Vec<_>>();
    let has_more = entries.len() > st.visible_count;

    let hostname = s
        .core_ready()
        .and_then(|core| {
            core.buckets
                .values()
                .map(|bucket| bucket.hostname.as_str())
                .filter(|hostname| !hostname.is_empty() && *hostname != "unknown")
                .next()
        })
        .unwrap_or(tr("ui.categoryBuilder.notSelected"))
        .to_string();
    let today = chrono::Utc::now().date_naive();
    let start = today - chrono::Duration::days(1);
    let stop = today + chrono::Duration::days(1);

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
                                start.format("%Y-%m-%d"),
                                stop.format("%Y-%m-%d")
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
        page = page.child(crate::shell::divider(t)).child(
            text("Query options are fixed to the recent two-day window in this port.")
                .font(type_::LABEL)
                .color(t.text_muted),
        );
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
        .child(list);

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
                        editor.status = crate::i18n::tr(&locale, "settings.activePattern.invalid").into();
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

    page
}
