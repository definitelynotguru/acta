#![recursion_limit = "256"]

use aw_app::canonical_queries::*;
use serde_json::{Value, json};
use std::collections::HashMap;

fn cats_semi() -> Categories {
    vec![
        (
            vec!["Work".into()],
            json!({"type":"regex","regex":"foo;bar|https://work|/\\*"}),
        ),
        (
            vec!["Media".into(), "Video".into()],
            json!({"type":"regex","regex":"youtube","ignore_case":true,"select_keys":["title"]}),
        ),
    ]
}

fn cats_select() -> Categories {
    vec![(
        vec!["Work".into()],
        json!({"type":"regex","regex":"Firefox","select_keys":["app"]}),
    )]
}

fn fc_work() -> Vec<Vec<String>> {
    vec![vec!["Work".into()]]
}

fn desktop_base() -> DesktopQueryParams {
    DesktopQueryParams {
        bid_window: "aw-watcher-window_host".into(),
        bid_afk: "aw-watcher-afk_host".into(),
        filter_afk: true,
        always_active_pattern: Some("zoom|specials: \\w(\\)".into()),
        base: BaseQueryParams {
            include_audible: true,
            categories: Some(cats_semi()),
            filter_categories: fc_work(),
            bid_browsers: vec![
                "aw-watcher-web-chrome_host".into(),
                "aw-watcher-web-arc_host".into(),
                "aw-watcher-web-helium_host".into(),
                "aw-watcher-web-firefox_host".into(),
            ],
            bid_browsers_omitted: false,
            bid_stopwatch: Some("aw-stopwatch_host".into()),
            return_variable_suffix: None,
        },
    }
}

fn desktop_min() -> DesktopQueryParams {
    DesktopQueryParams {
        bid_window: "aw-watcher-window_min".into(),
        bid_afk: "aw-watcher-afk_min".into(),
        filter_afk: false,
        always_active_pattern: None,
        base: BaseQueryParams {
            include_audible: false,
            categories: Some(vec![]),
            filter_categories: vec![],
            bid_browsers: vec![],
            bid_browsers_omitted: false,
            bid_stopwatch: None,
            return_variable_suffix: None,
        },
    }
}

fn desktop_no_afk() -> DesktopQueryParams {
    let mut p = desktop_min();
    p.bid_window = "aw-watcher-window_noafk".into();
    p.bid_afk.clear();
    p.base.include_audible = true;
    p.base.bid_browsers = vec!["aw-watcher-web-chrome_noafk".into()];
    p
}

fn desktop_partial() -> DesktopQueryParams {
    let mut p = desktop_min();
    p.bid_window = "aw-watcher-window_".into();
    p.bid_afk = "aw-watcher-afk_".into();
    p.filter_afk = true;
    p
}

fn android_default() -> AndroidQueryParams {
    AndroidQueryParams {
        bid_android: "aw-watcher-android_phone".into(),
        is_ios: false,
        keep_event_timestamps: false,
        base: BaseQueryParams {
            categories: Some(cats_select()),
            ..Default::default()
        },
    }
}

fn android_ios() -> AndroidQueryParams {
    AndroidQueryParams {
        bid_android: "aw-import-screentime_phone".into(),
        is_ios: true,
        keep_event_timestamps: false,
        base: android_default().base,
    }
}

fn android_keep() -> AndroidQueryParams {
    AndroidQueryParams {
        keep_event_timestamps: true,
        ..android_default()
    }
}

