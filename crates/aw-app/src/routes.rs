#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsGroup {
    General,
    Appearance,
    Categorization,
    Privacy,
    Developer,
    Notifications,
}

impl SettingsGroup {
    pub fn slug(&self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Appearance => "appearance",
            Self::Categorization => "categorization",
            Self::Privacy => "privacy",
            Self::Developer => "developer",
            Self::Notifications => "notifications",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    Home,
    Activity {
        host: String,
        period_length: Option<String>,
        date: Option<String>,
        view_id: Option<String>,
        category: Option<String>,
    },
    Buckets,
    Bucket {
        id: String,
    },
    Timeline,
    Trends {
        host: Option<String>,
    },
    Report,
    Query {
        query: Option<String>,
    },
    Alerts,
    Timespiral,
    Settings {
        group: SettingsGroup,
        builder_open: bool,
    },
    CategoryBuilder,
    Stopwatch,
    WorkReport,
    Billing,
    AISummary,
    Search,
    Graph,
    Dev,
    NotFound {
        path: String,
    },
}

fn encode_segment(segment: &str) -> String {
    crate::model::encode_uri_component(segment)
}

impl Route {
    pub fn path(&self) -> String {
        match self {
            Self::Home => "/home".into(),
            Self::Activity {
                host,
                period_length,
                date,
                view_id,
                category,
            } => {
                let mut path = format!("/activity/{}", encode_segment(host));
                if let Some(period) = period_length {
                    path.push('/');
                    path.push_str(&encode_segment(period));
                }
                if let Some(date) = date {
                    path.push('/');
                    path.push_str(&encode_segment(date));
                }
                if let Some(view) = view_id {
                    path.push_str("/view/");
                    path.push_str(&encode_segment(view));
                }
                if let Some(category) = category {
                    path.push_str("?category=");
                    path.push_str(
                        &url::form_urlencoded::byte_serialize(category.as_bytes())
                            .collect::<String>(),
                    );
                }
                path
            }
            Self::Buckets => "/buckets".into(),
            Self::Bucket { id } => format!("/buckets/{}", encode_segment(id)),
            Self::Timeline => "/timeline".into(),
            Self::Trends { host: None } => "/trends".into(),
            Self::Trends { host: Some(host) } => format!("/trends/{}", encode_segment(host)),
            Self::Report => "/report".into(),
            Self::Query { query } => query.as_ref().map_or_else(
                || "/query".into(),
                |query| {
                    format!(
                        "/query?q={}",
                        url::form_urlencoded::byte_serialize(query.as_bytes()).collect::<String>()
                    )
                },
            ),
            Self::Alerts => "/alerts".into(),
            Self::Timespiral => "/timespiral".into(),
            Self::Settings {
                group,
                builder_open,
            } => {
                let mut path = format!("/settings/{}", group.slug());
                if *builder_open {
                    path.push_str("?builder=open");
                }
                path
            }
            Self::CategoryBuilder => "/category-builder".into(),
            Self::Stopwatch => "/stopwatch".into(),
            Self::WorkReport => "/work-report".into(),
            Self::Billing => "/billing".into(),
            Self::AISummary => "/analysis/activity".into(),
            Self::Search => "/search".into(),
            Self::Graph => "/graph".into(),
            Self::Dev => "/dev".into(),
            Self::NotFound { path } => path.clone(),
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Activity { .. } => "Activity",
            Self::Buckets | Self::Bucket { .. } => "Raw Data",
            Self::Timeline => "Timeline",
            Self::Trends { .. } => "Trends",
            Self::Report => "Report",
            Self::Query { .. } => "Query Explorer",
            Self::Alerts => "Alerts",
            Self::Timespiral => "Timespiral",
            Self::Settings { .. } => "Settings",
            Self::CategoryBuilder => "Category Builder",
            Self::Stopwatch => "Stopwatch",
            Self::WorkReport => "Work Report",
            Self::Billing => "Billing",
            Self::AISummary => "AI Summary",
            Self::Search => "Search",
            Self::Graph => "Graph",
            Self::Dev => "Dev",
            Self::NotFound { .. } => "Not Found",
        }
    }
}

impl Default for Route {
    fn default() -> Self {
        Self::Home
    }
}

fn decode_segment(segment: &str) -> String {
    crate::model::percent_decode(segment)
}

fn query_param(query_string: &str, key: &str) -> Option<String> {
    url::form_urlencoded::parse(query_string.as_bytes())
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.into_owned())
}

