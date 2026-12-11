//! Rust port of upstream `aw-server/aw-webui/src/queries.ts`.
//!
//! This module intentionally generates the same query-language text as the
//! upstream web UI. The query language, not local re-aggregation, is the
//! compatibility seam for ActivityWatch analytics.

pub const DEFAULT_LIMIT: usize = 100;

pub type Category = (Vec<String>, serde_json::Value);
pub type Categories = Vec<Category>;

#[derive(Clone, Debug, Default)]
pub struct BaseQueryParams {
    pub include_audible: bool,
    pub categories: Option<Categories>,
    pub filter_categories: Vec<Vec<String>>,
    pub bid_browsers: Vec<String>,
    /// Representation detail for upstream's optional `bid_browsers` property.
    /// JavaScript distinguishes an absent property (no browser-events step)
    /// from an empty array (which is truthy and emits `browser_events = []`).
    /// Rust slices cannot make that distinction, so set this flag when porting
    /// a caller that omits the property. The default preserves the behavior of
    /// the full desktop/activity helpers, which always materialize an array.
    pub bid_browsers_omitted: bool,
    pub bid_stopwatch: Option<String>,
    pub return_variable_suffix: Option<String>,
}

#[derive(Clone, Debug)]
pub struct DesktopQueryParams {
    pub bid_window: String,
    pub bid_afk: String,
    pub filter_afk: bool,
    pub always_active_pattern: Option<String>,
    pub base: BaseQueryParams,
}

#[derive(Clone, Debug)]
pub struct AndroidQueryParams {
    pub bid_android: String,
    pub is_ios: bool,
    pub keep_event_timestamps: bool,
    pub base: BaseQueryParams,
}

#[derive(Clone, Debug)]
pub struct HostParamsOverride {
    pub desktop: Option<DesktopOverride>,
    pub android: Option<AndroidOverride>,
}

