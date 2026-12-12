//! Category tree editing, shared between the Categorization settings group
//! and the Category Builder page. Mirrors the upstream category store
//! (`stores/categories.ts`, `util/classes.ts`, `components/CategoryEditTree.vue`
//! and `components/CategoryEditModal.vue`): categories live in the server
//! setting `classes` as a flat list of `{name: [path], rule, data: {color}}`.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use crate::theme::awtype as type_;
use rune::{
    Color, Cursor, El, Icon, Key, Latest, TextEdit, Tx, col, el, icon, row, spacer, text,
    text_input,
};
use rune_kit::{
    ButtonMetrics, ControlSize, Kit, Select, SelectAppearance, SelectOption, SelectState,
};
use serde_json::{Value, json};

use crate::AppState;
use crate::pages::activity::tree::{CIRCLE_ICON, MINUS_SQUARE_ICON, PLUS_SQUARE_ICON};
use crate::theme::{AwTheme, rgb};

/// The synchronous inputs of one settings write, echoed back by its worker so
/// central polling can discard an answer that no longer belongs to the newest
/// user input even if it somehow survived `Latest` replacement.
#[derive(Clone, Debug, PartialEq)]
pub struct SettingWriteInput {
    pub server_url: String,
    pub key: String,
    pub value: Value,
    /// Additional keys written after the primary key in the same logical save.
    /// Category saves are a three-key settings transaction upstream
    /// (`category_sets`, `active_set_ids`, and legacy `classes`).
    pub additional_writes: Vec<(String, Value)>,
    /// Serialized local category tree used to detect whether the user moved
    /// on while a save was in flight. This can differ from the legacy wire
    /// `classes` value when multiple active sets filter inherited rows.
    pub editor_value: Option<Value>,
}

#[derive(Clone, Debug)]
pub struct SettingWriteAnswer {
    pub input: SettingWriteInput,
    pub result: Result<(), String>,
}

#[derive(Clone, Debug)]
pub struct CategoryImportAnswer {
    pub path: PathBuf,
    /// Optional category-set id followed by the imported categories. Legacy
    /// exports have no id and import into the effective class list directly;
    /// named exports first show upstream's replace/layer choice modal.
    pub result: Result<(Option<String>, Vec<CatEdit>), String>,
}

#[derive(Clone, Debug)]
pub struct CategoryExportAnswer {
    pub path: PathBuf,
    pub fingerprint: u64,
    pub result: Result<(), String>,
}

fn request_setting_write(loader: &Latest<SettingWriteAnswer>, input: SettingWriteInput) {
    loader.request(input, |input| {
        let result = crate::api::client_for(&input.server_url).and_then(|client| {
            for (key, value) in &input.additional_writes {
                client
                    .set_setting(key, value)
                    .map_err(|err| err.to_string())?;
            }
            client
                .set_setting(&input.key, &input.value)
                .map_err(|err| err.to_string())?;
            Ok(())
        });
        SettingWriteAnswer { input, result }
    });
}

fn uses_upstream_local_cache(key: &str) -> bool {
    // Upstream always mirrors theme and landingpage to localStorage because
    // they are needed before settings load; locale has its own immediate cache.
    matches!(key, "theme" | "landingpage" | "locale")
}

pub(crate) fn local_storage_value(value: &Value) -> String {
    match value {
        Value::String(value) => value.clone(),
        Value::Bool(value) => value.to_string(),
        Value::Number(value) => value.to_string(),
        other => serde_json::to_string(other).unwrap_or_else(|_| "null".into()),
    }
}

fn local_prefs() -> &'static std::sync::RwLock<rune::prefs::Prefs> {
    static PREFS: std::sync::OnceLock<std::sync::RwLock<rune::prefs::Prefs>> =
        std::sync::OnceLock::new();
    PREFS.get_or_init(|| std::sync::RwLock::new(rune::prefs::Prefs::open("net.activitywatch.rune")))
}

fn read_local_setting(key: &str) -> Option<Value> {
    if !uses_upstream_local_cache(key) {
        return None;
    }
    local_prefs()
        .read()
        .unwrap_or_else(|err| err.into_inner())
        .get::<String>(key)
        .filter(|raw| raw != "null")
        .map(Value::String)
}

pub(crate) fn write_local_setting(key: &str, value: &Value) {
    if uses_upstream_local_cache(key) {
        let _ = local_prefs()
            .write()
            .unwrap_or_else(|err| err.into_inner())
            .set(key, &local_storage_value(value));
    }
}

/// Write a settings key off the UI thread. Upstream settings writes are
/// optimistic, so the override is visible immediately; if the server write
/// fails, `apply_settings_write_answer` removes exactly this optimistic value
/// again. The override is not a rollback of a write that may already have
/// reached the server: it is only local presentation state.
pub fn write_setting(s: &mut AppState, key: &str, value: Value) {
    let input = SettingWriteInput {
        server_url: s.server_url.clone(),
        key: key.to_string(),
        value,
        additional_writes: Vec::new(),
        editor_value: None,
    };
    write_local_setting(&input.key, &input.value);
    if input.key == "requestTimeout" {
        crate::api::update_request_timeout_value(&input.value);
    }
    s.pages
        .settings
        .overrides
        .insert(input.key.clone(), input.value.clone());
    let editor = &mut s.pages.category_builder.editor;
    editor.pending_setting_write = Some(input.clone());
    request_setting_write(&editor.settings_write_loader, input);
}

/// The effective value of a settings key: optimistic override first, then
/// whatever the server last reported.
pub fn effective(s: &AppState, key: &str) -> Value {
    if let Some(value) = s.pages.settings.overrides.get(key) {
        return value.clone();
    }
    s.core_ready()
        .and_then(|core| core.settings.get(key).cloned())
        .or_else(|| read_local_setting(key))
        .unwrap_or(Value::Null)
}

pub fn effective_bool(s: &AppState, key: &str, default: bool) -> bool {
    effective(s, key).as_bool().unwrap_or(default)
}

pub fn effective_str<'a>(s: &'a AppState, key: &str, default: &'a str) -> String {
    effective(s, key)
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| default.to_string())
}

pub fn effective_f64(s: &AppState, key: &str, default: f64) -> f64 {
    effective(s, key).as_f64().unwrap_or(default)
}

/// Effective nested object field, e.g. `uncategorizedNotificationData.isEnabled`.
pub fn nested(s: &AppState, key: &str, inner: &str) -> Value {
    effective(s, key).get(inner).cloned().unwrap_or(Value::Null)
}

/// Patch one field of a nested object setting and write the whole object back.
pub fn write_nested(s: &mut AppState, key: &str, inner: &str, value: Value) {
    let mut object = effective(s, key);
    if !object.is_object() {
        object = json!({});
    }
    object[inner] = value;
    write_setting(s, key, object);
}

/// Internal marker for the in-memory `rule.type === null` parents upstream
/// synthesizes. It is never serialized: explicit `none` rules and regex rules
/// are both cleaned to their upstream wire shape instead.
const GENERATED_PARENT_RULE_MARKER: &str = "_activitywatch_rune_generated_parent";

fn generated_parent(path: &[String]) -> CatEdit {
    let mut extra_rule = serde_json::Map::new();
    extra_rule.insert(GENERATED_PARENT_RULE_MARKER.into(), json!(true));
    CatEdit {
        name: path.to_vec(),
        rule_none: true,
        regex: String::new(),
        ignore_case: false,
        color: None,
        extra_rule,
        extra_data: serde_json::Map::new(),
        id: None,
    }
}

/// Port of upstream `isEmptyCategoryParent`: only a generated `null`-rule
/// parent with no stored metadata may be silently replaced by a move.
pub fn is_empty_category_parent(cat: &CatEdit) -> bool {
    cat.rule_none
        && cat
            .extra_rule
            .get(GENERATED_PARENT_RULE_MARKER)
            .and_then(Value::as_bool)
            .unwrap_or(false)
        && cat.color.is_none()
        && cat.extra_data.values().all(Value::is_null)
}

#[derive(Clone, Debug)]
pub struct CatEdit {
    /// Runtime-only numeric identity, assigned positionally by `assign_ids`
    /// when classes are loaded (the port of upstream `assignIds`). Updates and
    /// removals find categories by this id, so duplicate identical paths stay
    /// independently addressable. It is never serialized: `to_json` omits it
    /// and `from_json` never reads it, matching upstream where ids are
    /// reassigned on every load and carry no persistent meaning.
    pub id: Option<i64>,
    pub name: Vec<String>,
    /// `rule.type` is "none"/null: the category matches nothing by itself.
    pub rule_none: bool,
    pub regex: String,
    pub ignore_case: bool,
    pub color: Option<String>,
    /// Rule fields not represented by first-class struct members (`priority`,
    /// `select_keys`, `weight` and unknown upstream extensions). They round-trip
    /// according to the modal's submit rules so editing never silently strips data.
    pub extra_rule: serde_json::Map<String, Value>,
    /// Data fields besides color (`score`, `private`, ...), preserved for the
    /// same reason.
    pub extra_data: serde_json::Map<String, Value>,
}

// Upstream compares categories by value with `id` omitted
// (`_.omit(comparableCategory(c), 'id')` in `syncToPrimarySet`): the runtime
// id is identity, not content.
impl PartialEq for CatEdit {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
            && self.rule_none == other.rule_none
            && self.regex == other.regex
            && self.ignore_case == other.ignore_case
            && self.color == other.color
            && self.extra_rule == other.extra_rule
            && self.extra_data == other.extra_data
    }
}

/// Port of upstream `assignIds`: effective classes get sequential numeric
/// runtime ids in array order, overwriting whatever they had.
pub fn assign_ids(classes: &mut [CatEdit]) {
    for (index, cat) in classes.iter_mut().enumerate() {
        cat.id = Some(index as i64);
    }
}
/// The id upstream `addClass`/`updateClass` give an appended class:
/// `max(existing ids) + 1`, or 0 when the list is empty. Deletion holes are
/// never reused.
pub fn next_class_id(classes: &[CatEdit]) -> i64 {
    classes
        .iter()
        .filter_map(|cat| cat.id)
        .max()
        .map(|max| max + 1)
        .unwrap_or(0)
}

fn integer_json(value: &Value) -> Option<i64> {
    value.as_i64().or_else(|| {
        value.as_f64().and_then(|number| {
            if number.is_finite()
                && number.fract() == 0.0
                && number >= i64::MIN as f64
                && number <= i64::MAX as f64
            {
                Some(number as i64)
            } else {
                None
            }
        })
    })
}

impl CatEdit {
    /// Explicit rule rank, mirroring upstream `categoryRank`'s
    /// `rule.priority ?? rule.weight` read (integer only).
    pub fn priority(&self) -> Option<i64> {
        // `rule.priority ?? rule.weight`: null and absent fall back; any other
        // present malformed value shadows weight.
        match self.extra_rule.get("priority") {
            Some(Value::Null) | None => self.extra_rule.get("weight").and_then(integer_json),
            Some(priority) => integer_json(priority),
        }
    }

    /// The modal's slightly different `priorityFromRule` legacy read: only an
    /// absent `priority` key falls back to weight; even present null does not.
    pub fn modal_priority(&self) -> Option<i64> {
        if self.extra_rule.contains_key("priority") {
            self.extra_rule.get("priority").and_then(integer_json)
        } else {
            self.extra_rule.get("weight").and_then(integer_json)
        }
    }

    /// The rule's `select_keys` in upstream normalized form: non-empty unique
    /// strings, or `None` (meaning all string event fields are matched).
    pub fn select_keys(&self) -> Option<Vec<String>> {
        let keys = self.extra_rule.get("select_keys")?.as_array()?;
        let mut unique: Vec<String> = Vec::new();
        for key in keys {
            if let Some(key) = key.as_str() {
                if !key.is_empty() && !unique.iter().any(|k| k == key) {
                    unique.push(key.to_string());
                }
            }
        }
        if unique.is_empty() {
            None
        } else {
            Some(unique)
        }
    }

    /// Productivity score stored in `data.score`, if any.
    pub fn score(&self) -> Option<&Value> {
        self.extra_data.get("score")
    }

    pub fn key(&self) -> String {
        self.name.join("\u{1}")
    }

    pub fn to_json(&self) -> Value {
        // Upstream `cleanCategory`: a `none` rule is exactly `{type: "none"}`;
        // every other rule field is stripped on save. Regex rules keep their
        // advanced fields (priority, select_keys, ...) round-tripping.
        let mut rule = if self.rule_none {
            serde_json::Map::new()
        } else {
            let mut rule = self.extra_rule.clone();
            rule.remove(GENERATED_PARENT_RULE_MARKER);
            rule
        };
        if self.rule_none {
            rule.insert("type".into(), json!("none"));
        } else {
            rule.insert("type".into(), json!("regex"));
            rule.insert("regex".into(), json!(self.regex));
            if self.ignore_case {
                rule.insert("ignore_case".into(), json!(true));
            } else {
                rule.remove("ignore_case");
            }
            // `normalizeSelectKeys`: empty/blank select_keys never reach the wire.
            let keys_ok = rule
                .get("select_keys")
                .and_then(Value::as_array)
                .map(|keys| {
                    keys.iter()
                        .any(|k| k.as_str().is_some_and(|s| !s.is_empty()))
                })
                .unwrap_or(false);
            if !keys_ok {
                rule.remove("select_keys");
            }
        }
        let mut data = self.extra_data.clone();
        if let Some(color) = &self.color {
            data.insert("color".into(), json!(color));
        } else {
            data.remove("color");
        }
        let mut cat = json!({ "name": self.name, "rule": Value::Object(rule) });
        if !data.is_empty() {
            cat["data"] = Value::Object(data);
        }
        cat
    }

    pub fn from_json(value: &Value) -> Option<CatEdit> {
        let name: Vec<String> = value
            .get("name")?
            .as_array()?
            .iter()
            .filter_map(|part| part.as_str().map(str::to_string))
            .collect();
        if name.is_empty() {
            return None;
        }
        let rule = value.get("rule").cloned().unwrap_or(Value::Null);
        let rule_type = rule.get("type").and_then(Value::as_str).unwrap_or("none");
        let rule_none = rule_type != "regex";
        let mut extra_rule = rule.as_object().cloned().unwrap_or_default();
        if rule.get("type").is_some_and(Value::is_null) {
            extra_rule.insert(GENERATED_PARENT_RULE_MARKER.into(), json!(true));
        }
        extra_rule.remove("type");
        extra_rule.remove("regex");
        extra_rule.remove("ignore_case");
        let mut extra_data = value
            .get("data")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        extra_data.remove("color");
        Some(CatEdit {
            name,
            rule_none,
            regex: rule
                .get("regex")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            ignore_case: rule
                .get("ignore_case")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            color: value
                .get("data")
                .and_then(|data| data.get("color"))
                .and_then(Value::as_str)
                .map(str::to_string),
            extra_rule,
            extra_data,
            id: None,
        })
    }
}

pub fn parse_classes(value: &Value) -> Vec<CatEdit> {
    value
        .as_array()
        .map(|items| items.iter().filter_map(CatEdit::from_json).collect())
        .unwrap_or_default()
}

/// The upstream default categories (`util/classes.ts` `defaultCategories`),
/// what "Restore defaults" restores.
pub fn default_classes() -> Vec<CatEdit> {
    let spec: &[(&[&str], Option<&str>, bool, Option<&str>)] = &[
        (
            &["Work"],
            Some("Google Docs|Google Sheets|libreoffice|ReText|TextEdit|^Pages$|Obsidian"),
            false,
            Some("#4ADE80"),
        ),
        (
            &["Work", "Programming"],
            Some(
                "GitHub|Stack Overflow|BitBucket|Gitlab|vim|Spyder|^kate$|Ghidra|Scite|iTerm|Visual Studio Code",
            ),
            false,
            None,
        ),
        (
            &["Work", "Programming", "ActivityWatch"],
            Some("ActivityWatch|aw-"),
            true,
            None,
        ),
        (&["Work", "Image"], Some("GIMP|Inkscape"), false, None),
        (&["Work", "Video"], Some("Kdenlive"), false, None),
        (&["Work", "Audio"], Some("Audacity"), false, None),
        (&["Work", "3D"], Some("Blender"), false, None),
        (&["Media"], None, false, Some("#F87171")),
        (
            &["Media", "Games"],
            Some("Minecraft|RimWorld"),
            false,
            Some("#FB923C"),
        ),
        (
            &["Media", "Video"],
            Some("YouTube|Plex|VLC"),
            false,
            Some("#F87171"),
        ),
        (
            &["Media", "Social Media"],
            Some("reddit|Facebook|Twitter|Instagram|devRant|LinkedIn|Hacker News"),
            true,
            Some("#FACC15"),
        ),
        (
            &["Media", "Music"],
            Some("Spotify|Deezer|Amazon Music"),
            true,
            Some("#A3E635"),
        ),
        (&["Comms"], None, false, Some("#67E8F9")),
        (
            &["Comms", "IM"],
            Some(
                "Messenger|Telegram|Signal|WhatsApp|Rambox|Slack|Riot|Element|Discord|Nheko|NeoChat|Mattermost|^Texts$",
            ),
            false,
            None,
        ),
        (
            &["Comms", "Email"],
            Some("Gmail|Thunderbird|mutt|alpine|Superhuman"),
            false,
            None,
        ),
        (&["Uncategorized"], None, false, Some("#CCC")),
    ];
    spec.iter()
        .map(|(path, regex, ignore_case, color)| {
            let mut extra_data = serde_json::Map::new();
            // Upstream ships a productivity score of 10 on Work.
            if *path == ["Work"] {
                extra_data.insert("score".into(), json!(10));
            }
            CatEdit {
                name: path.iter().map(|part| part.to_string()).collect(),
                rule_none: regex.is_none(),
                regex: regex.unwrap_or("").to_string(),
                ignore_case: *ignore_case,
                color: color.map(str::to_string),
                extra_rule: serde_json::Map::new(),
                extra_data,
                id: None,
            }
        })
        .collect()
}

fn classes_json(classes: &[CatEdit]) -> Value {
    json!(classes.iter().map(CatEdit::to_json).collect::<Vec<_>>())
}

fn export_fingerprint(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};

    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

/// Apply the newest ordinary settings write on the UI thread. `input` is part
/// of the answer deliberately: if it is not the input most recently prepared
/// synchronously by the event handler, the answer is stale and must not roll
/// back or reaffirm local state.
pub(crate) fn apply_settings_write_answer(s: &mut AppState, answer: SettingWriteAnswer) {
    let input = answer.input;
    if input.key == "aw-notify" {
        let locale = crate::effective_locale(s);
        let settings = &mut s.pages.settings;
        settings.notify_saving = false;
        match &answer.result {
            Ok(()) => {
                settings.notify_config = Some(input.value.clone());
                settings.notify_success = true;
                settings.notify_status.clear();
            }
            Err(err) => {
                settings.notify_success = false;
                settings.notify_status = crate::i18n::interpolate(
                    crate::i18n::tr(&locale, "settings.notifications.saveFailed"),
                    &[("error", err.as_str())],
                )
                .to_string();
            }
        }
    }
    if s.pages
        .category_builder
        .editor
        .pending_setting_write
        .as_ref()
        != Some(&input)
    {
        return;
    }
    s.pages.category_builder.editor.pending_setting_write = None;
    match answer.result {
        Ok(()) => {
            s.pages
                .settings
                .overrides
                .insert(input.key.clone(), input.value.clone());
        }
        Err(err) => {
            if s.pages.settings.overrides.get(&input.key) == Some(&input.value) {
                s.pages.settings.overrides.remove(&input.key);
            }
            log::warn!("failed to save setting {}: {err}", input.key);
        }
    }
}

/// Apply the newest category-tree save. The save itself remains pessimistic:
/// the rest of the app only sees the saved `classes` override after success.
/// If the user edited or discarded the tree while the write was in flight, the
/// successful answer is still recorded as the server value but does not mark
/// the newer local tree clean.
pub(crate) fn apply_classes_write_answer(s: &mut AppState, answer: SettingWriteAnswer) {
    let input = answer.input;
    if s.pages
        .category_builder
        .editor
        .pending_classes_write
        .as_ref()
        != Some(&input)
    {
        return;
    }
    s.pages.category_builder.editor.pending_classes_write = None;
    let locale = crate::effective_locale(s);
    let current_matches = s
        .pages
        .category_builder
        .editor
        .classes
        .as_ref()
        .is_some_and(|classes| {
            let expected = input.editor_value.as_ref().unwrap_or(&input.value);
            classes_json(classes) == *expected
        });
    match answer.result {
        Ok(()) => {
            s.pages
                .settings
                .overrides
                .insert(input.key.clone(), input.value.clone());
            for (key, value) in &input.additional_writes {
                s.pages
                    .settings
                    .overrides
                    .insert(key.clone(), value.clone());
            }
            if current_matches {
                s.pages.category_builder.editor.mark_saved(&locale);
            }
        }
        Err(err) if current_matches => {
            // Keep the dirty local editor intact so the user can retry or
            // explicitly discard. This is the meaningful rollback state: the
            // failed write must never be presented as durable.
            let editor = &mut s.pages.category_builder.editor;
            editor.dirty = true;
            editor.status.clear();
            crate::browser_alert(format!("Failed to save categories: {err}"));
        }
        Err(_) => {
            // The user moved on while this write was in flight. The network
            // failure is stale for the editor now; never resurrect a discarded
            // tree or overwrite newer editing status with an older attempt.
        }
    }
}

fn valid_import_category(value: &Value) -> bool {
    let Some(object) = value.as_object() else {
        return false;
    };
    let valid_name = object
        .get("name")
        .and_then(Value::as_array)
        .is_some_and(|name| {
            !name.is_empty()
                && name
                    .iter()
                    .all(|segment| segment.as_str().is_some_and(|segment| !segment.is_empty()))
        });
    let Some(rule) = object.get("rule").and_then(Value::as_object) else {
        return false;
    };
    if !valid_name {
        return false;
    }
    match rule.get("type") {
        Some(Value::Null) => {}
        Some(rule_type) if rule_type.as_str() == Some("none") => {}
        Some(rule_type) if rule_type.as_str() == Some("regex") => {
            if !rule.get("regex").is_some_and(Value::is_string) {
                return false;
            }
        }
        _ => return false,
    }
    if rule.contains_key("ignore_case") && !rule["ignore_case"].is_boolean() {
        return false;
    }
    for field in ["priority", "weight"] {
        if let Some(number) = rule.get(field)
            && !number.is_null()
            && !number.is_number()
        {
            return false;
        }
    }
    if let Some(select_keys) = rule.get("select_keys")
        && !select_keys.is_null()
        && !select_keys
            .as_array()
            .is_some_and(|keys| keys.iter().all(|key| key.is_string()))
    {
        return false;
    }
    if let Some(data) = object.get("data") {
        let Some(data) = data.as_object() else {
            return false;
        };
        if let Some(color) = data.get("color")
            && !color.is_null()
            && !color.is_string()
        {
            return false;
        }
        if let Some(score) = data.get("score")
            && !score.is_null()
            && !score.is_number()
        {
            return false;
        }
    }
    true
}

/// Browser `shouldAttemptJsonImport` for a native path. Browsers infer
/// `File.type` from the OS/extension; `mime_guess` is the closest desktop
/// equivalent. Android's empty/octet-stream/text-plain cases intentionally
/// still attempt JSON parsing.
pub(crate) fn should_attempt_json_import(path: &std::path::Path) -> bool {
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    let file_type = mime.essence_str().to_ascii_lowercase();
    if file_type.starts_with("image/")
        || file_type.starts_with("video/")
        || file_type.starts_with("audio/")
    {
        return false;
    }
    if file_type == "application/json" || file_type == "text/json" || file_type.ends_with("+json") {
        return true;
    }
    if path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
    {
        return true;
    }
    file_type.is_empty() || file_type == "application/octet-stream" || file_type == "text/plain"
}

fn parse_import_file(
    path: &std::path::Path,
    locale: &str,
) -> Result<(Option<String>, Vec<CatEdit>), String> {
    let invalid =
        || crate::i18n::tr(locale, "settings.categorization.invalidImportFile").to_string();
    let parsed = std::fs::read_to_string(path)
        .map_err(|_| invalid())
        .and_then(|text| serde_json::from_str::<Value>(&text).map_err(|_| invalid()))?;
    let Some(items) = parsed.get("categories").and_then(Value::as_array) else {
        return Err(invalid());
    };
    if items.iter().any(|item| !valid_import_category(item)) {
        return Err(invalid());
    }
    let categories = items.iter().map(CatEdit::from_json).collect::<Vec<_>>();
    if categories.iter().any(Option::is_none) {
        return Err(invalid());
    }
    let id = parsed.get("id").and_then(Value::as_str).map(str::to_string);
    Ok((id, categories.into_iter().flatten().collect()))
}

