pub mod activity;
pub mod ai_summary;
pub mod alerts;
pub mod billing;
pub mod bucket_detail;
pub mod buckets;
pub mod category_builder;
pub mod dev;
pub mod event_editor;
pub mod event_editor_datetime;
pub mod graph;
pub mod home;
pub mod not_found;
pub mod notifications;
pub mod query;
pub mod report;
pub mod search;
pub mod settings;
pub mod stopwatch;
pub mod timeline;
pub mod timespiral;
pub mod trends;
pub mod work_report;

use rune::{Cx, El};

use crate::AppState;
use crate::routes::Route;
use crate::theme::AwTheme;

#[derive(Default)]
pub struct PageStates {
    pub home: home::State,
    pub activity: activity::State,
    pub buckets: buckets::State,
    pub bucket_detail: bucket_detail::State,
    pub timeline: timeline::State,
    pub trends: trends::State,
    pub report: report::State,
    pub query: query::State,
    pub alerts: alerts::State,
    pub timespiral: timespiral::State,
    pub settings: settings::State,
    pub category_builder: category_builder::State,
    pub stopwatch: stopwatch::State,
    pub work_report: work_report::State,
    pub billing: billing::State,
    pub ai_summary: ai_summary::State,
    pub search: search::State,
    pub graph: graph::State,
    pub dev: dev::State,
    pub notifications: notifications::State,
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>, t: AwTheme) -> El {
    match &s.route {
        Route::Home => home::view(s, cx, t),
        Route::Activity { .. } => activity::view(s, cx, t),
        Route::Buckets => buckets::view(s, cx, t),
        Route::Bucket { .. } => bucket_detail::view(s, cx, t),
        Route::Timeline => timeline::view(s, cx, t),
        Route::Trends { .. } => trends::view(s, cx, t),
        Route::Report => report::view(s, cx, t),
        Route::Query { .. } => query::view(s, cx, t),
        Route::Alerts => alerts::view(s, cx, t),
        Route::Timespiral => timespiral::view(s, cx, t),
        Route::Settings { .. } => settings::view(s, cx, t),
        Route::CategoryBuilder => category_builder::view(s, cx, t),
        Route::Stopwatch => stopwatch::view(s, cx, t),
        Route::WorkReport => work_report::view(s, cx, t),
        Route::Billing => billing::view(s, cx, t),
        Route::AISummary => ai_summary::view(s, cx, t),
        Route::Search => search::view(s, cx, t),
        Route::Graph => graph::view(s, cx, t),
        Route::Dev => dev::view(s, cx, t),
        Route::NotFound { path } => not_found::view(s, cx, t, path),
    }
}