#[derive(Clone, Debug, Default)]
pub struct DesktopOverride {
    pub bid_window: Option<String>,
    pub bid_afk: Option<String>,
    pub bid_browsers: Option<Vec<String>>,
    pub always_active_pattern: Option<String>,
    pub categories: Option<Categories>,
    pub filter_categories: Option<Vec<Vec<String>>>,
    pub bid_stopwatch: Option<String>,
    pub return_variable_suffix: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct AndroidOverride {
    pub bid_android: Option<String>,
    pub is_ios: Option<bool>,
}

#[derive(Clone, Debug)]
pub struct MultiQueryParams {
    pub hosts: Vec<String>,
    pub filter_afk: bool,
    pub always_active_pattern: String,
    pub host_params: std::collections::HashMap<String, HostParamsOverride>,
    pub base: BaseQueryParams,
}

#[derive(Clone, Debug)]
pub enum CanonicalQueryParams<'a> {
    Desktop(&'a DesktopQueryParams),
    Android(&'a AndroidQueryParams),
}

#[derive(Clone, Debug, Default)]
pub struct ActivityQuerySource {
    pub bid_afk: Option<String>,
    pub bid_android: Option<String>,
    pub bid_window: Option<String>,
    pub bid_browsers: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct ActivityQueryOptions {
    pub filter_afk: Option<bool>,
    pub include_audible: bool,
    pub always_active_pattern: Option<String>,
}

/// Split on semicolons only outside double-quoted strings, preserving the
/// upstream behavior that regexes may contain semicolons.
pub fn querystr_to_array(querystr: &str) -> Vec<String> {
    let mut statements = Vec::new();
    let mut current = String::new();
    let mut in_string = false;
    let mut in_escape = false;

    for ch in querystr.chars() {
        if in_escape {
            current.push(ch);
            in_escape = false;
        } else if ch == '\\' && in_string {
            current.push(ch);
            in_escape = true;
        } else if ch == '"' {
            in_string = !in_string;
            current.push(ch);
        } else if ch == ';' && !in_string {
            let trimmed = current.trim();
            if !trimmed.is_empty() {
                statements.push(format!("{trimmed};"));
            }
            current.clear();
        } else {
            current.push(ch);
        }
    }

    let trimmed = current.trim();
    if !trimmed.is_empty() {
        statements.push(format!("{trimmed};"));
    }
    statements
}

pub fn escape_doublequote(s: &str) -> String {
    s.replace('"', "\\\"")
}

pub fn safe_hostname(hostname: &str) -> String {
    hostname
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect()
}

fn json_string<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_string(value).expect("query JSON serialization")
}

/// Undo JSON's extra escaping of backslashes in the same way upstream does
/// before embedding regex/category JSON into query source.
///
/// Note: `serde_json::Value` uses lexicographic object-key ordering while
/// JavaScript preserves insertion order in `JSON.stringify`. The AQL parser
/// consumes these rule objects as data, so object-key order is not semantic;
/// the oracle comparison intentionally normalizes that difference rather than
/// churning the representation.
fn query_json_string<T: serde::Serialize>(value: &T) -> String {
    json_string(value).replace("\\\\", "\\")
}

fn query_bucket(bid: &str) -> String {
    if bid.ends_with('_') {
        format!("query_bucket(find_bucket(\"{bid}\"))")
    } else {
        format!("query_bucket(\"{bid}\")")
    }
}

fn host_variable_suffix(params: &MultiQueryParams, i: usize) -> String {
    format!("{}_{}", safe_hostname(&params.hosts[i]), i)
}

fn get_desktop_params(params: &MultiQueryParams, i: usize) -> DesktopQueryParams {
    let host = &params.hosts[i];
    let mut desktop = DesktopQueryParams {
        bid_window: format!("aw-watcher-window_{host}"),
        bid_afk: format!("aw-watcher-afk_{host}"),
        filter_afk: params.filter_afk,
        always_active_pattern: Some(params.always_active_pattern.clone()),
        base: BaseQueryParams {
            include_audible: params.base.include_audible,
            categories: params.base.categories.clone(),
            filter_categories: params.base.filter_categories.clone(),
            bid_browsers: Vec::new(),
            bid_browsers_omitted: false,
            bid_stopwatch: params.base.bid_stopwatch.clone(),
            return_variable_suffix: Some(host_variable_suffix(params, i)),
        },
    };
    if let Some(host_params) = params.host_params.get(host) {
        if let Some(overrides) = &host_params.desktop {
            if let Some(value) = &overrides.bid_window {
                if !value.is_empty() {
                    desktop.bid_window = value.clone();
                }
            }
            if let Some(value) = &overrides.bid_afk {
                if !value.is_empty() {
                    desktop.bid_afk = value.clone();
                }
            }
            if let Some(value) = &overrides.bid_browsers {
                if !value.is_empty() {
                    desktop.base.bid_browsers = value.clone();
                }
            }
            // upstream applies every present string/array-valued desktop override
            // whose length is non-zero, not just the bucket IDs.
            if let Some(value) = &overrides.always_active_pattern {
                if !value.is_empty() {
                    desktop.always_active_pattern = Some(value.clone());
                }
            }
            if let Some(value) = &overrides.categories {
                if !value.is_empty() {
                    desktop.base.categories = Some(value.clone());
                }
            }
            if let Some(value) = &overrides.filter_categories {
                if !value.is_empty() {
                    desktop.base.filter_categories = value.clone();
                }
            }
            if let Some(value) = &overrides.bid_stopwatch {
                if !value.is_empty() {
                    desktop.base.bid_stopwatch = Some(value.clone());
                }
            }
            if let Some(value) = &overrides.return_variable_suffix {
                if !value.is_empty() {
                    desktop.base.return_variable_suffix = Some(value.clone());
                }
            }
        }
    }
    desktop
}

fn get_android_params(
    params: &MultiQueryParams,
    i: usize,
    overrides: &AndroidOverride,
) -> AndroidQueryParams {
    AndroidQueryParams {
        bid_android: overrides.bid_android.clone().unwrap_or_default(),
        is_ios: overrides.is_ios.unwrap_or(false),
        keep_event_timestamps: true,
        base: BaseQueryParams {
            include_audible: params.base.include_audible,
            categories: params.base.categories.clone(),
            filter_categories: params.base.filter_categories.clone(),
            bid_browsers: params.base.bid_browsers.clone(),
            bid_browsers_omitted: params.base.bid_browsers_omitted,
            bid_stopwatch: params.base.bid_stopwatch.clone(),
            return_variable_suffix: Some(host_variable_suffix(params, i)),
        },
    }
}

/// Browser application IDs, preserving upstream insertion order.
pub fn browser_appnames() -> Vec<(&'static str, Vec<&'static str>)> {
    vec![
        (
            "chrome",
            vec![
                "com.google.Chrome",
                "com.google.ChromeDev",
                "org.chromium.Chromium",
                "company.thebrowser.dia",
                "com.android.chrome",
                "com.chrome.beta",
                "com.chrome.dev",
                "com.chrome.canary",
                "org.bromite.cromite",
            ],
        ),
        (
            "firefox",
            vec![
                "org.mozilla.firefox",
                "io.gitlab.librewolf-community",
                "net.waterfox.waterfox",
                "org.mozilla.fenix",
                "org.mozilla.firefox_beta",
                "org.mozilla.focus",
            ],
        ),
        (
            "opera",
            vec![
                "com.opera.Opera",
                "com.opera.browser",
                "com.opera.browser.beta",
            ],
        ),
        (
            "brave",
            vec![
                "com.brave.Browser",
                "com.brave.browser",
                "com.brave.browser_beta",
                "com.brave.browser_nightly",
            ],
        ),
        (
            "edge",
            vec![
                "com.microsoft.Edge",
                "com.microsoft.EdgeDev",
                "com.microsoft.emmx",
                "com.microsoft.emmx.beta",
                "com.microsoft.emmx.dev",
            ],
        ),
        ("arc", vec![]),
        (
            "vivaldi",
            vec!["com.vivaldi.Vivaldi", "com.vivaldi.browser"],
        ),
        ("orion", vec!["Orion"]),
        ("yandex", vec!["ru.yandex.Browser", "ru.yandex.browser"]),
        ("zen", vec!["app.zen_browser.zen"]),
        ("floorp", vec!["one.ablaze.floorp"]),
        ("helium", vec!["net.imput.helium"]),
    ]
}

const CHROME_BASE_ALTS: [&str; 4] = [
    "google[-_ ]?chrome",
    "chrome",
    "chromium",
    "ungoogled[-_ ]?chromium",
];

fn chrome_fork_alt(name: &str) -> Option<&'static str> {
    match name {
        "arc" => Some("arc(\\.exe)?$"),
        "dia" => Some("dia(\\.exe)?$"),
        "helium" => Some("helium(\\.exe)?$"),
        _ => None,
    }
}

pub fn chrome_appname_regex(exclude_forks: &[&str]) -> String {
    let mut alts: Vec<String> = CHROME_BASE_ALTS.iter().map(|s| s.to_string()).collect();
    for fork in ["arc", "dia", "helium"] {
        if !exclude_forks.contains(&fork) {
            if let Some(alt) = chrome_fork_alt(fork) {
                alts.push(alt.to_string());
            }
        }
    }
    format!("(?i)^({})", alts.join("|"))
}

pub fn browser_appname_regex(name: &str) -> Option<String> {
    match name {
        "chrome" => Some(chrome_appname_regex(&[])),
        "firefox" => Some("(?i)(firefox|librewolf|waterfox|nightly)".into()),
        "opera" => Some("(?i)(opera)".into()),
        "brave" => Some("(?i)(brave)".into()),
        "edge" => Some("(?i)^(microsoft[-_ ]?edge|msedge)".into()),
        "arc" => Some("(?i)^arc(\\.exe)?$".into()),
        "vivaldi" => Some("(?i)(vivaldi)".into()),
        "orion" => Some("(?i)(orion)".into()),
        "yandex" => Some("(?i)(yandex)".into()),
        "zen" => Some("(?i)(zen)".into()),
        "floorp" => Some("(?i)(floorp)".into()),
        "helium" => Some("(?i)(helium)".into()),
        _ => None,
    }
}

fn browsers_with_buckets(browser_buckets: &[String]) -> Vec<(String, String)> {
    browser_appnames()
        .into_iter()
        .filter_map(|(name, _)| {
            browser_buckets
                .iter()
                .find(|bucket_id| bucket_id.contains(name))
                .map(|bucket_id| (name.to_string(), bucket_id.clone()))
        })
        .collect()
}

fn browser_events_query(params: &DesktopQueryParams) -> String {
    let browsers = browsers_with_buckets(&params.base.bid_browsers);
    let dedicated_chrome_forks: Vec<String> = browsers
        .iter()
        .filter_map(|(name, _)| chrome_fork_alt(name).map(|_| name.clone()))
        .collect();

    let mut code = "\n    browser_events = [];\n  ".to_string();
    for (browser_name, bucket_id) in browsers {
        let appnames = browser_appnames()
            .into_iter()
            .find(|(name, _)| *name == browser_name)
            .map(|(_, names)| names)
            .unwrap_or_default();
        let appnames_str = json_string(&appnames);
        code.push_str(&format!(
            "events_{browser_name} = flood(query_bucket(\"{bucket_id}\"));\n       window_{browser_name} = filter_keyvals(events, \"app\", {appnames_str});"
        ));

        let mut pattern = browser_appname_regex(&browser_name);
        if browser_name == "chrome" && !dedicated_chrome_forks.is_empty() {
            pattern = Some(chrome_appname_regex(
                &dedicated_chrome_forks
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>(),
            ));
        }
        if let Some(pattern) = pattern {
            let pattern_str = query_json_string(&pattern);
            code.push_str(&format!(
                "\n       window_{browser_name}_re = filter_keyvals_regex(events, \"app\", {pattern_str});\n       window_{browser_name} = sort_by_timestamp(concat(window_{browser_name}, window_{browser_name}_re));"
            ));
        }

        code.push_str(&format!(
            "\n       events_{browser_name} = filter_period_intersect(events_{browser_name}, window_{browser_name});\n       events_{browser_name} = split_url_events(events_{browser_name});\n       browser_events = concat(browser_events, events_{browser_name});\n       browser_events = sort_by_timestamp(browser_events);"
        ));
    }
    code
}

/// Port of upstream `canonicalEvents`.
pub fn canonical_events(params: CanonicalQueryParams<'_>) -> String {
    let (bid_window, is_android, keep_event_timestamps, is_ios, base) = match params {
        CanonicalQueryParams::Desktop(p) => (p.bid_window.as_str(), false, false, false, &p.base),
        CanonicalQueryParams::Android(p) => (
            p.bid_android.as_str(),
            true,
            p.keep_event_timestamps,
            p.is_ios,
            &p.base,
        ),
    };
    let categories_str = base
        .categories
        .as_ref()
        .map(query_json_string)
        .unwrap_or_default();
    let cat_filter_str = json_string(&base.filter_categories);

    let events_line = format!("events = flood({});", query_bucket(bid_window));
    let merge_line = if is_android && !keep_event_timestamps {
        if is_ios {
            "events = merge_events_by_keys(events, [\"app\", \"title\"]);".to_string()
        } else {
            "events = merge_events_by_keys(events, [\"app\"]);".to_string()
        }
    } else {
        String::new()
    };

    let afk_line = match params {
        CanonicalQueryParams::Desktop(p) => {
            if !p.bid_afk.is_empty() {
                let mut afk = format!(
                    "not_afk = flood({});\n           not_afk = filter_keyvals(not_afk, \"status\", [\"not-afk\"]);",
                    query_bucket(&p.bid_afk)
                );
                // upstream tests JavaScript truthiness: an empty pattern is absent,
                // not a regex that matches every app and title.
                if let Some(pattern) = p.always_active_pattern.as_deref().filter(|s| !s.is_empty())
                {
                    afk.push_str(&format!(
                        "not_treat_as_afk = filter_keyvals_regex(events, \"app\", \"{pattern}\");\n               not_afk = period_union(not_afk, not_treat_as_afk);\n               not_treat_as_afk = filter_keyvals_regex(events, \"title\", \"{pattern}\");\n               not_afk = period_union(not_afk, not_treat_as_afk);"
                    ));
                }
                afk
            } else {
                "not_afk = [];".to_string()
            }
        }
        CanonicalQueryParams::Android(_) => "not_afk = events;".to_string(),
    };

    let browser_line = if let CanonicalQueryParams::Desktop(p) = params {
        if p.base.bid_browsers_omitted {
            String::new()
        } else {
            // JavaScript arrays are truthy even when empty. The desktop helpers
            // materialize bid_browsers as an array, so browserEvents() still
            // runs and initializes browser_events = [] for later aggregation.
            let mut browser = browser_events_query(p);
            if p.base.include_audible {
                browser.push_str("audible_events = filter_keyvals(browser_events, \"audible\", [true]);\n             not_afk = period_union(not_afk, audible_events);");
            }
            browser
        }
    } else {
        String::new()
    };
    let filter_line = if matches!(params, CanonicalQueryParams::Desktop(p) if p.filter_afk) {
        "events = filter_period_intersect(events, not_afk);".to_string()
    } else {
        String::new()
    };

    // upstream tests JavaScript truthiness: an empty stopwatch bucket ID is
    // absent, not a bucket named "".
    let stopwatch_line = if let Some(stopwatch) =
        base.bid_stopwatch.as_deref().filter(|s| !s.is_empty())
    {
        format!(
            "stopwatch_events = query_bucket(\"{stopwatch}\");\n         events = union_no_overlap(stopwatch_events, events);"
        )
    } else {
        "stopwatch_events = [];".to_string()
    };
    let categorize_line = if base.categories.is_some() {
        format!("events = categorize(events, {categories_str});")
    } else {
        String::new()
    };
    let category_filter_line = if !base.filter_categories.is_empty() {
        format!("events = filter_keyvals(events, \"$category\", {cat_filter_str});")
    } else {
        String::new()
    };
    // upstream tests JavaScript truthiness here as well.
    let return_line = if let Some(suffix) = base
        .return_variable_suffix
        .as_deref()
        .filter(|s| !s.is_empty())
    {
        format!("events_{suffix} = events;\n         not_afk_{suffix} = not_afk;")
    } else {
        String::new()
    };

    // Keep the same ten array slots as upstream canonicalEvents, including
    // empty slots. The blank lines are usually trimmed by querystr_to_array,
    // but canonicalEvents is itself a public upstream seam.
    [
        events_line,
        merge_line,
        "raw_window_events = events;".to_string(),
        afk_line,
        browser_line,
        filter_line,
        stopwatch_line,
        categorize_line,
        category_filter_line,
        return_line,
    ]
    .join("\n")
}

pub fn canonical_multidevice_events(
    params: &MultiQueryParams,
    track_host_durations: bool,
) -> String {
    let mut queries = Vec::new();
    for (i, host) in params.hosts.iter().enumerate() {
        let android_override = params
            .host_params
            .get(host)
            .and_then(|hp| hp.android.as_ref());
        let query = if let Some(android) =
            android_override.filter(|a| a.bid_android.as_deref().is_some_and(|bid| !bid.is_empty()))
        {
            // Upstream selects the Android path whenever the bid_android key is
            // present and truthy, even if desktop-looking keys are also present.
            canonical_events(CanonicalQueryParams::Android(&get_android_params(
                params, i, android,
            )))
        } else {
            canonical_events(CanonicalQueryParams::Desktop(&get_desktop_params(
                params, i,
            )))
        };
        queries.push(query);
    }

    let mut query = queries.join("\n");
    query.push_str("events = [];");
    query.push_str("not_afk = [];");
    for i in 0..queries.len() {
        query.push_str(&format!(
            "\n    events = union_no_overlap(events, events_{});\n    not_afk = union_no_overlap(not_afk, not_afk_{});\n    ",
            host_variable_suffix(params, i),
            host_variable_suffix(params, i)
        ));
        if track_host_durations {
            query.push_str(&format!(
                "\n    host_cumulative_{i} = sum_durations(events);\n    host_raw_{i} = sum_durations(events_{});\n    ",
                host_variable_suffix(params, i)
            ));
        }
    }
    query
}

pub fn full_desktop_query(params: &DesktopQueryParams) -> Vec<String> {
    let mut escaped = params.clone();
    escaped.bid_window = escape_doublequote(&params.bid_window);
    escaped.bid_afk = escape_doublequote(&params.bid_afk);
    escaped.base.bid_browsers = params
        .base
        .bid_browsers
        .iter()
        .map(|b| escape_doublequote(b))
        .collect();
    // upstream _.map(undefined, ...) still produces an empty array here.
    escaped.base.bid_browsers_omitted = false;
    let canonical = canonical_events(CanonicalQueryParams::Desktop(&escaped));
    let code = format!(
        "\n    {canonical}\n    title_events = sort_by_duration(merge_events_by_keys(events, [\"app\", \"title\"]));\n    app_events   = sort_by_duration(merge_events_by_keys(title_events, [\"app\"]));\n    cat_events   = sort_by_duration(merge_events_by_keys(events, [\"$category\"]));\n    app_cat_events = sort_by_duration(merge_events_by_keys(events, [\"app\", \"$category\"]));\n\n    app_events  = limit_events(app_events, {DEFAULT_LIMIT});\n    title_events  = limit_events(title_events, {DEFAULT_LIMIT});\n    duration = sum_durations(events);\n    raw_window_duration = sum_durations(raw_window_events);\n    \n    browser_events = split_url_events(browser_events);\n    browser_urls = merge_events_by_keys(browser_events, [\"url\"]);\n    browser_urls = sort_by_duration(browser_urls);\n    browser_urls = limit_events(browser_urls, {DEFAULT_LIMIT});\n    browser_domains = merge_events_by_keys(browser_events, [\"$domain\"]);\n    browser_domains = sort_by_duration(browser_domains);\n    browser_domains = limit_events(browser_domains, {DEFAULT_LIMIT});\n    browser_titles = merge_events_by_keys(browser_events, [\"title\"]);\n    browser_titles = sort_by_duration(browser_titles);\n    browser_titles = limit_events(browser_titles, {DEFAULT_LIMIT});\n    browser_duration = sum_durations(browser_events);\n    stopwatch_events = merge_events_by_keys(stopwatch_events, [\"label\"]);\n    stopwatch_events = sort_by_duration(stopwatch_events);\n    stopwatch_events = limit_events(stopwatch_events, {DEFAULT_LIMIT});\n\n    RETURN = {{\n        \"window\": {{\n            \"app_events\": app_events,\n            \"app_cat_events\": app_cat_events,\n            \"title_events\": title_events,\n            \"cat_events\": cat_events,\n            \"active_events\": not_afk,\n            \"duration\": duration,\n            \"raw_duration\": raw_window_duration\n        }},\n        \"browser\": {{\n            \"domains\": browser_domains,\n            \"urls\": browser_urls,\n            \"titles\": browser_titles,\n            \"duration\": browser_duration\n        }},\n        \"stopwatch\": {{\n            \"stopwatch_events\": stopwatch_events\n        }}\n    }};"
    );
    querystr_to_array(&code)
}

pub fn multidevice_query(params: &MultiQueryParams) -> Vec<String> {
    let host_cumulative = (0..params.hosts.len())
        .map(|i| format!("host_cumulative_{i}"))
        .collect::<Vec<_>>()
        .join(", ");
    let host_raw = (0..params.hosts.len())
        .map(|i| format!("host_raw_{i}"))
        .collect::<Vec<_>>()
        .join(", ");
    let canonical = canonical_multidevice_events(params, true);
    let code = format!(
        "\n    {canonical}\n    title_events = sort_by_duration(merge_events_by_keys(events, [\"app\", \"title\"]));\n    app_events   = sort_by_duration(merge_events_by_keys(events, [\"app\"]));\n    cat_events   = sort_by_duration(merge_events_by_keys(events, [\"$category\"]));\n    app_cat_events = sort_by_duration(merge_events_by_keys(events, [\"app\", \"$category\"]));\n\n    app_events  = limit_events(app_events, {DEFAULT_LIMIT});\n    title_events  = limit_events(title_events, {DEFAULT_LIMIT});\n    duration = sum_durations(events);\n\n    RETURN = {{\n        \"window\": {{\n            \"app_events\": app_events,\n            \"app_cat_events\": app_cat_events,\n            \"title_events\": title_events,\n            \"cat_events\": cat_events,\n            \"active_events\": not_afk,\n            \"duration\": duration,\n            \"host_cumulative_durations\": [{host_cumulative}],\n            \"host_raw_durations\": [{host_raw}]\n        }}\n    }};"
    );
    querystr_to_array(&code)
}

/// Port of upstream `appQuery` for Android watcher and iOS ScreenTime buckets.
pub fn app_query(
    appbucket: &str,
    categories: Categories,
    filter_categories: Vec<Vec<String>>,
    is_ios: bool,
    limit: usize,
) -> Vec<String> {
    let appbucket = escape_doublequote(appbucket);
    let params = AndroidQueryParams {
        bid_android: appbucket,
        is_ios,
        keep_event_timestamps: false,
        base: BaseQueryParams {
            categories: Some(categories),
            filter_categories,
            ..Default::default()
        },
    };
    let canonical = canonical_events(CanonicalQueryParams::Android(&params));
    let title_merge_keys = if is_ios {
        "[\"app\", \"title\"]"
    } else {
        "[\"app\", \"classname\"]"
    };
    let code = format!(
        "\n    {canonical}\n\n    title_events = sort_by_duration(merge_events_by_keys(events, {title_merge_keys}));\n    app_events   = sort_by_duration(merge_events_by_keys(title_events, [\"app\"]));\n    cat_events   = sort_by_duration(merge_events_by_keys(events, [\"$category\"]));\n    app_cat_events = sort_by_duration(merge_events_by_keys(events, [\"app\", \"$category\"]));\n\n    events = sort_by_timestamp(events);\n    app_events  = limit_events(app_events, {limit});\n    title_events  = limit_events(title_events, {limit});\n    duration = sum_durations(events);\n    RETURN  = {{\"app_events\": app_events, \"app_cat_events\": app_cat_events, \"title_events\": title_events, \"cat_events\": cat_events, \"duration\": duration, \"active_events\": app_events}};\n  "
    );
    querystr_to_array(&code)
}

pub fn screentime_names_query(bucket_ids: &[String]) -> Vec<String> {
    let mut q = vec!["events = [];".to_string()];
    for bid in bucket_ids {
        q.push(format!(
            "events = concat(events, query_bucket(\"{}\"));",
            escape_doublequote(bid)
        ));
    }
    q.push("RETURN = merge_events_by_keys(events, [\"app\", \"title\"]);".to_string());
    q
}

pub fn editor_activity_query(editor_buckets: &[String], limit: usize) -> Vec<String> {
    let mut q = vec!["events = [];".to_string()];
    for bucket in editor_buckets {
        q.push(format!(
            "events = concat(events, flood(query_bucket(\"{}\")));",
            escape_doublequote(bucket)
        ));
    }
    q.extend([
        "files = sort_by_duration(merge_events_by_keys(events, [\"file\", \"language\"]));".to_string(),
        format!("files = limit_events(files, {limit});"),
        "languages = sort_by_duration(merge_events_by_keys(events, [\"language\"]));".to_string(),
        format!("languages = limit_events(languages, {limit});"),
        "projects = sort_by_duration(merge_events_by_keys(events, [\"project\"]));".to_string(),
        format!("projects = limit_events(projects, {limit});"),
        "duration = sum_durations(events);".to_string(),
        "RETURN = {\"files\": files, \"languages\": languages, \"projects\": projects, \"duration\": duration};".to_string(),
    ]);
    q
}

pub fn activity_query(afk_buckets: &[String]) -> Vec<String> {
    let mut q = vec!["not_afk = [];".to_string()];
    for bucket in afk_buckets {
        let bucket = escape_doublequote(bucket);
        q.extend([
            format!("not_afk_curr = query_bucket(\"{bucket}\");"),
            "not_afk_curr = filter_keyvals(not_afk_curr, \"status\", [\"not-afk\"]);".to_string(),
            "not_afk = union_no_overlap(not_afk, not_afk_curr);".to_string(),
        ]);
    }
    q.push("not_afk = merge_events_by_keys(not_afk, [\"status\"]);".to_string());
    q.push("RETURN = not_afk;".to_string());
    q
}

/// Upstream Timeline `_queryAfkFilteredEvents`: canonical desktop events with
/// AFK filtering and `always_active_pattern`, followed by `RETURN = events`.
/// Upstream passes an empty categories array, which is truthy in JavaScript and
/// therefore still emits the categorize step.
pub fn timeline_afk_filter_query(
    bid_window: &str,
    bid_afk: &str,
    always_active_pattern: Option<String>,
) -> Vec<String> {
    let params = DesktopQueryParams {
        bid_window: bid_window.to_string(),
        bid_afk: bid_afk.to_string(),
        filter_afk: true,
        always_active_pattern,
        base: BaseQueryParams {
            categories: Some(Vec::new()),
            bid_browsers_omitted: true,
            ..Default::default()
        },
    };
    querystr_to_array(&format!(
        "{}
RETURN = events;",
        canonical_events(CanonicalQueryParams::Desktop(&params))
    ))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimelineQueryBucket {
    pub id: String,
    pub bucket_type: String,
    pub hostname: String,
}

impl TimelineQueryBucket {
    pub fn new(
        id: impl Into<String>,
        bucket_type: impl Into<String>,
        hostname: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            bucket_type: bucket_type.into(),
            hostname: hostname.into(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct CategoryTimelineParams {
    pub categories: Option<Categories>,
    pub filter_categories: Vec<Vec<String>>,
    pub always_active_pattern: Option<String>,
}

/// Upstream `categoryTimelineQuery`: run Activity's canonical source query for
/// each visible window/ScreenTime source, union them with earlier sources
/// winning overlaps, and only then filter selected categories. Filtering after
/// overlap resolution is load-bearing: hiding a category must not expose a
/// lower-priority device underneath it.
pub fn category_timeline_query(
    visible: &[TimelineQueryBucket],
    all: &[TimelineQueryBucket],
    params: &CategoryTimelineParams,
) -> Option<Vec<String>> {
    let sources = visible
        .iter()
        .filter(|bucket| {
            bucket.bucket_type == "currentwindow"
                || (bucket.bucket_type == "app" && bucket.id.starts_with("aw-import-screentime"))
        })
        .collect::<Vec<_>>();
    if sources.is_empty() {
        return None;
    }
    let mut queries = Vec::new();
    for (index, bucket) in sources.iter().enumerate() {
        let base = BaseQueryParams {
            categories: params.categories.clone(),
            filter_categories: Vec::new(),
            bid_browsers_omitted: true,
            return_variable_suffix: Some(format!("timeline_{index}")),
            ..Default::default()
        };
        if bucket.id.starts_with("aw-watcher-android")
            || bucket.id.starts_with("aw-import-screentime")
        {
            let android = AndroidQueryParams {
                bid_android: bucket.id.clone(),
                is_ios: bucket.id.starts_with("aw-import-screentime"),
                keep_event_timestamps: true,
                base,
            };
            queries.push(canonical_events(CanonicalQueryParams::Android(&android)));
        } else {
            let afk = all.iter().find(|candidate| {
                candidate.bucket_type == "afkstatus" && candidate.hostname == bucket.hostname
            });
            let desktop = DesktopQueryParams {
                bid_window: bucket.id.clone(),
                bid_afk: afk.map(|bucket| bucket.id.clone()).unwrap_or_default(),
                filter_afk: afk.is_some(),
                always_active_pattern: params.always_active_pattern.clone(),
                base,
            };
            queries.push(canonical_events(CanonicalQueryParams::Desktop(&desktop)));
        }
    }
    queries.push("events = [];".to_string());
    for index in 0..sources.len() {
        queries.push(format!(
            "events = union_no_overlap(events, events_timeline_{index});"
        ));
    }
    if !params.filter_categories.is_empty() {
        let mut selected = params.filter_categories.clone();
        if let Some(categories) = &params.categories {
            for (name, _) in categories {
                let matches_parent = params
                    .filter_categories
                    .iter()
                    .any(|parent| name.len() >= parent.len() && name[..parent.len()] == parent[..]);
                if matches_parent && !selected.contains(name) {
                    selected.push(name.clone());
                }
            }
        }
        queries.push(format!(
            "events = filter_keyvals(events, \"$category\", {});",
            query_json_string(&selected)
        ));
    }
    queries.push("RETURN = sort_by_timestamp(events);".to_string());
    Some(querystr_to_array(&queries.join("\n")))
}

pub fn active_duration_query(
    sources: &[ActivityQuerySource],
    options: &ActivityQueryOptions,
) -> Vec<String> {
    let mut code = "history_events = [];".to_string();
    for source in sources {
        // upstream branches on JavaScript truthiness, so an empty-string bucket
        // ID falls through to the next source kind instead of being queried.
        if let Some(bid_android) = source.bid_android.as_deref().filter(|s| !s.is_empty()) {
            code.push_str(&format!(
                "history_events = union_no_overlap(history_events, flood({}));",
                query_bucket(&escape_doublequote(bid_android))
            ));
        } else if let Some(bid_window) = source.bid_window.as_deref().filter(|s| !s.is_empty()) {
            let desktop = DesktopQueryParams {
                bid_window: escape_doublequote(bid_window),
                bid_afk: escape_doublequote(source.bid_afk.as_deref().unwrap_or_default()),
                filter_afk: options.filter_afk.unwrap_or(true),
                always_active_pattern: options
                    .always_active_pattern
                    .as_ref()
                    .map(|p| escape_doublequote(p)),
                base: BaseQueryParams {
                    include_audible: options.include_audible,
                    categories: None,
                    filter_categories: Vec::new(),
                    bid_browsers: source
                        .bid_browsers
                        .iter()
                        .map(|b| escape_doublequote(b))
                        .collect(),
                    bid_browsers_omitted: false,
                    bid_stopwatch: None,
                    return_variable_suffix: None,
                },
            };
            code.push_str(&canonical_events(CanonicalQueryParams::Desktop(&desktop)));
            code.push_str(&format!(
                "history_events = union_no_overlap(history_events, {});",
                if options.filter_afk == Some(false) {
                    "events"
                } else {
                    "not_afk"
                }
            ));
        } else if let Some(bid_afk) = &source.bid_afk {
            let bid_afk = escape_doublequote(bid_afk);
            code.push_str(&format!(
                "\n        not_afk = flood({});\n        not_afk = filter_keyvals(not_afk, \"status\", [\"not-afk\"]);\n      ",
                query_bucket(&bid_afk)
            ));
            code.push_str("history_events = union_no_overlap(history_events, not_afk);");
        }
    }
    code.push_str("RETURN = history_events;");
    querystr_to_array(&code)
}

pub fn activity_query_android(android_bucket: &str) -> Vec<String> {
    let android_bucket = escape_doublequote(android_bucket);
    vec![
        format!("events = query_bucket(\"{android_bucket}\");"),
        "RETURN = sum_durations(events);".to_string(),
    ]
}

pub fn multidevice_activity_query(
    afk_buckets: &[String],
    android_buckets: &[String],
) -> Vec<String> {
    let mut q = vec!["not_afk = [];".to_string()];
    for bucket in afk_buckets {
        let bucket = escape_doublequote(bucket);
        q.extend([
            format!("not_afk_curr = query_bucket(\"{bucket}\");"),
            "not_afk_curr = filter_keyvals(not_afk_curr, \"status\", [\"not-afk\"]);".to_string(),
            "not_afk = period_union(not_afk, not_afk_curr);".to_string(),
        ]);
    }
    for bucket in android_buckets {
        q.push(format!(
            "not_afk = period_union(not_afk, query_bucket(\"{}\"));",
            escape_doublequote(bucket)
        ));
    }
    q.push("RETURN = sum_durations(not_afk);".to_string());
    q
}

pub fn analysis_context_query(params: &DesktopQueryParams) -> Vec<String> {
    let mut escaped = params.clone();
    escaped.bid_window = escape_doublequote(&params.bid_window);
    escaped.bid_afk = escape_doublequote(&params.bid_afk);
    escaped.base.bid_browsers = params
        .base
        .bid_browsers
        .iter()
        .map(|b| escape_doublequote(b))
        .collect();
    // upstream _.map(undefined, ...) still produces an empty array here.
    escaped.base.bid_browsers_omitted = false;
    let canonical = canonical_events(CanonicalQueryParams::Desktop(&escaped));
    let bucket = query_bucket(&escape_doublequote(&params.bid_window));
    let code = format!(
        "\n    {canonical}\n    events = sort_by_timestamp(events);\n    browser_events = split_url_events(browser_events);\n    browser_domains = sort_by_duration(merge_events_by_keys(browser_events, [\"$domain\"]));\n    tracked_events = {bucket};\n    RETURN = {{\n        \"events\": events,\n        \"browser_domains\": browser_domains,\n        \"tracked_duration\": sum_durations(tracked_events)\n    }};"
    );
    querystr_to_array(&code)
}

pub enum CategoryQueryParams<'a> {
    Multi(&'a MultiQueryParams),
    Desktop(&'a DesktopQueryParams),
    Android(&'a AndroidQueryParams),
}

pub fn category_query(params: CategoryQueryParams<'_>) -> Vec<String> {
    let canonical = match params {
        CategoryQueryParams::Multi(p) => canonical_multidevice_events(p, false),
        CategoryQueryParams::Desktop(p) => canonical_events(CanonicalQueryParams::Desktop(p)),
        CategoryQueryParams::Android(p) => canonical_events(CanonicalQueryParams::Android(p)),
    };
    querystr_to_array(&format!(
        "\n  {canonical}\n  cat_events   = sort_by_duration(merge_events_by_keys(events, [\"$category\"]));\n  RETURN = {{ \"cat_events\": cat_events }};\n"
    ))
}

pub fn browser_only_query(browser_buckets: &[String]) -> Vec<String> {
    let mut code = "browser_events = [];".to_string();
    for (i, bucket) in browser_buckets
        .iter()
        .map(|b| escape_doublequote(b))
        .enumerate()
    {
        code.push_str(&format!(
            "\n    events_browser_{i} = flood(query_bucket(\"{bucket}\"));\n    browser_events = concat(browser_events, events_browser_{i});"
        ));
    }
    code.push_str(&format!(
        "\n    browser_events = split_url_events(browser_events);\n    browser_urls = merge_events_by_keys(browser_events, [\"url\"]);\n    browser_urls = sort_by_duration(browser_urls);\n    browser_urls = limit_events(browser_urls, {DEFAULT_LIMIT});\n    browser_domains = merge_events_by_keys(browser_events, [\"$domain\"]);\n    browser_domains = sort_by_duration(browser_domains);\n    browser_domains = limit_events(browser_domains, {DEFAULT_LIMIT});\n    browser_titles = merge_events_by_keys(browser_events, [\"title\"]);\n    browser_titles = sort_by_duration(browser_titles);\n    browser_titles = limit_events(browser_titles, {DEFAULT_LIMIT});\n    browser_duration = sum_durations(browser_events);\n    RETURN = {{\n      \"browser\": {{\n        \"domains\": browser_domains,\n        \"urls\": browser_urls,\n        \"titles\": browser_titles,\n        \"duration\": browser_duration\n      }}\n    }};"
    ));
    querystr_to_array(&code)
}

fn matching_android_browser_bucket(browser_name: &str, bucket_id: &str) -> bool {
    bucket_id == format!("aw-watcher-web-{browser_name}")
        || bucket_id.starts_with(&format!("aw-watcher-web-{browser_name}_"))
        || bucket_id.starts_with(&format!("aw-watcher-web-{browser_name}-synced-from-"))
}

pub fn android_browser_query(
    bid_android: &str,
    bid_browsers: &[String],
    categories: Categories,
    // Accepted for upstream signature parity. Like upstream, it is deliberately
    // not applied before browser foreground periods are selected.
    _filter_categories: Vec<Vec<String>>,
    is_ios: bool,
) -> Vec<String> {
    let bid_android = escape_doublequote(bid_android);
    let escaped_browsers: Vec<String> =
        bid_browsers.iter().map(|b| escape_doublequote(b)).collect();
    let mut browsers = Vec::new();
    for (browser_name, appnames) in browser_appnames() {
        if appnames.is_empty() {
            continue;
        }
        for bucket_id in &escaped_browsers {
            if matching_android_browser_bucket(browser_name, bucket_id) {
                browsers.push((
                    browser_name.to_string(),
                    bucket_id.clone(),
                    appnames.clone(),
                ));
            }
        }
    }

    let mut browser_code = "browser_events = [];".to_string();
    let mut matched = std::collections::HashSet::new();
    for (browser_name, bucket_id, appnames) in browsers {
        matched.insert(bucket_id.clone());
        let appnames_str = json_string(&appnames);
        browser_code.push_str(&format!(
            "\n      events_{browser_name} = flood(query_bucket(\"{bucket_id}\"));\n      window_{browser_name} = filter_keyvals(events, \"package\", {appnames_str});\n      events_{browser_name} = filter_period_intersect(events_{browser_name}, window_{browser_name});\n      events_{browser_name} = split_url_events(events_{browser_name});\n      browser_events = concat(browser_events, events_{browser_name});\n      browser_events = sort_by_timestamp(browser_events);"
        ));
    }
    for (i, bucket_id) in escaped_browsers
        .iter()
        .filter(|b| !matched.contains(*b))
        .enumerate()
    {
        browser_code.push_str(&format!(
            "\n      events_custom_{i} = flood(query_bucket(\"{bucket_id}\"));\n      events_custom_{i} = split_url_events(events_custom_{i});\n      browser_events = concat(browser_events, events_custom_{i});"
        ));
    }

    let android = AndroidQueryParams {
        bid_android,
        is_ios,
        keep_event_timestamps: true,
        base: BaseQueryParams {
            categories: Some(categories),
            filter_categories: Vec::new(),
            ..Default::default()
        },
    };
    let canonical = canonical_events(CanonicalQueryParams::Android(&android));
    let code = format!(
        "\n    {canonical}\n    {browser_code}\n    browser_urls = merge_events_by_keys(browser_events, [\"url\"]);\n    browser_urls = sort_by_duration(browser_urls);\n    browser_domains = merge_events_by_keys(browser_events, [\"$domain\"]);\n    browser_domains = sort_by_duration(browser_domains);\n    browser_titles = merge_events_by_keys(browser_events, [\"title\"]);\n    browser_titles = sort_by_duration(browser_titles);\n    browser_duration = sum_durations(browser_events);\n    RETURN = {{\n      \"browser\": {{\n        \"domains\": browser_domains,\n        \"urls\": browser_urls,\n        \"titles\": browser_titles,\n        \"duration\": browser_duration\n      }}\n    }};"
    );
    querystr_to_array(&code)
}

pub fn browser_search_query(browser_buckets: &[String], pattern: &str) -> Vec<String> {
    if browser_buckets.is_empty() {
        return Vec::new();
    }
    let escaped_pattern = query_json_string(&format!("(?i){pattern}"));
    let mut code = "browser_results = [];".to_string();
    for (idx, bucket_id) in browser_buckets.iter().enumerate() {
        let v = format!("b{idx}");
        let bucket_id = escape_doublequote(bucket_id);
        code.push_str(&format!(
            "\n    events_{v} = flood(query_bucket(\"{bucket_id}\"));\n    events_{v} = split_url_events(events_{v});\n    url_{v} = filter_keyvals_regex(events_{v}, \"url\", {escaped_pattern});\n    title_{v} = filter_keyvals_regex(events_{v}, \"title\", {escaped_pattern});\n    events_{v} = sort_by_timestamp(concat(url_{v}, title_{v}));\n    browser_results = concat(browser_results, events_{v});\n    browser_results = sort_by_timestamp(browser_results);"
        ));
    }
    code.push_str("\nRETURN = browser_results;");
    querystr_to_array(&code)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desktop() -> DesktopQueryParams {
        DesktopQueryParams {
            bid_window: "aw-watcher-window_host".into(),
            bid_afk: "aw-watcher-afk_host".into(),
            filter_afk: true,
            always_active_pattern: None,
            base: BaseQueryParams {
                categories: Some(vec![(
                    vec!["Work".into()],
                    serde_json::json!({"type":"regex","regex":"foo;bar"}),
                )]),
                filter_categories: vec![vec!["Work".into()]],
                bid_browsers: vec!["aw-watcher-web-chrome_host".into()],
                bid_stopwatch: Some("aw-stopwatch_host".into()),
                ..Default::default()
            },
        }
    }

    #[test]
    fn split_preserves_semicolons_inside_strings() {
        let q = "events = categorize(events, [{\"regex\": \"foo;bar\"}]);\nRETURN = events;";
        let statements = querystr_to_array(q);
        assert_eq!(statements.len(), 2);
        assert!(statements[0].contains("foo;bar"));
        assert_eq!(statements[1], "RETURN = events;");
    }

    #[test]
    fn android_does_not_merge_missing_title_key() {
        let android = AndroidQueryParams {
            bid_android: "aw-watcher-android_phone".into(),
            is_ios: false,
            keep_event_timestamps: false,
            base: Default::default(),
        };
        let query = canonical_events(CanonicalQueryParams::Android(&android));
        assert!(query.contains("merge_events_by_keys(events, [\"app\"])"));
        assert!(!query.contains("[\"app\", \"title\"]"));
        assert!(query.contains("not_afk = events;"));
    }

    #[test]
    fn ios_merges_title_but_android_does_not() {
        let ios = AndroidQueryParams {
            bid_android: "bucket".into(),
            is_ios: true,
            keep_event_timestamps: false,
            base: Default::default(),
        };
        let query = canonical_events(CanonicalQueryParams::Android(&ios));
        assert!(query.contains("[\"app\", \"title\"]"));
    }

    #[test]
    fn empty_afk_bucket_generates_empty_not_afk() {
        let mut params = desktop();
        params.bid_afk.clear();
        let query = canonical_events(CanonicalQueryParams::Desktop(&params));
        assert!(query.contains("not_afk = [];"));
        assert!(!query.contains("query_bucket(find_bucket(\"aw-watcher-afk\"))"));
    }

    #[test]
    fn category_filter_and_stopwatch_are_present() {
        let query = canonical_events(CanonicalQueryParams::Desktop(&desktop()));
        assert!(query.contains("union_no_overlap(stopwatch_events, events)"));
        assert!(query.contains("filter_keyvals(events, \"$category\""));
        assert!(query.contains("foo;bar"));
    }

    #[test]
    fn browser_regex_escapes_query_json_like_upstream() {
        let query = canonical_events(CanonicalQueryParams::Desktop(&desktop()));
        assert!(query.contains("filter_keyvals_regex(events, \"app\""));
        assert!(query.contains("arc(\\.exe)?$"));
        assert!(!query.contains("arc(\\\\.exe)?$"));
    }

    #[test]
    fn multidevice_suffixes_avoid_hostname_collisions() {
        let mut host_params = std::collections::HashMap::new();
        host_params.insert(
            "phone".to_string(),
            HostParamsOverride {
                desktop: None,
                android: Some(AndroidOverride {
                    bid_android: Some("android".into()),
                    is_ios: None,
                }),
            },
        );
        let params = MultiQueryParams {
            hosts: vec!["work-laptop".into(), "worklaptop".into(), "phone".into()],
            filter_afk: true,
            always_active_pattern: String::new(),
            host_params,
            base: Default::default(),
        };
        let query = canonical_multidevice_events(&params, true);
        assert!(query.contains("events_worklaptop_0"));
        assert!(query.contains("events_worklaptop_1"));
        assert!(query.contains("events_phone_2"));
        assert!(query.contains("host_cumulative_2"));
    }

    #[test]
    fn full_desktop_return_shape_matches_upstream_keys() {
        let q = full_desktop_query(&desktop()).join("\n");
        assert!(q.contains("\"raw_duration\": raw_window_duration"));
        assert!(q.contains("\"stopwatch_events\": stopwatch_events"));
        assert!(q.contains("browser_titles = limit_events"));
    }

    #[test]
    fn browser_search_uses_numeric_suffixes() {
        let q = browser_search_query(&["aw-watcher-web-custom_a".into()], "foo.bar").join("\n");
        assert!(q.contains("events_b0"));
        assert!(q.contains("(?i)foo.bar"));
    }

    #[test]
    fn browser_search_matches_upstream_snapshot_exactly() {
        let q = browser_search_query(&["aw-watcher-web-firefox_testhost".into()], "github\\.com");
        assert_eq!(
            q,
            vec![
                "browser_results = [];",
                "events_b0 = flood(query_bucket(\"aw-watcher-web-firefox_testhost\"));",
                "events_b0 = split_url_events(events_b0);",
                "url_b0 = filter_keyvals_regex(events_b0, \"url\", \"(?i)github\\.com\");",
                "title_b0 = filter_keyvals_regex(events_b0, \"title\", \"(?i)github\\.com\");",
                "events_b0 = sort_by_timestamp(concat(url_b0, title_b0));",
                "browser_results = concat(browser_results, events_b0);",
                "browser_results = sort_by_timestamp(browser_results);",
                "RETURN = browser_results;",
            ]
        );
    }

    #[test]
    fn browser_regexes_cover_upstream_historical_app_names() {
        // Complete known-name lists from upstream test/unit/queries.test.node.ts.
        let chrome = regex::Regex::new(&browser_appname_regex("chrome").unwrap()).unwrap();
        for name in [
            "Google Chrome",
            "Google-chrome",
            "Chrome.exe",
            "chrome.exe",
            "google-chrome-stable",
            "Google_Chrome",
            "Chromium",
            "Chromium-browser",
            "chromium-browser",
            "Chromium-browser-chromium",
            "Chromium.exe",
            "chromium.exe",
            "Google-chrome-beta",
            "Google-chrome-unstable",
            "Arc",
            "arc.exe",
            "Arc.exe",
            "Dia",
            "Dia.exe",
            "Helium",
            "helium.exe",
            "ungoogled-chromium",
            "ungoogled_chromium",
            "Ungoogled Chromium",
            "ungoogled-chromium-bin",
        ] {
            assert!(chrome.is_match(name), "chrome regex should match {name}");
        }
        for name in [
            "com.google.Chrome",
            "company.thebrowser.dia",
            "Slack",
            "Electron",
            "archive",
            "arcade",
            "Dialog",
            "Heliumburger",
        ] {
            assert!(
                !chrome.is_match(name),
                "chrome regex should not match {name}"
            );
        }

        let firefox = regex::Regex::new(&browser_appname_regex("firefox").unwrap()).unwrap();
        for name in [
            "Firefox",
            "Firefox.exe",
            "firefox",
            "firefox.exe",
            "Firefox Developer Edition",
            "firefoxdeveloperedition",
            "Firefox-esr",
            "firefox-esr-esr140",
            "Firefox Beta",
            "Nightly",
            "firefox-aurora",
            "firefox-trunk-dev",
            "LibreWolf-Portable.exe",
            "LibreWolf",
            "LibreWolf.exe",
            "Librewolf",
            "Librewolf.exe",
            "librewolf",
            "librewolf.exe",
            "librewolf-default",
            "Waterfox",
            "Waterfox.exe",
            "waterfox",
            "waterfox.exe",
        ] {
            assert!(firefox.is_match(name), "firefox regex should match {name}");
        }
        let opera = regex::Regex::new(&browser_appname_regex("opera").unwrap()).unwrap();
        for name in ["opera.exe", "Opera.exe", "Opera"] {
            assert!(opera.is_match(name), "opera regex should match {name}");
        }
        let brave = regex::Regex::new(&browser_appname_regex("brave").unwrap()).unwrap();
        for name in [
            "Brave-browser",
            "brave-browser",
            "Brave Browser",
            "brave.exe",
            "Brave.exe",
        ] {
            assert!(brave.is_match(name), "brave regex should match {name}");
        }
        let edge = regex::Regex::new(&browser_appname_regex("edge").unwrap()).unwrap();
        for name in [
            "msedge.exe",
            "Microsoft Edge",
            "Microsoft Edge Beta",
            "Microsoft-Edge-Stable",
            "Microsoft-edge",
            "microsoft-edge",
            "microsoft-edge-beta",
            "microsoft-edge-dev",
        ] {
            assert!(edge.is_match(name), "edge regex should match {name}");
        }
        let arc = regex::Regex::new(&browser_appname_regex("arc").unwrap()).unwrap();
        for name in ["Arc", "arc.exe", "Arc.exe"] {
            assert!(arc.is_match(name), "arc regex should match {name}");
        }
        for name in ["archive", "arcade", "ReactNativeArcApp"] {
            assert!(!arc.is_match(name), "arc regex should not match {name}");
        }
        let vivaldi = regex::Regex::new(&browser_appname_regex("vivaldi").unwrap()).unwrap();
        for name in [
            "Vivaldi-stable",
            "Vivaldi-snapshot",
            "vivaldi.exe",
            "Vivaldi.exe",
            "Vivaldi",
        ] {
            assert!(vivaldi.is_match(name), "vivaldi regex should match {name}");
        }
        let orion = regex::Regex::new(&browser_appname_regex("orion").unwrap()).unwrap();
        assert!(orion.is_match("Orion"));
        assert!(orion.is_match("orion"));
        let yandex = regex::Regex::new(&browser_appname_regex("yandex").unwrap()).unwrap();
        assert!(yandex.is_match("Yandex"));
        assert!(yandex.is_match("yandex"));
        let zen = regex::Regex::new(&browser_appname_regex("zen").unwrap()).unwrap();
        for name in [
            "Zen",
            "Zen Browser",
            "Zen-browser",
            "zen",
            "zen browser",
            "zen-browser",
            "zen.exe",
            "Zen.exe",
        ] {
            assert!(zen.is_match(name), "zen regex should match {name}");
        }
        let floorp = regex::Regex::new(&browser_appname_regex("floorp").unwrap()).unwrap();
        for name in ["Floorp", "floorp.exe", "Floorp.exe", "floorp"] {
            assert!(floorp.is_match(name), "floorp regex should match {name}");
        }
    }

    #[test]
    fn chrome_fork_exclusions_match_upstream() {
        let no_arc = regex::Regex::new(&chrome_appname_regex(&["arc"])).unwrap();
        assert!(!no_arc.is_match("Arc"));
        assert!(!no_arc.is_match("arc.exe"));
        assert!(no_arc.is_match("Dia"));
        assert!(no_arc.is_match("Google Chrome"));

        let no_helium = regex::Regex::new(&chrome_appname_regex(&["helium"])).unwrap();
        assert!(!no_helium.is_match("Helium"));
        assert!(!no_helium.is_match("helium.exe"));
        assert!(no_helium.is_match("Arc"));
    }

    #[test]
    fn dedicated_fork_buckets_are_removed_only_from_chrome_stream() {
        let mut params = desktop();
        params.base.bid_browsers = vec![
            "aw-watcher-web-chrome_host".into(),
            "aw-watcher-web-arc_host".into(),
            "aw-watcher-web-helium_host".into(),
        ];
        let query = full_desktop_query(&params).join("\n");
        let start = query.find("window_chrome_re =").unwrap();
        let end = query
            .find("events_chrome = filter_period_intersect")
            .unwrap();
        let chrome_filter = &query[start..end];
        assert!(!chrome_filter.contains("arc(\\.exe)?$"));
        assert!(!chrome_filter.contains("helium(\\.exe)?$"));
        assert!(chrome_filter.contains("dia(\\.exe)?$"));
        assert!(query.contains("window_arc_re ="));
        assert!(query.contains("window_helium_re ="));
        assert!(query.contains("browser_events = concat(browser_events, events_chrome);"));
        assert!(query.contains("browser_events = concat(browser_events, events_arc);"));
    }

    #[test]
    fn omitted_browser_property_differs_from_empty_array_like_upstream() {
        let mut params = desktop();
        params.base.bid_browsers.clear();
        params.base.bid_browsers_omitted = true;
        let omitted = canonical_events(CanonicalQueryParams::Desktop(&params));
        assert!(!omitted.contains("browser_events = [];"));

        params.base.bid_browsers_omitted = false;
        let empty_array = canonical_events(CanonicalQueryParams::Desktop(&params));
        assert!(empty_array.contains("browser_events = [];"));

        // fullDesktopQuery/analysisContextQuery upstream materialize even an
        // absent bid_browsers property as an empty array through lodash map.
        params.base.bid_browsers_omitted = true;
        assert!(
            full_desktop_query(&params)
                .join("\n")
                .contains("browser_events = [];")
        );
        assert!(
            analysis_context_query(&params)
                .join("\n")
                .contains("browser_events = [];")
        );
    }

    #[test]
    fn empty_always_active_pattern_is_falsy_like_upstream() {
        let mut params = desktop();
        params.always_active_pattern = Some(String::new());
        let query = canonical_events(CanonicalQueryParams::Desktop(&params));
        assert!(!query.contains("not_treat_as_afk"));
        assert!(!query.contains("filter_keyvals_regex(events, \"app\", \"\")"));

        let multi = MultiQueryParams {
            hosts: vec!["host".into()],
            filter_afk: true,
            always_active_pattern: String::new(),
            host_params: Default::default(),
            base: Default::default(),
        };
        let query = canonical_multidevice_events(&multi, false);
        assert!(!query.contains("not_treat_as_afk"));
    }

    #[test]
    fn multidevice_android_override_truthiness_matches_upstream() {
        let mut host_params = std::collections::HashMap::new();
        host_params.insert(
            "empty".to_string(),
            HostParamsOverride {
                desktop: None,
                android: Some(AndroidOverride {
                    bid_android: Some(String::new()),
                    is_ios: None,
                }),
            },
        );
        host_params.insert(
            "both".to_string(),
            HostParamsOverride {
                desktop: Some(DesktopOverride {
                    bid_window: Some("aw-watcher-window_custom".into()),
                    bid_afk: Some("aw-watcher-afk_custom".into()),
                    bid_browsers: None,
                    ..Default::default()
                }),
                android: Some(AndroidOverride {
                    bid_android: Some("aw-watcher-android_real".into()),
                    is_ios: None,
                }),
            },
        );
        let params = MultiQueryParams {
            hosts: vec!["empty".into(), "both".into()],
            filter_afk: true,
            always_active_pattern: String::new(),
            host_params,
            base: Default::default(),
        };
        let query = canonical_multidevice_events(&params, false);
        assert!(query.contains("events = flood(query_bucket(\"aw-watcher-window_empty\"));"));
        assert!(query.contains("events = flood(query_bucket(\"aw-watcher-android_real\"));"));
        assert!(!query.contains("aw-watcher-window_custom"));
    }

    #[test]
    fn multidevice_rich_desktop_overrides_follow_upstream_truthy_rules() {
        let mut host_params = std::collections::HashMap::new();
        host_params.insert(
            "rich".to_string(),
            HostParamsOverride {
                desktop: Some(DesktopOverride {
                    bid_window: Some("aw-watcher-window_custom".into()),
                    bid_afk: Some("aw-watcher-afk_custom".into()),
                    bid_browsers: Some(vec!["aw-watcher-web-arc_custom".into()]),
                    always_active_pattern: Some("overridepattern".into()),
                    categories: Some(vec![(
                        vec!["Override".into()],
                        serde_json::json!({"type":"regex","regex":"override;regex"}),
                    )]),
                    filter_categories: Some(vec![vec!["Override".into()]]),
                    bid_stopwatch: Some("aw-stopwatch-override".into()),
                    return_variable_suffix: Some("custom_suffix".into()),
                }),
                android: None,
            },
        );
        let params = MultiQueryParams {
            hosts: vec!["rich".into()],
            filter_afk: true,
            always_active_pattern: "basepattern".into(),
            host_params,
            base: BaseQueryParams {
                categories: Some(vec![(
                    vec!["Base".into()],
                    serde_json::json!({"type":"regex","regex":"base"}),
                )]),
                filter_categories: vec![vec!["Base".into()]],
                bid_stopwatch: Some("aw-stopwatch-base".into()),
                ..Default::default()
            },
        };
        let query = canonical_multidevice_events(&params, false);
        assert!(query.contains("aw-watcher-window_custom"));
        assert!(query.contains("aw-watcher-web-arc_custom"));
        assert!(query.contains("\"overridepattern\""));
        assert!(!query.contains("\"basepattern\""));
        assert!(query.contains("override;regex"));
        assert!(query.contains("aw-stopwatch-override"));
        assert!(query.contains("events_custom_suffix = events;"));
    }

    #[test]
    fn app_query_merge_keys_match_android_and_ios_upstream_regressions() {
        let android = app_query(
            "aw-watcher-android_device",
            vec![],
            vec![],
            false,
            DEFAULT_LIMIT,
        )
        .join("\n");
        assert!(!android.contains("merge_events_by_keys(events, [\"app\", \"title\"])"));
        assert!(android.contains("merge_events_by_keys(events, [\"app\", \"classname\"])"));
        assert!(!android.contains("\"app\", \"classname\", \"title\""));

        let ios = app_query("aw-import-screentime_device", vec![], vec![], true, 7).join("\n");
        assert!(ios.contains("merge_events_by_keys(events, [\"app\", \"title\"])"));
        assert!(ios.contains(
            "title_events = sort_by_duration(merge_events_by_keys(events, [\"app\", \"title\"]));"
        ));
        assert!(ios.contains("app_events  = limit_events(app_events, 7);"));
    }

    #[test]
    fn android_browser_query_uses_exact_packages_and_preserves_custom_buckets() {
        let buckets = vec![
            "aw-watcher-web-firefox_profile1".into(),
            "aw-watcher-web-firefox-synced-from-phone".into(),
            "aw-watcher-web-personal_phone".into(),
        ];
        let query = android_browser_query(
            "aw-watcher-android_device",
            &buckets,
            vec![],
            vec![vec!["Work".into()]],
            false,
        )
        .join("\n");
        assert!(query.contains("window_firefox = filter_keyvals(events, \"package\""));
        assert!(query.contains("org.mozilla.fenix"));
        assert!(!query.contains("filter_keyvals_regex(events, \"app\""));
        assert_eq!(query.matches("filter_period_intersect").count(), 2);
        assert!(query.contains("query_bucket(\"aw-watcher-web-personal_phone\")"));
        assert!(!query.contains("filter_keyvals(events, \"$category\""));
        assert!(!query.contains("limit_events(browser_"));
    }

    #[test]
    fn canonical_events_serializes_select_keys() {
        let android = AndroidQueryParams {
            bid_android: "aw-watcher-android_test".into(),
            is_ios: false,
            keep_event_timestamps: false,
            base: BaseQueryParams {
                categories: Some(vec![(
                    vec!["Work".into()],
                    serde_json::json!({"type":"regex","regex":"Firefox","select_keys":["app"]}),
                )]),
                ..Default::default()
            },
        };
        let query = canonical_events(CanonicalQueryParams::Android(&android));
        assert!(query.contains("\"select_keys\":[\"app\"]"));
        assert!(query.contains("\"regex\":\"Firefox\""));
    }

    #[test]
    fn active_duration_afk_only_source_preserves_intervals() {
        let sources = vec![ActivityQuerySource {
            bid_afk: Some("aw-watcher-afk_only".into()),
            ..Default::default()
        }];
        let query = active_duration_query(&sources, &ActivityQueryOptions::default()).join("\n");
        assert!(query.contains("history_events = union_no_overlap(history_events, not_afk);"));
        assert!(!query.contains("merge_events_by_keys(not_afk"));
    }

    #[test]
    fn empty_stopwatch_and_return_suffix_are_falsy_like_upstream() {
        // Oracle-verified: upstream canonicalEvents tests JavaScript truthiness,
        // so empty strings must not emit query_bucket("") or events_ = events.
        let mut params = desktop();
        params.base.bid_stopwatch = Some(String::new());
        params.base.return_variable_suffix = Some(String::new());
        let query = canonical_events(CanonicalQueryParams::Desktop(&params));
        assert!(query.contains("stopwatch_events = [];"));
        assert!(!query.contains("query_bucket(\"\")"));
        assert!(!query.contains("events_ = events;"));
    }

    #[test]
    fn active_duration_empty_source_ids_fall_through_like_upstream() {
        // Oracle-verified: an empty-string bid_android/bid_window is falsy in
        // upstream and falls through to the next source kind.
        let sources = vec![
            ActivityQuerySource {
                bid_android: Some(String::new()),
                bid_window: Some("w".into()),
                bid_afk: Some("a".into()),
                ..Default::default()
            },
            ActivityQuerySource {
                bid_android: Some(String::new()),
                bid_window: Some(String::new()),
                bid_afk: Some("afkonly".into()),
                ..Default::default()
            },
        ];
        let query = active_duration_query(&sources, &ActivityQueryOptions::default()).join("\n");
        assert!(query.contains("events = flood(query_bucket(\"w\"));"));
        assert!(query.contains("not_afk = flood(query_bucket(\"afkonly\"));"));
        assert!(!query.contains("query_bucket(\"\")"));
    }

    #[test]
    fn querystr_split_skips_whitespace_only_segments() {
        // Derived from upstream test/unit/queries.test.node.ts.
        let result =
            querystr_to_array("\n  events = query_bucket(\"bucket\");\n  RETURN = events;\n");
        assert_eq!(result.len(), 2);
        assert_eq!(result[0], "events = query_bucket(\"bucket\");");
        assert_eq!(result[1], "RETURN = events;");
    }

    #[test]
    fn querystr_split_simple_matches_upstream_exactly() {
        let result = querystr_to_array(
            "events = query_bucket(\"aw-watcher-window_host\"); RETURN = {\"events\": events};",
        );
        assert_eq!(
            result,
            vec![
                "events = query_bucket(\"aw-watcher-window_host\");",
                "RETURN = {\"events\": events};",
            ]
        );
    }

    #[test]
    fn android_browser_matches_mobile_packages_exactly() {
        // Derived from upstream androidBrowserQuery tests.
        let joined = android_browser_query(
            "aw-watcher-android_device",
            &[
                "aw-watcher-web-firefox".into(),
                "aw-watcher-web-brave".into(),
            ],
            vec![],
            vec![],
            false,
        )
        .join("\n");
        assert!(joined.contains("org.mozilla.fenix"));
        assert!(joined.contains("com.brave.browser_nightly"));
        assert!(joined.contains("window_firefox = filter_keyvals(events, \"package\","));
        assert!(!joined.contains("filter_keyvals(events, \"app\","));
        assert!(!joined.contains("filter_keyvals_regex(events, \"app\""));
    }

    #[test]
    fn android_browser_matches_yandex_and_edge_packages() {
        for (browser, package) in [
            ("yandex", "ru.yandex.browser"),
            ("edge", "com.microsoft.emmx.dev"),
        ] {
            let joined = android_browser_query(
                "aw-watcher-android_device",
                &[format!("aw-watcher-web-{browser}_phone")],
                vec![],
                vec![],
                false,
            )
            .join("\n");
            let line = joined
                .lines()
                .find(|l| {
                    l.contains(&format!(
                        "window_{browser} = filter_keyvals(events, \"package\","
                    ))
                })
                .unwrap_or("");
            assert!(
                line.contains(&format!("\"{package}\"")),
                "missing {package} in {line}"
            );
            assert!(joined.contains(&format!(
                "filter_period_intersect(events_{browser}, window_{browser})"
            )));
        }
    }

    #[test]
    fn android_browser_does_not_treat_hostnames_as_bucket_identifiers() {
        let joined = android_browser_query(
            "aw-watcher-android_device",
            &[
                "aw-watcher-web-firefox_chromephone".into(),
                "aw-watcher-web-brave_firefox-profile".into(),
            ],
            vec![],
            vec![],
            false,
        )
        .join("\n");
        assert_eq!(joined.matches("filter_period_intersect").count(), 2);
        assert!(!joined.contains("events_chrome ="));
        assert!(joined.contains(
            "events_firefox = flood(query_bucket(\"aw-watcher-web-firefox_chromephone\"))"
        ));
        assert!(joined.contains(
            "events_brave = flood(query_bucket(\"aw-watcher-web-brave_firefox-profile\"))"
        ));
    }

    #[test]
    fn android_browser_preserves_unknown_custom_buckets_without_intersection() {
        let joined = android_browser_query(
            "aw-watcher-android_device",
            &[
                "aw-watcher-web-cromite_phone".into(),
                "aw-watcher-web-personal_phone".into(),
                "aw-watcher-web-arc_phone".into(),
            ],
            vec![],
            vec![],
            false,
        )
        .join("\n");
        for bucket in [
            "aw-watcher-web-cromite_phone",
            "aw-watcher-web-personal_phone",
            "aw-watcher-web-arc_phone",
        ] {
            assert!(joined.contains(&format!("query_bucket(\"{bucket}\")")));
        }
        assert!(!joined.contains("filter_period_intersect"));
        assert!(joined.contains("split_url_events"));
    }

    #[test]
    fn android_browser_queries_every_profile_bucket() {
        let buckets = vec![
            "aw-watcher-web-firefox_profile1".into(),
            "aw-watcher-web-firefox_profile2".into(),
            "aw-watcher-web-firefox-synced-from-phone".into(),
        ];
        let joined =
            android_browser_query("aw-watcher-android_device", &buckets, vec![], vec![], false)
                .join("\n");
        for bucket in &buckets {
            assert!(joined.contains(&format!("query_bucket(\"{bucket}\")")));
        }
        assert_eq!(joined.matches("filter_period_intersect").count(), 3);
    }

    #[test]
    fn android_browser_keeps_event_timestamps_and_skips_category_filter() {
        let joined = android_browser_query(
            "aw-watcher-android_device",
            &["aw-watcher-web-chrome".into()],
            vec![(
                vec!["Work".into()],
                serde_json::json!({"type":"regex","regex":"Chrome"}),
            )],
            vec![vec!["Work".into()]],
            false,
        )
        .join("\n");
        assert!(!joined.contains("merge_events_by_keys(events, [\"app\"])"));
        assert!(!joined.contains("merge_events_by_keys(events, [\"app\", \"title\"])"));
        assert!(joined.contains("filter_period_intersect"));
        assert!(!joined.contains("filter_keyvals(events, \"$category\""));
        assert!(joined.contains("com.android.chrome"));
        assert!(!joined.contains("limit_events(browser_"));
        for key in ["\"domains\"", "\"urls\"", "\"titles\"", "\"duration\""] {
            assert!(joined.contains(key));
        }
    }

    #[test]
    fn multidevice_zero_hosts_matches_upstream() {
        let params = MultiQueryParams {
            hosts: vec![],
            filter_afk: true,
            always_active_pattern: String::new(),
            host_params: Default::default(),
            base: Default::default(),
        };
        let q = multidevice_query(&params).join("\n");
        assert!(q.contains("events = [];"));
        assert!(q.contains("\"host_cumulative_durations\": []"));
        assert!(q.contains("\"host_raw_durations\": []"));
        assert!(!q.contains("union_no_overlap(events, events_"));
    }

    #[test]
    fn first_matching_browser_bucket_wins_like_lodash_find() {
        let mut params = desktop();
        params.base.bid_browsers = vec![
            "aw-watcher-web-chrome-a".into(),
            "aw-watcher-web-chrome-b".into(),
        ];
        let query = canonical_events(CanonicalQueryParams::Desktop(&params));
        assert!(query.contains("aw-watcher-web-chrome-a"));
        assert!(!query.contains("aw-watcher-web-chrome-b"));
    }

    #[test]
    fn analysis_context_keeps_browser_domains_unlimited() {
        let query = analysis_context_query(&desktop()).join("\n");
        assert!(query.contains("browser_domains = sort_by_duration(merge_events_by_keys(browser_events, [\"$domain\"]));"));
        assert!(!query.contains("browser_domains = limit_events"));
        assert!(query.contains("tracked_duration"));
    }

    #[test]
    fn category_timeline_query_unions_canonical_sources_before_filtering() {
        let visible = vec![
            TimelineQueryBucket::new("aw-watcher-window_host", "currentwindow", "host"),
            TimelineQueryBucket::new("aw-import-screentime_phone", "app", "phone"),
        ];
        let all = vec![
            TimelineQueryBucket::new("aw-watcher-window_host", "currentwindow", "host"),
            TimelineQueryBucket::new("aw-watcher-afk_host", "afkstatus", "host"),
            TimelineQueryBucket::new("aw-import-screentime_phone", "app", "phone"),
        ];
        let params = CategoryTimelineParams {
            categories: Some(vec![
                (
                    vec!["Work".into(), "Programming".into()],
                    serde_json::json!({"type":"regex","regex":"Code"}),
                ),
                (
                    vec!["Media".into()],
                    serde_json::json!({"type":"regex","regex":"Video"}),
                ),
            ]),
            filter_categories: vec![vec!["Work".into()]],
            always_active_pattern: Some("meeting".into()),
        };
        let statements = category_timeline_query(&visible, &all, &params).expect("query");
        let query = statements.join("\n");
        assert!(query.contains("events_timeline_0 = events;"));
        assert!(query.contains("events_timeline_1 = events;"));
        assert!(query.contains("not_afk = flood(query_bucket(\"aw-watcher-afk_host\"));"));
        assert!(query.contains("filter_keyvals_regex(events, \"app\", \"meeting\");"));
        assert!(query.contains("events = union_no_overlap(events, events_timeline_0);"));
        assert!(query.contains("events = union_no_overlap(events, events_timeline_1);"));
        let union_index = query
            .find("events = union_no_overlap(events, events_timeline_1);")
            .expect("union");
        let filter_index = query
            .find("events = filter_keyvals(events, \"$category\", [[\"Work\"],[\"Work\",\"Programming\"]]);")
            .expect("post-union expanded filter");
        assert!(filter_index > union_index);
        assert!(query.contains("RETURN = sort_by_timestamp(events);"));
    }

    #[test]
    fn timeline_afk_filter_query_matches_upstream_empty_category_truthiness() {
        let query = timeline_afk_filter_query(
            "aw-watcher-window_host",
            "aw-watcher-afk_host",
            Some("meeting".into()),
        )
        .join("\n");
        assert!(query.contains("events = filter_period_intersect(events, not_afk);"));
        assert!(query.contains("events = categorize(events, []);"));
        assert!(query.contains("RETURN = events;"));
        assert!(query.contains("filter_keyvals_regex(events, \"app\", \"meeting\");"));
    }

    #[test]
    fn category_timeline_query_returns_none_without_window_or_screentime_source() {
        let visible = vec![TimelineQueryBucket::new(
            "aw-watcher-web-firefox_host",
            "web.tab.current",
            "host",
        )];
        let params = CategoryTimelineParams::default();
        assert_eq!(category_timeline_query(&visible, &visible, &params), None);
    }

    fn strip_string_literals(query: &str) -> String {
        regex::Regex::new(r#""(?:[^"\\]|\\.)*""#)
            .unwrap()
            .replace_all(query, "\"\"")
            .into_owned()
    }

    #[test]
    fn generated_queries_contain_no_javascript_comments() {
        let mut comment_like = desktop();
        comment_like.base.categories = Some(vec![(
            vec!["Work".into()],
            serde_json::json!({"type":"regex","regex":"https://work|/\\*"}),
        )]);
        let android = AndroidQueryParams {
            bid_android: "aw-watcher-android-test".into(),
            is_ios: false,
            keep_event_timestamps: false,
            base: BaseQueryParams {
                categories: comment_like.base.categories.clone(),
                ..Default::default()
            },
        };
        let multi = MultiQueryParams {
            hosts: vec!["host".into()],
            filter_afk: true,
            always_active_pattern: String::new(),
            host_params: Default::default(),
            base: BaseQueryParams {
                categories: comment_like.base.categories.clone(),
                ..Default::default()
            },
        };
        let queries = [
            full_desktop_query(&comment_like).join("\n"),
            multidevice_query(&multi).join("\n"),
            analysis_context_query(&comment_like).join("\n"),
            category_query(CategoryQueryParams::Desktop(&comment_like)).join("\n"),
            category_query(CategoryQueryParams::Multi(&multi)).join("\n"),
            category_query(CategoryQueryParams::Android(&android)).join("\n"),
            app_query(
                "aw-watcher-android-test",
                comment_like.base.categories.clone().unwrap(),
                vec![],
                false,
                DEFAULT_LIMIT,
            )
            .join("\n"),
            editor_activity_query(&["aw-watcher-vim_testhost".into()], DEFAULT_LIMIT).join("\n"),
            activity_query(&["aw-watcher-afk_testhost".into()]).join("\n"),
            browser_only_query(&["aw-watcher-web-firefox".into()]).join("\n"),
        ];
        for query in queries {
            let stripped = strip_string_literals(&query);
            assert!(
                !stripped.contains("//"),
                "inline comment leaked into {query}"
            );
            assert!(
                !stripped.contains("/*"),
                "block comment leaked into {query}"
            );
        }
    }
}