pub(crate) fn apply_import_answer(s: &mut AppState, answer: CategoryImportAnswer) {
    if s.pages.category_builder.editor.pending_import_path.as_ref() != Some(&answer.path) {
        return;
    }
    s.pages.category_builder.editor.pending_import_path = None;
    match answer.result {
        Ok((Some(id), categories)) => {
            s.pages.category_builder.editor.pending_import_set = Some((id, categories));
        }
        Ok((None, mut categories)) => {
            // Upstream legacy `import()` is
            // `assignIds(createMissingParents(classes))` followed by a sync
            // into the primary set so Save persists the imported tree.
            ensure_editor_store(s);
            let editor = &mut s.pages.category_builder.editor;
            let mut categories = create_missing_parents(&mut categories).to_vec();
            assign_ids(&mut categories);
            editor.classes = Some(categories);
            sync_editor_to_primary(editor);
            editor.dirty = true;
            editor.editing = None;
            editor.status = "Imported categories. Save to make them durable.".into();
        }
        Err(error) => {
            s.pages.category_builder.editor.status.clear();
            crate::browser_alert(error);
        }
    }
}

pub(crate) fn apply_export_answer(s: &mut AppState, answer: CategoryExportAnswer) {
    let current = s
        .pages
        .category_builder
        .editor
        .pending_export
        .as_ref()
        .is_some_and(|(path, fingerprint)| {
            *path == answer.path && *fingerprint == answer.fingerprint
        });
    if !current {
        return;
    }
    s.pages.category_builder.editor.pending_export = None;
    let locale = crate::effective_locale(s);
    s.pages.category_builder.editor.status = match answer.result {
        Ok(()) => "Exported categories.".into(),
        Err(err) => crate::i18n::interpolate(
            crate::i18n::tr(&locale, "buckets.exportFailed"),
            &[("error", err.as_str())],
        ),
    };
}

/// Browser string coercion for the scalar productivity-score values users can
/// realistically have in storage. Integer-valued floats lose their `.0`, as
/// JavaScript's number-to-string conversion does; ordinary decimals round-trip
/// through serde's shortest representation.
fn score_input_text(value: &Value) -> String {
    match value {
        Value::Number(number) => {
            if let Some(number) = number.as_f64() {
                if number.is_finite()
                    && number.fract() == 0.0
                    && number.abs() < 1.0e21
                    && number >= i64::MIN as f64
                    && number <= i64::MAX as f64
                {
                    return (number as i64).to_string();
                }
            }
            number.to_string()
        }
        Value::String(text) => text.clone(),
        Value::Bool(value) => value.to_string(),
        Value::Array(values) => values
            .iter()
            .map(|value| match value {
                Value::Null => String::new(),
                other => score_input_text(other),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".into(),
        Value::Null => String::new(),
    }
}

/// Estimate whether the browser float row has enough room beside the final
/// regex line. Bootstrap places the edit/add-child buttons in a `float-right`
/// element after the inline rule text. They share the final line when at least
/// their roughly 86 px width remains; otherwise the float drops below the text.
/// This is only a layout oracle: Rune still performs the real glyph wrapping.
fn regex_actions_below(regex: &str) -> bool {
    const COLUMN_WIDTH: f32 = 564.0;
    const LABEL_WIDTH: f32 = 96.0;
    const MONO_CHAR_WIDTH: f32 = 8.4;
    const FLOAT_WIDTH: f32 = 86.0;
    let mut x = LABEL_WIDTH;
    for word in regex.split_whitespace() {
        let mut width = word.chars().count() as f32 * MONO_CHAR_WIDTH;
        let space = if x > 0.0 { 4.0 } else { 0.0 };
        if x + space + width <= COLUMN_WIDTH {
            x += space + width;
        } else if width > COLUMN_WIDTH {
            x = 0.0;
            while width > COLUMN_WIDTH {
                width -= (COLUMN_WIDTH / MONO_CHAR_WIDTH).floor() * MONO_CHAR_WIDTH;
            }
            x = width;
        } else {
            x = width;
        }
    }
    COLUMN_WIDTH - x < FLOAT_WIDTH
}

pub struct EditorState {
    /// `None` until the first editing interaction; before that the tree is a
    /// read-only mirror of the server's `classes` setting.
    pub classes: Option<Vec<CatEdit>>,
    /// In-memory category-set store state. These stay `None` until a mutation
    /// needs them; once loaded they are the dirty upstream Pinia store copy
    /// and must not be overwritten by periodic server refreshes.
    pub category_sets: Option<Vec<CategorySet>>,
    pub active_set_ids: Option<Vec<String>>,
    pub dirty: bool,
    pub set_select_open: bool,
    pub create_set_modal: bool,
    pub create_set_name: TextEdit,
    pub delete_set_confirm: bool,
    pub pending_set_switch: Option<String>,
    pub pending_import_set: Option<(String, Vec<CatEdit>)>,
    pub collapsed: HashSet<String>,
    /// Explicitly expanded non-root rows. Upstream initializes each tree
    /// component with `expanded = depth < 1`, so child rows start collapsed
    /// until the user opens them.
    pub expanded: HashSet<String>,
    /// Runtime id of the category being edited, matching upstream where the
    /// modal is opened with a numeric `categoryId`. Path keys cannot
    /// distinguish duplicate identical paths; ids can.
    pub editing: Option<i64>,
    pub edit_name: TextEdit,
    /// Parent path chosen in the shared modal. Upstream's `None` option is
    /// the empty array, concatenated before the leaf name on submit.
    pub edit_parent: Vec<String>,
    /// Whether color is inherited upstream-style; when false the color input
    /// is explicit even if it is blank.
    pub edit_inherit_color: bool,
    /// Whether the Compact color picker dropdown is visible.
    pub edit_color_picker_open: bool,
    pub edit_parent_select_state: SelectState,
    pub edit_rule_type_select_state: SelectState,
    pub edit_rule_none: bool,
    pub edit_regex: TextEdit,
    pub edit_ignore_case: bool,
    pub edit_match_fields: Vec<String>,
    pub edit_priority: TextEdit,
    pub edit_color: TextEdit,
    pub edit_inherit_score: bool,
    pub edit_score: TextEdit,
    pub status: String,
    /// Latest-wins worker for ordinary settings values written through
    /// `write_setting`/`write_nested`.
    pub settings_write_loader: Latest<SettingWriteAnswer>,
    /// Separate worker for saving the category tree, so an unrelated settings
    /// write cannot cancel or be cancelled by a category mutation.
    pub classes_write_loader: Latest<SettingWriteAnswer>,
    /// Workers for the file portions of category import/export. The file
    /// dialog itself already runs asynchronously; only the disk work is here.
    pub import_loader: Latest<CategoryImportAnswer>,
    pub export_loader: Latest<CategoryExportAnswer>,
    pending_setting_write: Option<SettingWriteInput>,
    pending_classes_write: Option<SettingWriteInput>,
    pending_import_path: Option<PathBuf>,
    pending_export: Option<(PathBuf, u64)>,
}

impl Default for EditorState {
    fn default() -> Self {
        Self {
            classes: None,
            category_sets: None,
            active_set_ids: None,
            dirty: false,
            set_select_open: false,
            create_set_modal: false,
            create_set_name: TextEdit::new(""),
            delete_set_confirm: false,
            pending_set_switch: None,
            pending_import_set: None,
            collapsed: HashSet::new(),
            expanded: HashSet::new(),
            editing: None,
            edit_name: TextEdit::new(""),
            edit_parent: Vec::new(),
            edit_inherit_color: true,
            edit_color_picker_open: false,
            edit_parent_select_state: SelectState::default(),
            edit_rule_type_select_state: SelectState::default(),
            edit_rule_none: true,
            edit_regex: TextEdit::new(""),
            edit_ignore_case: false,
            edit_match_fields: Vec::new(),
            edit_priority: TextEdit::new(""),
            edit_color: TextEdit::new(""),
            edit_inherit_score: true,
            edit_score: TextEdit::new(""),
            status: String::new(),
            settings_write_loader: Latest::default(),
            classes_write_loader: Latest::default(),
            import_loader: Latest::default(),
            export_loader: Latest::default(),
            pending_setting_write: None,
            pending_classes_write: None,
            pending_import_path: None,
            pending_export: None,
        }
    }
}

pub(crate) fn category_intro(s: &AppState, t: AwTheme) -> El {
    let locale = crate::effective_locale(s);
    let link = |key: &'static str, label: &'static str, url: &'static str| {
        text(label)
            .font(type_::label())
            .color(t.primary)
            .key(key)
            .role("link")
            .label(label)
            .focusable(true)
            .focus_on_press()
            .press_on_return()
            .cursor(Cursor::Pointer)
            .on_press(move |_s: &mut AppState, tx: &mut Tx| {
                let _ = tx.open_url(url);
            })
    };
    col()
        .w_full()
        .gap(6.0)
        .child(
            text(crate::i18n::tr(
                &locale,
                "settings.categorization.rulesHelp",
            ))
            .font(type_::label())
            .color(t.text_muted)
            .w_full()
            .wrap(),
        )
        .child(
            row()
                .w_full()
                .flex_wrap()
                .gap(4.0)
                .child(
                    text(crate::i18n::tr(
                        &locale,
                        "settings.categorization.forumIntro",
                    ))
                    .font(type_::label())
                    .color(t.text_muted),
                )
                .child(link(
                    "category-forum-link",
                    crate::i18n::tr(&locale, "settings.categorization.forum"),
                    "https://forum.activitywatch.net/c/projects/category-rules",
                ))
                .child(text(".").font(type_::label()).color(t.text_muted)),
        )
        .child(
            row()
                .w_full()
                .flex_wrap()
                .gap(4.0)
                .child(
                    text(crate::i18n::tr(
                        &locale,
                        "settings.categorization.docsIntro",
                    ))
                    .font(type_::label())
                    .color(t.text_muted),
                )
                .child(link(
                    "category-docs-link",
                    crate::i18n::tr(&locale, "settings.categorization.documentation"),
                    "https://docs.activitywatch.net/en/latest/features/categorization.html",
                ))
                .child(text(".").font(type_::label()).color(t.text_muted)),
        )
}

/// Category-set selector and layering controls from CategorizationSettings.
/// This is local Pinia-store state upstream: changing it does not write to the
/// server until the ordinary category Save button is pressed.
pub(crate) fn category_set_panel(s: &AppState, t: AwTheme) -> El {
    let locale = crate::effective_locale(s);
    let loaded = load_editor_state(s);
    let editor = &s.pages.category_builder.editor;
    let sets = editor
        .category_sets
        .clone()
        .unwrap_or_else(|| loaded.sets.clone());
    let active_ids = editor
        .active_set_ids
        .clone()
        .unwrap_or_else(|| loaded.active_ids.clone());
    let active_id = active_ids
        .first()
        .cloned()
        .unwrap_or_else(|| "default".into());
    let extras: std::collections::HashSet<String> = active_ids.iter().skip(1).cloned().collect();
    let open = editor.set_select_open;
    let mut bold_label = type_::form_label();
    bold_label.weight = 700.0;
    let mut small_bold = type_::small();
    small_bold.weight = 700.0;

    let mut select = col().w(220.0).child(
        el().key("category-set-select")
            .role("button")
            .label(format!("Category set: {active_id}"))
            .focusable(true)
            .focus_on_press()
            .press_on_return()
            .cursor(Cursor::Pointer)
            .w_full()
            .h(31.0)
            .px(10.0)
            .center_y()
            .radius(4.0)
            .fill(t.surface)
            .border(1.0, t.border)
            .child(
                row()
                    .w_full()
                    .center_y()
                    .justify_between()
                    .child(text(active_id.clone()).font(type_::label()).color(t.text))
                    .child(text("⌄").font(type_::label()).color(t.text_muted)),
            )
            .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                let editor = &mut s.pages.category_builder.editor;
                editor.set_select_open = !editor.set_select_open;
            }),
    );
    if open {
        let mut list = col()
            .w_full()
            .radius(4.0)
            .fill(t.surface)
            .border(1.0, t.border)
            .mt(2.0);
        for (index, set) in sets.iter().enumerate() {
            let id = set.id.clone();
            let selected = id == active_id;
            list = list.child(
                el().key(format!("category-set-option-{index}"))
                    .cursor(Cursor::Pointer)
                    .w_full()
                    .px(10.0)
                    .py(5.0)
                    .fill(if selected {
                        t.primary_soft
                    } else {
                        Color {
                            r: 0.0,
                            g: 0.0,
                            b: 0.0,
                            a: 0.0,
                        }
                    })
                    .hover_fill(t.surface_muted)
                    .child(text(id.clone()).font(type_::body()).color(t.text))
                    .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                        let dirty = s.pages.category_builder.editor.dirty;
                        if dirty {
                            s.pages.category_builder.editor.pending_set_switch = Some(id.clone());
                        } else {
                            switch_category_set(s, &id);
                        }
                        s.pages.category_builder.editor.set_select_open = false;
                    }),
            );
        }
        select = select.child(list);
    }

    let mut controls = row()
        .w_full()
        .center_y()
        .flex_wrap()
        .gap(8.0)
        .child(
            text(crate::i18n::tr(
                &locale,
                "settings.categorization.categorySet",
            ))
            .font(bold_label)
            .color(t.text),
        )
        .child(select)
        .child(word_button(
            "category-set-new".into(),
            crate::i18n::tr(&locale, "settings.categorization.newSet"),
            t.surface,
            t.primary,
            t.primary,
            t.primary_soft,
            |s: &mut AppState, _tx: &mut Tx| {
                let editor = &mut s.pages.category_builder.editor;
                editor.create_set_name = TextEdit::new("");
                editor.create_set_modal = true;
            },
        ));
    if sets.len() > 1 {
        controls = controls.child(word_button(
            "category-set-delete".into(),
            crate::i18n::tr(&locale, "settings.categorization.deleteSet"),
            t.surface,
            t.danger,
            t.danger,
            rgb(248, 215, 218),
            move |s: &mut AppState, _tx: &mut Tx| {
                s.pages.category_builder.editor.delete_set_confirm = true;
            },
        ));
    }

    let mut root = col()
        .key("category-set-panel")
        .w_full()
        .gap(5.0)
        .padding(16.0)
        .radius(4.0)
        .fill(t.surface_muted)
        .child(controls);
    if sets.len() > 1 {
        root = root.child(
            text(crate::i18n::interpolate(
                crate::i18n::tr(&locale, "settings.categorization.setsAvailable"),
                &[("count", &sets.len().to_string())],
            ))
            .font(type_::small())
            .color(t.text_muted)
            .w_full()
            .wrap(),
        );
    }
    let other_sets: Vec<CategorySet> = sets
        .iter()
        .filter(|set| set.id != active_id)
        .cloned()
        .collect();
    if !other_sets.is_empty() {
        let mut extras_row = row().w_full().center_y().flex_wrap().gap(10.0).child(
            text(crate::i18n::tr(
                &locale,
                "settings.categorization.alsoApply",
            ))
            .font(small_bold)
            .color(t.text),
        );
        for set in other_sets {
            let id = set.id.clone();
            let checked = extras.contains(&id);
            let active_ids_now = active_ids.clone();
            let all_sets = sets.clone();
            let primary = active_id.clone();
            extras_row = extras_row.child(
                row()
                    .center_y()
                    .gap(5.0)
                    .key(format!("category-set-extra-{id}"))
                    .role("checkbox")
                    .label(id.clone())
                    .cursor(Cursor::Pointer)
                    .focusable(true)
                    .focus_on_press()
                    .press_on_return()
                    .child(bootstrap_checkbox(
                        format!("category-set-extra-box-{id}"),
                        checked,
                        t,
                    ))
                    .child(text(id.clone()).font(type_::small()).color(t.text))
                    .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                        let mut selected: std::collections::HashSet<String> =
                            active_ids_now.iter().skip(1).cloned().collect();
                        if checked {
                            selected.remove(&id);
                        } else {
                            selected.insert(id.clone());
                        }
                        let ordered = all_sets
                            .iter()
                            .filter(|set| set.id != primary)
                            .filter(|set| selected.contains(&set.id))
                            .map(|set| set.id.clone())
                            .collect::<Vec<_>>();
                        let mut ids = vec![primary.clone()];
                        ids.extend(ordered);
                        set_active_category_sets(s, ids);
                    }),
            );
        }
        root = root.child(extras_row);
    }
    if !extras.is_empty() {
        root = root.child(
            text(crate::i18n::interpolate(
                crate::i18n::tr(&locale, "settings.categorization.alsoApplyHelp"),
                &[("primary", active_id.as_str())],
            ))
            .font(type_::small())
            .color(t.text_muted)
            .w_full()
            .wrap(),
        );
    }
    root
}

impl EditorState {
    /// The classes to display: local edits when present, else the server's.
    pub fn visible_classes(&self, s: &AppState) -> Vec<CatEdit> {
        if let Some(classes) = &self.classes {
            return classes.clone();
        }
        // Upstream's store assigns positional runtime ids at load; the
        // read-only mirror does the same so rows are id-addressable before
        // the first mutation copies them into the editor.
        let mut classes = load_editor_state(s).classes;
        assign_ids(&mut classes);
        classes
    }

    /// Copy the server classes into the editor on the first mutation.
    pub fn ensure_loaded(&mut self, mut server_classes: Vec<CatEdit>) {
        if self.classes.is_none() {
            // `assignIds` is positional, so this is a no-op for classes that
            // already came through `compute_effective_classes`.
            assign_ids(&mut server_classes);
            self.classes = Some(server_classes);
        }
    }

    pub fn mark_saved(&mut self, locale: &str) {
        self.dirty = false;
        self.classes = None;
        self.category_sets = None;
        self.active_set_ids = None;
        self.editing = None;
        self.status = crate::i18n::tr(locale, "settings.notifications.saved").into();
    }

    /// Populate the inline editor exactly as upstream `resetModal` does.
    pub fn begin_edit(&mut self, id: i64, cat: &CatEdit) {
        // Upstream `resetModal`: the input is only `cat.subname`; hierarchy is
        // edited through the separate parent select.
        self.edit_name = TextEdit::new(cat.name.last().cloned().unwrap_or_default());
        self.edit_parent = cat.name[..cat.name.len().saturating_sub(1)].to_vec();
        self.edit_parent_select_state = SelectState::default();
        self.edit_rule_type_select_state = SelectState::default();
        self.edit_rule_none = cat.rule_none;
        self.edit_regex = TextEdit::new(cat.regex.clone());
        self.edit_ignore_case = cat.ignore_case;
        self.edit_match_fields = cat.select_keys().unwrap_or_default();
        self.edit_priority = TextEdit::new(
            cat.modal_priority()
                .map(|priority| priority.to_string())
                .unwrap_or_default(),
        );
        self.edit_color = TextEdit::new(cat.color.clone().unwrap_or_default());
        // JavaScript's `!color` treats both absent and empty strings as inherited.
        self.edit_inherit_color = cat.color.as_deref().is_none_or(str::is_empty);
        self.edit_color_picker_open = false;
        let stored_score = cat.extra_data.get("score");
        self.edit_inherit_score = match stored_score {
            None | Some(Value::Null) => true,
            Some(_) => false,
        };
        let score_text = stored_score
            .filter(|value| !value.is_null())
            .map(score_input_text)
            .unwrap_or_default();
        self.edit_score = TextEdit::new(score_text);
        self.editing = Some(id);
    }
}

/// vue-color Compact's exact default palette (`vue-color` 2.8.x), uppercase
/// like the upstream picker normalizes it.
const COMPACT_PICKER_COLORS: &[&str] = &[
    "#4D4D4D", "#999999", "#FFFFFF", "#F44E3B", "#FE9200", "#FCDC00", "#DBDF00", "#A4DD00",
    "#68CCCA", "#73D8FF", "#AEA1FF", "#FDA1FF", "#333333", "#808080", "#CCCCCC", "#D33115",
    "#E27300", "#FCC400", "#B0BC00", "#68BC00", "#16A5A5", "#009CE0", "#7B64FF", "#FA28FF",
    "#000000", "#666666", "#B3B3B3", "#9F0500", "#C45100", "#FB9E00", "#808900", "#194D33",
    "#0C797D", "#0062B1", "#653294", "#AB149E",
];

fn random_picker_color() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static STATE: AtomicU64 = AtomicU64::new(0);
    let mut seed = STATE.load(Ordering::Relaxed);
    if seed == 0 {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos() as u64)
            .unwrap_or(0x9e3779b97f4a7c15);
        seed = nanos ^ 0x9e3779b97f4a7c15;
    }
    // xorshift64*: deterministic mutation once seeded, with process-time entropy.
    seed ^= seed >> 12;
    seed ^= seed << 25;
    seed ^= seed >> 27;
    STATE.store(seed, Ordering::Relaxed);
    let value = seed.wrapping_mul(0x2545f4914f6cdd1d) % 0xff_ff_ff;
    format!("#{:06x}", value)
}

fn compact_swatch(hex: &str, selected: bool, key_prefix: &'static str) -> El {
    let hex = hex.to_string();
    let pressed_hex = hex.clone();
    let dot_color = if hex == "#FFFFFF" {
        rgb(0, 0, 0)
    } else {
        rgb(255, 255, 255)
    };
    let mut swatch = el()
        .key(format!("{key_prefix}-color-swatch-{hex}"))
        .role("option")
        .label(format!("color:{hex}"))
        .size(15.0, 15.0)
        .fill(swatch_color(&hex))
        .cursor(Cursor::Pointer)
        .center()
        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
            let editor = &mut s.pages.category_builder.editor;
            editor.edit_color = TextEdit::new(pressed_hex.clone());
            // Upstream's document click handler hides the Compact picker after
            // the swatch click because the popup is outside the input group.
            editor.edit_color_picker_open = false;
        });
    if hex == "#FFFFFF" {
        swatch = swatch.border(1.0, rgb(221, 221, 221));
    }
    if selected {
        swatch = swatch.child(el().size(5.0, 5.0).radius(3.0).fill(dot_color));
    }
    swatch
}

fn bootstrap_input_group(
    key: impl Into<String>,
    label: impl Into<String>,
    control: El,
    t: AwTheme,
) -> El {
    let key = key.into();
    let label = label.into();
    let dark = t.background.r < 0.05;
    let prepend_fill = if dark {
        t.surface_muted
    } else {
        rgb(233, 236, 239)
    };
    let prepend_text = if dark { t.text } else { rgb(73, 80, 87) };
    let border = if dark { t.border } else { rgb(206, 212, 218) };
    row()
        .key(key.clone())
        .w_full()
        .h(38.0)
        .center_y()
        .child(
            el().key(format!("{key}-prepend"))
                .h(38.0)
                .px(12.0)
                .center()
                .fill(prepend_fill)
                .corners([4.0, 0.0, 0.0, 4.0])
                .border(1.0, border)
                .child(text(label).font(type_::body()).color(prepend_text)),
        )
        .child(
            el().key(format!("{key}-control"))
                .grow(1.0)
                .shrink()
                .h(38.0)
                .ml(-1.0)
                .child(control),
        )
}

fn modal_input_group_text_field_inner(
    key: impl Into<String>,
    label: impl Into<String>,
    placeholder: Option<String>,
    validation_state: Option<bool>,
    autofocus: bool,
    edit: &rune::TextEdit,
    access: impl Fn(&mut AppState) -> &mut rune::TextEdit + Copy + 'static,
    on_enter: Option<fn(&mut AppState)>,
    numeric: bool,
    t: AwTheme,
) -> El {
    let key = key.into();
    let label = label.into();
    let mut input = text_input(edit, type_::body())
        .color(t.text)
        .key(format!("{key}-input"))
        .label(label.clone())
        .single_line()
        .on_edit(rune::edit_access(access));
    if numeric {
        input = input.on_input_change(move |s: &mut AppState, _| {
            let edit = access(s);
            let shaped = crate::number_input::shape_number_text(&edit.text);
            edit.amend_text(shaped);
        });
    }
    if let Some(placeholder) = placeholder {
        input = input.placeholder(placeholder, t.text_muted);
    }
    if autofocus {
        input = input.autofocus();
    }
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
    let border = match validation_state {
        Some(true) => t.success,
        Some(false) => t.danger,
        None => {
            if t.background.r < 0.05 {
                t.border
            } else {
                rgb(206, 212, 218)
            }
        }
    };
    let control = el()
        .key(format!("{key}-control-box"))
        .w_full()
        .h(38.0)
        .corners([0.0, 4.0, 4.0, 0.0])
        .border(1.0, border)
        .fill(t.surface)
        .px(12.0)
        .py(6.0)
        .child(input);
    bootstrap_input_group(key, label, control, t)
}

