//! Privacy, filtering and redaction model ported from upstream ActivityWatch.
//!
//! Sources of truth (oracle):
//! - `aw-server-rust/aw-datastore/src/privacy_filter.rs` — server-side rule
//!   engine applied at event ingestion ([`PrivacyFilterRule`],
//!   [`PrivacyFilterEngine`]).
//! - `aw-webui/src/util/privacyFilters.ts` — the settings editor's validation
//!   and default rules ([`validate_privacy_filters_input`],
//!   [`default_privacy_filters`], [`format_privacy_filters`]).
//! - `aw-watcher-window/aw_watcher_window/privacy_filter.py` — watcher-side
//!   pre-send filter with `field`/`replacement` defaults and skip-on-invalid
//!   behavior ([`compile_watcher_privacy_rules`],
//!   [`apply_watcher_privacy_filters`]).
//! - `aw-watcher-window/aw_watcher_window/main.py` — `exclude_title`,
//!   `exclude_titles`, `exclude_apps` handling in `transform_window`
//!   ([`WindowExclusions`], [`transform_window`]).
//! - `aw-watcher-window/aw_watcher_window/macos_permissions.py` and
//!   `main.py:_warn_wayland_once` — platform permission/capability guidance
//!   ([`platform`] module).

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use serde_json::map::Map;

use aw_models::Event;

// ---------------------------------------------------------------------------
// Server-side privacy filter engine (aw-server-rust parity)
// ---------------------------------------------------------------------------

/// Action to take when a rule matches an event.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PrivacyFilterAction {
    /// Drop the entire event from storage
    Drop,
    /// Redact a specific field's value with a replacement
    Redact,
}

/// A single privacy filter rule.
///
/// Field-for-field identical to upstream `aw-datastore`'s rule, so JSON
/// produced by the webui settings editor round-trips exactly.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrivacyFilterRule {
    /// If true, this rule is active
    pub enabled: bool,
    /// Only apply to buckets whose ID starts with this prefix (e.g. "aw-watcher-window")
    pub bucket_prefix: Option<String>,
    /// Dotted path to the event data field to check (e.g. "title")
    pub field: Option<String>,
    /// Regex pattern to match against the field value
    pub pattern: String,
    /// What to do when matched
    pub action: PrivacyFilterAction,
    /// Replacement text for the redact action
    pub replacement: Option<String>,
    /// Pre-compiled regex, populated lazily on first match. Not serialized.
    #[serde(skip)]
    regex_cache: OnceLock<Option<regex::Regex>>,
}

impl PartialEq for PrivacyFilterRule {
    fn eq(&self, other: &Self) -> bool {
        self.enabled == other.enabled
            && self.bucket_prefix == other.bucket_prefix
            && self.field == other.field
            && self.pattern == other.pattern
            && self.action == other.action
            && self.replacement == other.replacement
    }
}

impl PrivacyFilterRule {
    /// Construct a rule with no compiled-regex cache populated.
    pub fn new(
        enabled: bool,
        bucket_prefix: Option<String>,
        field: Option<String>,
        pattern: String,
        action: PrivacyFilterAction,
        replacement: Option<String>,
    ) -> Self {
        PrivacyFilterRule {
            enabled,
            bucket_prefix,
            field,
            pattern,
            action,
            replacement,
            regex_cache: OnceLock::new(),
        }
    }

    /// Check if this rule matches a given event in a given bucket.
    ///
    /// An invalid regex never matches (upstream: `unwrap_or(false)`); it is
    /// rejected earlier by [`PrivacyFilterEngine::from_json`], so reaching this
    /// path means a rule was constructed or mutated by hand.
    pub fn matches(&self, bucket_id: &str, event: &Event) -> bool {
        if !self.enabled {
            return false;
        }

        // Check bucket prefix if specified
        if let Some(ref prefix) = self.bucket_prefix {
            if !bucket_id.starts_with(prefix) {
                return false;
            }
        }

        // Check field pattern if specified
        if let Some(ref field_path) = self.field {
            let field_value = resolve_field(&event.data, field_path);
            match field_value {
                Some(Value::String(s)) => {
                    // Compile the regex once and cache it for subsequent calls.
                    let re = self
                        .regex_cache
                        .get_or_init(|| regex::Regex::new(&self.pattern).ok());
                    re.as_ref().map(|re| re.is_match(s)).unwrap_or(false)
                }
                Some(_) | None => false,
            }
        } else {
            true
        }
    }

    /// Apply this rule's action to an event.
    /// Returns None if dropped, Some(event) if kept (possibly redacted).
    pub fn apply<'a>(&self, event: &'a mut Event) -> Option<&'a mut Event> {
        match self.action {
            PrivacyFilterAction::Drop => None,
            PrivacyFilterAction::Redact => {
                if let Some(ref replacement) = self.replacement {
                    if let Some(ref field_path) = self.field {
                        set_field(
                            &mut event.data,
                            field_path,
                            Value::String(replacement.clone()),
                        );
                    }
                }
                Some(event)
            }
        }
    }
}

/// Engine that holds and applies privacy filter rules.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrivacyFilterEngine {
    rules: Vec<PrivacyFilterRule>,
}

impl PrivacyFilterEngine {
    pub fn new(rules: Vec<PrivacyFilterRule>) -> Self {
        PrivacyFilterEngine { rules }
    }

    /// Rules as currently configured.
    pub fn rules(&self) -> &[PrivacyFilterRule] {
        &self.rules
    }

    /// Example rules for common sensitive data patterns.
    /// Not applied automatically — use `new()` with these rules to opt in.
    pub fn with_defaults() -> Self {
        PrivacyFilterEngine::new(default_privacy_filters())
    }

