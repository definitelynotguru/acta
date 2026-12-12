use std::collections::HashMap;

use crate::theme::awtype as type_;
use rune::{Cursor, Cx, El, Key, Latest, TextEdit, Tx, col, el, row, spacer, text, text_input};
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
    CatEdit, CategoryDraft, CategoryUpdateError, EditorState, PALETTE, apply_category_update,
    effective, load_editor_state, next_class_id, regex_is_broad, save_classes, swatch_color,
    toggle_switch, valid_rule_regex, write_setting,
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
    /// Parent path chosen in the modal. Upstream's `None` option is the empty
    /// array, which is concatenated before the leaf name on submit.
    pub create_parent: Vec<String>,
    /// Whether the color field is inherited upstream-style. When false, the
    /// color picker is visible and an edited color is submitted explicitly.
    pub create_inherit_color: bool,
    pub create_parent_select_state: SelectState,
    pub create_rule_type_select_state: SelectState,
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
    /// Once bucket/settings loading has completed, upstream keeps the options
    /// button enabled for the component lifetime even if a later refresh fails.
    pub buckets_ready: bool,
    /// Retry was pressed while the shared core snapshot itself had failed.
    /// Upstream shows its loading state immediately while that reload is in flight.
    pub core_retry_pending: bool,
    /// Upstream awaits the category save and only then calls `fetchWords`.
    /// Writes are worker-backed here, so the refetch is deferred until the
    /// write answer has been applied to settings.
    pub refetch_after_save: bool,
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
            create_parent: Vec::new(),
            create_inherit_color: true,
            create_parent_select_state: SelectState::default(),
            create_rule_type_select_state: SelectState::default(),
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
            buckets_ready: false,
            core_retry_pending: false,
            refetch_after_save: false,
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
    events: Vec<aw_models::Event>,
}

/// Lodash `escapeRegExp`, used by upstream when pre-filling rule drafts. It
/// escapes a smaller set than `regex::escape`: in particular `-`, `/`, `:`,
/// `#`, `&` and `~` remain untouched.
fn lodash_escape_regexp(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(
            c,
            '\\' | '^' | '$' | '.' | '*' | '+' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '|'
        ) {
            escaped.push('\\');
        }
        escaped.push(c);
    }
    escaped
}

/// Upstream `validateRegex` rejects exactly the empty string before compiling;
/// whitespace is a valid regex there. `valid_rule_regex` alone treats empty as
/// the category editor's valid `none` shorthand, so modal drafts need this
/// stricter form.
fn valid_nonempty_rule_regex(pattern: &str) -> bool {
    !pattern.is_empty() && valid_rule_regex(pattern)
}

fn category_path_key(name: &[String]) -> String {
    // Upstream compares category values as deep arrays. JSON encoding keeps
    // segment boundaries exact even when a segment contains the control
    // separator used by the tree editor's internal `CatEdit::key` shorthand.
    serde_json::to_string(name).unwrap_or_default()
}

fn sorted_category_select_entries(
    mut classes: Vec<crate::pages::settings::categories::CatEdit>,
) -> Vec<crate::pages::settings::categories::CatEdit> {
    // upstream `allCategoriesSelect` first `uniqBy`s JSON-encoded paths, then
    // `_.sortBy(entries, 'text')` using the `A > B` display path.
    let mut seen = std::collections::HashSet::new();
    classes.retain(|cat| seen.insert(serde_json::to_string(&cat.name).unwrap_or_default()));
    classes.sort_by(|a, b| {
        let a = a.name.join(" > ").encode_utf16().collect::<Vec<_>>();
        let b = b.name.join(" > ").encode_utf16().collect::<Vec<_>>();
        // JavaScript string comparison orders UTF-16 code units, not Unicode
        // scalar values; this matters across the BMP boundary.
        a.cmp(&b)
    });
    classes
}

fn effective_classes(s: &AppState) -> Vec<crate::pages::settings::categories::CatEdit> {
    // Upstream CategoryBuilder always works with the category store's merged
    // active sets after `load()`, including synthesized parent rows. The legacy
    // flat setting is only the fallback inside that loader, not a parallel
    // interpretation.
    load_editor_state(s).classes
}

fn rule_type_is_null(class: &crate::pages::settings::categories::CatEdit) -> bool {
    // categories.rs represents upstream's in-memory `rule.type === null` with
    // this internal marker; unlike an explicit `none` rule, null rows are
    // omitted from `classes_for_query` entirely.
    class
        .extra_rule
        .get("_activitywatch_rune_generated_parent")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
}

fn categories_for_query(classes: Vec<crate::pages::settings::categories::CatEdit>) -> Categories {
    classes
        .into_iter()
        .filter(|class| !rule_type_is_null(class))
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
            let mut rule = value
                .get("rule")
                .cloned()
                .unwrap_or_else(|| json!({"type":"none"}));
            // upstream `classes_for_query` sends a blank regex as `none` so
            // every server implementation treats it as unmatchable.
            if !class.rule_none && class.regex.is_empty() {
                rule = json!({"type":"none"});
            }
            (name, rule)
        })
        .collect()
}