fn modal_input_group_text_field(
    key: impl Into<String>,
    label: impl Into<String>,
    edit: &rune::TextEdit,
    access: impl Fn(&mut AppState) -> &mut rune::TextEdit + Copy + 'static,
    on_enter: Option<fn(&mut AppState)>,
    t: AwTheme,
) -> El {
    modal_input_group_text_field_inner(
        key, label, None, None, false, edit, access, on_enter, false, t,
    )
}

/// Shared upstream `CategoryEditModal`. The editor state itself is already
/// shared between Settings and Category Builder through the category-store
/// analogue (`pages.category_builder.editor`), so both surfaces operate on the
/// same draft shape: leaf name plus a separate parent path.
pub(crate) fn category_edit_modal(
    s: &AppState,
    t: AwTheme,
    kit: &Kit,
    overlays: &mut Vec<El>,
    key_prefix: &'static str,
    submit: fn(&mut AppState),
    cancel: fn(&mut AppState),
    remove: fn(&mut AppState),
    can_submit: bool,
) -> El {
    let locale = crate::effective_locale(s);
    let tr = |key: &'static str| crate::i18n::tr(&locale, key);
    let mut select_kit = kit.clone();
    let mut select_button_sizes = ButtonMetrics::kit(&select_kit);
    select_button_sizes.large.height = 38.0;
    select_kit.metrics.button = Some(select_button_sizes);
    select_kit.radius.md = 4.0;
    select_kit.ty.ui_compact = type_::body();
    let editor = &s.pages.category_builder.editor;
    let modal_classes = editor.visible_classes(s);
    let mut parent_options = vec![SelectOption::new("[]", tr("ui.categoryEditor.none"))];
    for cat in sorted_category_select_entries(modal_classes) {
        parent_options.push(SelectOption::new(
            category_path_key(&cat.name),
            cat.name.join(" > "),
        ));
    }
    let parent_key = category_path_key(&editor.edit_parent);
    let parent_select = Select::options(format!("{key_prefix}-create-parent"), parent_options)
        .current(Some(parent_key.as_str()))
        .label(tr("ui.categoryEditor.parent"))
        .appearance(SelectAppearance::Field)
        .control_size(ControlSize::Large)
        .fill()
        .open_state(&editor.edit_parent_select_state, |s: &mut AppState| {
            &mut s.pages.category_builder.editor.edit_parent_select_state
        })
        .on_choose(|s: &mut AppState, id, _tx| {
            if let Ok(path) = serde_json::from_str::<Vec<String>>(id) {
                s.pages.category_builder.editor.edit_parent = path;
            }
        })
        .build(&select_kit, overlays);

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
        Select::options(format!("{key_prefix}-create-rule-type"), &rule_type_options)
            .current(Some(rule_type))
            .label(tr("ui.categoryEditor.type"))
            .appearance(SelectAppearance::Field)
            .control_size(ControlSize::Large)
            .fill()
            .open_state(&editor.edit_rule_type_select_state, |s: &mut AppState| {
                &mut s.pages.category_builder.editor.edit_rule_type_select_state
            })
            .on_choose(|s: &mut AppState, id, _tx| {
                s.pages.category_builder.editor.edit_rule_none = id == "none";
            })
            .build(&select_kit, overlays);

    let mut body = col()
        .w_full()
        .gap(10.0)
        .px(16.0)
        .py(16.0)
        .child(modal_input_group_text_field(
            format!("{key_prefix}-name"),
            tr("ui.categoryEditor.name"),
            &editor.edit_name,
            |s: &mut AppState| &mut s.pages.category_builder.editor.edit_name,
            Some(submit),
            t,
        ))
        .child(bootstrap_input_group(
            format!("{key_prefix}-parent"),
            tr("ui.categoryEditor.parent"),
            parent_select,
            t,
        ))
        .child(crate::shell::divider(t).key(format!("{key_prefix}-rule-divider")))
        .child(
            text(tr("ui.categoryEditor.rule"))
                .key(format!("{key_prefix}-rule-heading"))
                .font(rune::tok::TextStyle::new(16.0, 700.0))
                .color(t.text),
        )
        .child(bootstrap_input_group(
            format!("{key_prefix}-type"),
            tr("ui.categoryEditor.type"),
            rule_type_select,
            t,
        ));

    if !editor.edit_rule_none {
        body = body.child(modal_input_group_text_field(
            format!("{key_prefix}-regex"),
            tr("ui.categoryEditor.pattern"),
            &editor.edit_regex,
            |s: &mut AppState| &mut s.pages.category_builder.editor.edit_regex,
            Some(submit),
            t,
        ));
        let pattern = editor.edit_regex.text.clone();
        let pattern_valid = valid_nonempty_rule_regex(&pattern);
        let mut validation = row().w_full().center_y().child(
            row()
                .center_y()
                .gap(8.0)
                .child(toggle_switch(
                    format!("{key_prefix}-ignore-case"),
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
        let mut field_options = vec!["app".to_string(), "title".to_string()];
        for key in &editor.edit_match_fields {
            if key != "app" && key != "title" && !field_options.iter().any(|field| field == key) {
                field_options.push(key.clone());
            }
        }
        let mut fields = row().w_full().center_y().flex_wrap().gap(16.0);
        for field in field_options {
            let selected = editor.edit_match_fields.iter().any(|key| key == &field);
            fields = fields.child(
                row()
                    .key(format!("{key_prefix}-match-field-{field}"))
                    .center_y()
                    .gap(4.0)
                    .cursor(Cursor::Pointer)
                    .child(bootstrap_checkbox(
                        format!("{key_prefix}-match-field-{field}-box"),
                        selected,
                        t,
                    ))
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
            .child({
                let priority_state = if editor.edit_priority.text.trim().is_empty() {
                    None
                } else {
                    Some(priority_from_input(&editor.edit_priority.text).is_some())
                };
                modal_input_group_text_field_inner(
                    format!("{key_prefix}-priority"),
                    tr("settings.categorization.priority"),
                    Some(tr("settings.categorization.priorityDefault").into()),
                    priority_state,
                    false,
                    &editor.edit_priority,
                    |s: &mut AppState| &mut s.pages.category_builder.editor.edit_priority,
                    Some(submit),
                    true,
                    t,
                )
            });
        if priority_from_input(&editor.edit_priority.text).is_none() {
            body = body.child(
                text(tr("settings.categorization.priorityInteger"))
                    .key(format!("{key_prefix}-priority-error"))
                    .font(type_::small())
                    .color(t.danger),
            );
        }
    }

    body = body
        .child(crate::shell::divider(t).key(format!("{key_prefix}-color-divider")))
        .child(
            text(tr("ui.categoryEditor.color"))
                .key(format!("{key_prefix}-color-heading"))
                .font(rune::tok::TextStyle::new(16.0, 700.0))
                .color(t.text),
        )
        .child(
            row()
                .key(format!("{key_prefix}-inherit-color-row"))
                .center_y()
                .gap(8.0)
                .child(toggle_switch(
                    format!("{key_prefix}-inherit-color"),
                    editor.edit_inherit_color,
                    t,
                    |s: &mut AppState, _tx: &mut Tx| {
                        let editor = &mut s.pages.category_builder.editor;
                        editor.edit_inherit_color = !editor.edit_inherit_color;
                    },
                ))
                .child(
                    text(tr("ui.categoryEditor.inheritColor"))
                        .font(type_::label())
                        .color(t.text),
                ),
        );
    if !editor.edit_inherit_color {
        let mut input = text_input(&editor.edit_color, type_::body())
            .color(t.text)
            .key(format!("{key_prefix}-color-input"))
            .label(tr("ui.categoryEditor.color"))
            .placeholder("#FF00FF", t.text_muted)
            .single_line()
            .on_edit(rune::edit_access(|s: &mut AppState| {
                &mut s.pages.category_builder.editor.edit_color
            }))
            .on_focus_change(|s: &mut AppState, focused, _tx| {
                if focused {
                    s.pages.category_builder.editor.edit_color_picker_open = true;
                }
            });
        input = input.on_input_key(move |s: &mut AppState, ev, _tx| {
            if ev.key == Key::Enter {
                submit(s);
                true
            } else {
                false
            }
        });
        let current_color = color_from_css(&editor.edit_color.text).unwrap_or(rgb(0, 0, 0));
        let mut input_group = el()
            .key(format!("{key_prefix}-color-input-group"))
            .w_full()
            .h(38.0)
            .child(
                row()
                    .w_full()
                    .center_y()
                    .child(
                        el().grow(1.0)
                            .h(38.0)
                            .border(1.0, rgb(170, 170, 170))
                            .px(7.0)
                            .py(3.0)
                            .child(input),
                    )
                    .child(
                        el().key(format!("{key_prefix}-color-toggle"))
                            .role("button")
                            .label(tr("ui.categoryEditor.color"))
                            .focusable(true)
                            .focus_on_press()
                            .press_on_return()
                            .w(38.0)
                            .h(38.0)
                            .center()
                            .border(1.0, rgb(170, 170, 170))
                            .cursor(Cursor::Pointer)
                            .child(el().size(22.0, 22.0).radius(11.0).fill(current_color))
                            .on_press(|s: &mut AppState, _tx: &mut Tx| {
                                let editor = &mut s.pages.category_builder.editor;
                                editor.edit_color_picker_open = !editor.edit_color_picker_open;
                            }),
                    )
                    .child(
                        el().key(format!("{key_prefix}-color-randomize"))
                            .role("button")
                            .label(tr("ui.colorPicker.randomize"))
                            .focusable(true)
                            .focus_on_press()
                            .press_on_return()
                            .w(34.0)
                            .h(38.0)
                            .center()
                            .border(1.0, rgb(170, 170, 170))
                            .cursor(Cursor::Pointer)
                            .child(text("⟳").font(type_::body()).color(t.text))
                            .on_press(|s: &mut AppState, _tx: &mut Tx| {
                                s.pages.category_builder.editor.edit_color =
                                    TextEdit::new(random_picker_color());
                            }),
                    ),
            )
            .on_any_press(|s: &mut AppState, _button, p, _tx: &mut Tx| {
                // Upstream registers a document click listener and hides the
                // picker unless the click landed inside the input group.
                if p.x < 0.0 || p.y < 0.0 || p.x > p.w || p.y > p.h {
                    s.pages.category_builder.editor.edit_color_picker_open = false;
                }
            });
        if editor.edit_color_picker_open {
            let selected_hex = editor.edit_color.text.to_uppercase();
            let mut swatches = row().w_full().flex_wrap().gap(5.0);
            for hex in COMPACT_PICKER_COLORS {
                swatches = swatches.child(compact_swatch(hex, *hex == selected_hex, key_prefix));
            }
            input_group = input_group.child(
                el().key(format!("{key_prefix}-color-picker-anchor"))
                    .w_full()
                    .h(0.0)
                    .child(
                        col()
                            .key(format!("{key_prefix}-color-picker"))
                            .pin(Some(0.0), Some(0.0), None, None)
                            .w(245.0)
                            .pt(5.0)
                            .pl(5.0)
                            .pb(5.0)
                            .radius(2.0)
                            .fill(rgb(255, 255, 255))
                            .shadow(
                                2.0,
                                10.0,
                                Color {
                                    r: 0.0,
                                    g: 0.0,
                                    b: 0.0,
                                    a: 0.16,
                                },
                            )
                            .child(swatches),
                    ),
            );
        }
        body = body.child(input_group);
    }

    body = body
        .child(crate::shell::divider(t).key(format!("{key_prefix}-score-divider")))
        .child(
            text(tr("ui.categoryEditor.productivityScore"))
                .key(format!("{key_prefix}-score-heading"))
                .font(rune::tok::TextStyle::new(16.0, 700.0))
                .color(t.text),
        )
        .child(
            row()
                .key(format!("{key_prefix}-inherit-score-row"))
                .center_y()
                .gap(8.0)
                .child(toggle_switch(
                    format!("{key_prefix}-inherit-score"),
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
        body = body.child(modal_input_group_text_field(
            format!("{key_prefix}-score"),
            tr("ui.categoryEditor.score"),
            &editor.edit_score,
            |s: &mut AppState| &mut s.pages.category_builder.editor.edit_score,
            Some(submit),
            t,
        ));
    }

    if !editor.status.is_empty() {
        body = body.child(
            text(editor.status.clone())
                .key(format!("{key_prefix}-status"))
                .font(type_::small())
                .color(t.danger),
        );
    }
    body = body
        .child(crate::shell::divider(t).key(format!("{key_prefix}-remove-divider")))
        .child(danger_modal_button(
            format!("{key_prefix}-remove-created"),
            format!("{key_prefix}-remove-icon"),
            tr("ui.categoryEditor.remove"),
            move |s: &mut AppState, _tx: &mut Tx| remove(s),
        ));

    body = body.key_layer(move |s: &mut AppState, ev, _tx| {
        if ev.key == Key::Enter && can_submit {
            submit(s);
            true
        } else {
            false
        }
    });

    let buttons = row()
        .w_full()
        .justify_end()
        .gap(8.0)
        .px(16.0)
        .py(12.0)
        .child(secondary_modal_button(
            format!("{key_prefix}-cancel"),
            "Cancel",
            move |s: &mut AppState, _tx: &mut Tx| cancel(s),
        ))
        .child(primary_modal_button(
            format!("{key_prefix}-save"),
            "OK",
            t,
            can_submit,
            move |s: &mut AppState, _tx: &mut Tx| submit(s),
        ));
    modal_frame(
        key_prefix,
        tr("ui.categoryEditor.editTitle"),
        t,
        body,
        buttons,
        cancel,
    )
}

fn settings_category_can_submit(s: &AppState) -> bool {
    let editor = &s.pages.category_builder.editor;
    editor.edit_rule_none
        || (valid_nonempty_rule_regex(&editor.edit_regex.text)
            && priority_from_input(&editor.edit_priority.text).is_some())
}

fn category_update_status(
    locale: &str,
    result: Option<Result<(), CategoryUpdateError>>,
) -> Option<String> {
    match result {
        Some(Ok(())) => None,
        Some(Err(CategoryUpdateError::InvalidRegex)) => {
            Some(crate::i18n::tr(locale, "settings.activePattern.invalid").into())
        }
        Some(Err(CategoryUpdateError::InvalidPriority)) => {
            Some(crate::i18n::tr(locale, "settings.categorization.priorityInteger").into())
        }
        Some(Err(CategoryUpdateError::InvalidParent)) => Some("Invalid parent category".into()),
        Some(Err(CategoryUpdateError::EmptyName)) | None => Some("Name must not be empty".into()),
    }
}

/// Submit the shared Settings category modal. Unlike Category Builder's
/// create-rule flow this updates an existing runtime id and simply closes the
/// modal; saving to the server remains the explicit Categorization action.
fn submit_category_edit(s: &mut AppState) {
    let server_classes = load_editor_state(s).classes;
    s.pages
        .category_builder
        .editor
        .ensure_loaded(server_classes);
    if !settings_category_can_submit(s) {
        return;
    }
    let locale = crate::effective_locale(s);
    let editor = &mut s.pages.category_builder.editor;
    let Some(id) = editor.editing else {
        return;
    };
    // Upstream filters null/undefined/empty parent segments, but requires the
    // leaf itself to be non-empty rather than collapsing into the parent.
    let mut new_name = editor
        .edit_parent
        .iter()
        .filter(|part| !part.is_empty())
        .cloned()
        .collect::<Vec<_>>();
    if editor.edit_name.text.is_empty() {
        editor.status = "Name must not be empty".into();
        return;
    }
    new_name.push(editor.edit_name.text.clone());
    let draft = CategoryDraft {
        name: new_name,
        rule_none: editor.edit_rule_none,
        regex: editor.edit_regex.text.clone(),
        ignore_case: editor.edit_ignore_case,
        color: if editor.edit_inherit_color {
            None
        } else {
            Some(editor.edit_color.text.clone())
        },
        select_keys: editor.edit_match_fields.clone(),
        priority_input: editor.edit_priority.text.clone(),
        score_input: if editor.edit_inherit_score {
            None
        } else {
            Some(editor.edit_score.text.clone())
        },
        score_input_pristine: editor.edit_score.is_pristine(),
    };
    let result = editor
        .classes
        .as_mut()
        .map(|classes| apply_category_update(classes, Some(id), &draft));
    if let Some(status) = category_update_status(&locale, result) {
        editor.status = status;
    } else {
        editor.dirty = true;
        editor.status.clear();
        editor.editing = None;
    }
}

fn cancel_category_edit(s: &mut AppState) {
    let editor = &mut s.pages.category_builder.editor;
    editor.editing = None;
    editor.status.clear();
}

fn remove_category_edit(s: &mut AppState) {
    let server_classes = load_editor_state(s).classes;
    s.pages
        .category_builder
        .editor
        .ensure_loaded(server_classes);
    let editor = &mut s.pages.category_builder.editor;
    if let Some(id) = editor.editing {
        if let Some(classes) = &mut editor.classes {
            // Upstream `removeClass` deletes by numeric id only; orphaned
            // children keep their path and missing parents are synthesized.
            classes.retain(|cat| cat.id != Some(id));
            editor.dirty = true;
        }
    }
    editor.editing = None;
    editor.status.clear();
}

/// Full-screen Settings instance of the shared category modal. Select overlay
/// elements are appended as siblings of the modal so they are not trapped by
/// the settings group's nested layout or scroll clipping.
fn close_category_set_modal(s: &mut AppState) {
    let editor = &mut s.pages.category_builder.editor;
    editor.create_set_modal = false;
    editor.delete_set_confirm = false;
    editor.pending_set_switch = None;
    editor.pending_import_set = None;
}

fn submit_create_category_set(s: &mut AppState) {
    let name = s.pages.category_builder.editor.create_set_name.text.clone();
    if name.trim().is_empty() {
        // Bootstrap's prevented `@ok` handler simply keeps the modal open for
        // an empty name; it does not show the duplicate-name alert.
        return;
    }
    if create_category_set(s, &name) {
        close_category_set_modal(s);
    } else {
        crate::browser_alert(format!("A set named \"{}\" already exists.", name.trim()));
    }
}

fn confirm_delete_category_set(s: &mut AppState) {
    let id = s
        .pages
        .category_builder
        .editor
        .active_set_ids
        .as_ref()
        .and_then(|ids| ids.first())
        .cloned()
        .unwrap_or_else(|| {
            load_editor_state(s)
                .active_ids
                .first()
                .cloned()
                .unwrap_or_else(|| "default".into())
        });
    close_category_set_modal(s);
    if delete_category_set(s, &id) {
        // CategorizationSettings saves immediately after deleting a set,
        // unlike ordinary tree edits which remain unsaved until Save.
        save_classes(s);
    }
}

fn confirm_switch_category_set(s: &mut AppState) {
    let Some(id) = s.pages.category_builder.editor.pending_set_switch.take() else {
        return;
    };
    // Upstream first calls discardChanges, restoring effective classes from
    // the in-memory set store but not deleting created/imported sets.
    let editor = &mut s.pages.category_builder.editor;
    if let (Some(sets), Some(active_ids)) =
        (editor.category_sets.clone(), editor.active_set_ids.clone())
    {
        editor.classes = Some(compute_effective_classes(&sets, &active_ids));
    }
    editor.dirty = false;
    editor.editing = None;
    switch_category_set(s, &id);
}

fn modal_action_row(buttons: Vec<El>) -> El {
    let mut actions = row()
        .w_full()
        .center_y()
        .justify_end()
        .gap(8.0)
        .px(16.0)
        .py(12.0);
    for button in buttons {
        actions = actions.child(button);
    }
    actions
}

/// Create/delete/unsaved-switch/import category-set dialogs. They are shell
/// overlays rather than nested page elements so they sit above every UI layer,
/// matching Bootstrap's teleported `b-modal` behavior.
pub fn settings_category_set_modal(s: &AppState, t: AwTheme) -> Option<El> {
    let locale = crate::effective_locale(s);
    let editor = &s.pages.category_builder.editor;
    if editor.create_set_modal {
        let body = col()
            .w_full()
            .px(16.0)
            .py(16.0)
            .child(modal_input_group_text_field_inner(
                "category-set-create-name",
                crate::i18n::tr(&locale, "settings.categorization.newSetNameLabel"),
                Some(
                    crate::i18n::tr(&locale, "settings.categorization.newSetNamePlaceholder")
                        .to_string(),
                ),
                None,
                true,
                &editor.create_set_name,
                |s: &mut AppState| &mut s.pages.category_builder.editor.create_set_name,
                Some(submit_create_category_set),
                false,
                t,
            ));
        let buttons = modal_action_row(vec![
            word_button(
                "category-set-create-cancel".into(),
                crate::i18n::tr(&locale, "common.cancel"),
                t.surface,
                t.border,
                t.text,
                t.surface_muted,
                |s: &mut AppState, _tx: &mut Tx| close_category_set_modal(s),
            ),
            word_button(
                "category-set-create-confirm".into(),
                crate::i18n::tr(&locale, "settings.categorization.createSet"),
                t.primary,
                t.primary,
                Color::WHITE,
                t.primary,
                |s: &mut AppState, _tx: &mut Tx| submit_create_category_set(s),
            ),
        ]);
        return Some(modal_frame(
            "category-set-create",
            crate::i18n::tr(&locale, "settings.categorization.newSetModalTitle"),
            t,
            body,
            buttons,
            close_category_set_modal,
        ));
    }
    if editor.delete_set_confirm {
        let id = editor
            .active_set_ids
            .as_ref()
            .and_then(|ids| ids.first())
            .cloned()
            .unwrap_or_else(|| "default".into());
        let body = col().w_full().px(16.0).py(16.0).child(
            text(format!(
                "Delete category set \"{id}\"? This cannot be undone."
            ))
            .font(type_::body())
            .color(t.text)
            .w_full()
            .wrap(),
        );
        let buttons = modal_action_row(vec![
            word_button(
                "category-set-delete-cancel".into(),
                crate::i18n::tr(&locale, "common.cancel"),
                t.surface,
                t.border,
                t.text,
                t.surface_muted,
                |s: &mut AppState, _tx: &mut Tx| close_category_set_modal(s),
            ),
            word_button(
                "category-set-delete-confirm".into(),
                "Delete",
                t.danger,
                t.danger,
                Color::WHITE,
                t.danger,
                |s: &mut AppState, _tx: &mut Tx| confirm_delete_category_set(s),
            ),
        ]);
        return Some(modal_frame(
            "category-set-delete",
            "Delete Category Set",
            t,
            body,
            buttons,
            close_category_set_modal,
        ));
    }
    if editor.pending_set_switch.is_some() {
        let body = col().w_full().px(16.0).py(16.0).child(
            text("You have unsaved changes. Switch sets anyway? (Changes will be discarded)")
                .font(type_::body())
                .color(t.text)
                .w_full()
                .wrap(),
        );
        let buttons = modal_action_row(vec![
            word_button(
                "category-set-switch-cancel".into(),
                crate::i18n::tr(&locale, "common.cancel"),
                t.surface,
                t.border,
                t.text,
                t.surface_muted,
                |s: &mut AppState, _tx: &mut Tx| close_category_set_modal(s),
            ),
            word_button(
                "category-set-switch-confirm".into(),
                "Switch",
                t.primary,
                t.primary,
                Color::WHITE,
                t.primary,
                |s: &mut AppState, _tx: &mut Tx| confirm_switch_category_set(s),
            ),
        ]);
        return Some(modal_frame(
            "category-set-switch",
            "Unsaved Changes",
            t,
            body,
            buttons,
            close_category_set_modal,
        ));
    }
    if let Some((id, _categories)) = &editor.pending_import_set {
        let prompt = crate::i18n::interpolate(
            crate::i18n::tr(&locale, "settings.categorization.importSetPrompt"),
            &[("id", id.as_str())],
        );
        let body = col().w_full().gap(14.0).px(16.0).py(16.0).child(
            text(prompt)
                .font(type_::body())
                .color(t.text)
                .w_full()
                .wrap(),
        );
        let buttons = modal_action_row(vec![
            word_button(
                "category-set-import-replace".into(),
                crate::i18n::tr(&locale, "settings.categorization.importReplace"),
                t.surface,
                t.primary,
                t.primary,
                t.primary_soft,
                |s: &mut AppState, _tx: &mut Tx| import_named_replace(s),
            ),
            word_button(
                "category-set-import-on-top".into(),
                crate::i18n::tr(&locale, "settings.categorization.importAddOnTop"),
                t.primary,
                t.primary,
                Color::WHITE,
                t.primary,
                |s: &mut AppState, _tx: &mut Tx| import_named_add_on_top(s),
            ),
        ]);
        return Some(modal_frame(
            "category-set-import",
            crate::i18n::tr(&locale, "settings.categorization.importSetTitle"),
            t,
            body,
            buttons,
            close_category_set_modal,
        ));
    }
    None
}

pub fn settings_category_modal(s: &AppState, t: AwTheme) -> Option<El> {
    let editor = &s.pages.category_builder.editor;
    if editor.editing.is_none() || s.pages.category_builder.creating_word.is_some() {
        return None;
    }
    let kit = crate::theme::control_kit();
    let mut overlays = Vec::new();
    let modal = category_edit_modal(
        s,
        t,
        &kit,
        &mut overlays,
        "settings-category",
        submit_category_edit,
        cancel_category_edit,
        remove_category_edit,
        settings_category_can_submit(s),
    );
    let mut root = col()
        .key("settings-category-modal-root")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .child(modal);
    for overlay in overlays {
        root = root.child(overlay);
    }
    Some(root)
}

pub fn save_classes(s: &mut AppState) {
    if s.pages
        .category_builder
        .editor
        .pending_classes_write
        .is_some()
        || s.pages
            .category_builder
            .editor
            .classes_write_loader
            .is_busy()
    {
        return;
    }
    let local_classes = s.pages.category_builder.editor.classes.clone();
    let Some(local_classes) = local_classes else {
        let locale = crate::effective_locale(s);
        s.pages.category_builder.editor.mark_saved(&locale);
        return;
    };
    let loaded = load_editor_state(s);
    let mut sets = s
        .pages
        .category_builder
        .editor
        .category_sets
        .clone()
        .unwrap_or(loaded.sets);
    let active_ids = s
        .pages
        .category_builder
        .editor
        .active_set_ids
        .clone()
        .unwrap_or(loaded.active_ids);
    let synced_classes = sync_to_primary_set(&local_classes, &mut sets, &active_ids);
    let ordered_sets = ordered_active_sets(&sets, &active_ids);
    let legacy_classes = merge_category_sets(&ordered_sets);
    let value = classes_json(&legacy_classes);
    let editor_value = classes_json(&synced_classes);
    let input = SettingWriteInput {
        server_url: s.server_url.clone(),
        key: "classes".into(),
        value,
        additional_writes: vec![
            ("category_sets".into(), sets_to_json(&sets)),
            ("active_set_ids".into(), json!(active_ids)),
        ],
        editor_value: Some(editor_value),
    };
    let editor = &mut s.pages.category_builder.editor;
    editor.classes = Some(synced_classes);
    editor.pending_classes_write = Some(input.clone());
    request_setting_write(&editor.classes_write_loader, input);
}

fn color_from_hex(hex: &str) -> Option<Color> {
    let hex = hex.trim_start_matches('#');
    if hex.len() == 6 {
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        Some(rgb(r, g, b))
    } else if hex.len() == 3 {
        let r = u8::from_str_radix(&hex[0..1].repeat(2), 16).ok()?;
        let g = u8::from_str_radix(&hex[1..2].repeat(2), 16).ok()?;
        let b = u8::from_str_radix(&hex[2..3].repeat(2), 16).ok()?;
        Some(rgb(r, g, b))
    } else {
        None
    }
}

fn color_from_css(value: &str) -> Option<Color> {
    let value = value.trim();
    if value.starts_with('#') {
        return color_from_hex(value);
    }
    let lower = value.to_ascii_lowercase();
    let (inner, rgba) = if let Some(inner) = lower.strip_prefix("rgba(") {
        (inner, true)
    } else if let Some(inner) = lower.strip_prefix("rgb(") {
        (inner, false)
    } else {
        return None;
    };
    let inner = inner.strip_suffix(')')?;
    let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
    if parts.len() != if rgba { 4 } else { 3 } {
        return None;
    }
    let channel = |part: &str| -> Option<u8> {
        let value = part.parse::<f32>().ok()?;
        (value.is_finite() && (0.0..=255.0).contains(&value)).then(|| value.round() as u8)
    };
    let mut color = rgb(channel(parts[0])?, channel(parts[1])?, channel(parts[2])?);
    if rgba {
        let alpha = parts[3].parse::<f32>().ok()?;
        if !alpha.is_finite() {
            return None;
        }
        color.a = alpha.clamp(0.0, 1.0);
    }
    Some(color)
}

pub fn swatch_color(value: &str) -> Color {
    color_from_css(value).unwrap_or(rgb(204, 204, 204))
}

/// Validation used by category rule editors. Empty means rule type `none` and
/// is valid; a non-empty regex must compile with the same regex engine used by
/// the Rust server and the local category matcher.
pub fn valid_rule_regex(pattern: &str) -> bool {
    pattern.trim().is_empty() || regex::Regex::new(pattern).is_ok()
}

/// Port of upstream `isRegexBroad`: very short patterns and patterns matching
/// the canonical alphabet/numbers probe are almost certainly mistakes.
pub fn regex_is_broad(pattern: &str) -> bool {
    if pattern.len() < 3 {
        return true;
    }
    let Ok(re) = regex::Regex::new(pattern) else {
        return false;
    };
    let alphabet = "abcdefghijklmnopqrstuvwxyz";
    let probe = format!(
        "THIS STRING SHOULD PROBABLY NOT MATCH: {alphabet}{}{}",
        alphabet.to_uppercase(),
        "0123456789"
    );
    re.is_match(&probe)
}

/// JavaScript `Number(text)` for the numeric forms relevant to upstream form
/// input: decimal/exponent notation and unsigned hex/binary/octal literals.
fn js_number_value(text: &str) -> Option<f64> {
    if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        return u64::from_str_radix(hex, 16)
            .ok()
            .map(|number| number as f64);
    }
    if let Some(binary) = text.strip_prefix("0b").or_else(|| text.strip_prefix("0B")) {
        return u64::from_str_radix(binary, 2)
            .ok()
            .map(|number| number as f64);
    }
    if let Some(octal) = text.strip_prefix("0o").or_else(|| text.strip_prefix("0O")) {
        return u64::from_str_radix(octal, 8)
            .ok()
            .map(|number| number as f64);
    }
    text.parse::<f64>().ok()
}

/// Input semantics of upstream `priorityFromInput`: outer `None` means invalid;
/// inner `None` means the field was empty and the priority must be removed.
pub fn priority_from_input(value: &str) -> Option<Option<i64>> {
    if value.trim().is_empty() {
        return Some(None);
    }
    let number: f64 = js_number_value(value.trim())?;
    if number.is_finite() && number.fract() == 0.0 && number >= 0.0 && number <= i64::MAX as f64 {
        Some(Some(number as i64))
    } else {
        None
    }
}

fn normalize_select_key_list(keys: &[String]) -> Option<Vec<String>> {
    let mut unique = Vec::new();
    for key in keys {
        if !key.is_empty() && !unique.iter().any(|existing| existing == key) {
            unique.push(key.clone());
        }
    }
    if unique.is_empty() {
        None
    } else {
        Some(unique)
    }
}

fn path_starts_with(path: &[String], prefix: &[String]) -> bool {
    path.len() >= prefix.len() && path[..prefix.len()] == prefix[..]
}

/// Everything the shared category modal submits. This mirrors the upstream modal's
/// normalized submit model. Score input preserves the original JSON value while
/// it is pristine, just as an untouched Vue `v-model` input does; once edited,
/// the DOM input submits text.
#[derive(Clone, Debug, PartialEq)]
pub struct CategoryDraft {
    pub name: Vec<String>,
    pub rule_none: bool,
    pub regex: String,
    pub ignore_case: bool,
    pub color: Option<String>,
    pub select_keys: Vec<String>,
    pub priority_input: String,
    /// `None` means inherit; `Some` is the explicit input text.
    pub score_input: Option<String>,
    /// Whether the explicit score field still holds its unedited initial value.
    pub score_input_pristine: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CategoryUpdateError {
    EmptyName,
    InvalidRegex,
    InvalidPriority,
    InvalidParent,
}

/// Apply the upstream `updateClass` mutation, including validation performed
/// by `CategoryEditModal.handleSubmit`. The category is found by numeric
/// runtime id, never by path: duplicate identical paths remain independently
/// addressable. An idless (`None`) submission is appended with
/// `max(existing ids) + 1`, matching upstream's `new_class.id` branch.
pub fn apply_category_update(
    classes: &mut Vec<CatEdit>,
    edited_id: Option<i64>,
    draft: &CategoryDraft,
) -> Result<(), CategoryUpdateError> {
    if draft.name.is_empty() || draft.name.iter().any(|part| part.is_empty()) {
        return Err(CategoryUpdateError::EmptyName);
    }
    if !draft.rule_none && (draft.regex.is_empty() || !valid_rule_regex(&draft.regex)) {
        return Err(CategoryUpdateError::InvalidRegex);
    }
    let priority = if draft.rule_none {
        Some(None)
    } else {
        priority_from_input(&draft.priority_input)
    };
    let Some(priority) = priority else {
        return Err(CategoryUpdateError::InvalidPriority);
    };
    // Upstream reads `old_class` as `classes.find(c => c.id === new_class.id)`
    // before the idless branch, so an idless submission takes its rename
    // propagation origin from the first idless class in the list. When no
    // class matches, upstream throws; the append still makes sense without an
    // origin, so the draft itself is used, which makes propagation a no-op.
    let appending = edited_id.is_none();
    let original_index = classes.iter().position(|cat| cat.id == edited_id);
    if !appending && original_index.is_none() {
        return Err(CategoryUpdateError::InvalidParent);
    }
    let (own, original_score) = match original_index {
        Some(index) => (classes[index].name.clone(), classes[index].score().cloned()),
        None => (draft.name.clone(), None),
    };
    // Upstream does not parse or validate the productivity-score input. An
    // untouched input submits the original JavaScript value (often numeric);
    // once edited, DOM input semantics submit its exact string.
    let score = draft.score_input.as_ref().map(|input| {
        if draft.score_input_pristine {
            original_score.clone().unwrap_or_else(|| json!(input))
        } else {
            json!(input)
        }
    });
    let depth = own.len();

    if appending {
        // Upstream's idless branch: the submitted class is appended, never
        // merged into the class the id lookup happened to find. The modal
        // submits a fresh rule/data object, so no unknown fields survive.
        let mut extra_rule = serde_json::Map::new();
        let mut extra_data = serde_json::Map::new();
        if !draft.rule_none {
            if let Some(keys) = normalize_select_key_list(&draft.select_keys) {
                extra_rule.insert("select_keys".into(), json!(keys));
            }
            if let Some(value) = priority {
                extra_rule.insert("priority".into(), json!(value));
            }
        }
        if let Some(value) = &score {
            extra_data.insert("score".into(), value.clone());
        }
        let id = next_class_id(classes);
        classes.push(CatEdit {
            id: Some(id),
            name: draft.name.clone(),
            rule_none: draft.rule_none,
            regex: if draft.rule_none {
                String::new()
            } else {
                draft.regex.clone()
            },
            ignore_case: !draft.rule_none && draft.ignore_case,
            color: draft.color.clone(),
            extra_rule,
            extra_data,
        });
        // No children can hang below a class that did not exist before this
        // submit, so upstream's rename propagation is necessarily a no-op
        // here (or a duplicate-path rename, which the shared loop below
        // already covers when `own` came from a found idless class).
        return Ok(());
    }

    let Some(index) = classes.iter().position(|cat| cat.id == edited_id) else {
        return Err(CategoryUpdateError::InvalidParent);
    };
    {
        let cat = &mut classes[index];
        cat.name = draft.name.clone();
        cat.color = draft.color.clone();
        if draft.rule_none {
            // Upstream submits exactly `{type: 'none'}` for a none rule.
            cat.rule_none = true;
            cat.regex.clear();
            cat.ignore_case = false;
            cat.extra_rule.clear();
        } else {
            cat.rule_none = false;
            cat.regex = draft.regex.clone();
            cat.ignore_case = draft.ignore_case;
            cat.extra_rule.remove(GENERATED_PARENT_RULE_MARKER);
            match normalize_select_key_list(&draft.select_keys) {
                Some(keys) => {
                    cat.extra_rule.insert("select_keys".into(), json!(keys));
                }
                None => {
                    cat.extra_rule.remove("select_keys");
                }
            }
            // Priority replaces legacy weight outright on every regex submit.
            cat.extra_rule.remove("weight");
            match priority {
                Some(value) => {
                    cat.extra_rule.insert("priority".into(), json!(value));
                }
                None => {
                    cat.extra_rule.remove("priority");
                }
            }
        }
        // Upstream submits a fresh `data` object containing only color and
        // score. Unlike rule objects, unknown data fields do not survive.
        cat.extra_data.clear();
        if let Some(value) = score {
            cat.extra_data.insert("score".into(), json!(value));
        }
    }

    // Renaming a parent renames only strictly deeper paths with the exact old
    // prefix, never same-length siblings (#702).
    if own != draft.name {
        for child in classes.iter_mut() {
            if child.id != edited_id
                && child.name.len() > depth
                && path_starts_with(&child.name, &own)
            {
                let tail = child.name[depth..].to_vec();
                child.name = draft.name.iter().cloned().chain(tail).collect();
            }
        }
    }
    Ok(())
}

// ── Category sets ───────────────────────────────────────────────────────────
//
// Port of the multi-set model in upstream `util/classes.ts` and
// `stores/categories.ts`: named sets in the server setting `category_sets`,
// the priority-ordered selection in `active_set_ids`, and the merged legacy
// `classes` key kept for every other reader. Acta ships no preset sets, so the
// preset branches of upstream `loadCategories` are empty by definition here.

/// A named category set, the wire shape of one `category_sets` entry.
/// `tombstones` are JSON-encoded category paths hidden from secondary sets
/// when this set is primary.
#[derive(Clone, Debug, PartialEq)]
pub struct CategorySet {
    pub id: String,
    pub categories: Vec<CatEdit>,
    pub tombstones: Vec<String>,
}

/// Upstream keys categories by `JSON.stringify(name)` everywhere.
pub fn name_key(name: &[String]) -> String {
    json!(name).to_string()
}

/// Port of `mergeCategorySets`: first set wins per name; the primary set's
/// tombstones hide matching names from every secondary set.
pub fn merge_category_sets(sets: &[&CategorySet]) -> Vec<CatEdit> {
    let mut seen = std::collections::HashSet::new();
    let hidden: std::collections::HashSet<&String> = sets
        .first()
        .map(|set| set.tombstones.iter().collect())
        .unwrap_or_default();
    let mut merged = Vec::new();
    for (index, set) in sets.iter().enumerate() {
        for cat in &set.categories {
            let key = name_key(&cat.name);
            if !seen.contains(&key) && (index == 0 || !hidden.contains(&key)) {
                seen.insert(key);
                merged.push(cat.clone());
            }
        }
    }
    merged
}

/// Port of `createMissingParents`: synthesize rule-less parent categories for
/// any path whose ancestor is missing, recursively.
pub fn create_missing_parents(classes: &[CatEdit]) -> Vec<CatEdit> {
    let mut out = classes.to_vec();
    let mut names: std::collections::HashSet<String> =
        out.iter().map(|cat| name_key(&cat.name)).collect();
    let mut index = 0;
    while index < out.len() {
        let name = out[index].name.clone();
        for depth in 1..name.len() {
            let parent = &name[..depth];
            let key = name_key(parent);
            if !names.contains(&key) {
                names.insert(key);
                out.push(generated_parent(parent));
            }
        }
        index += 1;
    }
    out
}

/// Active sets in priority order: `active_ids[0]` is primary. The order of the
/// stored `category_sets` array is unrelated to priority.
pub fn ordered_active_sets<'a>(
    sets: &'a [CategorySet],
    active_ids: &[String],
) -> Vec<&'a CategorySet> {
    active_ids
        .iter()
        .filter_map(|id| sets.iter().find(|set| &set.id == id))
        .collect()
}

/// The effective class list: active sets merged in priority order with
/// implicit parents synthesized. Mirrors upstream `computeEffectiveClasses`,
/// which is `assignIds(createMissingParents(merged))`: positional runtime ids
/// are part of the effective view.
pub fn compute_effective_classes(sets: &[CategorySet], active_ids: &[String]) -> Vec<CatEdit> {
    let mut classes =
        create_missing_parents(&merge_category_sets(&ordered_active_sets(sets, active_ids)));
    assign_ids(&mut classes);
    classes
}

/// Port of `syncToPrimarySet`: copy the current effective classes back into
/// the primary active set, splitting merged views by provenance. Secondary
/// sets are never written; names removed from them are masked by tombstones
/// on the primary set. Returns the recomputed effective classes.
pub fn sync_to_primary_set(
    classes: &[CatEdit],
    sets: &mut [CategorySet],
    active_ids: &[String],
) -> Vec<CatEdit> {
    if active_ids.is_empty() || sets.is_empty() {
        return classes.to_vec();
    }
    let primary_id = active_ids[0].clone();
    let Some(primary_index) = sets.iter().position(|set| set.id == primary_id) else {
        return classes.to_vec();
    };
    let current = classes.to_vec();
    if active_ids.len() == 1 {
        sets[primary_index].categories = current;
        return compute_effective_classes(sets, active_ids);
    }

    let primary_names: std::collections::HashSet<String> = sets[primary_index]
        .categories
        .iter()
        .map(|cat| name_key(&cat.name))
        .collect();
    let mut secondary: std::collections::HashMap<String, CatEdit> =
        std::collections::HashMap::new();
    for id in &active_ids[1..] {
        if let Some(set) = sets.iter().find(|set| &set.id == id) {
            for cat in &set.categories {
                secondary
                    .entry(name_key(&cat.name))
                    .or_insert_with(|| cat.clone());
            }
        }
    }
    let merged = merge_category_sets(&ordered_active_sets(sets, active_ids));
    let merged_names: std::collections::HashSet<String> =
        merged.iter().map(|cat| name_key(&cat.name)).collect();
    let current_names: std::collections::HashSet<String> =
        current.iter().map(|cat| name_key(&cat.name)).collect();
    let mut tombstones: std::collections::HashSet<String> =
        sets[primary_index].tombstones.iter().cloned().collect();
    for name in secondary.keys() {
        if merged_names.contains(name) && !current_names.contains(name) {
            tombstones.insert(name.clone());
        }
    }
    // Explicitly re-adding a hidden name restores it.
    for name in &current_names {
        tombstones.remove(name);
    }
    sets[primary_index].tombstones = tombstones.into_iter().collect();
    sets[primary_index].tombstones.sort();

    let mut synthesized: std::collections::HashMap<String, CatEdit> =
        std::collections::HashMap::new();
    for cat in create_missing_parents(&merged) {
        let key = name_key(&cat.name);
        if !merged_names.contains(&key) {
            synthesized.insert(key, cat);
        }
    }

    sets[primary_index].categories = current
        .into_iter()
        .filter(|cat| {
            let key = name_key(&cat.name);
            if primary_names.contains(&key) {
                return true;
            }
            let inherited = secondary.get(&key).or_else(|| synthesized.get(&key));
            // Unchanged inherited copies (and untouched synthesized parents)
            // stay out of the primary set; everything else becomes an override.
            inherited != Some(cat)
        })
        .collect();
    compute_effective_classes(sets, active_ids)
}

pub fn sets_to_json(sets: &[CategorySet]) -> Value {
    Value::Array(
        sets.iter()
            .map(|set| {
                let mut object = json!({
                    "id": set.id,
                    "categories": set.categories.iter().map(CatEdit::to_json).collect::<Vec<_>>(),
                });
                if !set.tombstones.is_empty() {
                    object["tombstones"] = json!(set.tombstones);
                }
                object
            })
            .collect(),
    )
}

pub fn set_from_json(value: &Value) -> Option<CategorySet> {
    let id = value.get("id")?.as_str()?.to_string();
    let categories = value
        .get("categories")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(CatEdit::from_json).collect())
        .unwrap_or_default();
    let tombstones = value
        .get("tombstones")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    Some(CategorySet {
        id,
        categories,
        tombstones,
    })
}

pub fn sets_from_json(value: &Value) -> Vec<CategorySet> {
    value
        .as_array()
        .map(|items| items.iter().filter_map(set_from_json).collect())
        .unwrap_or_default()
}

// Colors the default categories had before the palette was softened (#1058).
// Stored installs carry these; they still count as install defaults and are
// shown in the current default color.
pub fn legacy_default_color(name: &[String]) -> Option<&'static str> {
    match name.join(">").as_str() {
        "Work" => Some("#0F0"),
        "Media" => Some("#F33"),
        "Media>Games" => Some("#F80"),
        "Media>Video" => Some("#F33"),
        "Media>Social Media" => Some("#FCC400"),
        "Media>Music" => Some("#A8FC00"),
        "Comms" => Some("#9FF"),
        _ => None,
    }
}

/// Port of `migrateLegacyDefaultColors`: show stored legacy default colors in
/// the current default color; keep every color the user picked themselves.
pub fn migrate_legacy_default_colors(classes: &[CatEdit]) -> Vec<CatEdit> {
    let defaults = default_classes();
    classes
        .iter()
        .map(|cat| {
            let Some(legacy) = legacy_default_color(&cat.name) else {
                return cat.clone();
            };
            let matches_legacy = cat
                .color
                .as_deref()
                .is_some_and(|color| color.eq_ignore_ascii_case(legacy));
            if !matches_legacy {
                return cat.clone();
            }
            let current = defaults
                .iter()
                .find(|reference| reference.name == cat.name)
                .and_then(|reference| reference.color.clone());
            match current {
                Some(color) => CatEdit {
                    color: Some(color),
                    ..cat.clone()
                },
                None => cat.clone(),
            }
        })
        .collect()
}

/// Port of `loadCategories` minus the preset branches (Acta ships no presets,
/// so upstream's preset list is empty by definition): stored sets win, the
/// legacy flat `classes` setting is wrapped into the `default` set, and the
/// selection never dangles.
pub fn load_category_sets(
    sets_value: &Value,
    active_ids_value: &Value,
    classes_value: &Value,
) -> (Vec<CategorySet>, Vec<String>) {
    let stored = sets_from_json(sets_value);
    let (mut sets, mut active_ids) = if !stored.is_empty() {
        let sets = stored
            .into_iter()
            .map(|set| CategorySet {
                categories: migrate_legacy_default_colors(&set.categories),
                ..set
            })
            .collect::<Vec<_>>();
        let ids: Vec<String> = active_ids_value
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_string))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let first = sets.first().map(|set| set.id.clone()).unwrap_or_default();
        let ids = if ids.is_empty() { vec![first] } else { ids };
        (sets, ids)
    } else {
        // In JS an empty stored array is truthy, so a deliberately empty
        // `classes` list stays empty; only a missing key yields the defaults.
        let legacy = if classes_value.is_array() {
            parse_classes(classes_value)
        } else {
            default_classes()
        };
        let set = CategorySet {
            id: "default".into(),
            categories: migrate_legacy_default_colors(&legacy),
            tombstones: Vec::new(),
        };
        (vec![set], vec!["default".to_string()])
    };
    if sets.is_empty() {
        sets.push(CategorySet {
            id: "default".into(),
            categories: default_classes(),
            tombstones: Vec::new(),
        });
    }
    active_ids.retain(|id| sets.iter().any(|set| &set.id == id));
    if active_ids.is_empty() {
        active_ids = vec![sets[0].id.clone()];
    }
    (sets, active_ids)
}

/// Category-set state loaded from server settings, ready for the editor.
pub struct LoadedCategories {
    pub sets: Vec<CategorySet>,
    pub active_ids: Vec<String>,
    pub classes: Vec<CatEdit>,
}

/// Load the effective editing state from server settings the way upstream's
/// store `load()` does: sets plus the merged, parent-completed class list.
pub fn load_editor_state(s: &AppState) -> LoadedCategories {
    let (sets, active_ids) = load_category_sets(
        &effective(s, "category_sets"),
        &effective(s, "active_set_ids"),
        &effective(s, "classes"),
    );
    let classes = compute_effective_classes(&sets, &active_ids);
    LoadedCategories {
        sets,
        active_ids,
        classes,
    }
}

/// Materialize the editor's upstream-like in-memory category store. Class
/// mutations predate the set UI in Acta, so a dirty flat class list is first
/// synced back into its primary set instead of being discarded.
fn ensure_editor_store(s: &mut AppState) {
    let loaded = load_editor_state(s);
    let editor = &mut s.pages.category_builder.editor;
    if editor.category_sets.is_none() || editor.active_set_ids.is_none() {
        let mut sets = editor.category_sets.take().unwrap_or(loaded.sets);
        let active_ids = editor.active_set_ids.take().unwrap_or(loaded.active_ids);
        if let Some(classes) = editor.classes.clone() {
            let synced = sync_to_primary_set(&classes, &mut sets, &active_ids);
            editor.classes = Some(synced);
        }
        editor.category_sets = Some(sets);
        editor.active_set_ids = Some(active_ids);
    }
    if editor.classes.is_none() {
        editor.ensure_loaded(loaded.classes);
    }
}

fn sync_editor_to_primary(editor: &mut EditorState) {
    let (Some(classes), Some(mut sets), Some(active_ids)) = (
        editor.classes.clone(),
        editor.category_sets.clone(),
        editor.active_set_ids.clone(),
    ) else {
        return;
    };
    let synced = sync_to_primary_set(&classes, &mut sets, &active_ids);
    editor.category_sets = Some(sets);
    editor.classes = Some(synced);
}

/// Port of the store's `switchToSet`: edits are first synchronized into the
/// previously primary set, then the selected set becomes the only active set.
fn switch_category_set(s: &mut AppState, id: &str) {
    ensure_editor_store(s);
    let editor = &mut s.pages.category_builder.editor;
    if !editor
        .category_sets
        .as_ref()
        .is_some_and(|sets| sets.iter().any(|set| set.id == id))
    {
        return;
    }
    let changed = editor
        .active_set_ids
        .as_ref()
        .is_none_or(|ids| ids.len() != 1 || ids[0] != id);
    sync_editor_to_primary(editor);
    let sets = editor.category_sets.clone().unwrap_or_default();
    let ids = vec![id.to_string()];
    editor.classes = Some(compute_effective_classes(&sets, &ids));
    editor.active_set_ids = Some(ids);
    editor.dirty = changed;
    editor.editing = None;
}

/// Port of `createSet` followed by the view's immediate `switchToSet`. The
/// store itself does not reject exact duplicates because upstream validates in
/// the modal; this helper carries that validation into the shared UI action.
fn create_category_set(s: &mut AppState, name: &str) -> bool {
    let name = name.trim();
    if name.is_empty() {
        return false;
    }
    ensure_editor_store(s);
    if s.pages
        .category_builder
        .editor
        .category_sets
        .as_ref()
        .is_some_and(|sets| sets.iter().any(|set| set.id == name))
    {
        return false;
    }
    s.pages
        .category_builder
        .editor
        .category_sets
        .as_mut()
        .expect("ensured category sets")
        .push(CategorySet {
            id: name.to_string(),
            categories: Vec::new(),
            tombstones: Vec::new(),
        });
    switch_category_set(s, name);
    true
}

/// Port of the store's `importSetOnTop`: preserve local edits against the
/// old sets, replace or create the imported secondary set, and layer it above
/// lower-priority sets without syncing the stale pre-import view again.
fn import_named_add_on_top(s: &mut AppState) {
    let Some((mut id, categories)) = s.pages.category_builder.editor.pending_import_set.take()
    else {
        return;
    };
    ensure_editor_store(s);
    {
        let editor = &mut s.pages.category_builder.editor;
        sync_editor_to_primary(editor);
    }
    let editor = &mut s.pages.category_builder.editor;
    let primary = editor
        .active_set_ids
        .as_ref()
        .and_then(|ids| ids.first())
        .cloned()
        .unwrap_or_else(|| "default".into());
    if id == primary {
        loop {
            id.push_str("-imported");
            if !editor
                .category_sets
                .as_ref()
                .is_some_and(|sets| sets.iter().any(|set| set.id == id))
            {
                break;
            }
        }
    }
    if let Some(existing) = editor
        .category_sets
        .as_mut()
        .and_then(|sets| sets.iter_mut().find(|set| set.id == id))
    {
        existing.categories = categories;
    } else {
        editor
            .category_sets
            .as_mut()
            .expect("ensured category sets")
            .push(CategorySet {
                id: id.clone(),
                categories,
                tombstones: Vec::new(),
            });
    }
    let mut active_ids = editor.active_set_ids.clone().unwrap_or_default();
    if !active_ids.contains(&id) {
        active_ids.push(id);
    }
    let sets = editor.category_sets.clone().unwrap_or_default();
    editor.classes = Some(compute_effective_classes(&sets, &active_ids));
    editor.active_set_ids = Some(active_ids);
    editor.dirty = true;
    editor.editing = None;
    editor.status = "Imported categories. Save to make them durable.".into();
}

/// Port of the view's `onImportReplace`: resolve inactive-set id collisions,
/// replace or create that set, then make it primary unless it already was.
fn import_named_replace(s: &mut AppState) {
    let Some((id, categories)) = s.pages.category_builder.editor.pending_import_set.take() else {
        return;
    };
    ensure_editor_store(s);
    let primary = s
        .pages
        .category_builder
        .editor
        .active_set_ids
        .as_ref()
        .and_then(|ids| ids.first())
        .cloned()
        .unwrap_or_else(|| "default".into());
    let mut set_id = id;
    loop {
        let collision = s
            .pages
            .category_builder
            .editor
            .category_sets
            .as_ref()
            .is_some_and(|sets| sets.iter().any(|set| set.id == set_id && set.id != primary));
        if !collision {
            break;
        }
        set_id.push_str("-imported");
    }

    let exists = s
        .pages
        .category_builder
        .editor
        .category_sets
        .as_ref()
        .is_some_and(|sets| sets.iter().any(|set| set.id == set_id));
    if exists {
        if let Some(existing) = s
            .pages
            .category_builder
            .editor
            .category_sets
            .as_mut()
            .and_then(|sets| sets.iter_mut().find(|set| set.id == set_id))
        {
            existing.categories = categories;
        }
        if set_id == primary {
            let editor = &mut s.pages.category_builder.editor;
            let sets = editor.category_sets.clone().unwrap_or_default();
            let active_ids = editor.active_set_ids.clone().unwrap_or_default();
            editor.classes = Some(compute_effective_classes(&sets, &active_ids));
            editor.editing = None;
        } else {
            switch_category_set(s, &set_id);
        }
    } else {
        s.pages
            .category_builder
            .editor
            .category_sets
            .as_mut()
            .expect("ensured category sets")
            .push(CategorySet {
                id: set_id.clone(),
                categories,
                tombstones: Vec::new(),
            });
        switch_category_set(s, &set_id);
    }
    let editor = &mut s.pages.category_builder.editor;
    editor.dirty = true;
    editor.status = "Imported categories. Save to make them durable.".into();
}

/// Port of `deleteSet`: remove the set, replace an empty active list with the
/// first remaining set or an empty default, then recompute effective classes.
fn delete_category_set(s: &mut AppState, id: &str) -> bool {
    ensure_editor_store(s);
    let editor = &mut s.pages.category_builder.editor;
    let Some(sets) = editor.category_sets.as_mut() else {
        return false;
    };
    if sets.len() <= 1 {
        return false;
    }
    let Some(index) = sets.iter().position(|set| set.id == id) else {
        return false;
    };
    sets.remove(index);
    let mut active_ids = editor.active_set_ids.clone().unwrap_or_default();
    active_ids.retain(|active| active != id);
    if active_ids.is_empty() {
        active_ids.push(
            editor
                .category_sets
                .as_ref()
                .and_then(|sets| sets.first())
                .map(|set| set.id.clone())
                .unwrap_or_else(|| "default".into()),
        );
    }
    if editor
        .category_sets
        .as_ref()
        .is_some_and(|sets| sets.is_empty())
    {
        editor.category_sets = Some(vec![CategorySet {
            id: "default".into(),
            categories: Vec::new(),
            tombstones: Vec::new(),
        }]);
    }
    let sets = editor.category_sets.clone().unwrap_or_default();
    editor.classes = Some(compute_effective_classes(&sets, &active_ids));
    editor.active_set_ids = Some(active_ids);
    editor.dirty = true;
    editor.editing = None;
    true
}

/// Port of `setActiveSets`: multiple sets are layered in priority order and
/// changing that layer selection is itself unsaved store state.
fn set_active_category_sets(s: &mut AppState, ids: Vec<String>) {
    ensure_editor_store(s);
    let editor = &mut s.pages.category_builder.editor;
    sync_editor_to_primary(editor);
    let sets = editor.category_sets.clone().unwrap_or_default();
    editor.classes = Some(compute_effective_classes(&sets, &ids));
    editor.active_set_ids = Some(ids);
    editor.dirty = true;
    editor.editing = None;
}

pub(crate) fn valid_nonempty_rule_regex(pattern: &str) -> bool {
    !pattern.is_empty() && valid_rule_regex(pattern)
}

pub(crate) fn category_path_key(name: &[String]) -> String {
    // Upstream compares category values as deep arrays. JSON encoding keeps
    // segment boundaries exact even when a segment contains the control
    // separator used by the tree editor's internal `CatEdit::key` shorthand.
    serde_json::to_string(name).unwrap_or_default()
}

pub(crate) fn sorted_category_select_entries(mut classes: Vec<CatEdit>) -> Vec<CatEdit> {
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

pub(crate) fn word_button(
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

pub(crate) fn outline_button(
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

static TRASH_ICON: Icon = Icon::svg(
    "trash",
    r#"<svg viewBox="0 0 448 512"><path d="M432 32c8.8 0 16 7.2 16 16v32c0 8.8-7.2 16-16 16h-416c-8.8 0-16-7.2-16-16v-32c0-8.8 7.2-16 16-16h120l9.4-18.7c3.6-7.3 13.1-13.3 21.3-13.3h0.1 114.3 0c8.2 0 17.8 6 21.5 13.3l9.4 18.7h120zM53.2 467l-21.2-339h384l-21.2 339c-1.6 24.8-23 45-47.9 45h-245.8c-24.9 0-46.3-20.2-47.9-45z" fill="currentColor"/></svg>"#,
);

fn danger_modal_button(
    key: String,
    icon_key: String,
    label: impl Into<String>,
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
        .h(38.0)
        .px(12.0)
        .center()
        .radius(4.0)
        .border(1.0, rgb(220, 53, 69))
        .fill(rgb(220, 53, 69))
        .hover_fill(rgb(200, 35, 51))
        .child(
            row()
                .center_y()
                .gap(4.0)
                .child(
                    icon(&TRASH_ICON, 14.0)
                        .key(icon_key)
                        .color(rgb(255, 255, 255)),
                )
                .child(text(label).font(type_::body()).color(rgb(255, 255, 255))),
        )
        .on_press(on_press)
}

fn secondary_modal_button(
    key: String,
    label: impl Into<String>,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let label = label.into();
    let fill = rgb(108, 117, 125);
    el().key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .h(38.0)
        .px(12.0)
        .center()
        .radius(4.0)
        .border(1.0, fill)
        .fill(fill)
        .hover_fill(rgb(90, 98, 104))
        .child(text(label).font(type_::body()).color(rgb(255, 255, 255)))
        .on_press(on_press)
}

pub(crate) fn primary_modal_button(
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
        .h(38.0)
        .px(12.0)
        .center()
        .radius(4.0)
        .border(1.0, t.primary)
        .fill(t.primary)
        .child(text(label).font(type_::body()).color(rgb(255, 255, 255)));
    if enabled {
        button
            .focusable(true)
            .focus_on_press()
            .press_on_return()
            .cursor(Cursor::Pointer)
            .hover_fill(t.primary)
            .on_press(on_press)
    } else {
        button.opacity(0.65).disabled(true)
    }
}

pub(crate) fn modal_frame(
    key_prefix: &'static str,
    title: &'static str,
    t: AwTheme,
    body: El,
    buttons: El,
    on_close: fn(&mut AppState),
) -> El {
    el().key(format!("{key_prefix}-modal-scrim"))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(rune::Color {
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
                .child(
                    col()
                        .key(format!("{key_prefix}-modal"))
                        .modal(true, on_close)
                        .w_full()
                        .max_w(500.0)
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
                                    el().key(format!("{key_prefix}-modal-close"))
                                        .role("button")
                                        .label("Close")
                                        .focusable(true)
                                        .focus_on_press()
                                        .press_on_return()
                                        .cursor(Cursor::Pointer)
                                        .child(text("×").font(type_::h5()).color(t.text_muted))
                                        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                                            on_close(s)
                                        }),
                                ),
                        )
                        .child(crate::shell::divider(t))
                        .child(body)
                        .child(crate::shell::divider(t))
                        .child(buttons),
                ),
        )
}

pub(crate) fn modal_text_field(
    key: impl Into<String>,
    label: &'static str,
    edit: &rune::TextEdit,
    access: impl Fn(&mut AppState) -> &mut rune::TextEdit + Copy + 'static,
    on_enter: Option<fn(&mut AppState)>,
    t: AwTheme,
) -> El {
    let key = key.into();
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

static CATEGORY_UNDO_ICON: Icon = Icon::svg(
    "undo",
    r#"<svg viewBox="0 0 512 512"><path d="M212.3 224.3h-200.3c-6.6 0-12-5.4-12-12v-200.3c0-6.6 5.4-12 12-12h48c6.6 0 12 5.4 12 12v78.1c45.8-50.8 112.3-82.6 186.2-82.1 136.9 1 246.4 111.6 246.2 248.5-0.3 136.7-111.2 247.5-248 247.5-64.1 0-122.5-24.3-166.5-64.2-5.1-4.6-5.3-12.6-0.5-17.4l34-34c4.5-4.5 11.7-4.7 16.4-0.5 31 27.5 71.9 44.1 116.6 44.1 97.3 0 176-78.7 176-176 0-97.3-78.7-176-176-176-58.5 0-110.3 28.5-142.3 72.3h98.3c6.6 0 12 5.4 12 12v48c0 6.6-5.4 12-12 12z" fill="currentColor"/></svg>"#,
);
static CATEGORY_EDIT_ICON: Icon = Icon::svg(
    "edit",
    r#"<svg viewBox="0 0 576 512"><path d="M402.6 83.2l90.2 90.2c3.8 3.8 3.8 10 0 13.8l-218.4 218.4-92.8 10.3c-12.4 1.4-22.9-9.1-21.5-21.5l10.3-92.8 218.4-218.4c3.8-3.8 10-3.8 13.8 0zM564.6 60.3c15.2 15.2 15.2 39.9 0 55.2l-35.4 35.4c-3.8 3.8-10 3.8-13.8 0l-90.2-90.2c-3.8-3.8-3.8-10 0-13.8l35.4-35.4c15.3-15.2 40-15.2 55.2 0zM384 346.2c0-3.2 1.3-6.2 3.5-8.5l40-40c7.6-7.5 20.5-2.2 20.5 8.5v157.8c0 26.5-21.5 48-48 48h-352c-26.5 0-48-21.5-48-48v-352c0-26.5 21.5-48 48-48h285.8c10.7 0 16.1 12.9 8.5 20.5l-40 40c-2.3 2.2-5.3 3.5-8.5 3.5h-229.8v320h320v-101.8z" fill="currentColor"/></svg>"#,
);
static CATEGORY_PLUS_ICON: Icon = Icon::svg(
    "plus",
    r#"<svg viewBox="0 0 448 512"><path d="M416 208c17.7 0 32 14.3 32 32v32c0 17.7-14.3 32-32 32h-144v144c0 17.7-14.3 32-32 32h-32c-17.7 0-32-14.3-32-32v-144h-144c-17.7 0-32-14.3-32-32v-32c0-17.7 14.3-32 32-32h144v-144c0-17.7 14.3-32 32-32h32c17.7 0 32 14.3 32 32v144h144z" fill="currentColor"/></svg>"#,
);

/// Borderless pill icon buttons used by CategoryEditTree rows upstream.
fn category_row_icon_button(
    key: String,
    label: &'static str,
    glyph: &'static Icon,
    color: Color,
    hover_fill: Color,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    el().key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .size(39.0, 29.0)
        .center()
        .radius(14.5)
        .fill(Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        })
        .hover_fill(hover_fill)
        .child(icon(glyph, 12.0).color(color))
        .on_press(on_press)
}

/// Bootstrap's normal 38px button used below the category tree upstream.
fn normal_action_button(
    key: impl Into<String>,
    label: impl Into<String>,
    fill: Color,
    border: Color,
    text_color: Color,
    hover_fill: Color,
    enabled: bool,
    glyph: Option<&'static Icon>,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let label = label.into();
    let mut content = row().center_y().gap(7.0);
    if let Some(glyph) = glyph {
        content = content.child(icon(glyph, 13.0).color(text_color));
    }
    content = content.child(text(label.clone()).font(type_::body()).color(text_color));
    let button = el()
        .key(key.into())
        .role("button")
        .label(label)
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .h(38.0)
        .px(12.0)
        .center()
        .radius(4.0)
        .border(1.0, border)
        .fill(fill)
        .hover_fill(hover_fill)
        .child(content);
    if enabled {
        button.on_press(on_press)
    } else {
        button.opacity(0.65).disabled(true)
    }
}

fn small_button(
    key: impl Into<String>,
    label: impl Into<String>,
    t: AwTheme,
    accent: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    small_button_styled(
        key,
        label,
        if accent { t.primary } else { t.surface },
        if accent { t.primary } else { t.border },
        if accent { Color::WHITE } else { t.text },
        if accent { t.primary } else { t.surface_muted },
        true,
        on_press,
    )
}

fn small_button_styled(
    key: impl Into<String>,
    label: impl Into<String>,
    fill: Color,
    border: Color,
    text_color: Color,
    hover_fill: Color,
    enabled: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let label = label.into();
    let button = el()
        .key(key.into())
        .role("button")
        .label(label.clone())
        .h(31.0)
        .px(8.0)
        .center()
        .radius(4.0)
        .fill(fill)
        .border(1.0, border)
        .child(text(label).font(type_::label()).color(text_color));
    if enabled {
        button
            .focusable(true)
            .focus_on_press()
            .press_on_return()
            .cursor(Cursor::Pointer)
            .hover_fill(hover_fill)
            .on_press(on_press)
    } else {
        button.opacity(0.65).disabled(true)
    }
}

fn small_icon_button_styled(
    key: impl Into<String>,
    label: impl Into<String>,
    glyph: &'static Icon,
    fill: Color,
    border: Color,
    text_color: Color,
    hover_fill: Color,
    enabled: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let label = label.into();
    let button = el()
        .key(key.into())
        .role("button")
        .label(label.clone())
        .h(31.0)
        .px(8.0)
        .center()
        .radius(4.0)
        .fill(fill)
        .border(1.0, border)
        .child(
            row()
                .center_y()
                .gap(4.0)
                .child(icon(glyph, 12.0).color(text_color))
                .child(text(label).font(type_::label()).color(text_color)),
        );
    if enabled {
        button
            .focusable(true)
            .focus_on_press()
            .press_on_return()
            .cursor(Cursor::Pointer)
            .hover_fill(hover_fill)
            .on_press(on_press)
    } else {
        button.opacity(0.65).disabled(true)
    }
}

fn small_success_button(
    key: impl Into<String>,
    label: impl Into<String>,
    t: AwTheme,
    enabled: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    small_button_styled(
        key,
        label,
        t.success,
        t.success,
        Color::WHITE,
        t.success,
        enabled,
        on_press,
    )
}

/// Flatten the category hierarchy in upstream render order. Root nodes are
/// sorted by their positional runtime id; descendants preserve the underlying
/// class array order because `build_category_hierarchy` filters without a sort.
fn category_hierarchy_rows(classes: &[CatEdit]) -> Vec<(usize, CatEdit, usize)> {
    let classes = create_missing_parents(classes);
    let mut children: HashMap<String, Vec<usize>> = HashMap::new();
    let mut roots = Vec::new();
    for (index, cat) in classes.iter().enumerate() {
        if cat.name.len() == 1 {
            roots.push(index);
        } else {
            let parent = cat.name[..cat.name.len() - 1].join("\u{1}");
            children.entry(parent).or_default().push(index);
        }
    }
    // lodash sortBy is stable and `c.id || 0` puts missing synthetic ids at
    // zero while preserving their input order among ties.
    roots.sort_by_key(|index| classes[*index].id.unwrap_or(0));

    fn visit(
        index: usize,
        depth: usize,
        classes: &[CatEdit],
        children: &HashMap<String, Vec<usize>>,
        rows: &mut Vec<(usize, CatEdit, usize)>,
    ) {
        let cat = &classes[index];
        fn descendant_count(
            index: usize,
            classes: &[CatEdit],
            children: &HashMap<String, Vec<usize>>,
        ) -> usize {
            children
                .get(&classes[index].key())
                .map(|child_indexes| {
                    child_indexes.len()
                        + child_indexes
                            .iter()
                            .map(|child| descendant_count(*child, classes, children))
                            .sum::<usize>()
                })
                .unwrap_or(0)
        }
        let child_count = descendant_count(index, classes, children);
        rows.push((depth, cat.clone(), child_count));
        if let Some(child_indexes) = children.get(&cat.key()) {
            for child in child_indexes {
                visit(*child, depth + 1, classes, children, rows);
            }
        }
    }

    let mut rows = Vec::new();
    for root in roots {
        visit(root, 0, &classes, &children, &mut rows);
    }
    rows
}

/// The category tree editor, used in the Categorization settings group.
/// Mirrors `CategorizationSettings.vue` + `CategoryEditTree.vue` +
/// `CategoryEditModal.vue` with the modal inlined under the edited row.
pub fn category_editor(s: &AppState, t: AwTheme) -> El {
    let locale = crate::effective_locale(s);
    let editor = &s.pages.category_builder.editor;
    let classes = editor.visible_classes(s);
    let dirty = editor.dirty;
    let saving = editor.pending_classes_write.is_some();
    let importing = editor.pending_import_path.is_some();
    let exporting = editor.pending_export.is_some();

    let rows = category_hierarchy_rows(&classes);
    let expanded_by_key: HashMap<String, bool> = rows
        .iter()
        .map(|(depth, cat, _)| {
            let key = cat.key();
            let expanded = if *depth == 0 {
                !editor.collapsed.contains(&key)
            } else {
                editor.expanded.contains(&key)
            };
            (key, expanded)
        })
        .collect();

    let mut list = col().w_full();
    for (depth, cat, child_count) in &rows {
        let has_children = *child_count > 0;
        // Rows are keyed by the numeric runtime id, matching upstream's
        // `_class.id` modal/element identity: duplicate identical paths must
        // not share element keys or editing state. The path remains part of
        // the key as a fallback for rows that never went through `assign_ids`.
        let path_key = cat.key();
        let key = match cat.id {
            Some(id) => format!("{id}:{path_key}"),
            None => format!("x:{path_key}"),
        };
        let row_expanded = expanded_by_key.get(&path_key).copied().unwrap_or(false);
        let depth_value = *depth;
        let indent = depth_value as f32 * 24.0;
        let color_dot = cat
            .color
            .clone()
            .map(|hex| el().size(14.0, 14.0).radius(7.0).fill(swatch_color(&hex)));
        let name = cat.name[*depth..].join(" ➤ ");
        let rule_label = if cat.rule_none {
            crate::i18n::tr(&locale, "ui.categoryEditor.noRule").to_string()
        } else {
            format!(
                "{} (regex): {}",
                crate::i18n::tr(&locale, "ui.categoryEditor.rule"),
                cat.regex
            )
        };

        let key_for_toggle = path_key.clone();
        let id_for_edit = cat.id;
        let cat_for_edit = cat.clone();
        let cat_name_for_child = cat.name.clone();

        let mut name_cell = row()
            .items_start()
            .gap(6.0)
            .pl(indent)
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .child(if has_children {
                icon(
                    if row_expanded {
                        &MINUS_SQUARE_ICON
                    } else {
                        &PLUS_SQUARE_ICON
                    },
                    11.5,
                )
                .color(t.text.alpha(0.8))
                .key(format!("exp-{key}"))
                .cursor(Cursor::Pointer)
                .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                    let editor = &mut s.pages.category_builder.editor;
                    if depth_value == 0 {
                        if !editor.collapsed.remove(&key_for_toggle) {
                            editor.collapsed.insert(key_for_toggle.clone());
                        }
                    } else if !editor.expanded.remove(&key_for_toggle) {
                        editor.expanded.insert(key_for_toggle.clone());
                    }
                })
            } else {
                row()
                    .items_start()
                    .child(el().w(14.4))
                    .child(icon(&CIRCLE_ICON, 5.8).color(t.text.alpha(0.6)))
                    .child(el().w(17.6))
                    .key(format!("exp-{key}"))
            })
            .child(
                text(name)
                    .font(type_::body())
                    .color(t.text)
                    .shrink()
                    .min_w(0.0),
            );
        if let Some(dot) = color_dot {
            name_cell = name_cell.child(dot);
        }
        if has_children {
            name_cell = name_cell.child(
                text(format!("({child_count})"))
                    .font(type_::body())
                    .color(t.text.alpha(0.5)),
            );
        }
        if let Some(score) = cat.score() {
            let numeric = score.as_f64().unwrap_or(f64::NAN);
            let mut display = score_input_text(score);
            if numeric >= 0.0 {
                display = format!("+{display}");
            }
            name_cell = name_cell.child(text(format!(" {display}")).font(type_::body()).color(
                if numeric > 0.0 {
                    rgb(0, 128, 0)
                } else {
                    rgb(255, 0, 0)
                },
            ));
        }

        let rule_content = if cat.rule_none {
            text(crate::i18n::tr(&locale, "ui.categoryEditor.noRule"))
                .font(type_::body())
                .color(t.text_muted)
                .w_full()
                .min_w(0.0)
        } else {
            let label = format!(
                "{} (regex): ",
                crate::i18n::tr(&locale, "ui.categoryEditor.rule")
            );
            let content = format!("{label}{}", cat.regex);
            // Upstream is one browser inline formatting context: ordinary
            // label text followed by a smaller pink mono `<code>` span. Rich
            // text preserves that exact wrapping behavior, including first-line
            // fragments beside the label and continuation lines at the column
            // edge; `wrap_anywhere` is Rune's overflow-wrap escape for long
            // unbroken regex tokens.
            let regex_start = label.len();
            rune::rich(
                content.clone(),
                vec![
                    rune::Span::new(regex_start, content.len())
                        .mono()
                        .size(14.0)
                        .color(rgb(232, 62, 140)),
                ],
            )
            .font(type_::body())
            .color(t.text)
            .w_full()
            .min_w(0.0)
            .wrap()
            .wrap_anywhere()
        };
        let actions = row()
            .child(
                category_row_icon_button(
                    format!("edit-{key}"),
                    "Edit category",
                    &CATEGORY_EDIT_ICON,
                    rgb(108, 117, 125),
                    rgb(226, 230, 234),
                    move |s: &mut AppState, _tx: &mut Tx| {
                        let server_classes = load_editor_state(s).classes;
                        let editor = &mut s.pages.category_builder.editor;
                        editor.ensure_loaded(server_classes);
                        if editor.editing == id_for_edit {
                            editor.editing = None;
                        } else if let Some(id) = id_for_edit {
                            editor.begin_edit(id, &cat_for_edit);
                        }
                    },
                )
                .ml(4.0),
            )
            .child(
                category_row_icon_button(
                    format!("child-{key}"),
                    "Add subclass",
                    &CATEGORY_PLUS_ICON,
                    rgb(40, 167, 69),
                    rgb(212, 237, 218),
                    move |s: &mut AppState, _tx: &mut Tx| {
                        let locale = crate::effective_locale(s);
                        let new_class = crate::i18n::tr(&locale, "ui.categoryEditor.newClass");
                        let regex_placeholder =
                            crate::i18n::tr(&locale, "ui.categoryEditor.regexPlaceholder");
                        let server_classes = load_editor_state(s).classes;
                        s.pages
                            .category_builder
                            .editor
                            .ensure_loaded(server_classes);
                        let editor = &mut s.pages.category_builder.editor;
                        let parent_key = cat_name_for_child.join("\u{1}");
                        if depth_value == 0 {
                            editor.collapsed.remove(&parent_key);
                        } else {
                            editor.expanded.insert(parent_key);
                        }
                        if let Some(classes) = &mut editor.classes {
                            let mut name = cat_name_for_child.clone();
                            name.push(new_class.into());
                            // Unique default name, as upstream (#702)
                            let mut counter = 2;
                            while classes.iter().any(|c| c.name == name) {
                                let mut retry = cat_name_for_child.clone();
                                retry.push(format!("{new_class} ({counter})"));
                                name = retry;
                                counter += 1;
                            }
                            // Upstream `addClass` assigns `max(id) + 1` before
                            // the modal opens on the new row, so deletion holes
                            // are never reused.
                            let new_id = next_class_id(classes);
                            let new_cat = CatEdit {
                                name: name.clone(),
                                rule_none: false,
                                regex: regex_placeholder.into(),
                                ignore_case: false,
                                color: None,
                                extra_rule: serde_json::Map::new(),
                                extra_data: serde_json::Map::new(),
                                id: Some(new_id),
                            };
                            classes.push(new_cat.clone());
                            editor.dirty = true;
                            editor.begin_edit(new_id, &new_cat);
                        }
                    },
                )
                .ml(4.0),
            );
        let rule_cell = if !cat.rule_none && regex_actions_below(&cat.regex) {
            col()
                .gap(4.0)
                .grow(2.0)
                .shrink()
                .min_w(0.0)
                .child(rule_content)
                .child(row().w_full().justify_end().child(actions))
        } else {
            row()
                .items_end()
                .grow(2.0)
                .shrink()
                .min_w(0.0)
                .child(rule_content)
                .child(actions.ml(-86.0))
        };

        let name_row = row()
            .w_full()
            .items_start()
            .child(name_cell)
            .child(rule_cell);

        let row_col = col().w_full().child(
            el().w_full()
                .py(8.0)
                .hover_fill(t.surface_muted)
                .radius(4.0)
                .child(name_row),
        );

        // Children are hidden while collapsed: filter them out by checking
        // ancestor collapsed keys.
        let mut hidden = false;
        for depth_cut in 1..cat.name.len() {
            let ancestor = cat.name[..depth_cut].join("\u{1}");
            if !expanded_by_key.get(&ancestor).copied().unwrap_or(false) {
                hidden = true;
            }
        }
        if !hidden {
            list = list.child(row_col);
        }
    }

    // Upstream puts only restore/import/export in the header. Add and Save
    // live below the tree; Discard appears inside the dirty warning alert.
    let header = row()
        .center_y()
        .gap(8.0)
        .child(
            text(crate::i18n::tr(
                &locale,
                "settings.categorization.categories",
            ))
            .font(type_::section())
            .color(t.text),
        )
        .child(spacer())
        .child(small_icon_button_styled(
            "cat-restore",
            crate::i18n::tr(&locale, "settings.categorization.restoreDefaults"),
            &CATEGORY_UNDO_ICON,
            t.surface,
            rgb(255, 193, 7),
            rgb(255, 193, 7),
            rgb(255, 224, 130),
            true,
            |s: &mut AppState, _tx: &mut Tx| {
                let editor = &mut s.pages.category_builder.editor;
                // Upstream `restoreDefaultClasses` is
                // `assignIds(createMissingParents(getDefaultClasses(activeId)))`;
                // the defaults have no missing parents, only the ids matter.
                let mut classes = default_classes();
                assign_ids(&mut classes);
                editor.classes = Some(classes);
                editor.dirty = true;
                editor.editing = None;
            },
        ))
        .child(small_button_styled(
            "cat-import",
            if importing {
                crate::i18n::tr(&locale, "buckets.importing")
            } else {
                crate::i18n::tr(&locale, "common.import")
            },
            t.surface,
            t.primary,
            t.primary,
            t.primary_soft,
            true,
            |s: &mut AppState, tx: &mut Tx| {
                if s.pages
                    .category_builder
                    .editor
                    .pending_import_path
                    .is_some()
                {
                    return;
                }
                let options = rune::FileDialogOptions {
                    title: "Import categories".into(),
                    ..Default::default()
                }
                .filter("JSON", &["json"]);
                tx.open_file(options, |s: &mut AppState, answer, _tx| {
                    let locale = crate::effective_locale(s);
                    let editor = &mut s.pages.category_builder.editor;
                    let Ok(Some(path)) = answer else {
                        return;
                    };
                    if !should_attempt_json_import(&path) {
                        crate::browser_alert(crate::i18n::tr(
                            &locale,
                            "settings.categorization.invalidImportType",
                        ));
                        return;
                    }
                    editor.pending_import_path = Some(path.clone());
                    editor.status = "Importing categories…".into();
                    editor.import_loader.request(path, move |path| {
                        let result = parse_import_file(&path, &locale);
                        CategoryImportAnswer { path, result }
                    });
                });
            },
        ))
        .child(small_button_styled(
            "cat-export",
            if exporting {
                crate::i18n::tr(&locale, "buckets.exporting")
            } else {
                crate::i18n::tr(&locale, "common.export")
            },
            t.surface,
            t.primary,
            t.primary,
            t.primary_soft,
            true,
            |s: &mut AppState, tx: &mut Tx| {
                if s.pages.category_builder.editor.pending_export.is_some() {
                    return;
                }
                let classes = s.pages.category_builder.editor.visible_classes(s);
                let active_id = s
                    .pages
                    .category_builder
                    .editor
                    .active_set_ids
                    .as_ref()
                    .and_then(|ids| ids.first())
                    .cloned()
                    .or_else(|| load_editor_state(s).active_ids.first().cloned())
                    .unwrap_or_else(|| "default".into());
                let export = json!({
                    "id": active_id,
                    "categories": classes.iter().map(CatEdit::to_json).collect::<Vec<_>>(),
                });
                let text = serde_json::to_string_pretty(&export).unwrap_or_else(|_| "{}".into());
                let fingerprint = export_fingerprint(&text);
                let options = rune::FileDialogOptions {
                    title: "Export categories".into(),
                    file_name: Some(format!("aw-category-export-{active_id}.json")),
                    ..Default::default()
                }
                .filter("JSON", &["json"]);
                tx.save_file(options, move |s: &mut AppState, answer, _tx| {
                    if let Ok(Some(path)) = answer {
                        let editor = &mut s.pages.category_builder.editor;
                        editor.pending_export = Some((path.clone(), fingerprint));
                        editor.status = "Exporting categories…".into();
                        let input = (path, fingerprint, text.clone());
                        editor
                            .export_loader
                            .request(input, |(path, fingerprint, text)| {
                                let result =
                                    std::fs::write(&path, text).map_err(|err| err.to_string());
                                CategoryExportAnswer {
                                    path,
                                    fingerprint,
                                    result,
                                }
                            });
                    }
                });
            },
        ));

    let dirty_alert = if dirty {
        Some(
            el().w_full()
                .key("cat-unsaved-alert")
                .fill(rgb(255, 243, 205))
                .border(1.0, rgb(255, 238, 186))
                .radius(4.0)
                .px(12.0)
                .py(8.0)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(8.0)
                        .child(
                            text(crate::i18n::tr(
                                &locale,
                                "settings.categorization.unsavedChanges",
                            ))
                            .font(type_::label())
                            .color(rgb(133, 100, 4)),
                        )
                        .child(spacer())
                        .child(small_success_button(
                            "cat-alert-save",
                            crate::i18n::tr(&locale, "common.save"),
                            t,
                            true,
                            |s: &mut AppState, _tx: &mut Tx| save_classes(s),
                        ))
                        .child(small_button_styled(
                            "cat-discard",
                            crate::i18n::tr(&locale, "settings.categorization.discard"),
                            rgb(255, 193, 7),
                            rgb(255, 193, 7),
                            rgb(33, 37, 41),
                            rgb(224, 168, 0),
                            true,
                            |s: &mut AppState, _tx: &mut Tx| {
                                let editor = &mut s.pages.category_builder.editor;
                                editor.classes = None;
                                editor.category_sets = None;
                                editor.active_set_ids = None;
                                editor.dirty = false;
                                editor.editing = None;
                            },
                        )),
                ),
        )
    } else {
        None
    };

    let bottom = row()
        .w_full()
        .center_y()
        .gap(8.0)
        .child(normal_action_button(
            "cat-add",
            crate::i18n::tr(&locale, "settings.categorization.addCategory"),
            rgb(108, 117, 125),
            rgb(108, 117, 125),
            Color::WHITE,
            rgb(90, 98, 104),
            true,
            Some(&CATEGORY_PLUS_ICON),
            |s: &mut AppState, _tx: &mut Tx| {
                let server_classes = load_editor_state(s).classes;
                s.pages
                    .category_builder
                    .editor
                    .ensure_loaded(server_classes);
                let editor = &mut s.pages.category_builder.editor;
                if let Some(classes) = &mut editor.classes {
                    // Upstream's top-level Add button does not uniquify the
                    // name; duplicate categories are representable and are
                    // distinguished by runtime id.
                    let name = vec!["New class".to_string()];
                    let new_id = next_class_id(classes);
                    let new_cat = CatEdit {
                        name,
                        rule_none: false,
                        regex: "FILL ME".into(),
                        ignore_case: false,
                        color: None,
                        extra_rule: serde_json::Map::new(),
                        extra_data: serde_json::Map::new(),
                        id: Some(new_id),
                    };
                    classes.push(new_cat.clone());
                    editor.dirty = true;
                    editor.begin_edit(new_id, &new_cat);
                }
            },
        ))
        .child(spacer())
        .child(normal_action_button(
            "cat-save",
            crate::i18n::tr(&locale, "common.save"),
            t.success,
            t.success,
            Color::WHITE,
            rgb(33, 136, 56),
            dirty,
            None,
            |s: &mut AppState, _tx: &mut Tx| save_classes(s),
        ));

    let mut root = col().w_full().gap(12.0).child(header);
    if let Some(alert) = dirty_alert {
        root = root.child(alert);
    }
    root = root.child(list).child(bottom);
    if saving {
        root = root.child(
            row()
                .center_y()
                .gap(6.0)
                .child(text("◌").font(type_::label()).color(t.text_muted))
                .child(
                    text("Saving categories…")
                        .font(type_::label())
                        .color(t.text_muted),
                ),
        );
    }
    if !editor.status.is_empty() {
        root = root.child(
            text(editor.status.clone())
                .font(type_::label())
                .color(t.text_muted),
        );
    }
    root
}