    /// Parse rules from a JSON string (as stored in settings).
    ///
    /// Error strings are verbatim upstream so users see the same diagnostics
    /// the server produces.
    pub fn from_json(json_str: &str) -> Result<Self, String> {
        let rules: Vec<PrivacyFilterRule> = serde_json::from_str(json_str)
            .map_err(|e| format!("Failed to parse privacy filter rules: {e}"))?;
        for rule in &rules {
            if rule.action == PrivacyFilterAction::Redact
                && rule.replacement.as_deref().is_none_or(str::is_empty)
            {
                return Err(format!(
                    "Redact rule with pattern {:?} is missing `replacement` — add a non-empty replacement string or use action=drop",
                    rule.pattern
                ));
            }
            if rule.action == PrivacyFilterAction::Redact && rule.field.is_none() {
                return Err(format!(
                    "Redact rule with pattern {:?} is missing `field` — specify which data field to redact (e.g. \"title\")",
                    rule.pattern
                ));
            }
            if rule.action == PrivacyFilterAction::Drop && rule.field.is_none() {
                return Err(format!(
                    "Drop rule with pattern {:?} is missing `field` — without a field path the pattern is never evaluated and every event in the matching bucket is dropped (specify a dotted field path, e.g. \"title\")",
                    rule.pattern
                ));
            }
            if let Err(e) = regex::Regex::new(&rule.pattern) {
                return Err(format!(
                    "Rule with pattern {:?} has an invalid regex: {e}",
                    rule.pattern
                ));
            }
        }
        Ok(PrivacyFilterEngine { rules })
    }

    /// Serialize rules to JSON string.
    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string(&self.rules)
            .map_err(|e| format!("Failed to serialize privacy filter rules: {e}"))
    }

    /// Filter a single event for a given bucket.
    /// Applies all matching rules. Returns None if dropped, Some (possibly redacted) event if kept.
    pub fn filter_event(&self, bucket_id: &str, event: Event) -> Option<Event> {
        let mut event = event;
        for rule in &self.rules {
            if rule.matches(bucket_id, &event) {
                match rule.apply(&mut event) {
                    Some(_) => {}        // Redacted — continue applying other rules
                    None => return None, // Dropped
                }
            }
        }
        Some(event)
    }

    /// Filter a batch of events for a given bucket.
    pub fn filter_events(&self, bucket_id: &str, events: Vec<Event>) -> Vec<Event> {
        events
            .into_iter()
            .filter_map(|e| self.filter_event(bucket_id, e))
            .collect()
    }
}

/// Resolve a dotted field path (e.g. "title", "data.url") from a serde_json Map.
fn resolve_field<'a>(data: &'a Map<String, Value>, path: &str) -> Option<&'a Value> {
    let parts: Vec<&str> = path.split('.').collect();
    let mut current: &Map<String, Value> = data;
    for (i, part) in parts.iter().enumerate() {
        let val = current.get(*part)?;
        if i == parts.len() - 1 {
            return Some(val);
        }
        match val {
            Value::Object(map) => current = map,
            _ => return None,
        }
    }
    None
}

/// Set a field value at a dotted path in a serde_json Map.
fn set_field(data: &mut Map<String, Value>, path: &str, value: Value) {
    let parts: Vec<&str> = path.split('.').collect();
    let mut current: &mut Map<String, Value> = data;
    for (i, part) in parts.iter().enumerate() {
        if i == parts.len() - 1 {
            current.insert(part.to_string(), value);
            return;
        }
        current = match current
            .entry(part.to_string())
            .or_insert_with(|| Value::Object(Map::new()))
            .as_object_mut()
        {
            Some(m) => m,
            None => return, // intermediate segment is not an object — skip silently
        };
    }
}

// ---------------------------------------------------------------------------
// Webui settings-editor parity (aw-webui/src/util/privacyFilters.ts)
// ---------------------------------------------------------------------------

/// The exact default rules the webui settings editor suggests, identical to
/// `DEFAULT_PRIVACY_FILTERS` upstream (and to the server's `with_defaults`).
pub fn default_privacy_filters() -> Vec<PrivacyFilterRule> {
    vec![
        PrivacyFilterRule::new(
            true,
            Some("aw-watcher-window".to_string()),
            Some("title".to_string()),
            r"(?i)(private browsing|incognito)".to_string(),
            PrivacyFilterAction::Drop,
            None,
        ),
        PrivacyFilterRule::new(
            true,
            Some("aw-watcher-window".to_string()),
            Some("title".to_string()),
            r"(?i).*banking.*".to_string(),
            PrivacyFilterAction::Redact,
            Some("REDACTED".to_string()),
        ),
    ]
}

/// Result of validating the settings editor's JSON text, mirroring
/// `PrivacyFilterValidationResult` upstream: `rules` is `None` whenever any
/// error was found.
#[derive(Debug, Clone, PartialEq)]
pub struct PrivacyFilterValidationResult {
    pub rules: Option<Vec<PrivacyFilterRule>>,
    pub errors: Vec<String>,
}

/// Serialize rules the way the webui editor does: pretty JSON, two spaces.
pub fn format_privacy_filters(rules: &[PrivacyFilterRule]) -> String {
    serde_json::to_string_pretty(rules).unwrap_or_else(|_| "[]".to_string())
}