fn classes_for_query(s: &AppState) -> Categories {
    categories_for_query(effective_classes(s))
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
    // fetchWords first applies `hosts.filter(Boolean)`, then accepts either
    // the sole known host or the sole legacy host (which may be "unknown").
    let present = hosts
        .iter()
        .filter(|host| !host.is_empty())
        .collect::<Vec<_>>();
    let known = present
        .iter()
        .filter(|host| host.as_str() != "unknown")
        .collect::<Vec<_>>();
    if known.len() == 1 {
        return Some((**known[0]).clone());
    }
    if present.len() == 1 {
        Some((*present[0]).clone())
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
    let class_write_settled = {
        let editor = &s.pages.category_builder.editor;
        s.pages.category_builder.refetch_after_save && !editor.classes_write_loader.is_busy()
    };
    if class_write_settled {
        // `mark_saved` clears the local tree only after a successful write.
        // A failed write leaves it dirty, and upstream does not refetch then.
        let saved_cleanly = s.pages.category_builder.editor.classes.is_none();
        let state = &mut s.pages.category_builder;
        state.refetch_after_save = false;
        if saved_cleanly {
            state.requested_key = None;
            state.words_key = None;
        }
    }
    let core_refresh_pending = s.force_refresh || s.core_loader.is_busy();
    let core_retry_settled = s.core_ready().is_some()
        || (matches!(s.core, crate::model::Load::Error(_)) && !core_refresh_pending);
    if core_retry_settled {
        s.pages.category_builder.core_retry_pending = false;
    }
    if s.core_ready().is_some() {
        s.pages.category_builder.buckets_ready = true;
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
    let core_failed = matches!(s.core, crate::model::Load::Error(_));
    let state = &mut s.pages.category_builder;
    state.requested_key = None;
    state.words_key = None;
    state.core_retry_pending = core_failed;
    // A normal upstream retry simply re-issues the query. When the shared core
    // snapshot itself failed (or never loaded), force that reload too because
    // this architecture does not retain the webui's independent bucket store.
    s.force_refresh = core_failed || !state.buckets_ready;
    ensure_words(s);
}

fn js_string_len(text: &str) -> usize {
    // JavaScript string.length counts UTF-16 code units. Rust `str::len`
    // counts bytes, which would incorrectly keep short non-ASCII words that
    // upstream filters out.
    text.encode_utf16().count()
}

/// Port of `util/categorization.ts` `findCommonPhrases`: words and dominant
/// bigrams in uncategorized event titles, weighted by duration.
fn find_common_phrases(events: &[aw_models::Event], ignored: &[String]) -> Vec<WordEntry> {
    let split = regex::Regex::new(r"[\s\-,()\[\]/:]").unwrap();
    let mut words: HashMap<String, (f64, Vec<aw_models::Event>, usize)> = HashMap::new();
    let mut bigrams: HashMap<String, (f64, usize, Vec<aw_models::Event>)> = HashMap::new();
    let mut next_order = 0usize;
    for event in events {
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
            if js_string_len(part) <= 2 || ignored.iter().any(|word| word == part) {
                continue;
            }
            let order = next_order;
            let entry = words.entry(part.to_string()).or_insert_with(|| {
                next_order += 1;
                (0.0, Vec::new(), order)
            });
            entry.0 += seconds;
            entry.1.push(event.clone());
        }
        for index in 0..parts.len().saturating_sub(1) {
            let (w1, w2) = (parts[index], parts[index + 1]);
            if js_string_len(w1) <= 2 || js_string_len(w2) <= 2 {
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
            entry.2.push(event.clone());
        }
    }

    // Promote bigrams dominating both constituent words (>50%). Iterate the
    // bigrams in first-seen order like a JavaScript Map. A promoted bigram is
    // appended to the word map at promotion time, not where its first example
    // occurred; that ordering is observable for equal-duration ties because
    // upstream's Array.sort is stable.
    let original: HashMap<String, f64> = words.iter().map(|(w, e)| (w.clone(), e.0)).collect();
    let mut ordered_bigrams: Vec<_> = bigrams.iter().collect();
    ordered_bigrams.sort_by_key(|(_, (_, order, _))| *order);
    for (bigram, (seconds, _, bigram_events)) in ordered_bigrams {
        let mut parts = bigram.splitn(2, ' ');
        let (w1, w2) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        let (Some(&d1), Some(&d2)) = (original.get(w1), original.get(w2)) else {
            continue;
        };
        if seconds / d1 > 0.5 && seconds / d2 > 0.5 {
            let order = next_order;
            next_order += 1;
            words.insert(bigram.clone(), (*seconds, bigram_events.clone(), order));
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
        .map(|(word, (seconds, events, _))| WordEntry {
            word,
            seconds,
            events,
        })
        .collect();
    entries.sort_by(|a, b| {
        b.seconds
            .total_cmp(&a.seconds)
            .then_with(|| ranks.get(&a.word).cmp(&ranks.get(&b.word)))
    });
    entries
}

fn open_create_rule_modal(s: &mut AppState, word: &str) {
    let escaped = lodash_escape_regexp(word);
    let server = effective_classes(s);
    let state = &mut s.pages.category_builder;
    state.editor.ensure_loaded(server);
    let mut created = CatEdit {
        id: None,
        name: vec![word.to_string()],
        rule_none: false,
        regex: escaped,
        ignore_case: false,
        color: None,
        extra_rule: serde_json::Map::new(),
        extra_data: serde_json::Map::new(),
    };
    if let Some(classes) = &mut state.editor.classes {
        let id = next_class_id(classes);
        created.id = Some(id);
        classes.push(created.clone());
        state.editor.dirty = true;
        state.editor.editing = Some(id);
    } else {
        state.editor.editing = None;
    }

    // Upstream's modal `resetModal` reads the just-added unsaved class. Its
    // name field is only the leaf; the parent is a separate select value.
    state.editor.edit_name = TextEdit::new(word);
    state.editor.edit_regex = TextEdit::new(created.regex.clone());
    state.editor.edit_rule_none = false;
    state.editor.edit_ignore_case = false;
    state.editor.edit_match_fields.clear();
    state.editor.edit_priority = TextEdit::new("");
    state.editor.edit_color = TextEdit::new("");
    state.editor.edit_inherit_score = true;
    state.editor.edit_score = TextEdit::new("");
    state.editor.status.clear();
    state.create_parent.clear();
    state.create_inherit_color = true;
    state.creating_word = Some(word.to_string());
}

fn create_rule_draft(state: &State) -> CategoryDraft {
    let mut name = state
        .create_parent
        .iter()
        .filter(|part| !part.is_empty())
        .cloned()
        .collect::<Vec<_>>();
    name.push(state.editor.edit_name.text.clone());
    let explicit_color = !state.create_inherit_color && !state.editor.edit_color.text.is_empty();
    let explicit_score = !state.editor.edit_inherit_score
        && !(state.editor.edit_score.text.is_empty() && state.editor.edit_score.is_pristine());
    CategoryDraft {
        name,
        rule_none: state.editor.edit_rule_none,
        regex: state.editor.edit_regex.text.clone(),
        ignore_case: state.editor.edit_ignore_case,
        color: explicit_color.then(|| state.editor.edit_color.text.clone()),
        select_keys: {
            let mut unique = Vec::new();
            for key in &state.editor.edit_match_fields {
                if !key.is_empty() && !unique.iter().any(|existing| existing == key) {
                    unique.push(key.clone());
                }
            }
            unique
        },
        priority_input: state.editor.edit_priority.text.clone(),
        score_input: explicit_score.then(|| state.editor.edit_score.text.clone()),
        score_input_pristine: state.editor.edit_score.is_pristine(),
    }
}

fn create_rule_can_submit(state: &State) -> bool {
    if state.editor.edit_rule_none {
        return true;
    }
    valid_nonempty_rule_regex(&state.editor.edit_regex.text)
        && crate::pages::settings::categories::priority_from_input(&state.editor.edit_priority.text)
            .is_some()
}

fn submit_create_rule(s: &mut AppState) {
    let draft = create_rule_draft(&s.pages.category_builder);
    if !create_rule_can_submit(&s.pages.category_builder) {
        return;
    }
    let Some(id) = s.pages.category_builder.editor.editing else {
        return;
    };
    let locale = crate::effective_locale(s);
    let server = effective_classes(s);
    let editor = &mut s.pages.category_builder.editor;
    editor.ensure_loaded(server);
    let result = editor
        .classes
        .as_mut()
        .map(|classes| apply_category_update(classes, Some(id), &draft));
    match result {
        Some(Ok(())) => {
            editor.dirty = true;
            editor.status.clear();
        }
        Some(Err(CategoryUpdateError::InvalidRegex))
        | Some(Err(CategoryUpdateError::EmptyName))
        | Some(Err(CategoryUpdateError::InvalidPriority))
        | None => {
            return;
        }
        Some(Err(CategoryUpdateError::InvalidParent)) => {
            editor.status = "Invalid parent category".into();
            return;
        }
        Some(Err(CategoryUpdateError::NameCollision { path, descendant })) => {
            editor.status = if descendant {
                format!("A descendant would collide with {}", path.join(" > "))
            } else {
                crate::i18n::tr(&locale, "ui.categoryEditor.nameTaken").into()
            };
            return;
        }
    }
    save_classes(s);
    s.pages.category_builder.refetch_after_save = true;
    s.pages.category_builder.creating_word = None;
    s.pages.category_builder.editor.editing = None;
}

fn cancel_create_rule(s: &mut AppState) {
    let editor = &mut s.pages.category_builder.editor;
    // `createRuleCancel` calls categoryStore.load(), discarding the unsaved
    // class added when the modal opened (and any other unsaved category edit).
    editor.classes = None;
    editor.dirty = false;
    editor.editing = None;
    editor.status.clear();
    s.pages.category_builder.creating_word = None;
}

fn open_append_rule_modal(state: &mut State, word: &str) {
    state.append_draft.replace_text(&lodash_escape_regexp(word));
    // Upstream does not reset `append.category` when opening, cancelling or
    // completing this modal; the selection is component state and therefore
    // persists for the page.
    state.editor.status.clear();
    state.append_open = Some(word.to_string());
}

/// Port of upstream `showEvents`: group examples by the whole JSON `data`
/// object, sum durations inside each group, and keep first-seen group order.
/// Upstream uses `JSON.stringify(event.data)` as the key. Serde maps do not
/// retain source key insertion order, but serializing the map is the closest
/// canonical representation available at this seam and still keys on every
/// data field rather than just app/title.
fn grouped_event_rows(events: &[aw_models::Event]) -> Vec<(String, f64)> {
    let mut positions: HashMap<String, usize> = HashMap::new();
    let mut rows: Vec<(String, f64)> = Vec::new();
    for event in events {
        let key = serde_json::to_string(&event.data).unwrap_or_default();
        let seconds = event_seconds(event);
        if let Some(&index) = positions.get(&key) {
            rows[index].1 += seconds;
        } else {
            let title = data_string(event, "title").unwrap_or("");
            let app = data_string(event, "app").unwrap_or("");
            let shown = if title.is_empty() { app } else { title }.to_string();
            positions.insert(key, rows.len());
            rows.push((shown, seconds));
        }
    }
    rows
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
        .child(text(label).font(type_::label()).color(text_color))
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

fn link_button(
    key: String,
    label: impl Into<String>,
    t: AwTheme,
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
        .child(text(label).font(type_::label()).color(t.primary))
        .on_press(on_press)
}

fn disabled_outline_button(key: String, label: impl Into<String>, t: AwTheme) -> El {
    let label = label.into();
    el().key(key)
        .role("button")
        .label(label.clone())
        .disabled(true)
        .h(31.0)
        .px(8.0)
        .center()
        .radius(4.0)
        .border(1.0, rgb(52, 58, 64))
        .fill(t.surface)
        .child(text(label).font(type_::label()).color(rgb(52, 58, 64)))
}

/// Bootstrap modal OK button. When validation fails upstream sets
/// `ok-disabled`, leaving the primary colour in place but removing focus and
/// activation; mirror that rather than relying only on a handler-side guard.
fn primary_modal_button(
    key: String,
    label: impl Into<String>,
    t: AwTheme,
    enabled: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let label = label.into();
    let button = el()
        .key(key)
        .role("button")
        .label(label.clone())
        .h(31.0)
        .px(8.0)
        .center()
        .radius(4.0)
        .border(1.0, t.primary)
        .fill(t.primary)
        .child(text(label).font(type_::label()).color(rgb(255, 255, 255)));
    if enabled {
        button
            .focusable(true)
            .focus_on_press()
            .press_on_return()
            .cursor(Cursor::Pointer)
            .hover_fill(t.primary)
            .on_press(on_press)
    } else {
        button.disabled(true)
    }
}

fn submit_append_rule(s: &mut AppState) {
    let pattern = s.pages.category_builder.append_draft.text.clone();
    let selected = s.pages.category_builder.append_category.clone();
    if !valid_nonempty_rule_regex(&pattern) {
        return;
    }
    let Some(cat_key) = selected else {
        return;
    };
    let server = effective_classes(s);
    let editor = &mut s.pages.category_builder.editor;
    editor.ensure_loaded(server);
    if let Some(classes) = &mut editor.classes {
        if let Some(cat) = classes
            .iter_mut()
            .find(|c| category_path_key(&c.name) == cat_key)
        {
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
    s.pages.category_builder.refetch_after_save = true;
    s.pages.category_builder.append_open = None;
}

fn close_create_modal(s: &mut AppState) {
    cancel_create_rule(s);
}

fn close_append_modal(s: &mut AppState) {
    s.pages.category_builder.append_open = None;
}

fn modal_frame(
    title: &'static str,
    t: AwTheme,
    body: El,
    buttons: El,
    on_close: fn(&mut AppState),
) -> El {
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
                .modal(true, on_close)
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
                        .child(text(title).font(type_::h5()).color(t.text))
                        .child(
                            el().key("category-builder-modal-close")
                                .role("button")
                                .label("Close")
                                .focusable(true)
                                .focus_on_press()
                                .press_on_return()
                                .cursor(Cursor::Pointer)
                                .child(text("×").font(type_::h5()).color(t.text_muted))
                                .on_press(move |s: &mut AppState, _tx: &mut Tx| on_close(s)),
                        ),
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
    on_enter: Option<fn(&mut AppState)>,
    t: AwTheme,
) -> El {
    let mut input = text_input(edit, type_::body())
        .color(t.text)
        .key(format!("{key}-input"))
        .label(label)
        .single_line()
        .on_edit(rune::edit_access(access));
    if let Some(on_enter) = on_enter {
        input = input.on_input_key(move |s: &mut AppState, ev, _tx| {
            if ev.key == Key::Enter {
                on_enter(s);
                true
            } else {
                false
            }
        });
    }
    col()
        .w_full()
        .gap(4.0)
        .child(text(label).font(type_::label()).color(t.text))
        .child(
            el().key(key)
                .w_full()
                .radius(4.0)
                .border(1.0, t.border)
                .fill(t.surface)
                .px(8.0)
                .py(4.0)
                .child(input),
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
    let loading = matches!(s.core, crate::model::Load::Loading)
        || st.core_retry_pending
        || st.words_loader.is_busy()
        || (st.requested_key.is_some() && st.requested_key != st.words_key);
    let core_error = matches!(s.core, crate::model::Load::Error(_));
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
    if entries.is_empty() && ignored.is_empty() {
        list = list.child(
            text(tr("ui.categoryBuilder.noWords"))
                .key("category-builder-no-words")
                .font(type_::body())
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
            .key(format!("word-row-{word}"))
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
                .font(type_::body())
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
                    open_create_rule_modal(s, &word_for_create);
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
                    open_append_rule_modal(&mut s.pages.category_builder, &word);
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
            let mut events_col = col()
                .key(format!("word-events-{word}"))
                .w_full()
                .pl(4.0)
                .pb(8.0);
            events_col = events_col.child(
                row()
                    .w_full()
                    .py(4.0)
                    .child(
                        text(tr("ui.categoryBuilder.titleColumn"))
                            .font(type_::small())
                            .color(t.text)
                            .grow(1.0),
                    )
                    .child(
                        text(tr("ui.categoryBuilder.duration"))
                            .font(type_::small())
                            .color(t.text),
                    ),
            );
            for (shown, seconds) in grouped_event_rows(&entry.events) {
                events_col = events_col.child(
                    row()
                        .w_full()
                        .py(3.0)
                        .child(
                            text(shown)
                                .font(type_::small())
                                .color(t.text)
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0),
                        )
                        .child(
                            text(format!("{}s", seconds.round() as i64))
                                .font(type_::small())
                                .color(t.text),
                        ),
                );
            }
            list = list
                .child(events_col)
                .child(crate::shell::divider(t).key(format!("word-divider-{word}")));
        }
    }
    if has_more {
        list = list.child(
            row()
                .key("category-builder-show-more")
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
                    .font(type_::small())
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

    let options_label = if st.show_options {
        tr("extraViews.categoryBuilder.hideOptions")
    } else {
        tr("extraViews.categoryBuilder.showOptions")
    };
    let options_button = if st.buckets_ready {
        outline_button(
            "category-builder-options".into(),
            options_label,
            t,
            |s: &mut AppState, _tx: &mut Tx| {
                s.pages.category_builder.show_options = !s.pages.category_builder.show_options;
            },
        )
    } else {
        // upstream disables the toggle until bucketsStore.ensureLoaded() has
        // completed for the first time.
        disabled_outline_button("category-builder-options".into(), options_label, t)
    };

    let mut page = page_card("page-category_builder", t)
        .gap(10.0)
        .child(page_title(tr("ui.categoryBuilder.title"), t))
        .child(
            text(tr("ui.categoryBuilder.intro"))
                .font(type_::body())
                .color(t.text)
                .w_full()
                .wrap()
                .mt(-2.0)
                .mb(6.0),
        )
        .child(
            row()
                .w_full()
                .items_start()
                .child(
                    col()
                        .grow(1.0)
                        .gap(0.0)
                        .child(
                            text(tr("search.options"))
                                .font(rune::tok::TextStyle::new(16.0, 700.0).lh(24.0))
                                .color(t.text),
                        )
                        .child(
                            text(format!("{}: {hostname}", tr("ui.search.hostname")))
                                .font(rune::tok::TextStyle::new(14.0, 400.0).lh(24.0))
                                .color(t.text),
                        )
                        .child(
                            text(format!(
                                "{}: {} - {}",
                                tr("extraViews.categoryBuilder.range"),
                                start_label,
                                stop_label
                            ))
                            .font(rune::tok::TextStyle::new(14.0, 400.0).lh(24.0))
                            .color(t.text),
                        ),
                )
                .child(options_button),
        );

    if st.show_options {
        page = page
            .child(crate::shell::divider(t))
            .child(text(tr("search.options")).font(type_::h5()).color(t.text))
            .child(
                row()
                    .center_y()
                    .gap(10.0)
                    .child(
                        text(tr("ui.queryOptions.hostname"))
                            .font(type_::label())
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
                            .font(type_::label())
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
                            .font(type_::label())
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
                            .font(type_::label())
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
                                    .font(type_::body())
                                    .color(t.text),
                            )
                            .child(
                                text(tr("ui.queryOptions.excludeAfkHelp"))
                                    .font(type_::body())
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
                .key("category-builder-words-loading")
                .center_y()
                .gap(6.0)
                .child(Spinner::new().size(16.0).color(t.text).build(&kit))
                .child(
                    text(tr("common.loading"))
                        .font(type_::body())
                        .color(t.text_muted),
                ),
        );
    } else if st.load_error.is_some() || core_error {
        let error = st.load_error.clone().unwrap_or_else(|| {
            // fetchWords collapses bucket/core loading failures into the same
            // fixed retry copy as query failures upstream.
            "Could not load uncategorized words. Please try again.".to_string()
        });
        words_body = words_body
            .child(
                text(error)
                    .key("category-builder-words-error")
                    .font(type_::body())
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
                .key("category-builder-no-activity-buckets")
                .font(type_::body())
                .color(t.text_muted)
                .w_full()
                .wrap(),
        );
    } else if st.hostname.is_empty() {
        if hosts.iter().all(|host| host.is_empty()) {
            words_body = words_body.child(
                row()
                    .key("category-builder-no-host")
                    .w_full()
                    .center_y()
                    .gap(4.0)
                    .child(
                        text(tr("extraViews.categoryBuilder.noHostPrefix"))
                            .font(type_::body())
                            .color(t.text_muted),
                    )
                    .child(
                        text(tr("extraViews.categoryBuilder.watcher"))
                            .font(type_::body())
                            .color(t.primary)
                            .key("category-builder-watcher-link")
                            .role("link")
                            .label(tr("extraViews.categoryBuilder.watcher"))
                            .focusable(true)
                            .focus_on_press()
                            .press_on_return()
                            .cursor(Cursor::Pointer)
                            .on_press(|_s: &mut AppState, tx: &mut Tx| {
                                let _ = tx.open_url(
                                    "https://docs.activitywatch.net/en/latest/watchers.html",
                                );
                            }),
                    )
                    .child(
                        text(tr("extraViews.categoryBuilder.noHostSuffix"))
                            .font(type_::body())
                            .color(t.text_muted),
                    ),
            );
        } else {
            words_body = words_body.child(
                text(tr("ui.categoryBuilder.selectHost"))
                    .key("category-builder-select-host")
                    .font(type_::body())
                    .color(t.text_muted)
                    .w_full()
                    .wrap(),
            );
        }
    } else {
        words_body = words_body.child(list.key("category-builder-word-list"));
    }

    page = page
        .child(crate::shell::divider(t).mt(6.0))
        .child(
            text(crate::i18n::interpolate(
                tr("ui.categoryBuilder.commonWords"),
                &[("category", "Uncategorized")],
            ))
            .font(type_::h5())
            .color(t.text)
            .mt(6.0),
        )
        .child(words_body.mt(-2.0));

    // Upstream nests ignored-word controls inside the successful words branch:
    // they disappear while loading, after a load error, when no hostname is
    // selected and when the host has no activity buckets.
    let words_state_visible = !loading
        && st.load_error.is_none()
        && !core_error
        && !st.no_activity_buckets
        && !st.hostname.is_empty();
    if !ignored.is_empty() && words_state_visible {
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
                    .font(type_::small())
                    .color(t.text_muted),
                )
                .child(link_button(
                    "toggle-ignored".into(),
                    if st.show_ignored {
                        tr("extraViews.categoryBuilder.hide")
                    } else {
                        tr("extraViews.categoryBuilder.show")
                    },
                    t,
                    |s: &mut AppState, _tx: &mut Tx| {
                        s.pages.category_builder.show_ignored =
                            !s.pages.category_builder.show_ignored;
                    },
                ))
                .child(link_button(
                    "reset-ignored".into(),
                    tr("extraViews.categoryBuilder.reset"),
                    t,
                    |s: &mut AppState, _tx: &mut Tx| {
                        s.pages.category_builder.show_ignored = false;
                        write_setting(s, "category_builder_ignored_words", json!([]));
                        // Upstream refetches after reset because its
                        // fetched word map had already dropped ignored words.
                        retry_words(s);
                    },
                )),
        );
        if st.show_ignored {
            for word in &ignored {
                let word = word.clone();
                ignored_section = ignored_section.child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(8.0)
                        .child(text(word.clone()).font(type_::body()).color(t.text))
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
                                // Same refetch lifecycle as upstream's unignoreWord.
                                retry_words(s);
                            },
                        )),
                );
            }
        }
        page = page.child(ignored_section);
    }

    if st.creating_word.is_some() {
        let editor = &st.editor;
        let modal_classes = editor.visible_classes(s);
        let mut parent_options = vec![SelectOption::new("[]", tr("ui.categoryEditor.none"))];
        for cat in sorted_category_select_entries(modal_classes) {
            parent_options.push(SelectOption::new(
                category_path_key(&cat.name),
                cat.name.join(" > "),
            ));
        }
        let parent_key = category_path_key(&st.create_parent);
        let parent_select = Select::options("category-builder-create-parent", parent_options)
            .current(Some(parent_key.as_str()))
            .label(tr("ui.categoryEditor.parent"))
            .appearance(SelectAppearance::Field)
            .control_size(ControlSize::Large)
            .width(430.0)
            .open_state(&st.create_parent_select_state, |s: &mut AppState| {
                &mut s.pages.category_builder.create_parent_select_state
            })
            .on_choose(|s: &mut AppState, id, _tx| {
                if let Ok(path) = serde_json::from_str::<Vec<String>>(id) {
                    s.pages.category_builder.create_parent = path;
                }
            })
            .build(&kit, &mut overlays);

        let rule_type = if editor.edit_rule_none {
            "none"
        } else {
            "regex"
        };
        let rule_type_options = [
            SelectOption::new("none", tr("ui.categoryEditor.none")),
            SelectOption::new("regex", tr("ui.categoryEditor.regularExpression")),
        ];
        let rule_type_select =
            Select::options("category-builder-create-rule-type", &rule_type_options)
                .current(Some(rule_type))
                .label(tr("ui.categoryEditor.type"))
                .appearance(SelectAppearance::Field)
                .control_size(ControlSize::Large)
                .width(430.0)
                .open_state(&st.create_rule_type_select_state, |s: &mut AppState| {
                    &mut s.pages.category_builder.create_rule_type_select_state
                })
                .on_choose(|s: &mut AppState, id, _tx| {
                    s.pages.category_builder.editor.edit_rule_none = id == "none";
                })
                .build(&kit, &mut overlays);

        let mut body = col()
            .w_full()
            .gap(10.0)
            .px(16.0)
            .py(14.0)
            .child(modal_text_field(
                "category-builder-name",
                tr("ui.categoryEditor.name"),
                &editor.edit_name,
                |s: &mut AppState| &mut s.pages.category_builder.editor.edit_name,
                Some(submit_create_rule),
                t,
            ))
            .child(
                col()
                    .w_full()
                    .gap(4.0)
                    .child(
                        text(tr("ui.categoryEditor.parent"))
                            .font(type_::label())
                            .color(t.text),
                    )
                    .child(parent_select),
            )
            .child(crate::shell::divider(t))
            .child(
                text(tr("ui.categoryEditor.rule"))
                    .font(rune::tok::TextStyle::new(13.0, 700.0))
                    .color(t.text),
            )
            .child(
                col()
                    .w_full()
                    .gap(4.0)
                    .child(
                        text(tr("ui.categoryEditor.type"))
                            .font(type_::label())
                            .color(t.text),
                    )
                    .child(rule_type_select),
            );

        if !editor.edit_rule_none {
            body = body.child(modal_text_field(
                "category-builder-regex",
                tr("ui.categoryEditor.pattern"),
                &editor.edit_regex,
                |s: &mut AppState| &mut s.pages.category_builder.editor.edit_regex,
                Some(submit_create_rule),
                t,
            ));
            let pattern = editor.edit_regex.text.clone();
            let pattern_valid = valid_nonempty_rule_regex(&pattern);
            let mut validation = row().w_full().center_y().child(
                row()
                    .center_y()
                    .gap(8.0)
                    .child(toggle_switch(
                        "category-builder-ignore-case",
                        editor.edit_ignore_case,
                        t,
                        |s: &mut AppState, _tx: &mut Tx| {
                            let editor = &mut s.pages.category_builder.editor;
                            editor.edit_ignore_case = !editor.edit_ignore_case;
                        },
                    ))
                    .child(
                        text(tr("ui.categoryEditor.caseInsensitive"))
                            .font(type_::label())
                            .color(t.text),
                    ),
            );
            validation = validation.child(spacer());
            if !pattern_valid {
                validation = validation.child(
                    text(tr("settings.activePattern.invalid"))
                        .font(type_::small())
                        .color(t.danger),
                );
            } else if regex_is_broad(&pattern) {
                validation = validation.child(
                    text(tr("settings.activePattern.tooBroad"))
                        .font(type_::small())
                        .color(t.warning),
                );
            }
            body = body.child(validation);

            body = body.child(
                text(tr("ui.categoryEditor.matchFields"))
                    .font(type_::small())
                    .color(t.text_muted),
            );
            let mut fields = row().w_full().center_y().gap(12.0);
            for field in ["app", "title"] {
                let selected = editor.edit_match_fields.iter().any(|key| key == field);
                let field = field.to_string();
                fields = fields.child(
                    row()
                        .key(format!("category-builder-match-field-{field}"))
                        .center_y()
                        .gap(4.0)
                        .cursor(Cursor::Pointer)
                        .child(
                            text(if selected { "☑" } else { "☐" })
                                .font(type_::body())
                                .color(t.text),
                        )
                        .child(text(field.clone()).font(type_::body()).color(t.text))
                        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                            let fields = &mut s.pages.category_builder.editor.edit_match_fields;
                            if let Some(index) = fields.iter().position(|key| key == &field) {
                                fields.remove(index);
                            } else {
                                fields.push(field.clone());
                            }
                        }),
                );
            }
            body = body
                .child(fields)
                .child(
                    text(tr("ui.categoryEditor.matchFieldsHelp"))
                        .font(type_::small())
                        .color(t.text_muted)
                        .w_full()
                        .wrap(),
                )
                .child(modal_text_field(
                    "category-builder-priority",
                    tr("settings.categorization.priority"),
                    &editor.edit_priority,
                    |s: &mut AppState| &mut s.pages.category_builder.editor.edit_priority,
                    Some(submit_create_rule),
                    t,
                ))
                .child(
                    text(tr("settings.categorization.priorityDefault"))
                        .font(type_::small())
                        .color(t.text_muted),
                );
            if crate::pages::settings::categories::priority_from_input(&editor.edit_priority.text)
                .is_none()
            {
                body = body.child(
                    text(tr("settings.categorization.priorityInteger"))
                        .font(type_::small())
                        .color(t.danger),
                );
            }
        }

        body = body
            .child(crate::shell::divider(t))
            .child(
                text(tr("ui.categoryEditor.color"))
                    .font(rune::tok::TextStyle::new(13.0, 700.0))
                    .color(t.text),
            )
            .child(
                row()
                    .center_y()
                    .gap(8.0)
                    .child(toggle_switch(
                        "category-builder-inherit-color",
                        st.create_inherit_color,
                        t,
                        |s: &mut AppState, _tx: &mut Tx| {
                            let state = &mut s.pages.category_builder;
                            state.create_inherit_color = !state.create_inherit_color;
                        },
                    ))
                    .child(
                        text(tr("ui.categoryEditor.inheritColor"))
                            .font(type_::label())
                            .color(t.text),
                    ),
            );
        if !st.create_inherit_color {
            let mut palette_row = row().center_y().gap(5.0);
            for hex in PALETTE {
                let hex = *hex;
                let selected = editor.edit_color.text == hex;
                palette_row = palette_row.child(
                    el().key(format!("category-builder-swatch-{hex}"))
                        .size(18.0, 18.0)
                        .radius(4.0)
                        .fill(swatch_color(hex))
                        .border(
                            if selected { 2.0 } else { 1.0 },
                            if selected { t.text } else { t.border },
                        )
                        .cursor(Cursor::Pointer)
                        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                            s.pages.category_builder.editor.edit_color = TextEdit::new(hex);
                        }),
                );
            }
            body = body.child(palette_row).child(modal_text_field(
                "category-builder-color",
                tr("ui.categoryEditor.color"),
                &editor.edit_color,
                |s: &mut AppState| &mut s.pages.category_builder.editor.edit_color,
                Some(submit_create_rule),
                t,
            ));
        }

        body = body
            .child(crate::shell::divider(t))
            .child(
                text(tr("ui.categoryEditor.productivityScore"))
                    .font(rune::tok::TextStyle::new(13.0, 700.0))
                    .color(t.text),
            )
            .child(
                row()
                    .center_y()
                    .gap(8.0)
                    .child(toggle_switch(
                        "category-builder-inherit-score",
                        editor.edit_inherit_score,
                        t,
                        |s: &mut AppState, _tx: &mut Tx| {
                            let editor = &mut s.pages.category_builder.editor;
                            editor.edit_inherit_score = !editor.edit_inherit_score;
                        },
                    ))
                    .child(
                        text(tr("ui.categoryEditor.inheritScore"))
                            .font(type_::label())
                            .color(t.text),
                    ),
            );
        if !editor.edit_inherit_score {
            body = body.child(modal_text_field(
                "category-builder-score",
                tr("ui.categoryEditor.score"),
                &editor.edit_score,
                |s: &mut AppState| &mut s.pages.category_builder.editor.edit_score,
                Some(submit_create_rule),
                t,
            ));
        }

        if !editor.status.is_empty() {
            body = body.child(
                text(editor.status.clone())
                    .font(type_::small())
                    .color(t.danger),
            );
        }
        body = body.child(crate::shell::divider(t)).child(word_button(
            "category-builder-remove-created".into(),
            tr("ui.categoryEditor.remove"),
            rgb(220, 53, 69),
            rgb(220, 53, 69),
            rgb(255, 255, 255),
            rgb(200, 35, 51),
            |s: &mut AppState, _tx: &mut Tx| cancel_create_rule(s),
        ));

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
                |s: &mut AppState, _tx: &mut Tx| cancel_create_rule(s),
            ))
            .child(primary_modal_button(
                "category-builder-save".into(),
                "OK",
                t,
                create_rule_can_submit(st),
                |s: &mut AppState, _tx: &mut Tx| submit_create_rule(s),
            ));
        page = page.child(modal_frame(
            tr("ui.categoryEditor.editTitle"),
            t,
            body,
            buttons,
            close_create_modal,
        ));
    }

    if st.append_open.is_some() {
        let draft = st.append_draft.text.clone();
        let draft_valid = valid_nonempty_rule_regex(&draft);
        let mut options = col().w_full().gap(2.0);
        for cat in sorted_category_select_entries(effective_classes(s)) {
            let cat_label = cat.name.join(" > ");
            let cat_key = category_path_key(&cat.name);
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
                    .child(text(cat_label).font(type_::body()).color(t.text))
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
                    .font(type_::label())
                    .color(t.text_muted),
            )
            .child(options);
        // Bootstrap renders the select's invalid feedback inside its form
        // group, before the following word input and its pattern feedback.
        if st.append_category.is_none() {
            body = body.child(
                text(tr("ui.categoryBuilder.categoryRequired"))
                    .font(type_::small())
                    .color(t.danger),
            );
        }
        body = body.child(modal_text_field(
            "category-builder-append-word",
            tr("ui.categoryBuilder.word"),
            &st.append_draft,
            |s: &mut AppState| &mut s.pages.category_builder.append_draft,
            Some(submit_append_rule),
            t,
        ));
        if draft_valid {
            body = body.child(
                text(tr("ui.categoryBuilder.valid"))
                    .font(type_::small())
                    .color(t.success),
            );
            if regex_is_broad(&draft) {
                body = body.child(
                    text(tr("extraViews.categoryBuilder.tooBroad"))
                        .font(type_::small())
                        .color(t.warning),
                );
            }
        } else {
            body = body.child(
                text(tr("extraViews.categoryBuilder.invalid"))
                    .font(type_::small())
                    .color(t.danger),
            );
        }
        if !st.editor.status.is_empty() {
            body = body.child(
                text(st.editor.status.clone())
                    .font(type_::small())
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
                },
            ))
            .child(primary_modal_button(
                "append-modal-save".into(),
                "OK",
                t,
                draft_valid && st.append_category.is_some(),
                |s: &mut AppState, _tx: &mut Tx| submit_append_rule(s),
            ));
        page = page.child(modal_frame(
            tr("ui.categoryBuilder.appendRule"),
            t,
            body,
            buttons,
            close_append_modal,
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

    fn test_event(timestamp: &str, seconds: i64, data: serde_json::Value) -> aw_models::Event {
        aw_models::Event {
            id: None,
            timestamp: chrono::DateTime::parse_from_rfc3339(timestamp)
                .unwrap()
                .with_timezone(&chrono::Utc),
            duration: chrono::Duration::seconds(seconds),
            data: data.as_object().cloned().unwrap_or_default(),
        }
    }

    fn test_cat(path: &[&str]) -> crate::pages::settings::categories::CatEdit {
        crate::pages::settings::categories::CatEdit {
            name: path.iter().map(|part| part.to_string()).collect(),
            rule_none: true,
            regex: String::new(),
            ignore_case: false,
            color: None,
            extra_rule: serde_json::Map::new(),
            extra_data: serde_json::Map::new(),
            id: None,
        }
    }

    #[test]
    fn category_builder_escape_regexp_matches_lodash_not_rust_escape() {
        assert_eq!(lodash_escape_regexp("a-b/c:d#e&f~g"), "a-b/c:d#e&f~g");
        assert_eq!(
            lodash_escape_regexp(r"^$.+*?()[]{}|"),
            r"\^\$\.\+\*\?\(\)\[\]\{\}\|"
        );
    }

    #[test]
    fn category_builder_rule_modals_prefill_lodash_escaped_regex() {
        let mut app = AppState::new("http://server".into());
        open_create_rule_modal(&mut app, "a-b/c:d#e&f~g");
        let state = &mut app.pages.category_builder;
        assert_eq!(state.editor.edit_regex.text, "a-b/c:d#e&f~g");
        open_append_rule_modal(state, "a+b[test]");
        assert_eq!(state.append_draft.text, r"a\+b\[test\]");
    }

    #[test]
    fn category_builder_append_category_selection_survives_modal_close_and_reopen() {
        let mut state = State::default();
        state.append_category = Some("[\"Work\"]".into());
        open_append_rule_modal(&mut state, "first");
        state.append_open = None;
        open_append_rule_modal(&mut state, "second");
        assert_eq!(state.append_category.as_deref(), Some("[\"Work\"]"));
        assert_eq!(state.append_draft.text, "second");
    }

    #[test]
    fn category_builder_modal_regex_validation_rejects_only_empty_before_compile() {
        assert!(!valid_nonempty_rule_regex(""));
        assert!(
            valid_nonempty_rule_regex(" "),
            "upstream validateRegex treats whitespace as a compilable non-empty pattern"
        );
        assert!(!valid_nonempty_rule_regex("("));
    }

    #[test]
    fn category_builder_append_category_choices_are_sorted_by_display_path() {
        let sorted = sorted_category_select_entries(vec![
            test_cat(&["Zulu"]),
            test_cat(&["Alpha", "Child"]),
            test_cat(&["Alpha"]),
        ]);
        let labels = sorted
            .iter()
            .map(|cat| cat.name.join(" > "))
            .collect::<Vec<_>>();
        assert_eq!(labels, vec!["Alpha", "Alpha > Child", "Zulu"]);

        let sorted =
            sorted_category_select_entries(vec![test_cat(&["\u{ffff}"]), test_cat(&["\u{10000}"])]);
        assert_eq!(
            sorted[0].name[0], "\u{10000}",
            "JavaScript sorts UTF-16 surrogate halves before U+FFFF"
        );
    }

    #[test]
    fn category_builder_category_keys_preserve_segment_boundaries() {
        assert_ne!(
            category_path_key(&["a\u{1}b".to_string()]),
            category_path_key(&["a".to_string(), "b".to_string()])
        );
    }

    #[test]
    fn category_builder_words_keep_input_order_and_promoted_bigram_insertion_order() {
        let events = vec![
            test_event(
                "2026-12-10T00:00:02Z",
                61,
                json!({"app":"app","title":"alpha beta"}),
            ),
            test_event(
                "2026-12-10T00:00:01Z",
                61,
                json!({"app":"app","title":"gamma"}),
            ),
        ];
        let entries = find_common_phrases(&events, &[]);
        let words = entries
            .iter()
            .map(|entry| entry.word.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            words,
            vec!["gamma", "alpha beta"],
            "a promoted bigram is appended after words already present in the upstream Map"
        );
    }

    #[test]
    fn category_builder_word_length_uses_javascript_utf16_units() {
        let events = vec![test_event(
            "2026-12-10T00:00:00Z",
            61,
            json!({"app":"app","title":"éé éée"}),
        )];
        let words = find_common_phrases(&events, &[])
            .into_iter()
            .map(|entry| entry.word)
            .collect::<Vec<_>>();
        assert_eq!(words, vec!["éée"]);
    }

    #[test]
    fn category_builder_event_rows_group_by_full_data_in_first_seen_order() {
        let first = json!({"app":"app","title":"same","extra":1});
        let second = json!({"app":"app","title":"same"});
        let events = vec![
            test_event("2026-12-10T00:00:00Z", 30, first.clone()),
            test_event("2026-12-10T00:00:01Z", 100, second),
            test_event("2026-12-10T00:00:02Z", 5, first),
        ];
        let rows = grouped_event_rows(&events);
        assert_eq!(
            rows,
            vec![("same".to_string(), 35.0), ("same".to_string(), 100.0)],
            "same visible title but different complete data objects remain separate, without duration sorting"
        );
    }

    #[test]
    fn category_builder_event_rows_fall_back_to_app_for_empty_title() {
        let rows = grouped_event_rows(&[test_event(
            "2026-12-10T00:00:00Z",
            61,
            json!({"app":"android-app","title":""}),
        )]);
        assert_eq!(rows, vec![("android-app".to_string(), 61.0)]);
    }

    #[test]
    fn category_builder_append_choices_include_synthesized_parent_paths() {
        let mut app = AppState::new("http://server".into());
        app.pages.settings.overrides.insert(
            "classes".into(),
            json!([{"name":["Work","Child"],"rule":{"type":"regex","regex":"child"}}]),
        );
        let labels = sorted_category_select_entries(effective_classes(&app))
            .iter()
            .map(|cat| cat.name.join(" > "))
            .collect::<Vec<_>>();
        assert_eq!(labels, vec!["Work", "Work > Child"]);
    }

    #[test]
    fn category_builder_query_categories_drop_null_parents_and_blank_regexes() {
        let mut null_parent = test_cat(&["Work"]);
        null_parent
            .extra_rule
            .insert("_activitywatch_rune_generated_parent".into(), json!(true));
        let explicit_none = test_cat(&["Media"]);
        let mut blank_regex = test_cat(&["Blank"]);
        blank_regex.rule_none = false;
        let categories = categories_for_query(vec![null_parent, explicit_none, blank_regex]);
        assert_eq!(
            categories,
            vec![
                (vec!["Media".to_string()], json!({"type":"none"})),
                (vec!["Blank".to_string()], json!({"type":"none"})),
            ]
        );
    }

    #[test]
    fn category_builder_legacy_empty_classes_stay_empty_like_upstream() {
        let mut app = AppState::new("http://server".into());
        app.pages
            .settings
            .overrides
            .insert("classes".into(), json!([]));
        assert!(
            effective_classes(&app).is_empty(),
            "an explicitly empty stored classes array is truthy in upstream and must not reinject defaults"
        );
    }

    #[test]
    fn category_builder_query_categories_use_active_sets_in_priority_order() {
        let mut app = AppState::new("http://server".into());
        app.pages.settings.overrides.insert(
            "category_sets".into(),
            json!([
                {
                    "id": "secondary",
                    "categories": [{"name":["Work"],"rule":{"type":"regex","regex":"secondary"}}],
                    "tombstones": []
                },
                {
                    "id": "primary",
                    "categories": [{"name":["Work"],"rule":{"type":"regex","regex":"primary"}}],
                    "tombstones": []
                }
            ]),
        );
        app.pages
            .settings
            .overrides
            .insert("active_set_ids".into(), json!(["primary", "secondary"]));
        let categories = classes_for_query(&app);
        assert_eq!(
            categories,
            vec![(
                vec!["Work".to_string()],
                json!({"type":"regex","regex":"primary"})
            )]
        );
    }

    #[test]
    fn category_builder_hostname_selection_matches_upstream_boolean_filtering() {
        let hosts = vec![String::new(), "unknown".to_string()];
        assert_eq!(sole_or_only_hostname(&hosts).as_deref(), Some("unknown"));
        let hosts = vec![String::new(), "one".to_string(), "two".to_string()];
        assert_eq!(sole_or_only_hostname(&hosts), None);
        let hosts = vec!["unknown".to_string(), "real".to_string()];
        assert_eq!(sole_or_only_hostname(&hosts).as_deref(), Some("real"));
    }

    #[test]
    fn category_builder_prefer_known_hostnames_keeps_unknown_last() {
        let hosts = vec!["unknown".to_string(), "real".to_string(), String::new()];
        assert_eq!(
            prefer_known_hostnames(&hosts),
            vec!["real".to_string(), String::new(), "unknown".to_string()],
            "upstream filters only the exact unknown pseudo-host out of the preferred prefix"
        );
    }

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
    fn category_builder_successful_rule_save_defers_then_invalidates_word_query() {
        let mut app = AppState::new("http://server".into());
        app.route = crate::routes::Route::CategoryBuilder;
        let state = &mut app.pages.category_builder;
        state.requested_key = Some("old".into());
        state.words_key = Some("old".into());
        state.refetch_after_save = true;
        state.editor.classes = None;
        ensure_words(&mut app);
        assert!(!app.pages.category_builder.refetch_after_save);
        assert_eq!(app.pages.category_builder.requested_key, None);
        assert_eq!(app.pages.category_builder.words_key, None);
    }

    #[test]
    fn category_builder_failed_rule_save_does_not_refetch_like_upstream_rejected_save() {
        let mut app = AppState::new("http://server".into());
        app.route = crate::routes::Route::CategoryBuilder;
        let state = &mut app.pages.category_builder;
        state.requested_key = Some("old".into());
        state.words_key = Some("old".into());
        state.refetch_after_save = true;
        state.editor.classes = Some(Vec::new());
        ensure_words(&mut app);
        assert!(!app.pages.category_builder.refetch_after_save);
        assert_eq!(
            app.pages.category_builder.requested_key.as_deref(),
            Some("old")
        );
    }

    #[test]
    fn category_builder_options_stay_enabled_after_first_bucket_load() {
        let mut app = AppState::new("http://server".into());
        app.route = crate::routes::Route::CategoryBuilder;
        app.pages.category_builder.hostname = "missing-host".into();
        assert!(!app.pages.category_builder.buckets_ready);
        app.core = crate::model::Load::Ready(crate::fixtures::core_fixture());
        ensure_words(&mut app);
        assert!(app.pages.category_builder.buckets_ready);
        app.core = crate::model::Load::Error("later refresh failed".into());
        ensure_words(&mut app);
        assert!(
            app.pages.category_builder.buckets_ready,
            "upstream bucketsReady is latched for the component lifetime"
        );
    }

    #[test]
    fn category_builder_retry_after_core_failure_shows_loading_until_refresh_settles() {
        let mut app = AppState::new("http://server".into());
        app.route = crate::routes::Route::CategoryBuilder;
        app.core = crate::model::Load::Error("connection refused".into());
        retry_words(&mut app);
        assert!(app.pages.category_builder.core_retry_pending);
        assert!(app.force_refresh);

        app.force_refresh = false;
        ensure_words(&mut app);
        assert!(!app.pages.category_builder.core_retry_pending);
    }

    #[test]
    fn category_builder_create_rule_draft_uses_parent_and_advanced_modal_fields() {
        let mut app = AppState::new("http://server".into());
        open_create_rule_modal(&mut app, "unsafe+word");
        let state = &mut app.pages.category_builder;
        state.create_parent = vec!["Work".into(), "Programming".into()];
        state.editor.edit_name.replace_text("Child");
        state.editor.edit_regex.replace_text("code|vim");
        state.editor.edit_ignore_case = true;
        state.editor.edit_match_fields = vec!["title".into(), "app".into(), "title".into()];
        state.editor.edit_priority.replace_text("7");
        state.create_inherit_color = false;
        state.editor.edit_color.replace_text("#123456");
        state.editor.edit_inherit_score = false;
        state.editor.edit_score.replace_text("8");
        state.editor.edit_score.mark_edited();

        let draft = create_rule_draft(&state);
        assert_eq!(draft.name, vec!["Work", "Programming", "Child"]);
        assert!(!draft.rule_none);
        assert_eq!(draft.regex, "code|vim");
        assert!(draft.ignore_case);
        assert_eq!(draft.color.as_deref(), Some("#123456"));
        assert_eq!(draft.select_keys, vec!["title", "app"]);
        assert_eq!(draft.priority_input, "7");
        assert_eq!(draft.score_input.as_deref(), Some("8"));
    }

    #[test]
    fn category_builder_create_rule_submit_appends_advanced_category_once() {
        let mut app = AppState::new("http://server".into());
        app.pages.settings.overrides.insert(
            "classes".into(),
            json!([{"name":["Work"],"rule":{"type":"regex","regex":"office"}}]),
        );
        open_create_rule_modal(&mut app, "child");
        app.pages.category_builder.create_parent = vec!["Work".into()];
        app.pages.category_builder.editor.edit_match_fields = vec!["title".into()];
        app.pages
            .category_builder
            .editor
            .edit_priority
            .replace_text("3");
        app.pages.category_builder.create_inherit_color = false;
        app.pages
            .category_builder
            .editor
            .edit_color
            .replace_text("#123456");

        submit_create_rule(&mut app);
        let classes = app
            .pages
            .category_builder
            .editor
            .classes
            .as_ref()
            .expect("local category edit");
        let created = classes
            .iter()
            .filter(|cat| cat.name == vec!["Work".to_string(), "child".to_string()])
            .collect::<Vec<_>>();
        assert_eq!(created.len(), 1);
        assert_eq!(created[0].regex, "child");
        assert_eq!(created[0].select_keys(), Some(vec!["title".to_string()]));
        assert_eq!(created[0].priority(), Some(3));
        assert_eq!(created[0].color.as_deref(), Some("#123456"));
        assert!(app.pages.category_builder.creating_word.is_none());
        assert!(app.pages.category_builder.refetch_after_save);
    }

    #[test]
    fn category_builder_create_rule_none_type_strips_regex_only_fields() {
        let mut app = AppState::new("http://server".into());
        app.pages
            .settings
            .overrides
            .insert("classes".into(), json!([]));
        open_create_rule_modal(&mut app, "parent");
        app.pages.category_builder.editor.edit_rule_none = true;
        app.pages
            .category_builder
            .editor
            .edit_regex
            .replace_text("(");
        app.pages
            .category_builder
            .editor
            .edit_priority
            .replace_text("not-a-number");
        app.pages.category_builder.editor.edit_match_fields = vec!["title".into()];

        submit_create_rule(&mut app);
        let classes = app
            .pages
            .category_builder
            .editor
            .classes
            .as_ref()
            .expect("local category edit");
        assert_eq!(classes.len(), 1);
        assert!(classes[0].rule_none);
        assert!(classes[0].regex.is_empty());
        assert!(!classes[0].extra_rule.contains_key("priority"));
        assert!(!classes[0].extra_rule.contains_key("select_keys"));
        assert!(app.pages.category_builder.creating_word.is_none());
    }

    #[test]
    fn category_builder_create_rule_invalid_regex_priority_keeps_modal_open() {
        let mut app = AppState::new("http://server".into());
        app.pages
            .settings
            .overrides
            .insert("classes".into(), json!([]));
        open_create_rule_modal(&mut app, "child");
        app.pages
            .category_builder
            .editor
            .edit_priority
            .replace_text("1.5");

        submit_create_rule(&mut app);
        assert!(app.pages.category_builder.creating_word.is_some());
        let classes = app
            .pages
            .category_builder
            .editor
            .classes
            .as_ref()
            .expect("unsaved pre-added class");
        assert_eq!(classes.len(), 1);
        assert_eq!(classes[0].regex, "child");
        assert!(!classes[0].extra_rule.contains_key("priority"));
        assert!(!app.pages.category_builder.refetch_after_save);
    }

    #[test]
    fn category_builder_create_rule_cancel_discards_without_touching_classes() {
        let mut app = AppState::new("http://server".into());
        app.pages
            .settings
            .overrides
            .insert("classes".into(), json!([]));
        open_create_rule_modal(&mut app, "child");
        cancel_create_rule(&mut app);
        assert!(app.pages.category_builder.creating_word.is_none());
        assert!(app.pages.category_builder.editor.classes.is_none());
        assert!(!app.pages.category_builder.editor.dirty);
    }

    fn create_modal_runtime() -> rune::Runtime<AppState> {
        let mut app = AppState::new("http://server".into());
        app.pages
            .settings
            .overrides
            .insert("classes".into(), json!([]));
        open_create_rule_modal(&mut app, "child");
        rune::Runtime::new(
            app,
            |s: &AppState, cx: &mut Cx<AppState>| view(s, cx, crate::theme::theme(false)),
            (900.0, 700.0),
            rune::Env::new(true, 1.0),
        )
    }

    fn key_event(key: rune::Key) -> rune::KeyEvent {
        rune::KeyEvent {
            key,
            mods: rune::Mods::default(),
        }
    }

    #[test]
    fn category_builder_create_modal_escape_cancels_like_upstream() {
        let mut rt = create_modal_runtime();
        rt.frame(0.0);
        assert!(rt.find("category-builder-modal").is_some());
        rt.key(key_event(rune::Key::Escape));
        for _ in 0..4 {
            rt.frame(0.016);
        }
        assert!(rt.find("category-builder-modal").is_none());
        assert!(rt.state.pages.category_builder.editor.classes.is_none());
    }

    #[test]
    fn category_builder_create_modal_outside_click_cancels_like_upstream() {
        let mut rt = create_modal_runtime();
        rt.frame(0.0);
        assert!(rt.find("category-builder-modal").is_some());
        rt.pointer_move(20.0, 20.0);
        rt.pointer_down(20.0, 20.0);
        rt.pointer_up(20.0, 20.0);
        for _ in 0..4 {
            rt.frame(0.016);
        }
        assert!(rt.find("category-builder-modal").is_none());
        assert!(rt.state.pages.category_builder.editor.classes.is_none());
    }

    #[test]
    fn category_builder_create_modal_enter_with_invalid_priority_stays_open() {
        let mut rt = create_modal_runtime();
        rt.state
            .pages
            .category_builder
            .editor
            .edit_priority
            .replace_text("1.5");
        rt.frame(0.0);
        rt.click("category-builder-name-input");
        rt.key(key_event(rune::Key::Enter));
        for _ in 0..4 {
            rt.frame(0.016);
        }
        assert!(rt.find("category-builder-modal").is_some());
        assert!(rt.state.pages.category_builder.creating_word.is_some());
        assert!(!rt.state.pages.category_builder.refetch_after_save);
    }

    #[test]
    fn category_builder_create_modal_parent_select_interaction_keeps_modal_open() {
        let mut rt = create_modal_runtime();
        rt.frame(0.0);
        rt.click("category-builder-create-parent-trigger");
        rt.frame(0.016);
        assert!(rt.find("category-builder-modal").is_some());
        rt.click(r#"category-builder-create-parent-option-["child"]"#);
        for _ in 0..4 {
            rt.frame(0.016);
        }
        assert!(rt.find("category-builder-modal").is_some());
        assert!(rt.state.pages.category_builder.creating_word.is_some());
        assert_eq!(rt.state.pages.category_builder.create_parent, vec!["child"]);
    }

    #[test]
    fn category_builder_create_modal_enter_submits_like_upstream() {
        let mut rt = create_modal_runtime();
        rt.frame(0.0);
        assert!(rt.find("category-builder-modal").is_some());
        rt.click("category-builder-name-input");
        rt.key(key_event(rune::Key::Enter));
        for _ in 0..4 {
            rt.frame(0.016);
        }
        assert!(rt.find("category-builder-modal").is_none());
        assert!(rt.state.pages.category_builder.refetch_after_save);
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