/// Small iOS-style switch used across the settings pages.
fn bootstrap_checkbox(key: impl Into<String>, checked: bool, t: AwTheme) -> El {
    let key = key.into();
    let fill = if checked { t.primary } else { t.surface };
    let border = if checked {
        t.primary
    } else {
        rgb(173, 181, 189)
    };
    let mut box_el = el()
        .key(key)
        .size(16.0, 16.0)
        .corners([4.0; 4])
        .border(1.0, border)
        .fill(fill)
        .center();
    if checked {
        box_el = box_el.child(
            text("✓")
                .font(rune::tok::TextStyle::new(10.0, 700.0).lh(10.0))
                .color(Color::WHITE),
        );
    }
    box_el
}

pub fn toggle_switch(
    key: impl Into<String>,
    on: bool,
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let key = key.into();
    let knob_x_fill = if on { t.primary } else { t.surface_muted };
    let fallback_label = key.replace('-', " ");
    el().key(key)
        .role("switch")
        .label(fallback_label)
        .focusable(true)
        .focus_on_press()
        .cursor(Cursor::Pointer)
        .size(36.0, 20.0)
        .radius(10.0)
        .fill(if on { t.primary } else { t.border })
        .border(1.0, if on { t.primary } else { t.border })
        .child(
            el().w_full().h_full().padding(2.0).child(
                row()
                    .w_full()
                    .child(if on { spacer() } else { el().size(0.0, 0.0) })
                    .child(
                        el().size(16.0, 16.0)
                            .radius(8.0)
                            .fill(if on { Color::WHITE } else { knob_x_fill })
                            .border(1.0, t.border),
                    ),
            ),
        )
        .on_press(on_press)
}

