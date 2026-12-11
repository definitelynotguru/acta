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
    Query,
    Alerts,
    Timespiral,
    Settings {
        group: SettingsGroup,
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

impl Route {
    pub fn path(&self) -> String {
        match self {
            Self::Home => "/home".into(),
            Self::Activity {
                host,
                period_length,
                date,
                view_id,
            } => {
                let mut path = format!("/activity/{host}");
                if let Some(period) = period_length {
                    path.push('/');
                    path.push_str(period);
                }
                if let Some(date) = date {
                    path.push('/');
                    path.push_str(date);
                }
                if let Some(view) = view_id {
                    path.push_str("/view/");
                    path.push_str(view);
                }
                path
            }
            Self::Buckets => "/buckets".into(),
            Self::Bucket { id } => format!("/buckets/{id}"),
            Self::Timeline => "/timeline".into(),
            Self::Trends { host: None } => "/trends".into(),
            Self::Trends { host: Some(host) } => format!("/trends/{host}"),
            Self::Report => "/report".into(),
            Self::Query => "/query".into(),
            Self::Alerts => "/alerts".into(),
            Self::Timespiral => "/timespiral".into(),
            Self::Settings { group } => format!("/settings/{}", group.slug()),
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
            Self::Query => "Query Explorer",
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