pub fn parse_route(path: &str) -> Route {
    let without_fragment = path.split('#').next().unwrap_or(path);
    let (path, query_string) = without_fragment
        .split_once('?')
        .map_or((without_fragment, None), |(path, query)| {
            (path, Some(query))
        });
    let path = path.trim_end_matches('/');
    if path.is_empty() || path == "/" {
        return Route::Home;
    }

    match path {
        "/home" => return Route::Home,
        "/buckets" => return Route::Buckets,
        "/timeline" => return Route::Timeline,
        "/trends" => return Route::Trends { host: None },
        "/report" => return Route::Report,
        "/query" => {
            return Route::Query {
                query: query_string.and_then(|query| query_param(query, "q")),
            };
        }
        "/alerts" => return Route::Alerts,
        "/timespiral" => return Route::Timespiral,
        "/settings" => {
            return Route::Settings {
                group: SettingsGroup::General,
                builder_open: false,
            };
        }
        "/category-builder" | "/settings/category-builder" => return Route::CategoryBuilder,
        "/stopwatch" => return Route::Stopwatch,
        "/work-report" => return Route::WorkReport,
        "/billing" => return Route::Billing,
        "/analysis/activity" => return Route::AISummary,
        "/search" => return Route::Search,
        "/graph" => return Route::Graph,
        "/dev" => return Route::Dev,
        _ => {}
    }

    if let Some(rest) = path.strip_prefix("/activity/") {
        let parts = rest.split('/').collect::<Vec<_>>();
        if parts.is_empty() || parts[0].is_empty() {
            return Route::NotFound {
                path: path.to_string(),
            };
        }
        let host = decode_segment(parts[0]);
        let mut index = 1;
        let mut period_length = None;
        let mut date = None;
        let mut view_id = None;
        if index < parts.len() && parts[index] != "view" && !parts[index].is_empty() {
            period_length = Some(decode_segment(parts[index]));
            index += 1;
        }
        if index < parts.len() && parts[index] != "view" && !parts[index].is_empty() {
            date = Some(decode_segment(parts[index]));
            index += 1;
        }
        if index < parts.len() && parts[index] == "view" {
            index += 1;
            if index < parts.len() && !parts[index].is_empty() {
                view_id = Some(decode_segment(parts[index]));
                index += 1;
            }
        }
        if index == parts.len() || (index + 1 == parts.len() && parts[index].is_empty()) {
            return Route::Activity {
                host,
                period_length,
                date,
                view_id,
                category: query_string.and_then(|query| query_param(query, "category")),
            };
        }
        return Route::NotFound {
            path: path.to_string(),
        };
    }

    if let Some(id) = path.strip_prefix("/buckets/") {
        if !id.is_empty() && !id.contains('/') {
            return Route::Bucket {
                id: decode_segment(id),
            };
        }
    }
    if let Some(host) = path.strip_prefix("/trends/") {
        if !host.is_empty() && !host.contains('/') {
            return Route::Trends {
                host: Some(decode_segment(host)),
            };
        }
    }
    if let Some(group) = path.strip_prefix("/settings/") {
        let group = match group {
            "general" => Some(SettingsGroup::General),
            "appearance" => Some(SettingsGroup::Appearance),
            "categorization" => Some(SettingsGroup::Categorization),
            "privacy" => Some(SettingsGroup::Privacy),
            "developer" => Some(SettingsGroup::Developer),
            "notifications" => Some(SettingsGroup::Notifications),
            _ => None,
        };
        if let Some(group) = group {
            return Route::Settings {
                group,
                builder_open: query_string
                    .and_then(|query| query_param(query, "builder"))
                    .as_deref()
                    == Some("open"),
            };
        }
    }

    Route::NotFound {
        path: path.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::{Route, SettingsGroup, parse_route};

    #[test]
    fn parse_upstream_paths() {
        assert_eq!(parse_route("/home"), Route::Home);
        assert_eq!(parse_route("/timeline"), Route::Timeline);
        assert_eq!(
            parse_route("/settings/privacy"),
            Route::Settings {
                group: SettingsGroup::Privacy,
                builder_open: false,
            }
        );
        assert_eq!(
            parse_route("/settings/category-builder"),
            Route::CategoryBuilder
        );
        assert_eq!(
            parse_route("/trends/host%20one"),
            Route::Trends {
                host: Some("host one".into())
            }
        );
    }

    #[test]
    fn activity_and_bucket_paths_percent_encode_dynamic_segments() {
        assert_eq!(
            Route::Activity {
                host: "host one".into(),
                period_length: None,
                date: None,
                view_id: Some("view one".into()),
                category: None,
            }
            .path(),
            "/activity/host%20one/view/view%20one"
        );
        assert_eq!(
            Route::Bucket {
                id: "bucket id".into()
            }
            .path(),
            "/buckets/bucket%20id"
        );
        assert_eq!(
            Route::Trends {
                host: Some("host one".into())
            }
            .path(),
            "/trends/host%20one"
        );
    }

    #[test]
    fn query_route_preserves_and_roundtrips_q_parameter() {
        assert_eq!(
            parse_route("/query?q=RETURN%20%3D%20%5B%5D%3B"),
            Route::Query {
                query: Some("RETURN = [];".into())
            }
        );
        assert_eq!(
            Route::Query {
                query: Some("RETURN = [];".into())
            }
            .path(),
            "/query?q=RETURN+%3D+%5B%5D%3B"
        );
        assert_eq!(parse_route("/query"), Route::Query { query: None });
    }

    #[test]
    fn activity_category_query_roundtrips_browser_format() {
        let route = parse_route("/activity/host/day/2026-12-10?category=Work%3EEmail");
        assert_eq!(
            route,
            Route::Activity {
                host: "host".into(),
                period_length: Some("day".into()),
                date: Some("2026-12-10".into()),
                view_id: None,
                category: Some("Work>Email".into()),
            }
        );
        assert_eq!(
            route.path(),
            "/activity/host/day/2026-12-10?category=Work%3EEmail"
        );
    }

    #[test]
    fn settings_builder_deep_link_roundtrips() {
        let route = parse_route("/settings/categorization?builder=open");
        assert_eq!(
            route,
            Route::Settings {
                group: SettingsGroup::Categorization,
                builder_open: true,
            }
        );
        assert_eq!(route.path(), "/settings/categorization?builder=open");
        assert_eq!(
            parse_route("/settings/categorization"),
            Route::Settings {
                group: SettingsGroup::Categorization,
                builder_open: false,
            }
        );
    }

    #[test]
    fn parse_activity_and_landing_paths() {
        assert_eq!(
            parse_route("/activity/host%20one/view/"),
            Route::Activity {
                host: "host one".into(),
                period_length: None,
                date: None,
                view_id: None,
                category: None,
            }
        );
        assert_eq!(
            parse_route("/activity/host/day/2026-12-10/view/custom"),
            Route::Activity {
                host: "host".into(),
                period_length: Some("day".into()),
                date: Some("2026-12-10".into()),
                view_id: Some("custom".into()),
                category: None,
            }
        );
    }
}
