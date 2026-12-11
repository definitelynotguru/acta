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
    pub fn key(&self) -> String {
        self.name.join("\u{1}")
    }

    pub fn to_json(&self) -> Value {
        let mut rule = self.extra_rule.clone();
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
        .map(|(path, regex, ignore_case, color)| CatEdit {
            name: path.iter().map(|part| part.to_string()).collect(),
            rule_none: regex.is_none(),
            regex: regex.unwrap_or("").to_string(),
            ignore_case: *ignore_case,
            color: color.map(str::to_string),
            extra_rule: serde_json::Map::new(),
            extra_data: serde_json::Map::new(),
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
                s.pages.category_builder.editor.mark_saved();
            }
        }
        Err(err) if current_matches => {
            // Keep the dirty local editor intact so the user can retry or
            // explicitly discard. This is the meaningful rollback state: the
            // failed write must never be presented as durable.
            let editor = &mut s.pages.category_builder.editor;
            editor.dirty = true;
            editor.status = format!("Failed to save categories: {err}");
        }
        Err(_) => {
            // The user moved on while this write was in flight. The network
            // failure is stale for the editor now; never resurrect a discarded
            // tree or overwrite newer editing status with an older attempt.
        }
    }
}

fn parse_import_file(path: &std::path::Path) -> Result<Vec<CatEdit>, String> {
    let invalid =
        || "Could not import categories: file is not a valid JSON category export.".to_string();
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
    s.pages.category_builder.editor.status = match answer.result {
        Ok(()) => "Exported categories.".into(),
        Err(err) => format!("Export failed: {err}"),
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

    pub fn mark_saved(&mut self) {
        self.dirty = false;
        self.classes = None;
        self.editing = None;
        self.status = "Saved.".into();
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
        s.pages.category_builder.editor.mark_saved();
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
            "No rule".to_string()
        } else {
            format!("Rule (regex): {}", cat.regex)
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
                    let server_classes = parse_classes(&effective(s, "classes"));
                    s.pages
                        .category_builder
                        .editor
                        .ensure_loaded(server_classes);
                    let editor = &mut s.pages.category_builder.editor;
                    if let Some(classes) = &mut editor.classes {
                        let mut name = cat_name_for_child.clone();
                        name.push("New category".into());
                        // Unique default name, as upstream (#702)
                        let mut counter = 2;
                        while classes.iter().any(|c| c.name == name) {
                            let mut retry = cat_name_for_child.clone();
                            retry.push(format!("New category ({counter})"));
                            name = retry;
                            counter += 1;
                        }
                        classes.push(CatEdit {
                            name: name.clone(),
                            rule_none: false,
                            regex: "unregexed-rule".into(),
                            ignore_case: false,
                            color: None,
                            extra_rule: serde_json::Map::new(),
                            extra_data: serde_json::Map::new(),
                        });
                        editor.dirty = true;
                        let new_key = name.join("\u{1}");
                        editor.edit_name = TextEdit::new(name.join(" ➤ "));
                        editor.edit_regex = TextEdit::new("unregexed-rule");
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
                        .child(text("Name").font(type_::LABEL).color(t.text_muted).w(46.0))
                        .child(
                            el().border(1.0, t.border)
                                .radius(4.0)
                                .px(7.0)
                                .py(4.0)
                                .w(280.0)
                                .child(
                                    rune::text_input(&editor.edit_name, type_::BODY)
                                        .key(format!("edit-name-{key}"))
                                        .label("Category name")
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
                        .child(text("Rule").font(type_::LABEL).color(t.text_muted).w(46.0))
                        .child(
                            el().border(1.0, t.border)
                                .radius(4.0)
                                .px(7.0)
                                .py(4.0)
                                .w(280.0)
                                .child(
                                    rune::text_input(&editor.edit_regex, type_::BODY)
                                        .key(format!("edit-rule-{key}"))
                                        .label("Rule regex")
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
                        .child(text("Ignore case").font(type_::LABEL).color(t.text_muted)),
                );
            // Color palette
            let mut palette_row = row()
                .center_y()
                .gap(5.0)
                .child(text("Color").font(type_::LABEL).color(t.text_muted).w(46.0));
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
                "No color",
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
                    text("Invalid regular expression")
                        .font(type_::SMALL)
                        .color(t.danger),
                );
            } else if !editing_regex.trim().is_empty() && regex_is_broad(&editing_regex) {
                edit_col = edit_col.child(
                    text("Warning: this pattern is very broad")
                        .font(type_::SMALL)
                        .color(t.warning),
                );
            }
            edit_col = edit_col.child(
                row()
                    .gap(8.0)
                    .child(small_button(
                        format!("apply-{key}"),
                        "Apply",
                        t,
                        true,
                        move |s: &mut AppState, _tx: &mut Tx| {
                            let server_classes = parse_classes(&effective(s, "classes"));
                            s.pages
                                .category_builder
                                .editor
                                .ensure_loaded(server_classes);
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
                                editor.status = "Invalid regular expression".into();
                                return;
                            }
                            editor.status.clear();
                            if let Some(classes) = &mut editor.classes {
                                if let Some(cat) =
                                    classes.iter_mut().find(|c| c.key() == key_for_apply)
                                {
                                    cat.name = new_name;
                                    cat.regex = editor.edit_regex.text.clone();
                                    cat.rule_none = editor.edit_regex.text.trim().is_empty();
                                    cat.ignore_case = editor.edit_ignore_case;
                                    cat.color = editor.edit_color.clone();
                                    editor.dirty = true;
                                }
                            }
                            editor.editing = None;
                        },
                    ))
                    .child(small_button(
                        format!("cancel-edit-{key}"),
                        "Cancel",
                        t,
                        false,
                        |s: &mut AppState, _tx: &mut Tx| {
                            s.pages.category_builder.editor.editing = None;
                        },
                    ))
                    .child(small_button(
                        format!("delete-{key}"),
                        "Delete",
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
                                let prefix: Vec<String> =
                                    key_for_delete2.split('\u{1}').map(str::to_string).collect();
                                classes.retain(|c| {
                                    !(c.key() == key_for_delete2
                                        || (c.name.len() > prefix.len()
                                            && c.name[..prefix.len()] == prefix[..]))
                                });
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
    let mut header = row()
        .center_y()
        .gap(8.0)
        .child(text("Categories").font(type_::SECTION).color(t.text));
    if dirty {
        header = header.child(
            text("You have unsaved changes!")
                .font(type_::LABEL)
                .color(t.warning),
        );
    }
    header = header
        .child(spacer())
        .child(small_button(
            "cat-add",
            "Add category",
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
                    let mut name = vec!["New category".to_string()];
                    let mut counter = 2;
                    while classes.iter().any(|c| c.name == name) {
                        name = vec![format!("New category ({counter})")];
                        counter += 1;
                    }
                    classes.push(CatEdit {
                        name: name.clone(),
                        rule_none: false,
                        regex: "unregexed-rule".into(),
                        ignore_case: false,
                        color: None,
                        extra_rule: serde_json::Map::new(),
                        extra_data: serde_json::Map::new(),
                    });
                    editor.dirty = true;
                    let key = name.join("\u{1}");
                    editor.edit_name = TextEdit::new(name.join(" ➤ "));
                    editor.edit_regex = TextEdit::new("unregexed-rule");
                    editor.edit_ignore_case = false;
                    editor.edit_color = None;
                    editor.editing = Some(key);
                }
            },
        ))
        .child(small_button(
            "cat-discard",
            "Discard",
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
            if importing { "Importing…" } else { "Import" },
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
                    let editor = &mut s.pages.category_builder.editor;
                    let Ok(Some(path)) = answer else {
                        return;
                    };
                    editor.pending_import_path = Some(path.clone());
                    editor.status = "Importing categories…".into();
                    editor.import_loader.request(path, |path| {
                        let result = parse_import_file(&path);
                        CategoryImportAnswer { path, result }
                    });
                });
            },
        ))
        .child(small_button(
            "cat-export",
            if exporting { "Exporting…" } else { "Export" },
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
            "Restore defaults",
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
            if saving { "Saving…" } else { "Save" },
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
    el().key(key)
        .role("switch")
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
        assert_eq!(editor.status, "Saved.");
        assert_eq!(s.pages.settings.overrides["classes"], value);
    }

    #[test]
    fn classes_answer_after_newer_local_edit_does_not_mark_clean() {
        let mut s = crate::AppState::default();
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
        assert_ne!(editor.status, "Saved.");
        assert_eq!(s.pages.settings.overrides["classes"], value);
    }

    #[test]
    fn failed_classes_save_preserves_exact_error_and_dirty_tree() {
        let mut s = crate::AppState::default();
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
}