fn multi() -> MultiQueryParams {
    let mut host_params = HashMap::new();
    host_params.insert(
        "work-laptop".to_string(),
        HostParamsOverride {
            desktop: Some(DesktopOverride {
                bid_window: Some("aw-watcher-window_custom".into()),
                bid_afk: Some("aw-watcher-afk_custom".into()),
                bid_browsers: Some(vec!["aw-watcher-web-chrome_custom".into()]),
                ..Default::default()
            }),
            android: None,
        },
    );
    host_params.insert(
        "phone".to_string(),
        HostParamsOverride {
            desktop: None,
            android: Some(AndroidOverride {
                bid_android: Some("aw-watcher-android_phone".into()),
                is_ios: None,
            }),
        },
    );
    host_params.insert(
        "tablet".to_string(),
        HostParamsOverride {
            desktop: None,
            android: Some(AndroidOverride {
                bid_android: Some("aw-import-screentime_tablet".into()),
                is_ios: Some(true),
            }),
        },
    );
    MultiQueryParams {
        hosts: vec![
            "work-laptop".into(),
            "worklaptop".into(),
            "phone".into(),
            "tablet".into(),
        ],
        filter_afk: true,
        always_active_pattern: String::new(),
        host_params,
        base: BaseQueryParams {
            categories: Some(cats_semi()),
            filter_categories: fc_work(),
            bid_stopwatch: Some("aw-stopwatch".into()),
            ..Default::default()
        },
    }
}

fn collision_multi() -> MultiQueryParams {
    MultiQueryParams {
        hosts: vec!["a-b".into(), "ab".into(), "a_b".into()],
        filter_afk: true,
        always_active_pattern: String::new(),
        host_params: HashMap::new(),
        base: BaseQueryParams {
            categories: Some(vec![]),
            ..Default::default()
        },
    }
}

fn host_override_edges() -> MultiQueryParams {
    let mut host_params = HashMap::new();
    host_params.insert(
        "emptyandroid".to_string(),
        HostParamsOverride {
            desktop: None,
            android: Some(AndroidOverride {
                bid_android: Some(String::new()),
                is_ios: None,
            }),
        },
    );
    host_params.insert(
        "bothkinds".to_string(),
        HostParamsOverride {
            desktop: Some(DesktopOverride {
                bid_window: Some("aw-watcher-window_bothcustom".into()),
                bid_afk: Some("aw-watcher-afk_bothcustom".into()),
                bid_browsers: None,
                ..Default::default()
            }),
            android: Some(AndroidOverride {
                bid_android: Some("aw-watcher-android_both".into()),
                is_ios: None,
            }),
        },
    );
    MultiQueryParams {
        hosts: vec!["emptyandroid".into(), "bothkinds".into()],
        filter_afk: true,
        always_active_pattern: String::new(),
        host_params,
        base: BaseQueryParams {
            categories: Some(vec![]),
            ..Default::default()
        },
    }
}

fn rich_desktop_override() -> MultiQueryParams {
    let mut host_params = HashMap::new();
    host_params.insert(
        "rich".to_string(),
        HostParamsOverride {
            desktop: Some(DesktopOverride {
                bid_window: Some("aw-watcher-window_richcustom".into()),
                bid_afk: Some("aw-watcher-afk_richcustom".into()),
                bid_browsers: Some(vec!["aw-watcher-web-arc_rich".into()]),
                always_active_pattern: Some("overridepattern".into()),
                categories: Some(vec![(
                    vec!["Override".into()],
                    json!({"type":"regex","regex":"override;regex"}),
                )]),
                filter_categories: Some(vec![vec!["Override".into()]]),
                bid_stopwatch: Some("aw-stopwatch-override".into()),
                return_variable_suffix: Some("custom_suffix".into()),
            }),
            android: None,
        },
    );
    MultiQueryParams {
        hosts: vec!["rich".into()],
        filter_afk: true,
        always_active_pattern: "basepattern".into(),
        host_params,
        base: BaseQueryParams {
            categories: Some(cats_semi()),
            filter_categories: fc_work(),
            bid_stopwatch: Some("aw-stopwatch-base".into()),
            ..Default::default()
        },
    }
}

fn active_sources() -> Vec<ActivityQuerySource> {
    vec![
        ActivityQuerySource {
            bid_window: Some("aw-watcher-window_host".into()),
            bid_afk: Some("aw-watcher-afk_host".into()),
            bid_browsers: vec!["aw-watcher-web-chrome_host".into()],
            ..Default::default()
        },
        ActivityQuerySource {
            bid_android: Some("aw-watcher-android_phone".into()),
            ..Default::default()
        },
        ActivityQuerySource {
            bid_afk: Some("aw-watcher-afk_only".into()),
            ..Default::default()
        },
    ]
}

