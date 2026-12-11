//! Category tree editing, shared between the Categorization settings group
//! and the Category Builder page. Mirrors the upstream category store
//! (`stores/categories.ts`, `util/classes.ts`, `components/CategoryEditTree.vue`
//! and `components/CategoryEditModal.vue`): categories live in the server
//! setting `classes` as a flat list of `{name: [path], rule, data: {color}}`.

use std::collections::HashSet;
use std::path::PathBuf;

use crate::theme::awtype as type_;
use rune::{Color, Cursor, El, Latest, TextEdit, Tx, col, el, row, spacer, text};
use serde_json::{Value, json};

use crate::AppState;
use crate::theme::{AwTheme, rgb};

/// The synchronous inputs of one settings write, echoed back by its worker so
/// central polling can discard an answer that no longer belongs to the newest
/// user input even if it somehow survived `Latest` replacement.
#[derive(Clone, Debug, PartialEq)]
pub struct SettingWriteInput {
    pub server_url: String,
    pub key: String,
    pub value: Value,
}

#[derive(Clone, Debug)]
pub struct SettingWriteAnswer {
    pub input: SettingWriteInput,
    pub result: Result<(), String>,
}

#[derive(Clone, Debug)]
pub struct CategoryImportAnswer {
    pub path: PathBuf,
    pub result: Result<Vec<CatEdit>, String>,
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
            client
                .set_setting(&input.key, &input.value)
                .map_err(|err| err.to_string())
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

#[derive(Clone, Debug, PartialEq)]
pub struct CatEdit {
    pub name: Vec<String>,
    /// `rule.type` is "none"/null: the category matches nothing by itself.
    pub rule_none: bool,
    pub regex: String,
    pub ignore_case: bool,
    pub color: Option<String>,
    /// Rule fields this editor does not expose yet (`priority`, `select_keys`,
    /// `weight`, ...). They round-trip unchanged so editing one category never
    /// silently strips advanced upstream data.
    pub extra_rule: serde_json::Map<String, Value>,
    /// Data fields besides color (`score`, `private`, ...), preserved for the
    /// same reason.
    pub extra_data: serde_json::Map<String, Value>,
}

impl CatEdit {
    /// Explicit rule rank, mirroring upstream `categoryRank`'s
    /// `rule.priority ?? rule.weight` read (integer only).
    pub fn priority(&self) -> Option<i64> {
        self.extra_rule
            .get("priority")
            .or_else(|| self.extra_rule.get("weight"))
            .and_then(Value::as_i64)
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
            self.extra_rule.clone()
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
        .is_some_and(|classes| classes_json(classes) == input.value);
    match answer.result {
        Ok(()) => {
            s.pages
                .settings
                .overrides
                .insert(input.key.clone(), input.value.clone());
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
            editor.status = crate::i18n::interpolate(
                crate::i18n::tr(&locale, "settings.categorization.saveError"),
                &[("status", ""), ("detail", err.as_str())],
            );
        }
        Err(_) => {
            // The user moved on while this write was in flight. The network
            // failure is stale for the editor now; never resurrect a discarded
            // tree or overwrite newer editing status with an older attempt.
        }
    }
}

fn parse_import_file(path: &std::path::Path, locale: &str) -> Result<Vec<CatEdit>, String> {
    let invalid =
        || crate::i18n::tr(locale, "settings.categorization.invalidImportFile").to_string();
    let parsed = std::fs::read_to_string(path)
        .map_err(|_| invalid())
        .and_then(|text| serde_json::from_str::<Value>(&text).map_err(|_| invalid()))?;
    let Some(items) = parsed.get("categories").and_then(Value::as_array) else {
        return Err(invalid());
    };
    let categories = items.iter().map(CatEdit::from_json).collect::<Vec<_>>();
    if categories.iter().any(Option::is_none) {
        return Err("Could not import categories: file contains an invalid category.".into());
    }
    Ok(categories.into_iter().flatten().collect())
}

pub(crate) fn apply_import_answer(s: &mut AppState, answer: CategoryImportAnswer) {
    if s.pages.category_builder.editor.pending_import_path.as_ref() != Some(&answer.path) {
        return;
    }
    s.pages.category_builder.editor.pending_import_path = None;
    let editor = &mut s.pages.category_builder.editor;
    match answer.result {
        Ok(categories) => {
            editor.classes = Some(categories);
            editor.dirty = true;
            editor.editing = None;
            editor.status = "Imported categories. Save to make them durable.".into();
        }
        Err(error) => {
            editor.status = error;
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

pub struct EditorState {
    /// `None` until the first editing interaction; before that the tree is a
    /// read-only mirror of the server's `classes` setting.
    pub classes: Option<Vec<CatEdit>>,
    pub dirty: bool,
    pub collapsed: HashSet<String>,
    pub editing: Option<String>,
    pub edit_name: TextEdit,
    pub edit_regex: TextEdit,
    pub edit_ignore_case: bool,
    pub edit_color: Option<String>,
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
            dirty: false,
            collapsed: HashSet::new(),
            editing: None,
            edit_name: TextEdit::new(""),
            edit_regex: TextEdit::new(""),
            edit_ignore_case: false,
            edit_color: None,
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

impl EditorState {
    /// The classes to display: local edits when present, else the server's.
    pub fn visible_classes(&self, s: &AppState) -> Vec<CatEdit> {
        if let Some(classes) = &self.classes {
            return classes.clone();
        }
        parse_classes(&effective(s, "classes"))
    }

    /// Copy the server classes into the editor on the first mutation.
    pub fn ensure_loaded(&mut self, server_classes: Vec<CatEdit>) {
        if self.classes.is_none() {
            self.classes = Some(server_classes);
        }
    }

    pub fn mark_saved(&mut self, locale: &str) {
        self.dirty = false;
        self.classes = None;
        self.editing = None;
        self.status = crate::i18n::tr(locale, "settings.notifications.saved").into();
    }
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
            .is_pending()
    {
        return;
    }
    let value = s
        .pages
        .category_builder
        .editor
        .classes
        .as_ref()
        .map(|classes| classes_json(classes));
    let Some(value) = value else {
        let locale = crate::effective_locale(s);
        s.pages.category_builder.editor.mark_saved(&locale);
        return;
    };
    let input = SettingWriteInput {
        server_url: s.server_url.clone(),
        key: "classes".into(),
        value,
    };
    let editor = &mut s.pages.category_builder.editor;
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

pub fn swatch_color(hex: &str) -> Color {
    color_from_hex(hex).unwrap_or(rgb(204, 204, 204))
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
                out.push(CatEdit {
                    name: parent.to_vec(),
                    rule_none: true,
                    regex: String::new(),
                    ignore_case: false,
                    color: None,
                    extra_rule: serde_json::Map::new(),
                    extra_data: serde_json::Map::new(),
                });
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
/// implicit parents synthesized.
pub fn compute_effective_classes(sets: &[CategorySet], active_ids: &[String]) -> Vec<CatEdit> {
    create_missing_parents(&merge_category_sets(&ordered_active_sets(sets, active_ids)))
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

fn small_button(
    key: impl Into<String>,
    label: impl Into<String>,
    t: AwTheme,
    accent: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let label = label.into();
    el().key(key.into())
        .role("button")
        .label(label.clone())
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .h(26.0)
        .px(9.0)
        .center()
        .radius(4.0)
        .fill(if accent { t.primary } else { t.surface })
        .hover_fill(if accent { t.primary } else { t.surface_muted })
        .border(1.0, if accent { t.primary } else { t.border })
        .child(
            text(label)
                .font(type_::LABEL)
                .color(if accent { Color::WHITE } else { t.text }),
        )
        .on_press(on_press)
}

const PALETTE: &[&str] = &[
    "#4ADE80", "#A3E635", "#FACC15", "#FB923C", "#F87171", "#F472B6", "#C084FC", "#818CF8",
    "#60A5FA", "#67E8F9", "#2dd36f", "#54d1ea", "#CCC",
];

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

    // Order as a tree: depth-first by name path, parents before children,
    // creating implicit rows for missing parents the way upstream's
    // build_category_hierarchy does.
    let mut rows: Vec<(usize, CatEdit, bool)> = Vec::new(); // (depth, cat, has_children)
    let mut sorted = classes.clone();
    sorted.sort_by(|a, b| a.name.cmp(&b.name));
    let keys: HashSet<String> = sorted.iter().map(CatEdit::key).collect();
    for cat in &sorted {
        let depth = cat.name.len() - 1;
        let has_children = sorted.iter().any(|other| {
            other.name.len() == cat.name.len() + 1 && other.name[..cat.name.len()] == cat.name[..]
        });
        rows.push((depth, cat.clone(), has_children));
    }
    let _ = keys;

    let mut list = col().w_full().gap(2.0);
    for (depth, cat, has_children) in &rows {
        let key = cat.key();
        let collapsed = editor.collapsed.contains(&key);
        let editing_this = editor.editing.as_deref() == Some(key.as_str());
        let indent = *depth as f32 * 22.0;
        let expander = if *has_children {
            if collapsed { "+" } else { "-" }
        } else {
            "•"
        };
        let color_dot = cat
            .color
            .clone()
            .map(|hex| el().size(9.0, 9.0).radius(5.0).fill(swatch_color(&hex)));
        let name = cat.name.join(" ➤ ");
        let rule_label = if cat.rule_none {
            crate::i18n::tr(&locale, "ui.categoryEditor.noRule").to_string()
        } else {
            format!(
                "{} (regex): {}",
                crate::i18n::tr(&locale, "ui.categoryEditor.rule"),
                cat.regex
            )
        };

        let key_for_toggle = key.clone();
        let key_for_edit = key.clone();
        let key_for_delete = key.clone();
        let cat_for_edit = cat.clone();
        let cat_name_for_child = cat.name.clone();

        let mut name_row = row()
            .w_full()
            .center_y()
            .gap(6.0)
            .pl(indent)
            .child(
                text(expander)
                    .font(type_::LABEL)
                    .color(if *has_children { t.text } else { t.text_muted })
                    .key(format!("exp-{key}"))
                    .cursor(if *has_children {
                        Cursor::Pointer
                    } else {
                        Cursor::Default
                    })
                    .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                        let editor = &mut s.pages.category_builder.editor;
                        if !editor.collapsed.remove(&key_for_toggle) {
                            editor.collapsed.insert(key_for_toggle.clone());
                        }
                    }),
            )
            .child(text(name).font(type_::BODY).color(t.text));
        if let Some(dot) = color_dot {
            name_row = name_row.child(dot);
        }
        name_row = name_row
            .child(
                text(rule_label)
                    .font(type_::MONO_CAPTION)
                    .color(t.text_muted)
                    .pl(10.0),
            )
            .child(spacer())
            .child(small_button(
                format!("edit-{key}"),
                "✎",
                t,
                false,
                move |s: &mut AppState, _tx: &mut Tx| {
                    let server_classes = parse_classes(&effective(s, "classes"));
                    let editor = &mut s.pages.category_builder.editor;
                    editor.ensure_loaded(server_classes);
                    if editor.editing.as_deref() == Some(key_for_edit.as_str()) {
                        editor.editing = None;
                    } else {
                        editor.edit_name = TextEdit::new(cat_for_edit.name.join(" ➤ "));
                        editor.edit_regex = TextEdit::new(cat_for_edit.regex.clone());
                        editor.edit_ignore_case = cat_for_edit.ignore_case;
                        editor.edit_color = cat_for_edit.color.clone();
                        editor.editing = Some(key_for_edit.clone());
                    }
                },
            ))
            .child(small_button(
                format!("child-{key}"),
                "+",
                t,
                false,
                move |s: &mut AppState, _tx: &mut Tx| {
                    let locale = crate::effective_locale(s);
                    let new_class = crate::i18n::tr(&locale, "ui.categoryEditor.newClass");
                    let regex_placeholder =
                        crate::i18n::tr(&locale, "ui.categoryEditor.regexPlaceholder");
                    let server_classes = parse_classes(&effective(s, "classes"));
                    s.pages
                        .category_builder
                        .editor
                        .ensure_loaded(server_classes);
                    let editor = &mut s.pages.category_builder.editor;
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
                        classes.push(CatEdit {
                            name: name.clone(),
                            rule_none: false,
                            regex: regex_placeholder.into(),
                            ignore_case: false,
                            color: None,
                            extra_rule: serde_json::Map::new(),
                            extra_data: serde_json::Map::new(),
                        });
                        editor.dirty = true;
                        let new_key = name.join("\u{1}");
                        editor.edit_name = TextEdit::new(name.join(" ➤ "));
                        editor.edit_regex = TextEdit::new(regex_placeholder);
                        editor.edit_ignore_case = false;
                        editor.edit_color = None;
                        editor.editing = Some(new_key);
                    }
                },
            ));

        let mut row_col = col().w_full().child(
            el().w_full()
                .hover_fill(t.surface_muted)
                .radius(4.0)
                .child(name_row),
        );

        if editing_this {
            // Inline editor, the upstream modal inlined under the row.
            let key_for_apply = key.clone();
            let key_for_delete2 = key_for_delete.clone();
            let mut edit_col = col()
                .w_full()
                .gap(8.0)
                .padding(10.0)
                .radius(5.0)
                .fill(t.surface_muted)
                .child(
                    row()
                        .center_y()
                        .gap(8.0)
                        .child(
                            text(crate::i18n::tr(&locale, "ui.categoryEditor.name"))
                                .font(type_::LABEL)
                                .color(t.text_muted)
                                .w(46.0),
                        )
                        .child(
                            el().border(1.0, t.border)
                                .radius(4.0)
                                .px(7.0)
                                .py(4.0)
                                .w(280.0)
                                .child(
                                    rune::text_input(&editor.edit_name, type_::BODY)
                                        .key(format!("edit-name-{key}"))
                                        .label(crate::i18n::tr(&locale, "ui.categoryEditor.name"))
                                        .single_line()
                                        .on_edit(rune::edit_access(|s: &mut AppState| {
                                            &mut s.pages.category_builder.editor.edit_name
                                        })),
                                ),
                        ),
                )
                .child(
                    row()
                        .center_y()
                        .gap(8.0)
                        .child(
                            text(crate::i18n::tr(&locale, "ui.categoryEditor.rule"))
                                .font(type_::LABEL)
                                .color(t.text_muted)
                                .w(46.0),
                        )
                        .child(
                            el().border(1.0, t.border)
                                .radius(4.0)
                                .px(7.0)
                                .py(4.0)
                                .w(280.0)
                                .child(
                                    rune::text_input(&editor.edit_regex, type_::BODY)
                                        .key(format!("edit-rule-{key}"))
                                        .label(crate::i18n::tr(
                                            &locale,
                                            "ui.categoryEditor.pattern",
                                        ))
                                        .single_line()
                                        .on_edit(rune::edit_access(|s: &mut AppState| {
                                            &mut s.pages.category_builder.editor.edit_regex
                                        })),
                                ),
                        )
                        .child({
                            let on = editor.edit_ignore_case;
                            toggle_switch(
                                "edit-icase",
                                on,
                                t,
                                move |s: &mut AppState, _tx: &mut Tx| {
                                    s.pages.category_builder.editor.edit_ignore_case =
                                        !s.pages.category_builder.editor.edit_ignore_case;
                                },
                            )
                        })
                        .child(
                            text(crate::i18n::tr(
                                &locale,
                                "ui.categoryEditor.caseInsensitive",
                            ))
                            .font(type_::LABEL)
                            .color(t.text_muted),
                        ),
                );
            // Color palette
            let mut palette_row = row().center_y().gap(5.0).child(
                text(crate::i18n::tr(&locale, "ui.categoryEditor.color"))
                    .font(type_::LABEL)
                    .color(t.text_muted)
                    .w(46.0),
            );
            for hex in PALETTE {
                let hex = *hex;
                let selected = editor.edit_color.as_deref() == Some(hex);
                palette_row = palette_row.child(
                    el().key(format!("swatch-{hex}"))
                        .size(18.0, 18.0)
                        .radius(4.0)
                        .fill(swatch_color(hex))
                        .border(
                            if selected { 2.0 } else { 1.0 },
                            if selected { t.text } else { t.border },
                        )
                        .cursor(Cursor::Pointer)
                        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                            s.pages.category_builder.editor.edit_color = Some(hex.to_string());
                        }),
                );
            }
            palette_row = palette_row.child(small_button(
                format!("clear-color-{key}"),
                crate::i18n::tr(&locale, "ui.categoryEditor.inheritColor"),
                t,
                false,
                |s: &mut AppState, _tx: &mut Tx| {
                    s.pages.category_builder.editor.edit_color = None;
                },
            ));
            edit_col = edit_col.child(palette_row);
            let editing_regex = editor.edit_regex.text.clone();
            if !valid_rule_regex(&editing_regex) {
                edit_col = edit_col.child(
                    text(crate::i18n::tr(&locale, "settings.activePattern.invalid"))
                        .font(type_::SMALL)
                        .color(t.danger),
                );
            } else if !editing_regex.trim().is_empty() && regex_is_broad(&editing_regex) {
                edit_col = edit_col.child(
                    text(crate::i18n::tr(&locale, "settings.activePattern.tooBroad"))
                        .font(type_::SMALL)
                        .color(t.warning),
                );
            }
            edit_col = edit_col.child(
                row()
                    .gap(8.0)
                    .child(small_button(
                        format!("apply-{key}"),
                        crate::i18n::tr(&locale, "ui.timeInterval.apply"),
                        t,
                        true,
                        move |s: &mut AppState, _tx: &mut Tx| {
                            let server_classes = parse_classes(&effective(s, "classes"));
                            s.pages
                                .category_builder
                                .editor
                                .ensure_loaded(server_classes);
                            let locale = crate::effective_locale(s);
                            let editor = &mut s.pages.category_builder.editor;
                            let new_name: Vec<String> = editor
                                .edit_name
                                .text
                                .split('➤')
                                .map(|part| part.trim().to_string())
                                .filter(|part| !part.is_empty())
                                .collect();
                            if new_name.is_empty() {
                                editor.status = "Name must not be empty".into();
                                return;
                            }
                            if !valid_rule_regex(&editor.edit_regex.text) {
                                editor.status =
                                    crate::i18n::tr(&locale, "settings.activePattern.invalid")
                                        .into();
                                return;
                            }
                            editor.status.clear();
                            if let Some(classes) = &mut editor.classes {
                                let old_name = classes
                                    .iter()
                                    .find(|c| c.key() == key_for_apply)
                                    .map(|c| c.name.clone());
                                if let Some(cat) =
                                    classes.iter_mut().find(|c| c.key() == key_for_apply)
                                {
                                    cat.name = new_name.clone();
                                    cat.regex = editor.edit_regex.text.clone();
                                    cat.rule_none = editor.edit_regex.text.trim().is_empty();
                                    cat.ignore_case = editor.edit_ignore_case;
                                    cat.color = editor.edit_color.clone();
                                    editor.dirty = true;
                                }
                                // Upstream `updateClass`: renaming a parent renames its
                                // children too, matching only strictly deeper paths with
                                // the exact old prefix (never same-length siblings, #702).
                                if let Some(old_name) = old_name {
                                    let depth = old_name.len();
                                    if old_name != new_name {
                                        for child in classes.iter_mut() {
                                            if child.name.len() > depth
                                                && child.name[..depth] == old_name[..]
                                            {
                                                let tail: Vec<String> =
                                                    child.name[depth..].to_vec();
                                                child.name =
                                                    new_name.iter().cloned().chain(tail).collect();
                                            }
                                        }
                                    }
                                }
                            }
                            editor.editing = None;
                        },
                    ))
                    .child(small_button(
                        format!("cancel-edit-{key}"),
                        crate::i18n::tr(&locale, "common.cancel"),
                        t,
                        false,
                        |s: &mut AppState, _tx: &mut Tx| {
                            s.pages.category_builder.editor.editing = None;
                        },
                    ))
                    .child(small_button(
                        format!("delete-{key}"),
                        crate::i18n::tr(&locale, "ui.categoryEditor.remove"),
                        t,
                        false,
                        move |s: &mut AppState, _tx: &mut Tx| {
                            let server_classes = parse_classes(&effective(s, "classes"));
                            s.pages
                                .category_builder
                                .editor
                                .ensure_loaded(server_classes);
                            let editor = &mut s.pages.category_builder.editor;
                            if let Some(classes) = &mut editor.classes {
                                // Upstream `removeClass` deletes only the category
                                // itself; orphaned children keep their path and the
                                // missing parent is synthesized again implicitly.
                                classes.retain(|c| c.key() != key_for_delete2);
                                editor.dirty = true;
                            }
                            editor.editing = None;
                        },
                    )),
            );
            row_col = row_col.child(edit_col);
        }

        // Children are hidden while collapsed: filter them out by checking
        // ancestor collapsed keys.
        let mut hidden = false;
        for depth_cut in 1..cat.name.len() {
            let ancestor = cat.name[..depth_cut].join("\u{1}");
            if editor.collapsed.contains(&ancestor) {
                hidden = true;
            }
        }
        if !hidden {
            list = list.child(row_col);
        }
    }

    // Header row with actions.
    let mut header = row().center_y().gap(8.0).child(
        text(crate::i18n::tr(
            &locale,
            "settings.categorization.categories",
        ))
        .font(type_::SECTION)
        .color(t.text),
    );
    if dirty {
        header = header.child(
            text(crate::i18n::tr(
                &locale,
                "settings.categorization.unsavedChanges",
            ))
            .font(type_::LABEL)
            .color(t.warning),
        );
    }
    header = header
        .child(spacer())
        .child(small_button(
            "cat-add",
            crate::i18n::tr(&locale, "settings.categorization.addCategory"),
            t,
            false,
            |s: &mut AppState, _tx: &mut Tx| {
                let server_classes = parse_classes(&effective(s, "classes"));
                s.pages
                    .category_builder
                    .editor
                    .ensure_loaded(server_classes);
                let editor = &mut s.pages.category_builder.editor;
                if let Some(classes) = &mut editor.classes {
                    let mut name = vec!["New class".to_string()];
                    let mut counter = 2;
                    while classes.iter().any(|c| c.name == name) {
                        name = vec![format!("New category ({counter})")];
                        counter += 1;
                    }
                    classes.push(CatEdit {
                        name: name.clone(),
                        rule_none: false,
                        regex: "FILL ME".into(),
                        ignore_case: false,
                        color: None,
                        extra_rule: serde_json::Map::new(),
                        extra_data: serde_json::Map::new(),
                    });
                    editor.dirty = true;
                    let key = name.join("\u{1}");
                    editor.edit_name = TextEdit::new(name.join(" ➤ "));
                    editor.edit_regex = TextEdit::new("FILL ME");
                    editor.edit_ignore_case = false;
                    editor.edit_color = None;
                    editor.editing = Some(key);
                }
            },
        ))
        .child(small_button(
            "cat-discard",
            crate::i18n::tr(&locale, "settings.categorization.discard"),
            t,
            false,
            |s: &mut AppState, _tx: &mut Tx| {
                let editor = &mut s.pages.category_builder.editor;
                editor.classes = None;
                editor.dirty = false;
                editor.editing = None;
            },
        ))
        .child(small_button(
            "cat-import",
            if importing {
                crate::i18n::tr(&locale, "buckets.importing")
            } else {
                crate::i18n::tr(&locale, "common.import")
            },
            t,
            false,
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
                    editor.pending_import_path = Some(path.clone());
                    editor.status = "Importing categories…".into();
                    editor.import_loader.request(path, move |path| {
                        let result = parse_import_file(&path, &locale);
                        CategoryImportAnswer { path, result }
                    });
                });
            },
        ))
        .child(small_button(
            "cat-export",
            if exporting {
                crate::i18n::tr(&locale, "buckets.exporting")
            } else {
                crate::i18n::tr(&locale, "common.export")
            },
            t,
            false,
            |s: &mut AppState, tx: &mut Tx| {
                if s.pages.category_builder.editor.pending_export.is_some() {
                    return;
                }
                let classes = s.pages.category_builder.editor.visible_classes(s);
                let export = json!({
                    "id": "default",
                    "categories": classes.iter().map(CatEdit::to_json).collect::<Vec<_>>(),
                });
                let text = serde_json::to_string_pretty(&export).unwrap_or_else(|_| "{}".into());
                let fingerprint = export_fingerprint(&text);
                let options = rune::FileDialogOptions {
                    title: "Export categories".into(),
                    file_name: Some("aw-category-export-default.json".into()),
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
        ))
        .child(small_button(
            "cat-restore",
            crate::i18n::tr(&locale, "settings.categorization.restoreDefaults"),
            t,
            false,
            |s: &mut AppState, _tx: &mut Tx| {
                let editor = &mut s.pages.category_builder.editor;
                editor.classes = Some(default_classes());
                editor.dirty = true;
                editor.editing = None;
            },
        ))
        .child(small_button(
            "cat-save",
            if saving {
                crate::i18n::tr(&locale, "settings.notifications.saving")
            } else {
                crate::i18n::tr(&locale, "common.save")
            },
            t,
            true,
            |s: &mut AppState, _tx: &mut Tx| {
                save_classes(s);
            },
        ));

    let mut root = col().w_full().gap(8.0).child(header).child(list);
    if saving {
        root = root.child(
            row()
                .center_y()
                .gap(6.0)
                .child(text("◌").font(type_::LABEL).color(t.text_muted))
                .child(
                    text("Saving categories…")
                        .font(type_::LABEL)
                        .color(t.text_muted),
                ),
        );
    }
    if !editor.status.is_empty() {
        root = root.child(
            text(editor.status.clone())
                .font(type_::LABEL)
                .color(t.text_muted),
        );
    }
    root
}

/// Small iOS-style switch used across the settings pages.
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
        .press_on_return()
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
        CatEdit, SettingWriteAnswer, SettingWriteInput, apply_classes_write_answer,
        apply_settings_write_answer, classes_json, regex_is_broad, valid_rule_regex,
    };
    use serde_json::json;

    fn write_input(key: &str, value: serde_json::Value) -> SettingWriteInput {
        SettingWriteInput {
            server_url: "http://127.0.0.1:5600".into(),
            key: key.into(),
            value,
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
        }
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
        assert_eq!(editor.status, "Failed to save categories: offline");
    }

    #[test]
    fn failed_classes_save_status_uses_the_selected_upstream_locale() {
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
            s.pages.category_builder.editor.status,
            "No se pudieron guardar las categorías: offline"
        );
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
}