#[cfg(test)]
mod tests {
    use super::{
        CatEdit, EditorState, SettingWriteAnswer, SettingWriteInput, apply_classes_write_answer,
        apply_settings_write_answer, classes_json, default_classes, parse_import_file,
        regex_actions_below, regex_is_broad, valid_rule_regex,
    };
    use crate::AppState;
    use rune::Cx;
    use serde_json::json;

    fn write_input(key: &str, value: serde_json::Value) -> SettingWriteInput {
        SettingWriteInput {
            server_url: "http://127.0.0.1:5600".into(),
            key: key.into(),
            value,
            additional_writes: Vec::new(),
            editor_value: None,
        }
    }

    fn cat(regex: &str) -> CatEdit {
        CatEdit {
            name: vec!["Work".into()],
            rule_none: regex.trim().is_empty(),
            regex: regex.into(),
            ignore_case: false,
            color: None,
            extra_rule: serde_json::Map::new(),
            extra_data: serde_json::Map::new(),
            id: None,
        }
    }

    #[test]
    fn json_import_type_gate_matches_browser_file_type_rules() {
        use std::path::Path;
        assert!(!super::should_attempt_json_import(Path::new(
            "categories.png"
        )));
        assert!(!super::should_attempt_json_import(Path::new(
            "categories.mp4"
        )));
        assert!(!super::should_attempt_json_import(Path::new(
            "categories.mp3"
        )));
        assert!(super::should_attempt_json_import(Path::new(
            "categories.json"
        )));
        assert!(super::should_attempt_json_import(Path::new(
            "categories.txt"
        )));
        assert!(super::should_attempt_json_import(Path::new(
            "categories.bin"
        )));
        assert!(super::should_attempt_json_import(Path::new("categories")));
    }