/// Validate the JSON text of the privacy-filter settings editor exactly as
/// the webui does, including error message wording. This is display/editor
/// facing; the storage-facing parser is [`PrivacyFilterEngine::from_json`].
pub fn validate_privacy_filters_input(input: &str) -> PrivacyFilterValidationResult {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return PrivacyFilterValidationResult {
            rules: Some(Vec::new()),
            errors: Vec::new(),
        };
    }

    let parsed: Value = match serde_json::from_str(trimmed) {
        Ok(v) => v,
        Err(e) => {
            return PrivacyFilterValidationResult {
                rules: None,
                errors: vec![format!("Invalid JSON: {e}")],
            };
        }
    };

    let candidates = match parsed.as_array() {
        Some(arr) => arr.clone(),
        None => {
            return PrivacyFilterValidationResult {
                rules: None,
                errors: vec![
                    "Top-level value must be a JSON array of privacy filter rules.".to_string(),
                ],
            };
        }
    };

    let mut errors: Vec<String> = Vec::new();
    let mut rules: Vec<PrivacyFilterRule> = Vec::new();

    for (index, candidate) in candidates.iter().enumerate() {
        let rule_number = index + 1;
        let Some(obj) = candidate.as_object() else {
            errors.push(format!(
                "Rule {rule_number}: each rule must be a JSON object."
            ));
            continue;
        };

        let error_count_before = errors.len();

        let enabled = obj.get("enabled");
        let enabled_bool = match enabled {
            Some(Value::Bool(b)) => Some(*b),
            _ => {
                errors.push(format!("Rule {rule_number}: `enabled` must be a boolean."));
                None
            }
        };

        let pattern = obj.get("pattern");
        let pattern_str = match pattern {
            Some(Value::String(s)) if s.trim().is_empty() => {
                errors.push(format!(
                    "Rule {rule_number}: `pattern` cannot be an empty string."
                ));
                None
            }
            Some(Value::String(s)) => Some(s.clone()),
            _ => {
                errors.push(format!("Rule {rule_number}: `pattern` must be a string."));
                None
            }
        };

        let bucket_prefix = optional_string(
            obj.get("bucket_prefix"),
            "bucket_prefix",
            rule_number,
            &mut errors,
        );

        let mut field: Option<String> = None;
        match obj.get("field") {
            None | Some(Value::Null) => {
                errors.push(format!(
                    "Rule {rule_number}: `field` is required so the rule only matches the intended event data."
                ));
            }
            Some(Value::String(s)) if s.trim().is_empty() => {
                errors.push(format!(
                    "Rule {rule_number}: `field` cannot be an empty string."
                ));
            }
            Some(Value::String(s)) => field = Some(s.clone()),
            _ => {
                errors.push(format!("Rule {rule_number}: `field` must be a string."));
            }
        }

        let replacement = optional_string(
            obj.get("replacement"),
            "replacement",
            rule_number,
            &mut errors,
        );

        let action = obj.get("action");
        let action_val = match action {
            Some(Value::String(s)) if s == "drop" => Some(PrivacyFilterAction::Drop),
            Some(Value::String(s)) if s == "redact" => Some(PrivacyFilterAction::Redact),
            _ => {
                errors.push(format!(
                    "Rule {rule_number}: `action` must be either \"drop\" or \"redact\"."
                ));
                None
            }
        };

        if action_val == Some(PrivacyFilterAction::Redact) && replacement.is_none() {
            errors.push(format!(
                "Rule {rule_number}: redact rules need a non-empty `replacement` string."
            ));
        }

        if errors.len() > error_count_before
            || enabled_bool.is_none()
            || pattern_str.is_none()
            || field.is_none()
            || action_val.is_none()
        {
            continue;
        }

        rules.push(PrivacyFilterRule::new(
            enabled_bool.unwrap_or(false),
            bucket_prefix,
            field,
            pattern_str.unwrap_or_default(),
            action_val.unwrap_or(PrivacyFilterAction::Drop),
            replacement,
        ));
    }

    PrivacyFilterValidationResult {
        rules: if errors.is_empty() { Some(rules) } else { None },
        errors,
    }
}

/// Mirror of the webui's `optionalString` helper: absent/null is fine, a
/// non-string or blank string is an error and yields `None`.
fn optional_string(
    value: Option<&Value>,
    field_name: &str,
    rule_number: usize,
    errors: &mut Vec<String>,
) -> Option<String> {
    match value {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if s.trim().is_empty() => {
            errors.push(format!(
                "Rule {rule_number}: `{field_name}` cannot be empty when provided."
            ));
            None
        }
        Some(Value::String(s)) => Some(s.clone()),
        Some(_) => {
            errors.push(format!(
                "Rule {rule_number}: `{field_name}` must be a string when provided."
            ));
            None
        }
    }
}

// ---------------------------------------------------------------------------
// Watcher-side privacy filter (aw-watcher-window/privacy_filter.py parity)
// ---------------------------------------------------------------------------

/// Default replacement string the Python watcher uses when a redact rule
/// does not specify one.
pub const WATCHER_DEFAULT_REPLACEMENT: &str = "excluded";

/// A validated, compiled watcher-side privacy rule. Mirrors the dicts
/// produced by upstream `compile_privacy_rules`.
#[derive(Debug, Clone)]
pub struct WatcherPrivacyRule {
    pub pattern: regex::Regex,
    pub pattern_source: String,
    pub field: String,
    pub action: PrivacyFilterAction,
    pub replacement: String,
}