fn active_options() -> ActivityQueryOptions {
    ActivityQueryOptions {
        filter_afk: Some(true),
        include_audible: true,
        always_active_pattern: Some("zoom".into()),
    }
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

fn main() {
    let escaped_buckets = strings(&[
        "aw-watcher-web-firefox_host\"x",
        "aw-watcher-web-custom_profile",
    ]);
    let regex_all: serde_json::Map<String, Value> = browser_appnames()
        .iter()
        .filter_map(|(name, _)| {
            browser_appname_regex(name).map(|r| (name.to_string(), Value::String(r)))
        })
        .collect();
    let browser_appnames_json: serde_json::Map<String, Value> = browser_appnames()
        .into_iter()
        .map(|(name, apps)| (name.to_string(), json!(apps)))
        .collect();
    let mut active_unfiltered = active_options();
    active_unfiltered.filter_afk = Some(false);
    let mut desktop_empty_always = desktop_min();
    desktop_empty_always.always_active_pattern = Some(String::new());
    desktop_empty_always.filter_afk = true;
    let mut desktop_null_categories = desktop_min();
    desktop_null_categories.base.categories = None;
    desktop_null_categories.base.filter_categories = vec![];
    let mut desktop_no_browser_property = desktop_min();
    desktop_no_browser_property.base.bid_browsers_omitted = true;
    let mut desktop_empty_strings = desktop_min();
    desktop_empty_strings.bid_window = "w".into();
    desktop_empty_strings.bid_afk = "a".into();
    desktop_empty_strings.filter_afk = true;
    desktop_empty_strings.base.categories = None;
    desktop_empty_strings.base.bid_stopwatch = Some(String::new());
    desktop_empty_strings.base.return_variable_suffix = Some(String::new());
    let mut desktop_two_chromes = desktop_min();
    desktop_two_chromes.bid_window = "w".into();
    desktop_two_chromes.bid_afk = "a".into();
    desktop_two_chromes.filter_afk = true;
    desktop_two_chromes.base.categories = None;
    desktop_two_chromes.base.bid_browsers =
        strings(&["aw-watcher-web-chrome-a", "aw-watcher-web-chrome-b"]);
    let zero_host_multi = MultiQueryParams {
        hosts: vec![],
        filter_afk: true,
        always_active_pattern: String::new(),
        host_params: HashMap::new(),
        base: BaseQueryParams {
            categories: Some(vec![]),
            ..Default::default()
        },
    };
    let empty_id_sources = vec![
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

    let out = json!({
        "split_simple": querystr_to_array("events = query_bucket(\"aw-watcher-window_host\"); RETURN = {\"events\": events};"),
        "split_semicolon_string": querystr_to_array("events = categorize(events, [[\"Work\", {\"type\": \"regex\", \"regex\": \"foo;bar\"}]]);") ,
        "split_escaped_quotes": querystr_to_array("x = \"say \\\"hello;world\\\"\"; RETURN = x;"),
        "split_backslash_outside_string": querystr_to_array("x = foo\\;bar; y = 1;"),
        "split_escaped_backslash_before_quote": querystr_to_array("a = \"x\\\\\";\"; b = 2;"),
        "canonical_desktop_empty_strings": canonical_events(CanonicalQueryParams::Desktop(&desktop_empty_strings)),
        "canonical_desktop_two_chromes": canonical_events(CanonicalQueryParams::Desktop(&desktop_two_chromes)),
        "multidevice_query_zero_hosts": multidevice_query(&zero_host_multi),
        "active_duration_empty_ids": active_duration_query(&empty_id_sources, &ActivityQueryOptions::default()),
        "safe_hostname": safe_hostname("work-laptop.local_9$"),
        "browser_appnames": browser_appnames_json,
        "regex_chrome_default": browser_appname_regex("chrome"),
        "regex_chrome_no_arc": chrome_appname_regex(&["arc"]),
        "regex_chrome_no_arc_dia_helium": chrome_appname_regex(&["arc", "dia", "helium"]),
        "regex_all": regex_all,
        "canonical_desktop_full": canonical_events(CanonicalQueryParams::Desktop(&desktop_base())),
        "canonical_desktop_min": canonical_events(CanonicalQueryParams::Desktop(&desktop_min())),
        "canonical_desktop_noafk": canonical_events(CanonicalQueryParams::Desktop(&desktop_no_afk())),
        "canonical_desktop_partial": canonical_events(CanonicalQueryParams::Desktop(&desktop_partial())),
        "canonical_desktop_empty_always": canonical_events(CanonicalQueryParams::Desktop(&desktop_empty_always)),
        "canonical_desktop_null_categories": canonical_events(CanonicalQueryParams::Desktop(&desktop_null_categories)),
        "canonical_desktop_no_browser_property": canonical_events(CanonicalQueryParams::Desktop(&desktop_no_browser_property)),
        "canonical_android_default": canonical_events(CanonicalQueryParams::Android(&android_default())),
        "canonical_android_ios": canonical_events(CanonicalQueryParams::Android(&android_ios())),
        "canonical_android_keep": canonical_events(CanonicalQueryParams::Android(&android_keep())),
        "full_desktop_matrix": full_desktop_query(&desktop_base()),
        "full_desktop_min": full_desktop_query(&desktop_min()),
        "multidevice_events_mixed": canonical_multidevice_events(&multi(), true),
        "multidevice_query_mixed": multidevice_query(&multi()),
        "multidevice_query_collision": multidevice_query(&collision_multi()),
        "multidevice_query_host_override_edges": multidevice_query(&host_override_edges()),
        "multidevice_query_rich_desktop_override": multidevice_query(&rich_desktop_override()),
        "editor_activity": editor_activity_query(&strings(&["aw-watcher-vim_host", "aw-watcher-vscode_host\"x"]), 7),
        "activity": activity_query(&strings(&["aw-watcher-afk_a", "aw-watcher-afk_b\"x"])),
        "active_duration": active_duration_query(&active_sources(), &active_options()),
        "active_duration_unfiltered": active_duration_query(&active_sources(), &active_unfiltered),
        "activity_android": activity_query_android("aw-watcher-android_\"x\""),
        "multidevice_activity": multidevice_activity_query(&strings(&["aw-watcher-afk_a"]), &strings(&["aw-watcher-android_b"])),
        "analysis_context": analysis_context_query(&desktop_base()),
        "category_desktop": category_query(CategoryQueryParams::Desktop(&desktop_base())),
        "category_multi": category_query(CategoryQueryParams::Multi(&multi())),
        "category_android": category_query(CategoryQueryParams::Android(&android_default())),
        "category_ios": category_query(CategoryQueryParams::Android(&android_ios())),
        "browser_only": browser_only_query(&escaped_buckets),
        "android_browser_known": android_browser_query("aw-watcher-android_device", &strings(&["aw-watcher-web-firefox", "aw-watcher-web-brave"]), vec![], vec![], false),
        "android_browser_profiles_custom": android_browser_query(
            "aw-watcher-android_device",
            &strings(&[
                "aw-watcher-web-firefox_profile1",
                "aw-watcher-web-firefox_profile2",
                "aw-watcher-web-firefox-synced-from-phone",
                "aw-watcher-web-personal_phone",
                "aw-watcher-web-arc_phone",
            ]),
            cats_semi(),
            fc_work(),
            false,
        ),
        "android_browser_ios": android_browser_query("aw-import-screentime_device", &strings(&["aw-watcher-web-chrome"]), cats_semi(), fc_work(), true),
        "browser_search": browser_search_query(&escaped_buckets, "github\\.com/foo;bar \"quoted\""),
        "browser_search_empty": browser_search_query(&[], "github\\.com"),
        "screentime_names": screentime_names_query(&strings(&["aw-import-screentime_a", "aw-import-screentime_b\"x"])),
        "app_android": app_query("aw-watcher-android_device", cats_semi(), fc_work(), false, DEFAULT_LIMIT),
        "app_ios_limit7": app_query("aw-import-screentime_device", cats_select(), vec![], true, 7),
    });
    println!("{out}");
}