    #[test]
    fn invalid_import_uses_blocking_alert_and_no_inline_error() {
        let mut app = crate::AppState::default();
        app.pages.category_builder.editor.pending_import_path =
            Some(std::path::PathBuf::from("/tmp/import.json"));

        super::apply_import_answer(
            &mut app,
            super::CategoryImportAnswer {
                path: std::path::PathBuf::from("/tmp/import.json"),
                result: Err(
                    "Could not import categories: file is not a valid JSON category export.".into(),
                ),
            },
        );

        assert_eq!(
            crate::take_browser_alerts(),
            ["Could not import categories: file is not a valid JSON category export."]
        );
        assert!(app.pages.category_builder.editor.status.is_empty());
    }

    #[test]
    fn duplicate_category_set_name_uses_blocking_alert_and_keeps_modal_open() {
        let mut app = crate::AppState::new("http://server".into());
        let mut core = crate::fixtures::core_fixture();
        core.settings = json!({});
        app.core = crate::model::Load::Ready(core);
        super::ensure_editor_store(&mut app);
        assert!(super::create_category_set(&mut app, "focus"));
        app.pages.category_builder.editor.create_set_name = rune::TextEdit::new("focus");
        app.pages.category_builder.editor.create_set_modal = true;

        super::submit_create_category_set(&mut app);

        assert_eq!(
            crate::take_browser_alerts(),
            ["A set named \"focus\" already exists."]
        );
        assert!(app.pages.category_builder.editor.create_set_modal);
        assert!(app.pages.category_builder.editor.status.is_empty());
    }