/// Why a raw watcher rule was skipped. Upstream logs and skips; here we
/// surface the reason so the UI can report it.
#[derive(Debug, Clone, PartialEq)]
pub struct WatcherRuleError {
    pub index: usize,
    pub reason: WatcherRuleErrorKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum WatcherRuleErrorKind {
    /// Rule is not a JSON object/table.
    NotAnObject,
    /// `pattern` missing or empty.
    MissingPattern,
    /// Regex failed to compile; carries the regex error text.
    InvalidRegex(String),
    /// `action` is neither "drop" nor "redact".
    UnknownAction(String),
    /// `field` present but not a non-empty string.
    InvalidField,
    /// `replacement` present but not a string.
    InvalidReplacement,
}

/// Validate and compile raw watcher privacy rules (JSON values as read from
/// the watcher TOML config). Invalid rules are skipped, matching upstream
/// "skip with an error log" behavior; the skipped rules and reasons are
/// returned alongside the compiled rules.
///
/// Upstream defaults applied per rule: `field` defaults to `"title"`,
/// `action` defaults to `"redact"`, `replacement` defaults to `"excluded"`.
pub fn compile_watcher_privacy_rules(
    raw_rules: &[Value],
) -> (Vec<WatcherPrivacyRule>, Vec<WatcherRuleError>) {
    let mut compiled = Vec::new();
    let mut errors = Vec::new();
    for (index, raw) in raw_rules.iter().enumerate() {
        let Some(obj) = raw.as_object() else {
            errors.push(WatcherRuleError {
                index,
                reason: WatcherRuleErrorKind::NotAnObject,
            });
            continue;
        };

        let pattern_str = obj.get("pattern").and_then(Value::as_str).unwrap_or("");
        if pattern_str.is_empty() {
            errors.push(WatcherRuleError {
                index,
                reason: WatcherRuleErrorKind::MissingPattern,
            });
            continue;
        }
        let pattern = match regex::Regex::new(pattern_str) {
            Ok(re) => re,
            Err(e) => {
                errors.push(WatcherRuleError {
                    index,
                    reason: WatcherRuleErrorKind::InvalidRegex(e.to_string()),
                });
                continue;
            }
        };

        let action_str = obj
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("redact");
        let action = match action_str {
            "drop" => PrivacyFilterAction::Drop,
            "redact" => PrivacyFilterAction::Redact,
            other => {
                errors.push(WatcherRuleError {
                    index,
                    reason: WatcherRuleErrorKind::UnknownAction(other.to_string()),
                });
                continue;
            }
        };

        let field = match obj.get("field") {
            None | Some(Value::Null) => "title".to_string(),
            Some(Value::String(s)) if !s.is_empty() => s.clone(),
            Some(_) => {
                errors.push(WatcherRuleError {
                    index,
                    reason: WatcherRuleErrorKind::InvalidField,
                });
                continue;
            }
        };

        let replacement = match obj.get("replacement") {
            None | Some(Value::Null) => WATCHER_DEFAULT_REPLACEMENT.to_string(),
            Some(Value::String(s)) => s.clone(),
            Some(_) => {
                errors.push(WatcherRuleError {
                    index,
                    reason: WatcherRuleErrorKind::InvalidReplacement,
                });
                continue;
            }
        };

        compiled.push(WatcherPrivacyRule {
            pattern,
            pattern_source: pattern_str.to_string(),
            field,
            action,
            replacement,
        });
    }
    (compiled, errors)
}

/// Apply compiled watcher privacy rules to a window event dict. Returns
/// `None` when the event must be dropped, otherwise a (possibly modified)
/// copy. Never mutates the input, matching upstream `apply_privacy_filters`.
pub fn apply_watcher_privacy_filters(
    window: &Map<String, Value>,
    rules: &[WatcherPrivacyRule],
) -> Option<Map<String, Value>> {
    if rules.is_empty() {
        return Some(window.clone());
    }
    let mut result = window.clone();
    for rule in rules {
        let value = result.get(&rule.field).and_then(Value::as_str);
        let Some(value) = value else { continue };
        if rule.pattern.is_match(value) {
            match rule.action {
                PrivacyFilterAction::Drop => return None,
                PrivacyFilterAction::Redact => {
                    result.insert(rule.field.clone(), Value::String(rule.replacement.clone()));
                }
            }
        }
    }
    Some(result)
}

// ---------------------------------------------------------------------------
// Watcher exclusion model (aw-watcher-window/main.py parity)
// ---------------------------------------------------------------------------

/// Watcher exclusion configuration as exposed by upstream's
/// `aw-watcher-window.toml` and CLI flags:
///
/// ```toml
/// exclude_title = false
/// exclude_titles = []
/// exclude_apps = []
/// ```
///
/// `exclude_titles`/`exclude_apps` hold regex *sources*; upstream compiles
/// them case-insensitively (`re.IGNORECASE`) to match the Swift helper's
/// `.caseInsensitive` behavior so every platform excludes identically.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct WindowExclusions {
    #[serde(default)]
    pub exclude_title: bool,
    #[serde(default)]
    pub exclude_titles: Vec<String>,
    #[serde(default)]
    pub exclude_apps: Vec<String>,
}

/// Compile an exclusion regex exactly like upstream's `try_compile_regex`:
/// case-insensitive. Upstream exits the process on an invalid pattern; here
/// the safe fallback is a `Err` carrying the regex error so callers can
/// surface the problem instead of dying.
pub fn try_compile_exclusion_regex(pattern: &str) -> Result<regex::Regex, String> {
    regex::RegexBuilder::new(pattern)
        .case_insensitive(true)
        .build()
        .map_err(|e| format!("Invalid regex pattern: {pattern}: {e}"))
}

/// Compiled exclusion set, ready for [`transform_window`].
#[derive(Debug, Clone, Default)]
pub struct CompiledWindowExclusions {
    pub exclude_title: bool,
    pub exclude_titles: Vec<regex::Regex>,
    pub exclude_apps: Vec<regex::Regex>,
}

impl WindowExclusions {
    /// Compile all patterns case-insensitively. Returns the compiled set or
    /// the first compilation error (upstream terminates on the first invalid
    /// pattern).
    pub fn compile(&self) -> Result<CompiledWindowExclusions, String> {
        let mut titles = Vec::with_capacity(self.exclude_titles.len());
        for t in &self.exclude_titles {
            titles.push(try_compile_exclusion_regex(t)?);
        }
        let mut apps = Vec::with_capacity(self.exclude_apps.len());
        for a in &self.exclude_apps {
            apps.push(try_compile_exclusion_regex(a)?);
        }
        Ok(CompiledWindowExclusions {
            exclude_title: self.exclude_title,
            exclude_titles: titles,
            exclude_apps: apps,
        })
    }
}