    #[test]
    fn import_validation_rejects_malformed_categories_instead_of_filtering() {
        let path =
            std::env::temp_dir().join(format!("acta-invalid-import-{}.json", std::process::id()));
        std::fs::write(
            &path,
            serde_json::to_string(&json!({
                "categories": [
                    {"name": ["Work", 3], "rule": {"type": "none"}},
                    {"name": ["NoRule"]}
                ]
            }))
            .unwrap(),
        )
        .unwrap();
        assert_eq!(
            parse_import_file(&path, "en").unwrap_err(),
            "Could not import categories: file is not a valid JSON category export."
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn regex_float_placement_tracks_final_line_space() {
        assert!(!regex_actions_below(
            "GitHub|Stack Overflow|BitBucket|Gitlab|vim|Spyder|^kate$|Ghidra|Scite|iTerm|Visual Studio Code"
        ));
        assert!(regex_actions_below(
            "reddit|Facebook|Twitter|Instagram|devRant|LinkedIn|Hacker News"
        ));
        assert!(!regex_actions_below(
            "Messenger|Telegram|Signal|WhatsApp|Rambox|Slack|Riot|Element|Discord|Nheko|NeoChat|Mattermost|^Texts$"
        ));
    }

    #[test]
    fn empty_rule_is_valid_none_and_nonempty_rule_must_compile() {
        assert!(valid_rule_regex(""));
        assert!(valid_rule_regex("cargo|vim"));
        assert!(!valid_rule_regex("["));
    }

    #[test]
    fn broad_regex_detection_matches_upstream_probe() {
        assert!(regex_is_broad(".*"));
        assert!(regex_is_broad("ab"));
        // `abc` is literally contained in the upstream alphabet probe.
        assert!(regex_is_broad("abc"));
        assert!(!regex_is_broad("cargo|vim"));
    }

    #[test]
    fn advanced_rule_and_data_fields_round_trip() {
        let cat = CatEdit::from_json(&json!({
            "name": ["Work"],
            "rule": {"type":"regex","regex":"code","priority":5,"select_keys":["app","title"]},
            "data": {"color":"#fff000","score":1.5,"private":true}
        }))
        .unwrap();
        let out = cat.to_json();
        assert_eq!(out["rule"]["priority"], 5);
        assert_eq!(out["rule"]["select_keys"], json!(["app", "title"]));
        assert_eq!(out["data"]["score"], 1.5);
        assert_eq!(out["data"]["private"], true);
    }

    #[test]
    fn failed_settings_write_rolls_back_matching_optimistic_value() {
        let mut s = crate::AppState::default();
        let input = write_input("theme", json!("dark"));
        s.pages
            .settings
            .overrides
            .insert("theme".into(), json!("dark"));
        s.pages.category_builder.editor.pending_setting_write = Some(input.clone());

        apply_settings_write_answer(
            &mut s,
            SettingWriteAnswer {
                input,
                result: Err("offline".into()),
            },
        );

        assert!(!s.pages.settings.overrides.contains_key("theme"));
        assert!(
            s.pages
                .category_builder
                .editor
                .pending_setting_write
                .is_none()
        );
    }

    #[test]
    fn stale_settings_answer_does_not_roll_back_newer_value() {
        let mut s = crate::AppState::default();
        let old = write_input("theme", json!("dark"));
        let new = write_input("theme", json!("light"));
        s.pages
            .settings
            .overrides
            .insert("theme".into(), json!("light"));
        s.pages.category_builder.editor.pending_setting_write = Some(new);

        apply_settings_write_answer(
            &mut s,
            SettingWriteAnswer {
                input: old,
                result: Err("offline".into()),
            },
        );

        assert_eq!(s.pages.settings.overrides["theme"], json!("light"));
    }

    #[test]
    fn successful_classes_save_marks_only_the_same_tree_clean() {
        let mut s = crate::AppState::default();
        s.pages
            .settings
            .overrides
            .insert("locale".into(), json!("en"));
        let classes = vec![cat("code")];
        let value = classes_json(&classes);
        s.pages.category_builder.editor.classes = Some(classes);
        s.pages.category_builder.editor.dirty = true;
        let input = write_input("classes", value.clone());
        s.pages.category_builder.editor.pending_classes_write = Some(input.clone());

        apply_classes_write_answer(
            &mut s,
            SettingWriteAnswer {
                input,
                result: Ok(()),
            },
        );

        let editor = &s.pages.category_builder.editor;
        assert!(!editor.dirty);
        assert!(editor.classes.is_none());
        assert_eq!(editor.status, "Settings saved.");
        assert_eq!(s.pages.settings.overrides["classes"], value);
    }

    #[test]
    fn classes_answer_after_newer_local_edit_does_not_mark_clean() {
        let mut s = crate::AppState::default();
        s.pages
            .settings
            .overrides
            .insert("locale".into(), json!("en"));
        let original = vec![cat("code")];
        let value = classes_json(&original);
        let mut edited = original.clone();
        edited[0].regex = "vim".into();
        s.pages.category_builder.editor.classes = Some(edited);
        s.pages.category_builder.editor.dirty = true;
        let input = write_input("classes", value.clone());
        s.pages.category_builder.editor.pending_classes_write = Some(input.clone());

        apply_classes_write_answer(
            &mut s,
            SettingWriteAnswer {
                input,
                result: Ok(()),
            },
        );

        let editor = &s.pages.category_builder.editor;
        assert!(editor.dirty);
        assert!(editor.classes.is_some());
        assert_ne!(editor.status, "Settings saved.");
        assert_eq!(s.pages.settings.overrides["classes"], value);
    }

    #[test]
    fn failed_classes_save_preserves_exact_error_and_dirty_tree() {
        let mut s = crate::AppState::default();
        s.pages
            .settings
            .overrides
            .insert("locale".into(), json!("en"));
        let classes = vec![cat("code")];
        let value = classes_json(&classes);
        s.pages.category_builder.editor.classes = Some(classes);
        s.pages.category_builder.editor.dirty = true;
        let input = write_input("classes", value);
        s.pages.category_builder.editor.pending_classes_write = Some(input.clone());

        apply_classes_write_answer(
            &mut s,
            SettingWriteAnswer {
                input,
                result: Err("offline".into()),
            },
        );

        let editor = &s.pages.category_builder.editor;
        assert!(editor.dirty);
        assert!(editor.classes.is_some());
        assert_eq!(
            crate::take_browser_alerts(),
            ["Failed to save categories: offline"]
        );
        assert!(editor.status.is_empty());
    }

    #[test]
    fn failed_classes_save_alert_is_not_localized_upstream() {
        let mut s = crate::AppState::default();
        s.pages
            .settings
            .overrides
            .insert("locale".into(), json!("es"));
        let classes = vec![cat("code")];
        let value = classes_json(&classes);
        s.pages.category_builder.editor.classes = Some(classes);
        s.pages.category_builder.editor.dirty = true;
        let input = write_input("classes", value);
        s.pages.category_builder.editor.pending_classes_write = Some(input.clone());

        apply_classes_write_answer(
            &mut s,
            SettingWriteAnswer {
                input,
                result: Err("offline".into()),
            },
        );

        assert_eq!(
            crate::take_browser_alerts(),
            ["Failed to save categories: offline"]
        );
        assert!(s.pages.category_builder.editor.status.is_empty());
    }

    fn catpath(path: &[&str]) -> super::CatEdit {
        super::CatEdit {
            name: path.iter().map(|s| s.to_string()).collect(),
            rule_none: true,
            regex: String::new(),
            ignore_case: false,
            color: None,
            extra_rule: serde_json::Map::new(),
            extra_data: serde_json::Map::new(),
            id: None,
        }
    }

    fn set(id: &str, cats: Vec<super::CatEdit>) -> super::CategorySet {
        super::CategorySet {
            id: id.into(),
            categories: cats,
            tombstones: Vec::new(),
        }
    }

    #[test]
    fn merge_first_set_wins_per_name() {
        let a = set("a", vec![catpath(&["Work"]), catpath(&["Media"])]);
        let b = set("b", vec![catpath(&["Work"]), catpath(&["Play"])]);
        let merged = super::merge_category_sets(&[&a, &b]);
        let names: Vec<_> = merged.iter().map(|c| c.name.join(">")).collect();
        assert_eq!(names, vec!["Work", "Media", "Play"]);
    }

    #[test]
    fn tombstones_hide_secondary_names() {
        let mut a = set("a", vec![catpath(&["Work"])]);
        a.tombstones = vec![super::name_key(&["Media".to_string()])];
        let b = set("b", vec![catpath(&["Media"])]);
        let merged = super::merge_category_sets(&[&a, &b]);
        assert!(merged.iter().all(|c| c.name != ["Media"]));
    }

    #[test]
    fn missing_parents_are_synthesized_recursively() {
        let classes = vec![catpath(&["A", "B", "C"])];
        let out = super::create_missing_parents(&classes);
        assert!(out.iter().any(|c| c.name == ["A"]));
        assert!(out.iter().any(|c| c.name == ["A", "B"]));
        assert!(out.iter().all(|c| c.rule_none || c.name == ["A", "B", "C"]));
    }

    #[test]
    fn single_set_sync_copies_all_classes() {
        let mut sets = vec![set("default", vec![])];
        let ids = vec!["default".to_string()];
        let classes = vec![catpath(&["Work"]), catpath(&["Work", "Programming"])];
        super::sync_to_primary_set(&classes, &mut sets, &ids);
        assert_eq!(sets[0].categories.len(), 2);
    }

    #[test]
    fn multi_set_sync_keeps_unchanged_inherited_out_of_primary() {
        let shared = catpath(&["Media"]);
        let mut sets = vec![
            set("primary", vec![catpath(&["Work"])]),
            set("secondary", vec![shared.clone()]),
        ];
        let ids = vec!["primary".to_string(), "secondary".to_string()];
        let mut classes = vec![catpath(&["Work"]), shared.clone()];
        // An edit to the secondary's category becomes a primary override.
        let mut edited = shared.clone();
        edited.color = Some("#123456".into());
        classes.push(edited.clone());
        classes.retain(|c| c.name != ["Media"] || c.color.is_some());
        super::sync_to_primary_set(&classes, &mut sets, &ids);
        assert!(
            sets[0]
                .categories
                .iter()
                .any(|c| c.name == ["Media"] && c.color.as_deref() == Some("#123456"))
        );
        assert!(sets[1].categories.iter().any(|c| c.name == ["Media"]));
    }

    #[test]
    fn multi_set_sync_drops_unchanged_inherited_from_primary() {
        let shared = catpath(&["Media"]);
        let mut sets = vec![
            set("primary", vec![catpath(&["Work"])]),
            set("secondary", vec![shared.clone()]),
        ];
        let ids = vec!["primary".to_string(), "secondary".to_string()];
        let classes = vec![catpath(&["Work"]), shared];
        super::sync_to_primary_set(&classes, &mut sets, &ids);
        assert!(sets[0].categories.iter().all(|c| c.name != ["Media"]));
    }

    #[test]
    fn deleting_secondary_name_writes_tombstone() {
        let shared = catpath(&["Media"]);
        let mut sets = vec![
            set("primary", vec![catpath(&["Work"])]),
            set("secondary", vec![shared]),
        ];
        let ids = vec!["primary".to_string(), "secondary".to_string()];
        // The merged view no longer contains Media: it was deleted locally.
        let classes = vec![catpath(&["Work"])];
        super::sync_to_primary_set(&classes, &mut sets, &ids);
        assert_eq!(
            sets[0].tombstones,
            vec![super::name_key(&["Media".to_string()])]
        );
        // And the merged view keeps it hidden.
        let merged = super::merge_category_sets(&super::ordered_active_sets(&sets, &ids));
        assert!(merged.iter().all(|c| c.name != ["Media"]));
    }

    #[test]
    fn readding_tombstoned_name_clears_mask() {
        let mut primary = set("primary", vec![catpath(&["Work"])]);
        primary.tombstones = vec![super::name_key(&["Media".to_string()])];
        let mut sets = vec![primary, set("secondary", vec![catpath(&["Media"])])];
        let ids = vec!["primary".to_string(), "secondary".to_string()];
        let classes = vec![catpath(&["Work"]), catpath(&["Media"])];
        super::sync_to_primary_set(&classes, &mut sets, &ids);
        assert!(sets[0].tombstones.is_empty());
    }

    #[test]
    fn import_add_on_top_preserves_primary_edits_and_layers_imported_set() {
        let mut app = crate::AppState::new("http://server".into());
        let mut core = crate::fixtures::core_fixture();
        core.settings = json!({
            "category_sets": [{"id": "default", "categories": [{"name": ["Work"], "rule": {"type": "regex", "regex": "work"}}]}],
            "active_set_ids": ["default"],
        });
        app.core = crate::model::Load::Ready(core);
        super::ensure_editor_store(&mut app);
        app.pages
            .category_builder
            .editor
            .classes
            .as_mut()
            .expect("classes")[0]
            .regex = "edited".into();
        let imported = vec![CatEdit {
            name: vec!["Imported".into()],
            rule_none: false,
            regex: "imported".into(),
            ignore_case: false,
            color: None,
            extra_rule: serde_json::Map::new(),
            extra_data: serde_json::Map::new(),
            id: None,
        }];
        app.pages.category_builder.editor.pending_import_set =
            Some(("focus".to_string(), imported));

        super::import_named_add_on_top(&mut app);

        let editor = &app.pages.category_builder.editor;
        assert_eq!(
            editor.active_set_ids.as_deref(),
            Some(&["default".to_string(), "focus".to_string()][..])
        );
        let sets = editor.category_sets.as_ref().expect("sets");
        assert_eq!(
            sets.iter()
                .find(|set| set.id == "default")
                .expect("default")
                .categories[0]
                .regex,
            "edited"
        );
        assert!(
            editor
                .classes
                .as_ref()
                .expect("classes")
                .iter()
                .any(|cat| cat.name == vec!["Imported".to_string()])
        );
        assert!(editor.pending_import_set.is_none());
        assert!(editor.dirty);
    }

    #[test]
    fn named_category_import_is_staged_for_replace_or_layering_instead_of_flat_import() {
        let mut app = crate::AppState::new("http://server".into());
        let mut core = crate::fixtures::core_fixture();
        core.settings = json!({});
        app.core = crate::model::Load::Ready(core);
        app.pages.category_builder.editor.pending_import_path =
            Some(std::path::PathBuf::from("/tmp/import.json"));
        let categories = vec![CatEdit {
            name: vec!["Imported".into()],
            rule_none: false,
            regex: "imported".into(),
            ignore_case: false,
            color: None,
            extra_rule: serde_json::Map::new(),
            extra_data: serde_json::Map::new(),
            id: None,
        }];

        super::apply_import_answer(
            &mut app,
            super::CategoryImportAnswer {
                path: std::path::PathBuf::from("/tmp/import.json"),
                result: Ok((Some("focus".to_string()), categories)),
            },
        );

        let editor = &app.pages.category_builder.editor;
        assert!(editor.pending_import_set.is_some());
        assert!(editor.classes.is_none());
        assert!(!editor.dirty);
    }

    #[test]
    fn creating_a_category_set_switches_to_it_and_save_uses_it_as_primary() {
        let mut app = crate::AppState::new("http://server".into());
        let mut core = crate::fixtures::core_fixture();
        core.settings = json!({});
        app.core = crate::model::Load::Ready(core);
        super::ensure_editor_store(&mut app);

        assert!(super::create_category_set(&mut app, "work-profile"));
        super::save_classes(&mut app);

        let editor = &app.pages.category_builder.editor;
        assert_eq!(
            editor.active_set_ids.as_deref(),
            Some(&["work-profile".to_string()][..])
        );
        let input = editor
            .pending_classes_write
            .as_ref()
            .expect("save prepared");
        let sets = input
            .additional_writes
            .iter()
            .find(|(key, _)| key == "category_sets")
            .map(|(_, value)| value)
            .expect("category_sets payload");
        assert!(
            sets.as_array()
                .expect("sets array")
                .iter()
                .any(|set| { set["id"] == "work-profile" && set["categories"] == json!([]) })
        );
    }

    #[test]
    fn switching_category_sets_syncs_previous_primary_and_recomputes_effective_classes() {
        let mut app = crate::AppState::new("http://server".into());
        let mut core = crate::fixtures::core_fixture();
        core.settings = json!({
            "category_sets": [
                {"id": "primary", "categories": [{"name": ["Work"], "rule": {"type": "regex", "regex": "work"}}]},
                {"id": "secondary", "categories": [{"name": ["Media"], "rule": {"type": "regex", "regex": "media"}}]},
            ],
            "active_set_ids": ["primary"],
        });
        app.core = crate::model::Load::Ready(core);
        super::ensure_editor_store(&mut app);
        if let Some(classes) = &mut app.pages.category_builder.editor.classes {
            classes[0].regex = "edited".into();
        }

        super::switch_category_set(&mut app, "secondary");

        let editor = &app.pages.category_builder.editor;
        assert_eq!(
            editor.active_set_ids.as_deref(),
            Some(&["secondary".to_string()][..])
        );
        assert!(editor.dirty);
        assert!(
            editor
                .category_sets
                .as_ref()
                .and_then(|sets| sets.iter().find(|set| set.id == "primary"))
                .is_some_and(|set| set.categories[0].regex == "edited")
        );
        assert_eq!(
            editor.classes.as_ref().expect("classes")[0].name,
            vec!["Media".to_string()]
        );
    }

    #[test]
    fn category_save_prepares_sets_active_ids_and_legacy_classes_like_upstream() {
        let mut app = crate::AppState::new("http://server".into());
        let mut core = crate::fixtures::core_fixture();
        core.settings = serde_json::json!({});
        app.core = crate::model::Load::Ready(core);
        let source = super::load_editor_state(&app).classes;
        app.pages.category_builder.editor.ensure_loaded(source);

        super::save_classes(&mut app);

        let input = app
            .pages
            .category_builder
            .editor
            .pending_classes_write
            .as_ref()
            .expect("category save prepared");
        assert_eq!(input.key, "classes");
        assert!(
            input
                .additional_writes
                .iter()
                .any(|(key, _)| key == "category_sets")
        );
        assert!(
            input
                .additional_writes
                .iter()
                .any(|(key, _)| key == "active_set_ids")
        );
    }

    #[test]
    fn hierarchy_rows_use_upstream_depth_first_id_order() {
        let mut classes = default_classes();
        super::assign_ids(&mut classes);
        let rows = super::category_hierarchy_rows(&classes);
        let names = rows
            .iter()
            .map(|(_, cat, _)| cat.name.join(" > "))
            .collect::<Vec<_>>();
        assert_eq!(
            names,
            vec![
                "Work",
                "Work > Programming",
                "Work > Programming > ActivityWatch",
                "Work > Image",
                "Work > Video",
                "Work > Audio",
                "Work > 3D",
                "Media",
                "Media > Games",
                "Media > Video",
                "Media > Social Media",
                "Media > Music",
                "Comms",
                "Comms > IM",
                "Comms > Email",
                "Uncategorized",
            ]
        );
    }

    #[test]
    fn visible_classes_fall_back_to_upstream_defaults_when_settings_key_is_missing() {
        let mut app = crate::AppState::new("http://server".into());
        let mut core = crate::fixtures::core_fixture();
        core.settings = serde_json::json!({});
        app.core = crate::model::Load::Ready(core);

        let visible = EditorState::default().visible_classes(&app);
        assert_eq!(
            visible
                .iter()
                .map(|cat| cat.name.clone())
                .collect::<Vec<_>>(),
            default_classes()
                .iter()
                .map(|cat| cat.name.clone())
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn load_wraps_legacy_classes_into_default_set() {
        let legacy = json!([{"name":["Work"],"rule":{"type":"regex","regex":"x"}}]);
        let (sets, ids) = super::load_category_sets(&json!(null), &json!(null), &legacy);
        assert_eq!(sets.len(), 1);
        assert_eq!(sets[0].id, "default");
        assert_eq!(ids, vec!["default"]);
        assert_eq!(sets[0].categories[0].regex, "x");
    }

    #[test]
    fn load_without_anything_yields_defaults() {
        let (sets, ids) = super::load_category_sets(&json!(null), &json!(null), &json!(null));
        assert_eq!(sets[0].id, "default");
        assert!(!sets[0].categories.is_empty());
        assert_eq!(ids, vec!["default"]);
    }

    #[test]
    fn stored_empty_classes_stay_empty() {
        let (sets, _) = super::load_category_sets(&json!(null), &json!(null), &json!([]));
        assert!(sets[0].categories.is_empty());
    }

    #[test]
    fn stored_sets_win_and_dangling_ids_are_filtered() {
        let stored = json!([
            {"id":"mine","categories":[{"name":["X"],"rule":{"type":"none"}}]},
        ]);
        let (sets, ids) = super::load_category_sets(&stored, &json!(["gone"]), &json!(null));
        assert_eq!(sets[0].id, "mine");
        assert_eq!(ids, vec!["mine"]);
    }

    #[test]
    fn legacy_default_colors_migrate_to_current_palette() {
        let mut work = catpath(&["Work"]);
        work.color = Some("#0F0".into());
        let migrated = super::migrate_legacy_default_colors(&[work]);
        assert_eq!(migrated[0].color.as_deref(), Some("#4ADE80"));
        // A user-picked color is kept.
        let mut custom = catpath(&["Work"]);
        custom.color = Some("#010203".into());
        let migrated = super::migrate_legacy_default_colors(&[custom]);
        assert_eq!(migrated[0].color.as_deref(), Some("#010203"));
    }

    #[test]
    fn sets_wire_round_trip_preserves_tombstones() {
        let mut s = set("a", vec![catpath(&["Work"])]);
        s.tombstones = vec![super::name_key(&["Media".to_string()])];
        let value = super::sets_to_json(&[s.clone()]);
        let back = super::sets_from_json(&value);
        assert_eq!(back, vec![s]);
    }

    #[test]
    fn none_rule_strips_extras_on_serialize() {
        let mut c = cat("code");
        c.rule_none = true;
        c.extra_rule.insert("priority".into(), json!(5));
        let out = c.to_json();
        assert_eq!(out["rule"], json!({"type":"none"}));
    }

    #[test]
    fn empty_select_keys_never_reach_the_wire() {
        let mut c = cat("code");
        c.extra_rule.insert("select_keys".into(), json!([]));
        let out = c.to_json();
        assert!(out["rule"].get("select_keys").is_none());
    }

    #[test]
    fn priority_and_select_keys_accessors_normalize() {
        let mut c = cat("code");
        c.extra_rule.insert("weight".into(), json!(3));
        c.extra_rule
            .insert("select_keys".into(), json!(["app", "app", ""]));
        assert_eq!(c.priority(), Some(3));
        assert_eq!(c.select_keys(), Some(vec!["app".to_string()]));

        let mut integer_float = cat("code");
        integer_float
            .extra_rule
            .insert("priority".into(), json!(4.0));
        assert_eq!(integer_float.priority(), Some(4));
        integer_float.extra_rule.insert("weight".into(), json!(3));
        assert_eq!(integer_float.priority(), Some(4));
        integer_float
            .extra_rule
            .insert("priority".into(), json!(null));
        assert_eq!(integer_float.priority(), Some(3));
    }

    fn draft_for(path: &[&str]) -> super::CategoryDraft {
        super::CategoryDraft {
            name: path.iter().map(|part| part.to_string()).collect(),
            rule_none: false,
            regex: "cargo|vim".into(),
            ignore_case: false,
            color: None,
            select_keys: Vec::new(),
            priority_input: String::new(),
            score_input: None,
            score_input_pristine: false,
        }
    }

    #[test]
    fn priority_input_matches_upstream_validation_and_removal() {
        assert_eq!(super::priority_from_input(""), Some(None));
        assert_eq!(super::priority_from_input("  "), Some(None));
        assert_eq!(super::priority_from_input("2"), Some(Some(2)));
        assert_eq!(super::priority_from_input("2.0"), Some(Some(2)));
        assert_eq!(super::priority_from_input("1e2"), Some(Some(100)));
        assert_eq!(super::priority_from_input("0x10"), Some(Some(16)));
        assert_eq!(super::priority_from_input("+0x10"), None);
        assert_eq!(super::priority_from_input("1.5"), None);
        assert_eq!(super::priority_from_input("-1"), None);
        assert_eq!(super::priority_from_input("abc"), None);
    }

    #[test]
    fn regex_update_normalizes_rule_fields_but_replaces_data() {
        let mut work = catpath(&["Work"]);
        work.extra_rule.insert("weight".into(), json!(8));
        work.extra_rule.insert("custom".into(), json!("keep"));
        work.extra_rule
            .insert("select_keys".into(), json!(["title"]));
        work.extra_data.insert("private".into(), json!(true));
        let mut classes = vec![work];
        super::assign_ids(&mut classes);
        let key = classes[0].id;
        let mut draft = draft_for(&["Work"]);
        draft.ignore_case = true;
        draft.select_keys = vec!["app".into(), "app".into(), String::new(), "title".into()];
        draft.priority_input = "3".into();
        draft.score_input = Some("1,5".into());
        draft.color = Some("#123456".into());

        super::apply_category_update(&mut classes, key, &draft).unwrap();

        let work = &classes[0];
        assert_eq!(work.priority(), Some(3));
        assert!(!work.extra_rule.contains_key("weight"));
        assert_eq!(
            work.select_keys(),
            Some(vec!["app".to_string(), "title".to_string()])
        );
        assert_eq!(work.extra_rule["custom"], json!("keep"));
        assert_eq!(work.score(), Some(&json!("1,5")));
        assert!(!work.extra_data.contains_key("private"));
        assert_eq!(work.color.as_deref(), Some("#123456"));
    }

    #[test]
    fn explicit_score_input_round_trips_as_upstream_input_text() {
        let mut classes = vec![catpath(&["Work"])];
        super::assign_ids(&mut classes);
        let key = classes[0].id;
        let mut draft = draft_for(&["Work"]);
        draft.score_input = Some("not a number".into());
        super::apply_category_update(&mut classes, key, &draft).unwrap();
        assert_eq!(classes[0].score(), Some(&json!("not a number")));

        let mut draft = draft_for(&["Work"]);
        draft.score_input = Some(String::new());
        super::apply_category_update(&mut classes, key, &draft).unwrap();
        assert_eq!(classes[0].score(), Some(&json!("")));
    }

    #[test]
    fn pristine_numeric_score_input_preserves_stored_json_type() {
        let mut work = catpath(&["Work"]);
        work.extra_data.insert("score".into(), json!(10));
        let mut classes = vec![work];
        super::assign_ids(&mut classes);
        let key = classes[0].id;
        let mut draft = draft_for(&["Work"]);
        draft.score_input = Some("10".into());
        draft.score_input_pristine = true;
        super::apply_category_update(&mut classes, key, &draft).unwrap();
        assert_eq!(classes[0].score(), Some(&json!(10)));
    }

    #[test]
    fn empty_match_fields_and_priority_remove_existing_values() {
        let mut work = catpath(&["Work"]);
        work.extra_rule.insert("priority".into(), json!(2));
        work.extra_rule.insert("select_keys".into(), json!(["app"]));
        let mut classes = vec![work];
        super::assign_ids(&mut classes);
        let key = classes[0].id;

        super::apply_category_update(&mut classes, key, &draft_for(&["Work"])).unwrap();

        assert!(!classes[0].extra_rule.contains_key("priority"));
        assert!(!classes[0].extra_rule.contains_key("select_keys"));
    }

    #[test]
    fn none_rule_submit_strips_rule_extras_and_inherited_score() {
        let mut work = catpath(&["Work"]);
        work.regex = "code".into();
        work.rule_none = false;
        work.extra_rule.insert("priority".into(), json!(2));
        work.extra_rule.insert("select_keys".into(), json!(["app"]));
        work.extra_data.insert("score".into(), json!(5));
        work.extra_data.insert("private".into(), json!(true));
        let mut classes = vec![work];
        super::assign_ids(&mut classes);
        let key = classes[0].id;
        let mut draft = draft_for(&["Work"]);
        draft.rule_none = true;

        super::apply_category_update(&mut classes, key, &draft).unwrap();

        assert!(classes[0].rule_none);
        assert!(classes[0].extra_rule.is_empty());
        assert!(!classes[0].extra_data.contains_key("score"));
        assert!(!classes[0].extra_data.contains_key("private"));
        assert_eq!(classes[0].to_json()["rule"], json!({"type":"none"}));
    }

    #[test]
    fn explicit_empty_regex_is_invalid_but_none_accepts_it() {
        let mut classes = vec![catpath(&["Work"])];
        super::assign_ids(&mut classes);
        let key = classes[0].id;
        let mut invalid = classes.clone();
        let mut draft = draft_for(&["Work"]);
        draft.regex.clear();
        assert_eq!(
            super::apply_category_update(&mut invalid, key, &draft),
            Err(super::CategoryUpdateError::InvalidRegex)
        );
        assert_eq!(invalid, classes);

        let mut valid_none = classes;
        draft.rule_none = true;
        super::apply_category_update(&mut valid_none, key, &draft).unwrap();
        assert!(valid_none[0].rule_none);
    }

    #[test]
    fn color_inheritance_removes_explicit_value_and_custom_values_round_trip() {
        let mut work = catpath(&["Work"]);
        work.color = Some("#fff000".into());
        let mut classes = vec![work];
        super::assign_ids(&mut classes);
        let key = classes[0].id;
        super::apply_category_update(&mut classes, key, &draft_for(&["Work"])).unwrap();
        assert_eq!(classes[0].color, None);

        let mut draft = draft_for(&["Work"]);
        draft.color = Some("rgba(1, 2, 3, 0.5)".into());
        super::apply_category_update(&mut classes, key, &draft).unwrap();
        assert_eq!(classes[0].color.as_deref(), Some("rgba(1, 2, 3, 0.5)"));
        assert_eq!(
            classes[0].to_json()["data"]["color"],
            json!("rgba(1, 2, 3, 0.5)")
        );
    }

    #[test]
    fn moving_parent_renames_only_strict_descendants() {
        let mut classes = vec![catpath(&["Work"]), catpath(&["Work", "Programming"])];
        super::assign_ids(&mut classes);
        let key = classes[0].id;
        super::apply_category_update(&mut classes, key, &draft_for(&["Office"])).unwrap();
        assert!(classes.iter().any(|cat| cat.name == ["Office"]));
        assert!(
            classes
                .iter()
                .any(|cat| cat.name == ["Office", "Programming"])
        );
    }

    #[test]
    fn moving_into_an_existing_subtree_duplicate_is_allowed_like_upstream() {
        let mut classes = vec![
            catpath(&["Work"]),
            catpath(&["Work", "Programming"]),
            catpath(&["Office", "Programming"]),
        ];
        super::assign_ids(&mut classes);
        let key = classes[0].id;
        super::apply_category_update(&mut classes, key, &draft_for(&["Office"])).unwrap();
        assert_eq!(
            classes
                .iter()
                .filter(|cat| cat.name == ["Office", "Programming"])
                .count(),
            2
        );
    }

    #[test]
    fn generated_parent_at_destination_is_not_specially_replaced_upstream() {
        let generated = super::generated_parent(&["Media".to_string()]);
        assert!(super::is_empty_category_parent(&generated));
        let mut classes = vec![generated, catpath(&["Media", "Video"]), catpath(&["Work"])];
        super::assign_ids(&mut classes);
        let key = classes[2].id;
        super::apply_category_update(&mut classes, key, &draft_for(&["Media"])).unwrap();
        assert_eq!(
            classes.iter().filter(|cat| cat.name == ["Media"]).count(),
            2
        );
        assert!(classes.iter().any(|cat| cat.name == ["Media", "Video"]));
    }

    #[test]
    fn missing_numeric_category_id_is_the_only_parent_error() {
        let mut classes = vec![catpath(&["Work"])];
        super::assign_ids(&mut classes);
        assert_eq!(
            super::apply_category_update(&mut classes, Some(99), &draft_for(&["Work"])),
            Err(super::CategoryUpdateError::InvalidParent)
        );
    }

    #[test]
    fn upstream_update_allows_self_nested_and_duplicate_names() {
        let mut classes = vec![catpath(&["Work"])];
        super::assign_ids(&mut classes);
        let key = classes[0].id;
        super::apply_category_update(&mut classes, key, &draft_for(&["Work", "Child"])).unwrap();
        assert_eq!(classes[0].name, vec!["Work", "Child"]);

        let mut classes = vec![catpath(&["Work"]), catpath(&["Office"])];
        super::assign_ids(&mut classes);
        let office = classes[1].id;
        super::apply_category_update(&mut classes, office, &draft_for(&["Work"])).unwrap();
        assert_eq!(classes[0].name, vec!["Work"]);
        assert_eq!(classes[1].name, vec!["Work"]);
    }

    #[test]
    fn upstream_submit_replaces_data_and_drops_unknown_data_fields() {
        let mut work = catpath(&["Work"]);
        work.rule_none = false;
        work.regex = "code".into();
        work.extra_data.insert("private".into(), json!(true));
        let mut classes = vec![work];
        super::assign_ids(&mut classes);
        let key = classes[0].id;
        super::apply_category_update(&mut classes, key, &draft_for(&["Work"])).unwrap();
        assert!(!classes[0].extra_data.contains_key("private"));
    }

    #[test]
    fn local_storage_serializes_scalars_like_upstream() {
        assert_eq!(super::local_storage_value(&json!("dark")), "dark");
        assert_eq!(super::local_storage_value(&json!(false)), "false");
        assert_eq!(super::local_storage_value(&json!(100)), "100");
        assert_eq!(super::local_storage_value(&json!({"a": 1})), r#"{"a":1}"#);
    }

    #[test]
    fn work_default_carries_productivity_score() {
        let work = super::default_classes()
            .into_iter()
            .find(|c| c.name == ["Work"])
            .unwrap();
        assert_eq!(work.score(), Some(&json!(10)));
    }

    #[test]
    fn assign_ids_is_positional_and_overwrites_stale_ids() {
        let mut classes = vec![catpath(&["A"]), catpath(&["B"]), catpath(&["C"])];
        classes[0].id = Some(9);
        classes[2].id = Some(42);
        super::assign_ids(&mut classes);
        assert_eq!(classes[0].id, Some(0));
        assert_eq!(classes[1].id, Some(1));
        assert_eq!(classes[2].id, Some(2));
    }

    #[test]
    fn duplicate_identical_paths_are_independently_addressable() {
        let mut classes = vec![catpath(&["Work"]), catpath(&["Work"])];
        super::assign_ids(&mut classes);
        assert_eq!(classes[0].id, Some(0));
        assert_eq!(classes[1].id, Some(1));

        // Updating the second twin by id leaves the first untouched, even
        // though their paths compare equal.
        let mut draft = draft_for(&["Work"]);
        draft.color = Some("#123456".into());
        super::apply_category_update(&mut classes, Some(1), &draft).unwrap();
        assert_eq!(classes.len(), 2);
        assert_eq!(classes[0].color, None);
        assert_eq!(classes[1].color.as_deref(), Some("#123456"));

        // Removing the first twin by id leaves the second in place, unlike a
        // path-keyed delete which could not tell them apart.
        classes.retain(|cat| cat.id != Some(0));
        assert_eq!(classes.len(), 1);
        assert_eq!(classes[0].id, Some(1));
        assert_eq!(classes[0].color.as_deref(), Some("#123456"));
    }

    #[test]
    fn deletion_holes_are_not_reused_by_appends() {
        let mut classes = vec![catpath(&["A"]), catpath(&["B"]), catpath(&["C"])];
        super::assign_ids(&mut classes);
        // Remove the middle class, leaving the hole at id 1.
        classes.retain(|cat| cat.id != Some(1));
        assert_eq!(super::next_class_id(&classes), 3);
        // An idless submission is appended with max(id) + 1, never the hole.
        super::apply_category_update(&mut classes, None, &draft_for(&["D"])).unwrap();
        let appended = classes.iter().find(|cat| cat.name == ["D"]).unwrap();
        assert_eq!(appended.id, Some(3));
        // After clearAll, upstream assigns id 0 rather than NaN.
        assert_eq!(super::next_class_id(&[]), 0);
    }

    #[test]
    fn idless_append_normalizes_rule_like_the_modal_submit() {
        let mut classes = vec![catpath(&["A"])];
        super::assign_ids(&mut classes);
        let mut draft = draft_for(&["New"]);
        draft.priority_input = "4".into();
        draft.select_keys = vec!["app".into()];
        draft.score_input = Some("7".into());
        super::apply_category_update(&mut classes, None, &draft).unwrap();
        assert_eq!(classes.len(), 2);
        let appended = &classes[1];
        assert_eq!(appended.id, Some(1));
        assert_eq!(appended.priority(), Some(4));
        assert_eq!(appended.select_keys(), Some(vec!["app".to_string()]));
        assert_eq!(appended.score(), Some(&json!("7")));
        // The original class is untouched by the append.
        assert_eq!(classes[0].name, ["A"]);
    }

    #[test]
    fn rename_propagates_to_strict_descendants_not_same_length_duplicates() {
        let mut classes = vec![
            catpath(&["Work"]),
            catpath(&["Work", "Programming"]),
            catpath(&["Work"]),
            catpath(&["Workshop"]),
        ];
        super::assign_ids(&mut classes);
        // Rename the first twin; upstream propagation is prefix-based, so
        // strictly deeper paths move while the same-length duplicate twin and
        // mere prefix-sharing siblings keep their names (#702).
        super::apply_category_update(&mut classes, Some(0), &draft_for(&["Office"])).unwrap();
        assert_eq!(classes[0].name, ["Office"]);
        assert_eq!(classes[1].name, ["Office", "Programming"]);
        assert_eq!(classes[2].name, ["Work"]);
        assert_eq!(classes[3].name, ["Workshop"]);
    }

    #[test]
    fn wire_serialization_never_contains_runtime_ids() {
        let mut work = catpath(&["Work"]);
        work.id = Some(7);
        let out = work.to_json();
        assert!(out.get("id").is_none());
        assert_eq!(
            serde_json::to_string(&out).unwrap().contains("\"id\""),
            false
        );

        // A stray id in stored wire data is not read back and does not
        // round-trip: ids are runtime-only, reassigned on every load.
        let parsed = CatEdit::from_json(&json!({
            "id": 11,
            "name": ["Work"],
            "rule": {"type": "regex", "regex": "code"},
        }))
        .unwrap();
        assert_eq!(parsed.id, None);
        assert!(parsed.to_json().get("id").is_none());

        // The category_sets wire shape keeps only the set's own string id.
        let mut set = set("default", vec![work]);
        set.categories[0].id = Some(3);
        let wire = super::sets_to_json(&[set]);
        assert_eq!(wire[0]["id"], json!("default"));
        assert!(wire[0]["categories"][0].get("id").is_none());
    }

    #[test]
    fn effective_classes_carry_positional_runtime_ids() {
        let shared = catpath(&["Media", "Video"]);
        let sets = vec![set("default", vec![shared])];
        let ids = vec!["default".to_string()];
        let classes = super::compute_effective_classes(&sets, &ids);
        // Media's synthesized parent is part of the id sequence, matching
        // upstream `assignIds(createMissingParents(merged))`.
        for (index, cat) in classes.iter().enumerate() {
            assert_eq!(cat.id, Some(index as i64));
        }
    }
    #[test]
    fn begin_edit_uses_upstream_leaf_parent_and_inherit_color_reset() {
        let mut child = catpath(&["Work", "Programming"]);
        child.regex = "code".into();
        child.rule_none = false;
        child.color = Some("".into());
        child.extra_rule.insert("priority".into(), json!(3));
        let mut editor = super::EditorState::default();
        editor.begin_edit(7, &child);
        assert_eq!(editor.edit_name.text, "Programming");
        assert_eq!(editor.edit_parent, vec!["Work"]);
        assert!(editor.edit_inherit_color);
        assert_eq!(editor.edit_priority.text, "3");
    }

    fn settings_modal_runtime() -> rune::Runtime<AppState> {
        settings_modal_runtime_with_priority("")
    }

    fn settings_modal_runtime_with_priority(priority: &str) -> rune::Runtime<AppState> {
        settings_modal_runtime_with_options(priority, false)
    }

    fn settings_modal_runtime_with_options(
        priority: &str,
        stored_match_keys: bool,
    ) -> rune::Runtime<AppState> {
        let mut app = AppState::new("http://server".into());
        app.route = crate::routes::Route::Settings {
            group: crate::routes::SettingsGroup::Categorization,
            builder_open: false,
        };
        app.core = crate::model::Load::Ready(crate::fixtures::core_fixture());
        let parent = catpath(&["Work"]);
        let mut child = catpath(&["Work", "Programming"]);
        child.rule_none = false;
        child.regex = "code".into();
        if stored_match_keys {
            child
                .extra_rule
                .insert("select_keys".into(), json!(["app", "title"]));
        }
        let mut classes = vec![parent, child];
        super::assign_ids(&mut classes);
        let child = classes[1].clone();
        let id = child.id.expect("assigned id");
        let editor = &mut app.pages.category_builder.editor;
        editor.classes = Some(classes);
        editor.begin_edit(id, &child);
        editor.edit_priority = rune::TextEdit::new(priority);
        rune::Runtime::new(
            app,
            |s: &AppState, cx: &mut Cx<AppState>| {
                crate::shell::shell(s, cx, crate::theme::theme(false))
            },
            (1000.0, 760.0),
            rune::Env::new(true, 1.0),
        )
    }

    fn modal_key_event(key: rune::Key) -> rune::KeyEvent {
        rune::KeyEvent {
            key,
            mods: rune::Mods::default(),
        }
    }

    #[test]
    fn settings_category_modal_escape_cancels_like_upstream() {
        let mut rt = settings_modal_runtime();
        rt.frame(0.0);
        assert!(rt.find("settings-category-modal").is_some());
        rt.key(modal_key_event(rune::Key::Escape));
        for _ in 0..4 {
            rt.frame(0.016);
        }
        assert!(rt.find("settings-category-modal").is_none());
        assert!(rt.state.pages.category_builder.editor.editing.is_none());
    }

    #[test]
    fn settings_category_modal_outside_click_cancels_like_upstream() {
        let mut rt = settings_modal_runtime();
        rt.frame(0.0);
        rt.frame(0.016);
        assert!(rt.find("settings-category-modal").is_some());
        rt.pointer_move(20.0, 20.0);
        rt.pointer_down(20.0, 20.0);
        rt.pointer_up(20.0, 20.0);
        for _ in 0..4 {
            rt.frame(0.016);
        }
        assert!(rt.find("settings-category-modal").is_none());
        assert!(rt.state.pages.category_builder.editor.editing.is_none());
    }

    #[test]
    fn settings_category_modal_enter_submits_leaf_with_selected_parent() {
        let mut rt = settings_modal_runtime();
        rt.state
            .pages
            .category_builder
            .editor
            .edit_name
            .replace_text("Coding");
        rt.frame(0.0);
        assert!(rt.find("settings-category-modal").is_some());
        rt.click("settings-category-name-input");
        rt.key(modal_key_event(rune::Key::Enter));
        for _ in 0..4 {
            rt.frame(0.016);
        }
        assert!(rt.find("settings-category-modal").is_none());
        let editor = &rt.state.pages.category_builder.editor;
        assert!(editor.editing.is_none());
        assert!(editor.dirty);
        let classes = editor.classes.as_ref().expect("classes loaded");
        assert!(classes.iter().any(|cat| cat.name == vec!["Work", "Coding"]));
    }

    #[test]
    fn settings_category_modal_parent_select_moves_leaf_like_upstream() {
        let mut rt = settings_modal_runtime();
        rt.frame(0.0);
        rt.click("settings-category-create-parent-trigger");
        rt.frame(0.016);
        rt.click(r#"settings-category-create-parent-option-[]"#);
        for _ in 0..4 {
            rt.frame(0.016);
        }
        assert!(rt.find("settings-category-modal").is_some());
        assert!(
            rt.state
                .pages
                .category_builder
                .editor
                .edit_parent
                .is_empty()
        );
        rt.click("settings-category-name-input");
        rt.key(modal_key_event(rune::Key::Enter));
        for _ in 0..4 {
            rt.frame(0.016);
        }
        let editor = &rt.state.pages.category_builder.editor;
        let classes = editor.classes.as_ref().expect("classes loaded");
        assert!(classes.iter().any(|cat| cat.name == vec!["Programming"]));
    }

    #[test]
    fn css_rgba_colors_parse_with_alpha_for_color_swatches() {
        let color = super::swatch_color("rgba(255, 0, 0, 0.5)");
        assert_eq!(color.a, 0.5);
        assert_eq!(color.r, crate::theme::rgb(255, 0, 0).r);
        assert_eq!(color.g, crate::theme::rgb(255, 0, 0).g);
        assert_eq!(color.b, crate::theme::rgb(255, 0, 0).b);
    }

    #[test]
    fn settings_category_color_picker_opens_from_input_and_toggle() {
        let mut rt = settings_modal_runtime();
        rt.state.pages.category_builder.editor.edit_inherit_color = false;
        rt.frame(0.0);
        assert!(rt.find("settings-category-color-input").is_some());
        assert!(rt.find("settings-category-color-picker").is_none());

        rt.click("settings-category-color-input");
        rt.frame(0.016);
        assert!(rt.find("settings-category-color-picker").is_some());

        rt.click("settings-category-color-toggle");
        rt.frame(0.016);
        assert!(rt.find("settings-category-color-picker").is_none());
        rt.click("settings-category-color-toggle");
        rt.frame(0.016);
        assert!(rt.find("settings-category-color-picker").is_some());
    }

    #[test]
    fn settings_category_color_picker_document_click_closes_outside_input_group() {
        let mut rt = settings_modal_runtime();
        rt.state.pages.category_builder.editor.edit_inherit_color = false;
        rt.frame(0.0);
        rt.click("settings-category-color-toggle");
        rt.frame(0.016);
        assert!(rt.find("settings-category-color-picker").is_some());

        rt.click("settings-category-name-input");
        rt.frame(0.016);
        assert!(rt.find("settings-category-color-picker").is_none());
    }

    #[test]
    fn settings_category_color_swatch_commits_and_randomize_writes_hex() {
        let mut rt = settings_modal_runtime();
        rt.state.pages.category_builder.editor.edit_inherit_color = false;
        rt.frame(0.0);
        rt.click("settings-category-color-toggle");
        rt.frame(0.016);
        rt.click("settings-category-color-swatch-#F44E3B");
        for _ in 0..3 {
            rt.frame(0.016);
        }
        assert_eq!(
            rt.state.pages.category_builder.editor.edit_color.text,
            "#F44E3B"
        );
        assert!(rt.find("settings-category-color-picker").is_none());

        rt.click("settings-category-color-randomize");
        rt.frame(0.016);
        let color = rt
            .state
            .pages
            .category_builder
            .editor
            .edit_color
            .text
            .clone();
        assert!(color.starts_with('#'));
        assert_eq!(color.len(), 7);
        assert!(color[1..].chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn settings_category_modal_uses_upstream_top_margin() {
        let mut rt = settings_modal_runtime();
        rt.frame(0.0);
        let modal = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("settings-category-modal"))
            .expect("category modal");
        assert_eq!(modal.rect[1], 28.0);
    }

    #[test]
    fn settings_category_remove_button_matches_bootstrap_default_size() {
        let mut rt = settings_modal_runtime();
        rt.frame(0.0);
        let button = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("settings-category-remove-created"))
            .expect("remove button");
        assert_eq!(button.rect[3], 38.0);
        assert!(
            rt.elements()
                .into_iter()
                .any(|element| element.key.as_deref() == Some("settings-category-remove-icon"))
        );
    }

    #[test]
    fn settings_category_modal_footer_uses_bootstrap_default_buttons() {
        let mut rt = settings_modal_runtime();
        rt.frame(0.0);
        for key in ["settings-category-cancel", "settings-category-save"] {
            let button = rt
                .elements()
                .into_iter()
                .find(|element| element.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("missing {key}"));
            assert_eq!(button.rect[3], 38.0, "{key}");
        }
        let cancel = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("settings-category-cancel"))
            .expect("cancel button");
        let save = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("settings-category-save"))
            .expect("save button");
        assert_eq!(cancel.fill, crate::theme::rgb(108, 117, 125));
        assert_eq!(save.fill, crate::theme::theme(false).primary);
    }

    #[test]
    fn settings_category_modal_uses_bootstrap_input_groups() {
        let mut rt = settings_modal_runtime();
        rt.frame(0.0);
        let element = |key: &str| {
            rt.elements()
                .into_iter()
                .find(|element| element.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("missing {key}"))
        };
        let group = element("settings-category-name");
        let prepend = element("settings-category-name-prepend");
        let control = element("settings-category-name-control");
        assert!((group.rect[3] - 38.0).abs() < 0.5);
        assert!((prepend.rect[3] - 38.0).abs() < 0.5);
        assert!((control.rect[3] - 38.0).abs() < 0.5);
        assert_eq!(prepend.rect[0], group.rect[0]);
        assert!(prepend.rect[2] < control.rect[2]);
        let expected_control_x = prepend.rect[0] + prepend.rect[2] - 1.0;
        assert!((control.rect[0] - expected_control_x).abs() < 0.5);
        for key in [
            "settings-category-create-parent-trigger",
            "settings-category-create-rule-type-trigger",
        ] {
            let trigger = element(key);
            assert!(
                (trigger.rect[3] - 38.0).abs() < 0.5,
                "{key}: {:?}",
                trigger.rect
            );
        }
    }

    #[test]
    fn settings_category_modal_includes_stored_custom_match_fields() {
        let mut app = AppState::new("http://server".into());
        app.route = crate::routes::Route::Settings {
            group: crate::routes::SettingsGroup::Categorization,
            builder_open: false,
        };
        app.core = crate::model::Load::Ready(crate::fixtures::core_fixture());
        let mut child = catpath(&["Work", "Programming"]);
        child.rule_none = false;
        child.regex = "code".into();
        child
            .extra_rule
            .insert("select_keys".into(), json!(["title", "custom", "app"]));
        let mut classes = vec![child];
        super::assign_ids(&mut classes);
        let child = classes[0].clone();
        let id = child.id.expect("assigned id");
        let editor = &mut app.pages.category_builder.editor;
        editor.classes = Some(classes);
        editor.begin_edit(id, &child);
        let mut rt = rune::Runtime::new(
            app,
            |s: &AppState, cx: &mut Cx<AppState>| {
                crate::shell::shell(s, cx, crate::theme::theme(false))
            },
            (1000.0, 760.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        assert!(rt.find("settings-category-match-field-app").is_some());
        assert!(rt.find("settings-category-match-field-title").is_some());
        assert!(rt.find("settings-category-match-field-custom").is_some());
    }

    #[test]
    fn settings_category_modal_enter_submits_without_text_input_focus() {
        let mut rt = settings_modal_runtime();
        rt.frame(0.0);
        rt.key(modal_key_event(rune::Key::Enter));
        for _ in 0..4 {
            rt.frame(0.016);
        }
        assert!(rt.find("settings-category-modal").is_none());
        let classes = rt
            .state
            .pages
            .category_builder
            .editor
            .classes
            .as_ref()
            .expect("classes retained");
        assert!(
            classes
                .iter()
                .any(|cat| cat.name == vec!["Work", "Programming"])
        );
    }

    #[test]
    fn settings_category_modal_enter_from_checkbox_submits_like_upstream() {
        let mut rt = settings_modal_runtime();
        rt.frame(0.0);
        rt.click("settings-category-ignore-case");
        rt.frame(0.016);
        rt.key(modal_key_event(rune::Key::Enter));
        for _ in 0..4 {
            rt.frame(0.016);
        }
        assert!(rt.find("settings-category-modal").is_none());
    }

    #[test]
    fn settings_category_priority_input_uses_bootstrap_validation_border() {
        let mut invalid = settings_modal_runtime_with_priority("-1");
        invalid.frame(0.0);
        let control = invalid
            .elements()
            .into_iter()
            .find(|element| {
                element.key.as_deref() == Some("settings-category-priority-control-box")
            })
            .expect("priority control box");
        assert_eq!(
            control.border_color,
            Some(crate::theme::theme(false).danger)
        );

        let mut valid = settings_modal_runtime_with_priority("-1");
        valid.frame(0.0);
        valid.state.pages.category_builder.editor.edit_priority = rune::TextEdit::new("2");
        valid.invalidate();
        // Rune animates the border color transition, so let it finish before
        // comparing with Bootstrap's final success color.
        for _ in 0..100 {
            valid.frame(0.016);
        }
        let control = valid
            .elements()
            .into_iter()
            .find(|element| {
                element.key.as_deref() == Some("settings-category-priority-control-box")
            })
            .expect("priority control box");
        assert_eq!(
            control.border_color,
            Some(crate::theme::theme(false).success)
        );
    }

    #[test]
    fn settings_category_match_fields_use_bootstrap_checkboxes() {
        let mut rt = settings_modal_runtime_with_options("", true);
        rt.frame(0.0);
        let checkbox = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("settings-category-match-field-app-box"))
            .expect("match-field checkbox box");
        assert_eq!(checkbox.rect[2], 16.0);
        assert_eq!(checkbox.rect[3], 16.0);
        assert_eq!(checkbox.fill, crate::theme::theme(false).primary);
        assert_eq!(
            checkbox.border_color,
            Some(crate::theme::theme(false).primary)
        );
    }

    #[test]
    fn settings_category_modal_enter_on_select_does_not_submit() {
        let mut rt = settings_modal_runtime();
        rt.frame(0.0);
        rt.click("settings-category-create-parent-trigger");
        rt.frame(0.016);
        rt.key(modal_key_event(rune::Key::Enter));
        for _ in 0..4 {
            rt.frame(0.016);
        }
        assert!(rt.find("settings-category-modal").is_some());
    }

    #[test]
    fn settings_category_modal_invalid_priority_stays_open() {
        let mut rt = settings_modal_runtime();
        rt.state
            .pages
            .category_builder
            .editor
            .edit_priority
            .replace_text("1.5");
        rt.frame(0.0);
        rt.click("settings-category-name-input");
        rt.key(modal_key_event(rune::Key::Enter));
        for _ in 0..4 {
            rt.frame(0.016);
        }
        assert!(rt.find("settings-category-modal").is_some());
        assert!(rt.state.pages.category_builder.editor.editing.is_some());
    }
}