/// Port of upstream `transform_window` (aw-watcher-window/main.py), minus
/// research mode (which is out of privacy scope):
///
/// 1. watcher privacy filter rules run first — dropped events never reach
///    any other transform;
/// 2. `exclude_apps` — a matching app drops the event entirely;
/// 3. `exclude_titles` — a matching title is replaced with `"excluded"`;
/// 4. `exclude_title` — unconditionally replaces the title with `"excluded"`.
///
/// Returns `None` when the event is dropped. Never mutates the input.
pub fn transform_window(
    window: &Map<String, Value>,
    exclusions: &CompiledWindowExclusions,
    privacy_rules: &[WatcherPrivacyRule],
) -> Option<Map<String, Value>> {
    // Privacy filter runs first — sensitive events never reach other transforms
    let mut current = apply_watcher_privacy_filters(window, privacy_rules)?;

    // App exclusion is also a privacy guarantee and must run before any other
    // transform — a matching app must never be logged.
    let app = current.get("app").and_then(Value::as_str).unwrap_or("");
    for pattern in &exclusions.exclude_apps {
        if pattern.is_match(app) {
            return None;
        }
    }

    for pattern in &exclusions.exclude_titles {
        let title = current.get("title").and_then(Value::as_str).unwrap_or("");
        if pattern.is_match(title) {
            current.insert(
                "title".to_string(),
                Value::String(WATCHER_DEFAULT_REPLACEMENT.to_string()),
            );
        }
    }

    if exclusions.exclude_title {
        current.insert(
            "title".to_string(),
            Value::String(WATCHER_DEFAULT_REPLACEMENT.to_string()),
        );
    }

    Some(current)
}

/// Display/query-facing helper: whether an event visible in the UI would have
/// been excluded or redacted by the given watcher configuration, so the UI can
/// present titles consistently with what the watcher stored. Applies the same
/// transform logic to an event's data and returns the effective data, or
/// `None` if the event would have been dropped.
pub fn display_transformed_data(
    data: &Map<String, Value>,
    exclusions: &CompiledWindowExclusions,
    privacy_rules: &[WatcherPrivacyRule],
) -> Option<Map<String, Value>> {
    transform_window(data, exclusions, privacy_rules)
}

// ---------------------------------------------------------------------------
// Platform permission and capability model (pure state; no FFI)
// ---------------------------------------------------------------------------

pub mod platform {
    /// macOS permissions ActivityWatch needs, per
    /// `aw-watcher-window/macos_permissions.py` and the macOS screen-recording
    /// requirement for window titles on modern macOS.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum MacOSPermission {
        /// Required for window titles via the accessibility APIs / AppleScript.
        Accessibility,
        /// Required on macOS 10.15+ for window titles of other apps through
        /// the window server (CGWindowList), even when the app name is visible.
        ScreenRecording,
    }

    /// State of a single macOS permission.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum PermissionState {
        Granted,
        /// Not granted yet; macOS has not necessarily been asked.
        NotDetermined,
        /// The user (or a previous denial) has not granted the permission.
        Denied,
    }

    /// User-facing guidance for a macOS permission. Titles and body text for
    /// accessibility are verbatim upstream (`macos_permissions.py`).
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct PermissionGuidance {
        pub permission: MacOSPermission,
        pub title: &'static str,
        pub body: &'static str,
        /// Label of the affirmative button upstream shows.
        pub open_button: &'static str,
        /// `x-apple.systempreferences` URL opened by that button.
        pub settings_url: &'static str,
    }

    /// Guidance for accessibility permission, verbatim upstream:
    /// title "Missing accessibility permissions" and the re-adding hint.
    pub fn accessibility_guidance() -> PermissionGuidance {
        PermissionGuidance {
            permission: MacOSPermission::Accessibility,
            title: "Missing accessibility permissions",
            body: "To let ActivityWatch capture window titles grant it accessibility permissions. \n If you've already given ActivityWatch accessibility permissions and are still seeing this dialog, try removing and re-adding them.",
            open_button: "Open accessibility settings",
            settings_url: "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
        }
    }

    /// Guidance for screen recording permission. Upstream does not ship a
    /// dialog for this one (macOS itself prompts); the settings URL is the
    /// documented pane anchor.
    pub fn screen_recording_guidance() -> PermissionGuidance {
        PermissionGuidance {
            permission: MacOSPermission::ScreenRecording,
            title: "Missing screen recording permissions",
            body: "To let ActivityWatch capture window titles on macOS 10.15 or later, grant it screen recording permission. You do not need to restart ActivityWatch after granting it, but you may need to remove and re-add the permission if titles stay empty.",
            open_button: "Open screen recording settings",
            settings_url: "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture",
        }
    }

    /// Guidance for both macOS permissions, in the order a user should
    /// resolve them.
    pub fn macos_guidance() -> [PermissionGuidance; 2] {
        [accessibility_guidance(), screen_recording_guidance()]
    }

    /// Linux display-server capability note, mirroring upstream's
    /// `_warn_wayland_once` (aw-watcher-window/main.py): on Wayland the X11
    /// watcher only sees XWayland clients; native windows read as "unknown".
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum LinuxSession {
        X11,
        Wayland,
        /// Session type could not be determined.
        Unknown,
    }

    /// Detect the session kind from the same environment variables upstream
    /// inspects (`XDG_SESSION_TYPE`, `WAYLAND_DISPLAY`). Pure function of its
    /// arguments so tests need no environment manipulation.
    pub fn detect_linux_session(
        xdg_session_type: Option<&str>,
        wayland_display: Option<&str>,
    ) -> LinuxSession {
        let xdg = xdg_session_type.unwrap_or("").to_lowercase();
        let wl = wayland_display.unwrap_or("");
        if xdg == "wayland" || !wl.is_empty() {
            LinuxSession::Wayland
        } else if xdg == "x11" {
            LinuxSession::X11
        } else {
            LinuxSession::Unknown
        }
    }

    /// The exact warning text upstream logs on a Wayland session.
    pub const WAYLAND_WARNING: &str = "aw-watcher-window uses X11/Xlib and will only track XWayland apps — native Wayland windows will show as 'unknown'. For full Wayland support see aw-watcher-window-wayland: https://github.com/ActivityWatch/aw-watcher-window-wayland";

    /// Structured capability notes per platform. No special permissions are
    /// needed on Windows or X11; Wayland compositors do not expose window
    /// titles to clients at all through X11 APIs.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct CapabilityNote {
        pub platform: &'static str,
        /// Whether window titles are capturable without extra permissions.
        pub titles_without_permission: bool,
        /// Human-facing explanation shown in the UI.
        pub note: &'static str,
    }

    pub fn windows_capability() -> CapabilityNote {
        CapabilityNote {
            platform: "windows",
            titles_without_permission: true,
            note: "Windows requires no special permissions: window titles are read through the Win32 API (GetForegroundWindow/GetWindowText) available to every desktop process.",
        }
    }

    pub fn linux_capability(session: LinuxSession) -> CapabilityNote {
        match session {
            LinuxSession::X11 => CapabilityNote {
                platform: "linux-x11",
                titles_without_permission: true,
                note: "X11 requires no special permissions: any client may read other windows' titles through Xlib.",
            },
            LinuxSession::Wayland => CapabilityNote {
                platform: "linux-wayland",
                titles_without_permission: false,
                note: WAYLAND_WARNING,
            },
            LinuxSession::Unknown => CapabilityNote {
                platform: "linux-unknown",
                titles_without_permission: true,
                note: "Session type unknown; X11 tracking needs no special permissions, but on a Wayland session native windows will show as 'unknown'.",
            },
        }
    }

    pub fn macos_capability() -> CapabilityNote {
        CapabilityNote {
            platform: "macos",
            titles_without_permission: false,
            note: "macOS requires accessibility permission for window tracking, and screen recording permission on macOS 10.15+ for window titles of other applications.",
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use serde_json::json;

    fn test_event(title: &str) -> Event {
        let mut data = Map::new();
        data.insert("title".to_string(), json!(title));
        data.insert("app".to_string(), json!("Firefox"));
        Event {
            id: None,
            timestamp: Utc::now(),
            duration: chrono::Duration::seconds(1),
            data,
        }
    }

    fn window(app: &str, title: &str) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("app".to_string(), json!(app));
        m.insert("title".to_string(), json!(title));
        m
    }

    // -- Server engine parity (mirrors aw-datastore's own test suite) --

    #[test]
    fn test_drop_incognito_window() {
        let engine = PrivacyFilterEngine::with_defaults();
        let event = test_event("Private Browsing - Mozilla Firefox");
        let rule = &engine.rules()[0];
        assert!(rule.matches("aw-watcher-window", &event));
    }

    #[test]
    fn test_allow_normal_window() {
        let engine = PrivacyFilterEngine::with_defaults();
        let event = test_event("GitHub - Mozilla Firefox");
        let rule = &engine.rules()[0];
        assert!(!rule.matches("aw-watcher-window", &event));
    }

    #[test]
    fn test_redact_banking() {
        let engine = PrivacyFilterEngine::with_defaults();
        let mut event = test_event("Online Banking - My Account Balance");
        let rule = &engine.rules()[1];
        assert!(rule.matches("aw-watcher-window", &event));
        let result = rule.apply(&mut event);
        assert!(result.is_some());
        assert_eq!(
            result.unwrap().data.get("title").unwrap().as_str().unwrap(),
            "REDACTED"
        );
    }

    #[test]
    fn test_bucket_scoping() {
        let rule = PrivacyFilterRule::new(
            true,
            Some("aw-watcher-window".to_string()),
            Some("title".to_string()),
            r"(?i)(private browsing|incognito)".to_string(),
            PrivacyFilterAction::Drop,
            None,
        );
        let event = test_event("Private Browsing - Mozilla Firefox");
        assert!(rule.matches("aw-watcher-window", &event));
        assert!(!rule.matches("aw-watcher-afk", &event));
    }

    #[test]
    fn test_disabled_rule() {
        let rule = PrivacyFilterRule::new(
            false,
            Some("aw-watcher-window".to_string()),
            Some("title".to_string()),
            ".*".to_string(),
            PrivacyFilterAction::Drop,
            None,
        );
        let event = test_event("Anything at all");
        assert!(!rule.matches("aw-watcher-window", &event));
    }

    #[test]
    fn test_invalid_regex_no_panic() {
        let rule = PrivacyFilterRule::new(
            true,
            Some("aw-watcher-window".to_string()),
            Some("title".to_string()),
            r"[invalid".to_string(),
            PrivacyFilterAction::Drop,
            None,
        );
        let event = test_event("test");
        assert!(!rule.matches("aw-watcher-window", &event));
    }

    #[test]
    fn test_set_field_no_panic_on_non_object_intermediate() {
        let mut data = serde_json::Map::new();
        data.insert(
            "title".to_string(),
            Value::String("flat string".to_string()),
        );
        set_field(
            &mut data,
            "title.nested",
            Value::String("value".to_string()),
        );
        assert_eq!(data.get("title").unwrap().as_str().unwrap(), "flat string");
    }

    #[test]
    fn test_from_json_redact_without_replacement_is_error() {
        let json = r#"[{"enabled":true,"pattern":"(?i)secret","action":"redact","field":"title"}]"#;
        let result = PrivacyFilterEngine::from_json(json);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("replacement"));
    }

    #[test]
    fn test_from_json_redact_with_empty_replacement_is_error() {
        let json = r#"[{"enabled":true,"pattern":"(?i)secret","action":"redact","field":"title","replacement":""}]"#;
        let result = PrivacyFilterEngine::from_json(json);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("replacement"));
    }

    #[test]
    fn test_from_json_redact_without_field_is_error() {
        let json = r#"[{"enabled":true,"pattern":"(?i)secret","action":"redact","replacement":"REDACTED"}]"#;
        let result = PrivacyFilterEngine::from_json(json);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("field"));
    }

    #[test]
    fn test_from_json_invalid_regex_is_error() {
        let json = r#"[{"enabled":true,"pattern":"[unclosed","action":"drop","field":"title"}]"#;
        assert!(PrivacyFilterEngine::from_json(json).is_err());
    }

    #[test]
    fn test_from_json_drop_without_field_is_error() {
        let json = r#"[{"enabled":true,"pattern":"(?i)incognito","action":"drop"}]"#;
        let result = PrivacyFilterEngine::from_json(json);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("field"));
    }

    #[test]
    fn test_drop_action() {
        let rule = PrivacyFilterRule::new(
            true,
            None,
            Some("title".to_string()),
            ".*".to_string(),
            PrivacyFilterAction::Drop,
            None,
        );
        let mut event = test_event("anything");
        assert!(rule.matches("any-bucket", &event));
        assert!(rule.apply(&mut event).is_none());
    }

    #[test]
    fn test_filter_event_drops_and_redacts_in_order() {
        let engine = PrivacyFilterEngine::with_defaults();
        // "banking" + "incognito" — drop rule matches first in rule order? Rules
        // apply in order: rule 0 (incognito) does not match, rule 1 (banking) redacts.
        let e = test_event("My banking session");
        let kept = engine.filter_event("aw-watcher-window_host", e).unwrap();
        assert_eq!(
            kept.data.get("title").unwrap().as_str().unwrap(),
            "REDACTED"
        );
        // incognito drops entirely
        let e2 = test_event("incognito window");
        assert!(engine.filter_event("aw-watcher-window_host", e2).is_none());
    }

    #[test]
    fn test_roundtrip_json() {
        let engine = PrivacyFilterEngine::with_defaults();
        let json = engine.to_json().unwrap();
        let engine2 = PrivacyFilterEngine::from_json(&json).unwrap();
        assert_eq!(engine.rules(), engine2.rules());
    }

    // -- Webui validation parity --

    #[test]
    fn test_validate_empty_input_is_valid_empty_rules() {
        let r = validate_privacy_filters_input("   ");
        assert_eq!(r.rules, Some(vec![]));
        assert!(r.errors.is_empty());
    }

    #[test]
    fn test_validate_invalid_json() {
        let r = validate_privacy_filters_input("[{");
        assert!(r.rules.is_none());
        assert_eq!(r.errors.len(), 1);
        assert!(r.errors[0].starts_with("Invalid JSON: "));
    }

    #[test]
    fn test_validate_top_level_not_array() {
        let r = validate_privacy_filters_input("{}");
        assert!(r.rules.is_none());
        assert_eq!(
            r.errors[0],
            "Top-level value must be a JSON array of privacy filter rules."
        );
    }

    #[test]
    fn test_validate_rule_not_object() {
        let r = validate_privacy_filters_input("[42]");
        assert!(r.rules.is_none());
        assert!(r.errors[0].contains("Rule 1: each rule must be a JSON object."));
    }

    #[test]
    fn test_validate_exact_error_wording() {
        let input = r#"[{"enabled":"yes","pattern":"","field":5,"action":"hide"}]"#;
        let r = validate_privacy_filters_input(input);
        assert!(r.rules.is_none());
        assert!(
            r.errors
                .iter()
                .any(|e| e == "Rule 1: `enabled` must be a boolean.")
        );
        assert!(
            r.errors
                .iter()
                .any(|e| e == "Rule 1: `pattern` cannot be an empty string.")
        );
        assert!(
            r.errors
                .iter()
                .any(|e| e == "Rule 1: `field` must be a string.")
        );
        assert!(
            r.errors
                .iter()
                .any(|e| e == "Rule 1: `action` must be either \"drop\" or \"redact\".")
        );
    }

    #[test]
    fn test_validate_missing_field_error() {
        let input = r#"[{"enabled":true,"pattern":"x","action":"drop"}]"#;
        let r = validate_privacy_filters_input(input);
        assert!(r.rules.is_none());
        assert!(r.errors.iter().any(|e| e
            == "Rule 1: `field` is required so the rule only matches the intended event data."));
    }

    #[test]
    fn test_validate_redact_needs_replacement() {
        let input = r#"[{"enabled":true,"pattern":"x","action":"redact","field":"title"}]"#;
        let r = validate_privacy_filters_input(input);
        assert!(r.rules.is_none());
        assert!(
            r.errors
                .iter()
                .any(|e| e == "Rule 1: redact rules need a non-empty `replacement` string.")
        );
    }

    #[test]
    fn test_validate_valid_rule_passes() {
        let input = r#"[{"enabled":true,"bucket_prefix":"aw-watcher-window","pattern":"(?i)x","action":"drop","field":"title"}]"#;
        let r = validate_privacy_filters_input(input);
        assert!(r.errors.is_empty(), "errors: {:?}", r.errors);
        let rules = r.rules.unwrap();
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].pattern, "(?i)x");
        assert_eq!(rules[0].action, PrivacyFilterAction::Drop);
    }

    #[test]
    fn test_format_privacy_filters_two_space_pretty() {
        let text = format_privacy_filters(&default_privacy_filters());
        assert!(text.contains("\n  {\n"));
        // round-trips through the validator cleanly
        let r = validate_privacy_filters_input(&text);
        assert!(r.errors.is_empty());
    }

    #[test]
    fn test_default_filters_match_upstream_webui() {
        let rules = default_privacy_filters();
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[0].pattern, r"(?i)(private browsing|incognito)");
        assert_eq!(rules[0].action, PrivacyFilterAction::Drop);
        assert_eq!(rules[0].replacement, None);
        assert_eq!(rules[1].pattern, r"(?i).*banking.*");
        assert_eq!(rules[1].action, PrivacyFilterAction::Redact);
        assert_eq!(rules[1].replacement.as_deref(), Some("REDACTED"));
    }

    // -- Watcher-side privacy filter parity --

    #[test]
    fn test_watcher_compile_defaults() {
        let raw = vec![json!({"pattern": "secret"})];
        let (rules, errors) = compile_watcher_privacy_rules(&raw);
        assert!(errors.is_empty());
        assert_eq!(rules[0].field, "title");
        assert_eq!(rules[0].action, PrivacyFilterAction::Redact);
        assert_eq!(rules[0].replacement, "excluded");
    }

    #[test]
    fn test_watcher_compile_skips_invalid_regex() {
        let raw = vec![
            json!({"pattern": "[unclosed", "action": "drop"}),
            json!({"pattern": "ok", "action": "drop"}),
        ];
        let (rules, errors) = compile_watcher_privacy_rules(&raw);
        assert_eq!(rules.len(), 1);
        assert_eq!(errors.len(), 1);
        assert!(matches!(
            errors[0].reason,
            WatcherRuleErrorKind::InvalidRegex(_)
        ));
        assert_eq!(errors[0].index, 0);
    }

    #[test]
    fn test_watcher_compile_skips_non_object_and_bad_action() {
        let raw = vec![
            json!("not-a-table"),
            json!({"pattern": "x", "action": "hide"}),
            json!({"pattern": ""}),
        ];
        let (rules, errors) = compile_watcher_privacy_rules(&raw);
        assert!(rules.is_empty());
        assert_eq!(errors.len(), 3);
        assert_eq!(errors[0].reason, WatcherRuleErrorKind::NotAnObject);
        assert_eq!(
            errors[1].reason,
            WatcherRuleErrorKind::UnknownAction("hide".to_string())
        );
        assert_eq!(errors[2].reason, WatcherRuleErrorKind::MissingPattern);
    }

    #[test]
    fn test_watcher_apply_drop() {
        let raw = vec![json!({"pattern": "(?i)incognito", "action": "drop"})];
        let (rules, _) = compile_watcher_privacy_rules(&raw);
        let w = window("Firefox", "incognito mode");
        assert!(apply_watcher_privacy_filters(&w, &rules).is_none());
        let w2 = window("Firefox", "normal");
        assert!(apply_watcher_privacy_filters(&w2, &rules).is_some());
    }

    #[test]
    fn test_watcher_apply_redact_does_not_mutate_input() {
        let raw = vec![json!({"pattern": "bank", "action": "redact", "replacement": "X"})];
        let (rules, _) = compile_watcher_privacy_rules(&raw);
        let w = window("Firefox", "my bank login");
        let out = apply_watcher_privacy_filters(&w, &rules).unwrap();
        assert_eq!(out.get("title").unwrap().as_str().unwrap(), "X");
        // input untouched
        assert_eq!(w.get("title").unwrap().as_str().unwrap(), "my bank login");
    }

    // -- Exclusion / transform_window parity --

    #[test]
    fn test_exclude_title_sets_excluded() {
        let ex = WindowExclusions {
            exclude_title: true,
            ..Default::default()
        }
        .compile()
        .unwrap();
        let w = window("Firefox", "secret title");
        let out = transform_window(&w, &ex, &[]).unwrap();
        assert_eq!(out.get("title").unwrap().as_str().unwrap(), "excluded");
    }

    #[test]
    fn test_exclude_titles_case_insensitive() {
        // upstream compiles with re.IGNORECASE
        let ex = WindowExclusions {
            exclude_titles: vec!["bank".to_string()],
            ..Default::default()
        }
        .compile()
        .unwrap();
        let w = window("Firefox", "My BANK Account");
        let out = transform_window(&w, &ex, &[]).unwrap();
        assert_eq!(out.get("title").unwrap().as_str().unwrap(), "excluded");
    }

    #[test]
    fn test_exclude_apps_drops_event() {
        let ex = WindowExclusions {
            exclude_apps: vec!["1password".to_string()],
            ..Default::default()
        }
        .compile()
        .unwrap();
        let w = window("1Password", "vault");
        assert!(transform_window(&w, &ex, &[]).is_none());
        let w2 = window("Firefox", "page");
        assert!(transform_window(&w2, &ex, &[]).is_some());
    }

    #[test]
    fn test_transform_order_privacy_first() {
        // Privacy drop wins even when nothing else matches.
        let raw = vec![json!({"pattern": "secret", "action": "drop"})];
        let (rules, _) = compile_watcher_privacy_rules(&raw);
        let ex = WindowExclusions::default().compile().unwrap();
        let w = window("Firefox", "secret stuff");
        assert!(transform_window(&w, &ex, &rules).is_none());
    }

    #[test]
    fn test_compile_invalid_exclusion_regex_is_error_not_exit() {
        let ex = WindowExclusions {
            exclude_titles: vec!["[bad".to_string()],
            ..Default::default()
        };
        let err = ex.compile().unwrap_err();
        assert!(err.contains("Invalid regex pattern"));
    }

    // -- Platform model --

    #[test]
    fn test_accessibility_guidance_verbatim_upstream() {
        let g = platform::accessibility_guidance();
        assert_eq!(g.title, "Missing accessibility permissions");
        assert!(g.body.contains("grant it accessibility permissions"));
        assert!(g.body.contains("removing and re-adding"));
        assert_eq!(g.open_button, "Open accessibility settings");
        assert_eq!(
            g.settings_url,
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
        );
    }

    #[test]
    fn test_screen_recording_guidance_url() {
        let g = platform::screen_recording_guidance();
        assert!(g.settings_url.ends_with("Privacy_ScreenCapture"));
    }

    #[test]
    fn test_detect_linux_session() {
        use platform::{LinuxSession, detect_linux_session};
        assert_eq!(
            detect_linux_session(Some("wayland"), None),
            LinuxSession::Wayland
        );
        assert_eq!(
            detect_linux_session(None, Some("wayland-0")),
            LinuxSession::Wayland
        );
        assert_eq!(detect_linux_session(Some("x11"), None), LinuxSession::X11);
        assert_eq!(detect_linux_session(None, None), LinuxSession::Unknown);
    }

    #[test]
    fn test_wayland_capability_carries_upstream_warning() {
        let note = platform::linux_capability(platform::LinuxSession::Wayland);
        assert!(!note.titles_without_permission);
        assert_eq!(note.note, platform::WAYLAND_WARNING);
        assert!(note.note.contains("XWayland"));
    }

    #[test]
    fn test_windows_and_macos_capability_notes() {
        assert!(platform::windows_capability().titles_without_permission);
        assert!(!platform::macos_capability().titles_without_permission);
    }
}
