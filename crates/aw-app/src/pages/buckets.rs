pub mod util;

use std::collections::HashMap;
use std::path::PathBuf;

use crate::theme::awtype as type_;
use aw_models::{Bucket, Event};
use rune::{
    Color, Cursor, Cx, El, Icon, Latest, ScrollSpec, Tx, col, el, hairline, icon, row, spacer, text,
};
use rune_kit::Spinner;

use crate::AppState;
use crate::routes::Route;
use crate::shell::{page_card, page_title, section_title};
use crate::ui;
use crate::theme::AwTheme;

use util::{compact_relative_time, friendly_time, is_recent, sorted_buckets};

const ROW_H: f32 = 35.8;
const CARD_PAD: f32 = 8.0;

static DESKTOP: Icon = Icon::svg(
    "desktop",
    r#"<svg viewBox="0 0 576 512"><path d="M528 0c26.5 0 48 21.5 48 48v320c0 26.5-21.5 48-48 48h-192l16 48h72c13.3 0 24 10.7 24 24s-10.7 24-24 24h-272c-13.3 0-24-10.7-24-24s10.7-24 24-24h72l16-48h-192c-26.5 0-48-21.5-48-48v-320c0-26.5 21.5-48 48-48h480zM512 352v-288h-448v288h448z" fill="currentColor"/></svg>"#,
);
static MOBILE: Icon = Icon::svg(
    "mobile",
    r#"<svg viewBox="0 0 320 512"><path d="M272 0c26.5 0 48 21.5 48 48v416c0 26.5-21.5 48-48 48h-224c-26.5 0-48-21.5-48-48v-416c0-26.5 21.5-48 48-48h224zM160 480c17.7 0 32-14.3 32-32s-14.3-32-32-32-32 14.3-32 32 14.3 32 32 32z" fill="currentColor"/></svg>"#,
);
static QUESTION: Icon = Icon::svg(
    "question",
    r#"<svg viewBox="0 0 384 512"><path d="M202 0c84.9 0 175.5 66.3 175.5 153.6 0 116-125.3 117.8-125.3 160.6v5.8c0 13.3-10.7 24-24 24h-72.5c-13.3 0-24-10.7-24-24v-9.8c0-61.8 46.9-86.5 82.3-106.4 30.4-17 49-28.6 49-51.2 0-29.8-38.1-49.6-68.8-49.6-39.1 0-57.7 18.1-82.8 49.4-8.1 10.2-22.9 12-33.3 4.1l-43.1-32.7c-10.3-7.8-12.5-22.3-5.2-32.9 40.6-58.3 92.3-91 172.1-91zM192 373.5c38.2 0 69.3 31.1 69.3 69.3 0 38.2-31.1 69.3-69.3 69.3s-69.3-31.1-69.3-69.3c0-38.2 31.1-69.3 69.3-69.3z" fill="currentColor"/></svg>"#,
);
static ELLIPSIS_V: Icon = Icon::svg(
    "ellipsis-v",
    r#"<svg viewBox="0 0 192 512"><path d="M96 184c39.8 0 72 32.2 72 72s-32.2 72-72 72-72-32.2-72-72 32.2-72 72-72zM24 80c0-39.8 32.2-72 72-72s72 32.2 72 72-32.2 72-72 72-72-32.2-72-72zM24 432c0-39.8 32.2-72 72-72s72 32.2 72 72-32.2 72-72 72-72-32.2-72-72z" fill="currentColor"/></svg>"#,
);
static DOWNLOAD: Icon = Icon::svg(
    "download",
    r#"<svg viewBox="0 0 512 512"><path d="M216 0h80c13.3 0 24 10.7 24 24v168h87.7c17.8 0 26.7 21.5 14.1 34.1l-152.1 152.2c-7.5 7.5-19.8 7.5-27.3 0l-152.3-152.2c-12.6-12.6-3.7-34.1 14.1-34.1h87.8v-168c0-13.3 10.7-24 24-24zM512 376v112c0 13.3-10.7 24-24 24h-464c-13.3 0-24-10.7-24-24v-112c0-13.3 10.7-24 24-24h146.7l49 49c20.1 20.1 52.5 20.1 72.6 0l49-49h146.7c13.3 0 24 10.7 24 24zM388 464c0-11-9-20-20-20s-20 9-20 20 9 20 20 20 20-9 20-20zM452 464c0-11-9-20-20-20s-20 9-20 20 9 20 20 20 20-9 20-20z" fill="currentColor"/></svg>"#,
);
static TRASH: Icon = Icon::svg(
    "trash",
    r#"<svg viewBox="0 0 448 512"><path d="M432 32c8.8 0 16 7.2 16 16v32c0 8.8-7.2 16-16 16h-416c-8.8 0-16-7.2-16-16v-32c0-8.8 7.2-16 16-16h120l9.4-18.7c3.6-7.3 13.1-13.3 21.3-13.3h0.1 114.3 0c8.2 0 17.8 6 21.5 13.3l9.4 18.7h120zM53.2 467l-21.2-339h384l-21.2 339c-1.6 24.8-23 45-47.9 45h-245.8c-24.9 0-46.3-20.2-47.9-45z" fill="currentColor"/></svg>"#,
);
static EXCLAMATION_TRIANGLE: Icon = Icon::svg(
    "exclamation-triangle",
    r#"<svg viewBox="0 0 576 512"><path d="M569.5 440c18.5 32-4.7 72-41.6 72h-479.9c-36.9 0-60-40.1-41.6-72l239.9-416c18.5-32 64.7-32 83.2 0zM288 354c-25.4 0-46 20.6-46 46s20.6 46 46 46 46-20.6 46-46-20.6-46-46-46zM244.3 188.7l7.4 136c0.3 6.4 5.6 11.3 12 11.3h48.5c6.4 0 11.6-5 12-11.3l7.4-136c0.4-6.9-5.1-12.7-12-12.7h-63.4c-6.9 0-12.4 5.8-12 12.7z" fill="currentColor"/></svg>"#,
);
static CHECK: Icon = Icon::svg(
    "check",
    r#"<svg viewBox="0 0 512 512"><path d="M173.9 439.4l-166.4-166.4c-10-10-10-26.2 0-36.2l36.2-36.2c10-10 26.2-10 36.2 0l112.1 112.1 240.1-240.1c10-10 26.2-10 36.2 0l36.2 36.2c10 10 10 26.2 0 36.2l-294.4 294.4c-10 10-26.2 10-36.2 0z" fill="currentColor"/></svg>"#,
);
static INFO_CIRCLE: Icon = Icon::svg(
    "info-circle",
    r#"<svg viewBox="0 0 512 512"><path d="M256 8C119 8 8 119.1 8 256c0 137 111 248 248 248s248-111 248-248C504 119.1 393 8 256 8zm0 110c23.2 0 42 18.8 42 42s-18.8 42-42 42-42-18.8-42-42 18.8-42 42-42zm56 254c0 6.6-5.4 12-12 12h-88c-6.6 0-12-5.4-12-12v-24c0-6.6 5.4-12 12-12h12v-64h-12c-6.6 0-12-5.4-12-12v-24c0-6.6 5.4-12 12-12h64c6.6 0 12 5.4 12 12v100h12c6.6 0 12 5.4 12 12v24z" fill="currentColor"/></svg>"#,
);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportKind {
    AllJson,
    BucketJson(String),
    BucketCsv(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportRequest {
    pub server_url: String,
    pub kind: ExportKind,
    pub filename: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportWriteRequest {
    pub filename: String,
    pub path: PathBuf,
    pub contents: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportRequest {
    pub generation: u64,
    pub server_url: String,
    pub path: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeleteRequest {
    Bucket {
        generation: u64,
        server_url: String,
        bucket_id: String,
    },
    Host {
        generation: u64,
        selection_id: u64,
        server_url: String,
        hostname: String,
        bucket_ids: Vec<String>,
        bucket_created: HashMap<String, Option<i64>>,
    },
}

impl DeleteRequest {
    pub fn generation(&self) -> u64 {
        match self {
            Self::Bucket { generation, .. } | Self::Host { generation, .. } => *generation,
        }
    }
}

/// Completion of a destructive bucket mutation. Host deletion carries the
/// acknowledgements that arrived before a later failure: upstream removes
/// those rows from the retry selection instead of deleting them twice.
pub enum DeleteAnswer {
    Bucket(Result<(), String>),
    Host {
        deleted: Vec<String>,
        error: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BucketToolPicker {
    Validate,
    MergeFrom,
    MergeTo,
}

/// Identity of one bucket-events request made by the validation/merge tools.
pub struct BucketToolEventsAnswer {
    pub picker: BucketToolPicker,
    pub generation: u64,
    pub bucket_id: String,
}

pub struct MergeInsertAnswer {
    pub generation: u64,
}

#[derive(Clone, Debug, Default)]
pub struct ValidationAnalysis {
    /// `(first, second)` event indices in the validated bucket's event array.
    pub overlaps: Vec<(usize, usize)>,
    pub duplicates: Vec<(usize, usize)>,
    pub zero_duration: Vec<usize>,
    pub overlap_ms: f64,
    pub overlap_same_data_ms: f64,
}

#[derive(Default)]
pub struct State {
    /// `host:<hostname>` or `bucket:<id>` of the currently open kebab menu.
    pub open_menu: Option<String>,
    pub confirm_delete_bucket: Option<String>,
    /// Local transport error shown in the bucket deletion modal. Upstream
    /// routes this through its global ErrorBoundary; Acta has no page-local
    /// boundary seam, so keeping the modal open with the error preserves the
    /// destructive operation's acknowledgment/failure distinction.
    pub delete_bucket_error: Option<String>,
    pub confirm_delete_host: Option<DeleteHost>,
    pub import_success: bool,
    pub import_error: Option<String>,
    pub importing: bool,
    /// Name shown in the file control while an import selection is active.
    pub import_file_name: Option<String>,
    /// Import generation waiting for the catalogue reload upstream performs
    /// in `onImportFile`'s `finally` before clearing the file input/spinner.
    pub import_waiting_refresh: Option<u64>,
    pub export_error: Option<String>,
    pub exporting: bool,
    /// Count of independent export operations upstream tracks as
    /// `export_inflight`; the card stays busy until every overlapping one ends.
    pub export_inflight: usize,
    /// Transient notice after a file was written, e.g. `Exported aw-buckets-export.json`.
    pub notice: Option<String>,
    /// Background file read + server import. The answer carries the complete
    /// request so central polling can discard answers for superseded picks.
    pub import_loader: Latest<(ImportRequest, Result<(), String>)>,
    /// Independent background server fetches of raw export bodies. Unlike a
    /// single `Latest`, every slot preserves an overlapping operation's answer.
    pub export_loaders: Vec<Latest<(ExportRequest, Result<String, String>)>>,
    /// Independent background writes started after each save dialog answer.
    pub export_write_loaders: Vec<Latest<(ExportWriteRequest, Result<(), String>)>>,
    /// App-loop waker copied onto dynamically created export slots.
    pub export_waker: Option<rune::Waker>,
    /// Background single-bucket or host-wide delete.
    pub delete_loader: Latest<(DeleteRequest, DeleteAnswer)>,
    pub import_generation: u64,
    pub delete_generation: u64,
    /// Identity of the modal selection. A deletion can outlive dismissal, so
    /// its late answer must not close or rewrite a freshly reopened selection.
    pub delete_host_selection_generation: u64,
    /// Acknowledged bucket deletion incarnations, keyed by id with the source
    /// `created` timestamp in milliseconds. This survives cancel/reopen just
    /// like upstream's component-level reconciliation list.
    pub delete_host_deleted_created: HashMap<String, Option<i64>>,

    // Development-only bucket validation/merge tools (upstream `aw-devonly`).
    pub bucket_tools_hidden: bool,
    pub validate_bucket: Option<String>,
    pub validate_events: Option<Vec<Event>>,
    pub validate_loaded: Option<String>,
    pub validate_error: Option<String>,
    pub validate_analysis: Option<ValidationAnalysis>,
    pub validate_open_duplicates: bool,
    pub validate_open_overlaps: bool,
    pub validate_open_zero: bool,
    pub validate_events_loader: Latest<(BucketToolEventsAnswer, Result<Vec<Event>, String>)>,
    pub validate_events_generation: u64,
    pub merge_from: Option<String>,
    pub merge_to: Option<String>,
    pub merge_events_from: Option<Vec<Event>>,
    pub merge_events_to: Option<Vec<Event>>,
    pub merge_loaded_from: Option<String>,
    pub merge_loaded_to: Option<String>,
    pub merge_error_from: Option<String>,
    pub merge_error_to: Option<String>,
    /// `(from index, to index)` pairs, computed only when both selections are
    /// fully loaded, as upstream's `inputsLoaded` gate requires.
    pub merge_overlaps: Option<Vec<(usize, usize)>>,
    pub merge_from_events_loader: Latest<(BucketToolEventsAnswer, Result<Vec<Event>, String>)>,
    pub merge_to_events_loader: Latest<(BucketToolEventsAnswer, Result<Vec<Event>, String>)>,
    pub merge_from_generation: u64,
    pub merge_to_generation: u64,
    pub merge_insert_loader: Latest<(MergeInsertAnswer, Result<(), String>)>,
    pub merge_insert_generation: u64,
    pub merge_insert_busy: bool,
    /// Local mutation error stand-in for upstream's global ErrorBoundary.
    pub merge_insert_error: Option<String>,
}

pub struct DeleteHost {
    pub selection_id: u64,
    pub hostname: String,
    pub bucket_ids: Vec<String>,
    /// Source incarnation timestamps in milliseconds. A recreated bucket with
    /// the same id is a different deletion target and must not be skipped.
    pub bucket_created: HashMap<String, Option<i64>>,
    pub error: Option<String>,
    pub deleting: bool,
}

fn created_millis(bucket: &Bucket) -> Option<i64> {
    bucket.created.map(|created| created.timestamp_millis())
}

fn select_host_buckets_for_delete(
    candidates: Vec<(String, Option<i64>)>,
    acknowledged: &HashMap<String, Option<i64>>,
) -> Vec<String> {
    candidates
        .into_iter()
        .filter(|(bucket_id, created)| {
            acknowledged
                .get(bucket_id)
                .is_some_and(|acknowledged_created| acknowledged_created != created)
                || !acknowledged.contains_key(bucket_id)
        })
        .map(|(bucket_id, _)| bucket_id)
        .collect()
}

fn close_delete_modals(s: &mut AppState) {
    s.pages.buckets.confirm_delete_bucket = None;
    s.pages.buckets.delete_bucket_error = None;
    s.pages.buckets.confirm_delete_host = None;
}

fn menu_item(
    key: String,
    label: String,
    glyph: Option<&'static Icon>,
    danger: bool,
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let color = if danger { t.danger } else { t.text };
    let mut content = row().center_y().gap(6.0);
    if let Some(glyph) = glyph {
        content = content.child(icon(glyph, 13.0).color(color));
    }
    content = content.child(text(label.clone()).font(type_::body()).color(color));
    el().key(key)
        .role("menuitem")
        .label(label.clone())
        .help(label)
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .w_full()
        .min_h(30.0)
        .px(10.0)
        .py(6.0)
        .radius(ui::RADIUS_CONTROL)
        .hover_fill(t.surface_muted)
        .press_fill(t.recess)
        .focus_ring(2.0, 2.0, t.primary)
        .child(content)
        .on_press(on_press)
}

fn menu_panel(key: String, top: f32, t: AwTheme, items: Vec<El>) -> El {
    col()
        .key(key)
        .role("menu")
        .label("Bucket actions")
        .modal(true, |s: &mut AppState| {
            s.pages.buckets.open_menu = None;
        })
        .pin(None, Some(top), Some(4.0), None)
        .w(220.0)
        .py(4.0)
        .px(4.0)
        .radius(ui::RADIUS_OVERLAY)
        .fill(t.surface)
        .border(1.0, t.border)
        .children(items)
}

fn kebab(key: String, menu_id: String, title: String, t: AwTheme) -> El {
    el().key(key)
        .role("button")
        .label(title.clone())
        .help(title)
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .w(28.0)
        .h(28.0)
        .center()
        .radius(ui::RADIUS_CONTROL)
        .fill(Color::TRANSPARENT)
        .hover_fill(t.surface_muted)
        .press_fill(t.recess)
        .focus_ring(2.0, 2.0, t.primary)
        .child(icon(&ELLIPSIS_V, 14.0).color(t.text_muted))
        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
            let state = &mut s.pages.buckets;
            state.open_menu = if state.open_menu.as_deref() == Some(menu_id.as_str()) {
                None
            } else {
                Some(menu_id.clone())
            };
        })
}

struct DeviceGroup {
    /// Upstream `bucketsByDevice` object key: `hostname || device_id`.
    group_key: String,
    hostname: String,
    hostnames: Vec<String>,
    device_id: String,
    device_ids: Vec<String>,
    buckets: Vec<Bucket>,
    last_updated: Option<chrono::DateTime<chrono::Utc>>,
}

fn data_string<'a>(bucket: &'a Bucket, key: &str) -> Option<&'a str> {
    bucket.data.get(key).and_then(|value| value.as_str())
}

fn nonempty(value: &str) -> Option<&str> {
    if value.is_empty() { None } else { Some(value) }
}

fn bucket_last_updated(bucket: &Bucket) -> Option<chrono::DateTime<chrono::Utc>> {
    // Upstream `update_buckets` harmonizes server implementations by using
    // metadata.end when the top-level last_updated field is absent.
    bucket.last_updated.or(bucket.metadata.end)
}

fn unique_preserving_order(values: impl Iterator<Item = String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for value in values {
        if seen.insert(value.clone()) {
            out.push(value);
        }
    }
    out
}

fn uuid_shaped(id: &str) -> bool {
    // Upstream's UUID_RE, without pulling in regex compilation for a tight
    // render path: 8-4-4-4-12 hexadecimal digits, ASCII case-insensitive.
    let bytes = id.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    bytes.iter().enumerate().all(|(index, byte)| {
        if matches!(index, 8 | 13 | 18 | 23) {
            *byte == b'-'
        } else {
            byte.is_ascii_hexdigit()
        }
    })
}

fn group_devices(core: &crate::model::CoreData) -> Vec<DeviceGroup> {
    let mut group_indices: std::collections::HashMap<String, usize> =
        std::collections::HashMap::new();
    let mut groups: Vec<(String, Vec<Bucket>)> = Vec::new();
    // The upstream store keeps buckets ordered by id before grouping. CoreData
    // stores them in a HashMap, so reapply that ordering here rather than
    // letting hash iteration decide hostname/device-id precedence. The vector
    // also preserves first-seen device order for equal timestamps, matching
    // lodash's stable orderBy over the upstream object entries.
    for bucket in sorted_buckets(core.buckets.values()) {
        let key = nonempty(&bucket.hostname)
            .map(str::to_string)
            .or_else(|| {
                data_string(bucket, "device_id")
                    .and_then(nonempty)
                    .map(str::to_string)
            })
            .unwrap_or_else(|| "unknown".to_string());
        let index = *group_indices.entry(key.clone()).or_insert_with(|| {
            groups.push((key.clone(), Vec::new()));
            groups.len() - 1
        });
        groups[index].1.push(bucket.clone());
    }
    let mut devices: Vec<DeviceGroup> = groups
        .into_iter()
        .map(|(group_key, buckets)| {
            let hostnames = unique_preserving_order(buckets.iter().map(|b| {
                nonempty(&b.hostname)
                    .or_else(|| data_string(b, "hostname").and_then(nonempty))
                    .unwrap_or("unknown")
                    .to_string()
            }));
            let device_ids = unique_preserving_order(buckets.iter().map(|b| {
                data_string(b, "device_id")
                    .and_then(nonempty)
                    .or_else(|| nonempty(&b.hostname))
                    .unwrap_or("unknown")
                    .to_string()
            }));
            let hostname_set: std::collections::HashSet<String> =
                hostnames.iter().map(|h| h.to_lowercase()).collect();
            let device_id = device_ids
                .iter()
                .find(|id| uuid_shaped(id))
                .cloned()
                .or_else(|| {
                    device_ids
                        .iter()
                        .find(|id| !hostname_set.contains(&id.to_lowercase()))
                        .cloned()
                })
                .or_else(|| device_ids.first().cloned())
                .unwrap_or_default();
            let last_updated = buckets.iter().filter_map(bucket_last_updated).max();
            DeviceGroup {
                group_key,
                hostname: hostnames
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "unknown".into()),
                hostnames,
                device_id,
                device_ids,
                buckets,
                last_updated,
            }
        })
        .collect();
    // Upstream sorts with lodash `orderBy(..., 'desc')`, whose ordering puts
    // missing timestamps before dated devices in descending order. Dated
    // devices still sort newest first, and Rust's stable sort preserves the
    // id-ordered first-seen device order for exact ties.
    devices.sort_by(
        |left, right| match (left.last_updated, right.last_updated) {
            (None, None) => std::cmp::Ordering::Equal,
            (None, Some(_)) => std::cmp::Ordering::Less,
            (Some(_), None) => std::cmp::Ordering::Greater,
            (Some(left), Some(right)) => right.cmp(&left),
        },
    );
    if let Some(pos) = devices.iter().position(|d| d.group_key == core.hostname) {
        let current = devices.remove(pos);
        devices.insert(0, current);
    }
    devices
}

fn upstream_android_bucket(bucket: &Bucket) -> bool {
    // `bucketsAndroid` in the upstream store. Despite the getter's name, it
    // also treats aw-import-screentime iOS buckets as phone-like availability;
    // Buckets.vue uses that same availability value to choose the mobile icon.
    (bucket._type == "currentwindow" && bucket.id.starts_with("aw-watcher-android"))
        || (bucket._type == "app" && bucket.id.starts_with("aw-import-screentime"))
}

// ---------- BucketValidate/BucketMerge event analysis ----------

fn event_start_ms(event: &Event) -> f64 {
    event.timestamp.timestamp_millis() as f64
}

fn event_duration_ms(event: &Event) -> f64 {
    event
        .duration
        .num_nanoseconds()
        .map(|nanos| nanos as f64 / 1_000_000.0)
        .unwrap_or_else(|| event.duration.num_milliseconds() as f64)
}

fn event_end_ms(event: &Event) -> f64 {
    event_start_ms(event) + event_duration_ms(event)
}

#[derive(Clone, Copy)]
struct EventBound {
    start_ms: f64,
    end_ms: f64,
    index: usize,
}

fn event_bound(index: usize, event: &Event) -> Option<EventBound> {
    let start_ms = event_start_ms(event);
    let end_ms = event_end_ms(event);
    // Upstream drops empty and reversed intervals before the sweep.
    (start_ms < end_ms).then_some(EventBound {
        start_ms,
        end_ms,
        index,
    })
}

fn sorted_bounds(events: &[Event]) -> Vec<EventBound> {
    let mut bounds: Vec<EventBound> = events
        .iter()
        .enumerate()
        .filter_map(|(index, event)| event_bound(index, event))
        .collect();
    bounds.sort_by(|left, right| {
        left.start_ms
            .partial_cmp(&right.start_ms)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    bounds
}

fn bounds_intersect(left: EventBound, right: EventBound) -> bool {
    left.start_ms < left.end_ms
        && right.start_ms < right.end_ms
        && left.start_ms < right.end_ms
        && right.start_ms < left.end_ms
}

fn drop_ended(active: &mut Vec<EventBound>, now_ms: f64) {
    active.retain(|bound| bound.end_ms > now_ms);
}

/// Port of upstream `overlappingEvents`, returning original event indices in
/// the same pair order as the JavaScript sweep. `same_list` selects the
/// self-comparison mode that never pairs an event with itself.
fn overlapping_event_indices(
    events1: &[Event],
    events2: &[Event],
    same_list: bool,
) -> Vec<(usize, usize)> {
    let sorted1 = sorted_bounds(events1);
    let mut overlapping = Vec::new();
    let mut active1: Vec<EventBound> = Vec::new();

    if same_list {
        for current in sorted1 {
            drop_ended(&mut active1, current.start_ms);
            for other in active1.iter().copied() {
                if bounds_intersect(other, current) {
                    overlapping.push((other.index, current.index));
                }
            }
            active1.push(current);
        }
        return overlapping;
    }

    let sorted2 = sorted_bounds(events2);
    let mut active2: Vec<EventBound> = Vec::new();
    let mut i = 0;
    let mut j = 0;
    while i < sorted1.len() || j < sorted2.len() {
        let take_first =
            j >= sorted2.len() || (i < sorted1.len() && sorted1[i].start_ms <= sorted2[j].start_ms);
        let current = if take_first {
            let current = sorted1[i];
            i += 1;
            current
        } else {
            let current = sorted2[j];
            j += 1;
            current
        };

        if take_first {
            drop_ended(&mut active2, current.start_ms);
            for other in active2.iter().copied() {
                if bounds_intersect(current, other) {
                    overlapping.push((current.index, other.index));
                }
            }
            active1.push(current);
        } else {
            drop_ended(&mut active1, current.start_ms);
            for other in active1.iter().copied() {
                if bounds_intersect(current, other) {
                    overlapping.push((other.index, current.index));
                }
            }
            active2.push(current);
        }
    }
    overlapping
}

fn overlap_width_ms(first: &Event, second: &Event) -> f64 {
    let start = event_start_ms(first).max(event_start_ms(second));
    let end = event_end_ms(first).min(event_end_ms(second));
    end - start
}

/// Deep equality with JavaScript's single number type. JSON parsing in the
/// upstream browser has already collapsed integral and floating spellings
/// (`1` and `1.0`) and rounded large integers to IEEE-754 doubles; Rust's
/// serde representation still distinguishes those spellings, so numeric
/// leaves must compare as doubles for lodash-equivalent validation results.
fn json_js_equal(left: &serde_json::Value, right: &serde_json::Value) -> bool {
    use serde_json::Value;
    match (left, right) {
        (Value::Number(left), Value::Number(right)) => left.as_f64() == right.as_f64(),
        (Value::Array(left), Value::Array(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right.iter())
                    .all(|(left, right)| json_js_equal(left, right))
        }
        (Value::Object(left), Value::Object(right)) => {
            left.len() == right.len()
                && left.iter().all(|(key, left_value)| {
                    right
                        .get(key)
                        .is_some_and(|right_value| json_js_equal(left_value, right_value))
                })
        }
        _ => left == right,
    }
}

fn event_data_js_equal(left: &Event, right: &Event) -> bool {
    let left = serde_json::Value::Object(left.data.clone());
    let right = serde_json::Value::Object(right.data.clone());
    json_js_equal(&left, &right)
}

fn analyze_validation_events(events: &[Event]) -> ValidationAnalysis {
    let overlaps = overlapping_event_indices(events, events, true);
    let mut analysis = ValidationAnalysis {
        overlaps,
        ..ValidationAnalysis::default()
    };
    analysis.duplicates = analysis
        .overlaps
        .iter()
        .copied()
        .filter(|(first, second)| {
            let first = &events[*first];
            let second = &events[*second];
            first.timestamp == second.timestamp
                && event_end_ms(first) == event_end_ms(second)
                && event_data_js_equal(first, second)
        })
        .collect();
    analysis.overlap_ms = analysis
        .overlaps
        .iter()
        .map(|(first, second)| overlap_width_ms(&events[*first], &events[*second]))
        .sum();
    analysis.overlap_same_data_ms = analysis
        .overlaps
        .iter()
        .filter(|(first, second)| event_data_js_equal(&events[*first], &events[*second]))
        .map(|(first, second)| overlap_width_ms(&events[*first], &events[*second]))
        .sum();
    analysis.zero_duration = events
        .iter()
        .enumerate()
        .filter_map(|(index, event)| (event.duration == chrono::Duration::zero()).then_some(index))
        .collect();
    analysis
}

fn all_bucket_events(server_url: &str, bucket_id: &str) -> Result<Vec<Event>, String> {
    crate::api::client_for(server_url)?
        .get_events(bucket_id, None, None, None)
        .map_err(|err| err.to_string())
}

fn merge_inputs_loaded(state: &State) -> bool {
    state.merge_from.is_some()
        && state.merge_to.is_some()
        && state.loaded_merge_from_matches()
        && state.loaded_merge_to_matches()
        && state.merge_events_from.is_some()
        && state.merge_events_to.is_some()
}

impl State {
    fn loaded_merge_from_matches(&self) -> bool {
        self.merge_from.is_some() && self.loaded_merge_from_matches_selection()
    }

    fn loaded_merge_from_matches_selection(&self) -> bool {
        self.loaded_from() == self.merge_from.as_deref()
    }

    fn loaded_from(&self) -> Option<&str> {
        self.merge_loaded_from.as_deref()
    }

    fn loaded_merge_to_matches(&self) -> bool {
        self.merge_to.is_some() && self.merge_loaded_to.as_deref() == self.merge_to.as_deref()
    }
}

fn recompute_merge_overlaps(state: &mut State) {
    let overlaps = if merge_inputs_loaded(state) {
        let events_from = state.merge_events_from.as_ref().expect("loaded events");
        let events_to = state.merge_events_to.as_ref().expect("loaded events");
        // The two upstream arrays are distinct request results even when both
        // selections name the same bucket, so this is always cross-list mode.
        Some(overlapping_event_indices(events_from, events_to, false))
    } else {
        None
    };
    state.merge_overlaps = overlaps;
}

fn merge_selection_valid(state: &State) -> bool {
    state.merge_from.is_some()
        && state.merge_to.is_some()
        && state.merge_from != state.merge_to
        && merge_inputs_loaded(state)
        && state
            .merge_overlaps
            .as_ref()
            .is_some_and(|overlaps| overlaps.is_empty())
}

fn start_tool_events_load(s: &mut AppState, picker: BucketToolPicker, bucket_id: String) {
    let (generation, server_url) = {
        let state = &mut s.pages.buckets;
        let generation = match picker {
            BucketToolPicker::Validate => {
                let generation = next_generation(&mut state.validate_events_generation);
                state.validate_events = None;
                state.validate_loaded = None;
                state.validate_error = None;
                state.validate_analysis = None;
                generation
            }
            BucketToolPicker::MergeFrom => {
                let generation = next_generation(&mut state.merge_from_generation);
                state.merge_events_from = None;
                state.merge_loaded_from = None;
                state.merge_error_from = None;
                state.merge_overlaps = None;
                generation
            }
            BucketToolPicker::MergeTo => {
                let generation = next_generation(&mut state.merge_to_generation);
                state.merge_events_to = None;
                state.merge_loaded_to = None;
                state.merge_error_to = None;
                state.merge_overlaps = None;
                generation
            }
        };
        (generation, s.server_url.clone())
    };
    let loader = match picker {
        BucketToolPicker::Validate => &s.pages.buckets.validate_events_loader,
        BucketToolPicker::MergeFrom => &s.pages.buckets.merge_from_events_loader,
        BucketToolPicker::MergeTo => &s.pages.buckets.merge_to_events_loader,
    };
    loader.request(
        (picker, generation, server_url, bucket_id),
        |(picker, generation, server_url, bucket_id)| {
            let result = all_bucket_events(&server_url, &bucket_id);
            (
                BucketToolEventsAnswer {
                    picker,
                    generation,
                    bucket_id,
                },
                result,
            )
        },
    );
}

fn choose_tool_bucket(s: &mut AppState, picker: BucketToolPicker, bucket_id: String) {
    s.pages.buckets.open_menu = None;
    let unchanged = {
        let state = &s.pages.buckets;
        match picker {
            BucketToolPicker::Validate => {
                state.validate_bucket.as_deref() == Some(bucket_id.as_str())
            }
            BucketToolPicker::MergeFrom => state.merge_from.as_deref() == Some(bucket_id.as_str()),
            BucketToolPicker::MergeTo => state.merge_to.as_deref() == Some(bucket_id.as_str()),
        }
    };
    if unchanged {
        return;
    }
    match picker {
        BucketToolPicker::Validate => s.pages.buckets.validate_bucket = Some(bucket_id.clone()),
        BucketToolPicker::MergeFrom => s.pages.buckets.merge_from = Some(bucket_id.clone()),
        BucketToolPicker::MergeTo => s.pages.buckets.merge_to = Some(bucket_id.clone()),
    }
    start_tool_events_load(s, picker, bucket_id);
}

/// Applies one tool events answer. Central polling owns the `Latest::take`
/// side; keeping generation checks here makes late answers testable and safe.
pub(crate) fn apply_tool_events_answer(
    s: &mut AppState,
    answer: BucketToolEventsAnswer,
    result: Result<Vec<Event>, String>,
) {
    let state = &mut s.pages.buckets;
    match answer.picker {
        BucketToolPicker::Validate => {
            if answer.generation != state.validate_events_generation {
                return;
            }
            match result {
                Ok(events) => {
                    state.validate_analysis = Some(analyze_validation_events(&events));
                    state.validate_events = Some(events);
                    state.validate_loaded = Some(answer.bucket_id);
                    state.validate_error = None;
                }
                Err(error) => {
                    state.validate_events = None;
                    state.validate_loaded = None;
                    state.validate_analysis = None;
                    state.validate_error = Some(error);
                }
            }
        }
        BucketToolPicker::MergeFrom => {
            if answer.generation != state.merge_from_generation {
                return;
            }
            match result {
                Ok(events) => {
                    state.merge_events_from = Some(events);
                    state.merge_loaded_from = Some(answer.bucket_id);
                    state.merge_error_from = None;
                }
                Err(error) => {
                    state.merge_events_from = None;
                    state.merge_loaded_from = None;
                    state.merge_error_from = Some(error);
                }
            }
            recompute_merge_overlaps(state);
        }
        BucketToolPicker::MergeTo => {
            if answer.generation != state.merge_to_generation {
                return;
            }
            match result {
                Ok(events) => {
                    state.merge_events_to = Some(events);
                    state.merge_loaded_to = Some(answer.bucket_id);
                    state.merge_error_to = None;
                }
                Err(error) => {
                    state.merge_events_to = None;
                    state.merge_loaded_to = None;
                    state.merge_error_to = Some(error);
                }
            }
            recompute_merge_overlaps(state);
        }
    }
}

fn begin_merge_insert(s: &mut AppState) {
    // BucketMerge.vue has no busy/loading state: every click whose selections
    // currently validate starts an insertion request. `Latest` can only make
    // the newest response authoritative; truly parallel response accounting is
    // the same central scheduler limitation as concurrent imports/exports.
    let ready = merge_selection_valid(&s.pages.buckets);
    if !ready {
        return;
    }
    let (generation, server_url, bucket_to, events) = {
        let state = &mut s.pages.buckets;
        let generation = next_generation(&mut state.merge_insert_generation);
        state.merge_insert_busy = true;
        state.merge_insert_error = None;
        (
            generation,
            s.server_url.clone(),
            state.merge_to.clone().expect("validated merge target"),
            state
                .merge_events_from
                .clone()
                .expect("validated merge events"),
        )
    };
    s.pages.buckets.merge_insert_loader.request(
        (generation, server_url, bucket_to, events),
        |(generation, server_url, bucket_to, events)| {
            let result = crate::api::client_for(&server_url).and_then(|client| {
                client
                    .insert_events(&bucket_to, events)
                    .map_err(|err| err.to_string())
            });
            (MergeInsertAnswer { generation }, result)
        },
    );
}

pub(crate) fn apply_merge_insert_answer(
    s: &mut AppState,
    answer: MergeInsertAnswer,
    result: Result<(), String>,
) {
    if answer.generation != s.pages.buckets.merge_insert_generation {
        return;
    }
    let state = &mut s.pages.buckets;
    state.merge_insert_busy = false;
    // Upstream reports insertion failures through its global ErrorBoundary and
    // leaves the tool selections untouched on success. Acta has no page-local
    // boundary seam, so the error is kept beside the destructive action.
    state.merge_insert_error = result.err();
}

fn run_checks(device: &DeviceGroup) -> Vec<String> {
    let mut messages = Vec::new();
    if device.hostnames.len() > 1 {
        messages.push(format!(
            "Device known by several hostnames: {}",
            // JavaScript array interpolation uses a bare comma with no space.
            device.hostnames.join(",")
        ));
    }
    if device.device_ids.len() > 1 {
        messages.push(format!(
            "Device known by several IDs: {}",
            device.device_ids.join(",")
        ));
    }
    if device.hostnames == ["unknown"] {
        messages.push(
            "Device is a special device, unattributed to a hostname, or not assigned a device ID."
                .to_string(),
        );
    }
    messages
}

fn device_header_height(device: &DeviceGroup) -> f32 {
    // Bootstrap line heights are part of upstream's row positions: body 24px,
    // `.small` 21px, and `.mb-2` 8px.
    let mut height = 24.0 + 21.0;
    if !device.device_id.is_empty() && device.hostname != device.device_id {
        height += 21.0;
    }
    height + 8.0
}

fn device_card(
    s: &AppState,
    compact: bool,
    device: &DeviceGroup,
    core: &crate::model::CoreData,
    t: AwTheme,
) -> El {
    let locale = crate::effective_locale(s);
    let state = &s.pages.buckets;
    let unknown = device.hostname == "unknown";
    let is_current = core.hostname == device.hostname;
    let android = device.buckets.iter().any(upstream_android_bucket);
    let device_glyph = if unknown {
        &QUESTION
    } else if android {
        &MOBILE
    } else {
        &DESKTOP
    };

    // Header
    let mut name_col = col().gap(0.0).child(
        row()
            .center_y()
            .gap(8.0)
            .child(
                text(device.hostname.clone())
                    .font(type_::section())
                    .color(t.text),
            )
            .children(if is_current {
                vec![
                    ui::badge(
                        crate::i18n::tr(&locale, "buckets.thisDevice"),
                        ui::NoticeTone::Info,
                        t,
                    ),
                ]
            } else {
                vec![]
            }),
    );
    if !device.device_id.is_empty() && device.hostname != device.device_id {
        name_col = name_col.child(
            text(format!(
                "{}: {}",
                crate::i18n::tr(&locale, "ui.buckets.id"),
                device.device_id
            ))
            .font(type_::small())
            .color(t.text_muted),
        );
    }
    let has_events = device
        .buckets
        .iter()
        .any(|b| bucket_last_updated(b).is_some());
    if has_events {
        if let Some(updated) = device.last_updated {
            name_col = name_col.child(
                row()
                    .gap(4.0)
                    .child(
                        text(crate::i18n::tr(&locale, "buckets.lastUpdatedInline"))
                            .font(type_::label())
                            .color(t.text_muted),
                    )
                    .child(text(friendly_time(updated)).font(type_::label()).color(
                        if is_recent(updated) {
                            t.success
                        } else {
                            t.text_muted
                        },
                    )),
            );
        }
    } else {
        name_col = name_col.child(
            text(crate::i18n::tr(&locale, "buckets.noEventsYet"))
                .font(type_::label())
                .color(t.text_muted),
        );
    }

    let host_menu_id = format!("host:{}", device.hostname);
    let header = row()
        .w_full()
        .items_start()
        .justify_between()
        .child(
            row()
                .center_y()
                .gap(8.0)
                .child(icon(device_glyph, 18.0).color(t.quiet))
                .child(name_col),
        )
        .child(kebab(
            format!("kebab-host-{}", device.hostname),
            host_menu_id.clone(),
            crate::i18n::interpolate(
                crate::i18n::tr(&locale, "buckets.moreActionsFor"),
                &[("hostname", device.hostname.as_str())],
            ),
            t,
        ));

    let mut card = col()
        .key(format!("device-{}", device.hostname))
        .w_full()
        .padding(CARD_PAD)
        .radius(ui::RADIUS_OVERLAY)
        .fill(if unknown { t.surface_muted } else { t.surface })
        .border(1.0, t.border_light)
        .border_layout()
        .child(header)
        .child(el().h(8.0));

    // Bucket rows
    let rows = sorted_buckets(device.buckets.iter());
    let header_height = device_header_height(device);
    let mut open_menu_top: Option<(String, f32)> = None;
    for (index, bucket) in rows.iter().enumerate() {
        let menu_id = format!("bucket:{}", bucket.id);
        if state.open_menu.as_deref() == Some(menu_id.as_str()) {
            open_menu_top = Some((
                menu_id.clone(),
                CARD_PAD + header_height + index as f32 * ROW_H + ROW_H - 4.0,
            ));
        }
        card = card.child(bucket_row(s, bucket, compact, t));
    }

    // Host-level open menu (top right of the card)
    if state.open_menu.as_deref() == Some(host_menu_id.as_str()) {
        let host = device.hostname.clone();
        let created: HashMap<String, Option<i64>> = device
            .buckets
            .iter()
            .map(|bucket| (bucket.id.clone(), created_millis(bucket)))
            .collect();
        let bucket_count = device.buckets.len();
        let menu = menu_panel(
            format!("menu-host-{host}"),
            CARD_PAD + 28.0,
            t,
            vec![
                menu_item(
                    format!("menu-delete-host-{host}"),
                    crate::i18n::tr(&locale, "buckets.deleteAllForHost").to_string(),
                    Some(&TRASH),
                    true,
                    t,
                    move |s: &mut AppState, _tx: &mut Tx| {
                        s.pages.buckets.open_menu = None;
                        let selection_id =
                            next_generation(&mut s.pages.buckets.delete_host_selection_generation);
                        let candidates: Vec<(String, Option<i64>)> = created
                            .iter()
                            .map(|(id, created)| (id.clone(), *created))
                            .collect();
                        let remaining_ids = select_host_buckets_for_delete(
                            candidates,
                            &s.pages.buckets.delete_host_deleted_created,
                        );
                        s.pages.buckets.confirm_delete_host = Some(DeleteHost {
                            selection_id,
                            hostname: host.clone(),
                            bucket_ids: remaining_ids,
                            bucket_created: created.clone(),
                            error: None,
                            deleting: false,
                        });
                    },
                )
                .help(crate::i18n::interpolate(
                    crate::i18n::tr(&locale, "buckets.deleteAllTitle"),
                    &[
                        ("count", bucket_count.to_string().as_str()),
                        ("hostname", device.hostname.as_str()),
                    ],
                )),
            ],
        );
        card = card.child(menu);
    }

    // Bucket-level open menu, rendered last so it paints above rows.
    if let Some((menu_id, top)) = open_menu_top {
        let bucket_id = menu_id.trim_start_matches("bucket:").to_string();
        let id_for_json = bucket_id.clone();
        let id_for_csv = bucket_id.clone();
        let id_for_delete = bucket_id.clone();
        let menu = menu_panel(
            format!("menu-{bucket_id}"),
            top,
            t,
            vec![
                menu_item(
                    format!("menu-export-json-{bucket_id}"),
                    crate::i18n::tr(&locale, "buckets.exportBucketJson").to_string(),
                    Some(&DOWNLOAD),
                    false,
                    t,
                    move |s: &mut AppState, _tx: &mut Tx| {
                        s.pages.buckets.open_menu = None;
                        let id = id_for_json.clone();
                        start_export(
                            s,
                            format!("aw-bucket-export-{id}.json"),
                            ExportKind::BucketJson(id),
                        );
                    },
                ),
                menu_item(
                    format!("menu-export-csv-{bucket_id}"),
                    crate::i18n::tr(&locale, "buckets.exportEventsCsv").to_string(),
                    Some(&DOWNLOAD),
                    false,
                    t,
                    move |s: &mut AppState, _tx: &mut Tx| {
                        s.pages.buckets.open_menu = None;
                        let id = id_for_csv.clone();
                        start_export(
                            s,
                            format!("aw-events-export-{id}.csv"),
                            ExportKind::BucketCsv(id),
                        );
                    },
                ),
                hairline(t.border_light).w_full().my(2.0),
                menu_item(
                    format!("menu-delete-{bucket_id}"),
                    crate::i18n::tr(&locale, "buckets.deleteBucket").to_string(),
                    Some(&TRASH),
                    true,
                    t,
                    move |s: &mut AppState, _tx: &mut Tx| {
                        s.pages.buckets.open_menu = None;
                        s.pages.buckets.delete_bucket_error = None;
                        s.pages.buckets.confirm_delete_bucket = Some(id_for_delete.clone());
                    },
                ),
            ],
        );
        card = card.child(menu);
    }

    // Warning alerts
    for msg in run_checks(device) {
        card = card.child(
            row()
                .w_full()
                .center_y()
                .mt(8.0)
                .px(8.0)
                .py(4.0)
                .gap(5.0)
                .radius(4.0)
                .fill(t.warning.alpha(0.10))
                .border(1.0, t.warning.alpha(0.35))
                .border_layout()
                .child(icon(&ui::icons::WARNING, 13.0).color(t.warning))
                .child(
                    text(msg)
                        .font(type_::label())
                        .color(t.warning),
                ),
        );
    }

    el().key(format!("device-{}", device.hostname))
        .w_full()
        .pb(16.0)
        .child(card)
}

fn bucket_row(s: &AppState, bucket: &Bucket, compact: bool, t: AwTheme) -> El {
    let locale = crate::effective_locale(s);
    let id = bucket.id.clone();
    let (updated_text, updated_color) = match bucket_last_updated(bucket) {
        Some(ts) => (
            compact_relative_time(ts, &locale, compact),
            if is_recent(ts) {
                t.success
            } else {
                t.quiet
            },
        ),
        None => (
            crate::i18n::tr(&locale, "buckets.noEvents").to_string(),
            t.quiet,
        ),
    };
    let updated = text(updated_text.clone())
        .font(type_::label())
        .color(updated_color);
    // Same underline construction as rune-kit's link control, but kept inline
    // because upstream places the timestamp at the far edge inside the anchor:
    // the kit control's trailing slot does not flex to the right edge.
    let underline_bottom = ((type_::code().line_height - type_::code().size) * 0.5 - 1.0).max(0.0);
    let label_wrap = el()
        .key(format!("link-label-{id}"))
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .a11y_hidden()
        .child(
            text(id.clone())
                .font(type_::code())
                .color(t.text)
                .truncate(),
        )
        .child(
            el().key(format!("link-underline-{id}"))
                .pin(Some(0.0), None, Some(0.0), Some(underline_bottom))
                .h(1.0)
                .fill(t.border)
                .a11y_hidden()
                .group_opacity(0.0, 1.0),
        );
    let menu_id = format!("bucket:{}", bucket.id);
    let link_id = id.clone();
    let link = el()
        .key(format!("link-{id}"))
        .role("link")
        .label(format!("{id} {updated_text}"))
        .help(format!(
            "{}: {}",
            crate::i18n::tr(&locale, "buckets.openBucket"),
            id
        ))
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .hover_group()
        // Upstream `.bucket-link`: the id and timestamp are one anchor with
        // 0.4rem/0.3rem padding; only the kebab is a sibling outside it.
        .px(8.0)
        .py(6.0)
        .radius(ui::RADIUS_CONTROL)
        .focus_ring(2.0, 2.0, t.primary)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(
            row()
                .w_full()
                .center_y()
                .child(label_wrap)
                .child(updated.pl(12.0)),
        )
        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
            s.set_route(Route::Bucket {
                id: link_id.clone(),
            });
        });
    el().key(format!("row-{id}"))
        .w_full()
        .min_h(ROW_H)
        .hover_fill(t.surface_muted)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.border_light)
        .child(row().w_full().center_y().child(link).child(kebab(
            format!("kebab-{menu_id}"),
            menu_id,
            crate::i18n::tr(&locale, "common.more").to_string(),
            t,
        )))
}

fn begin_export_inflight(state: &mut State) {
    state.export_inflight = state.export_inflight.saturating_add(1);
    state.exporting = true;
}

fn finish_export_inflight(state: &mut State) {
    state.export_inflight = state.export_inflight.saturating_sub(1);
    state.exporting = state.export_inflight > 0;
}

fn next_generation(value: &mut u64) -> u64 {
    *value = value.wrapping_add(1);
    if *value == 0 {
        *value = 1;
    }
    *value
}

fn start_export(s: &mut AppState, filename: String, kind: ExportKind) {
    let state = &mut s.pages.buckets;
    begin_export_inflight(state);
    state.export_error = None;
    let request = ExportRequest {
        server_url: s.server_url.clone(),
        kind,
        filename,
    };
    let loader = Latest::default();
    if let Some(waker) = state.export_waker.clone() {
        loader.set_waker(waker);
    }
    loader.request(request, |request| {
        let result = match &request.kind {
            ExportKind::AllJson => util::export_all_json(&request.server_url),
            ExportKind::BucketJson(bucket_id) => {
                util::export_bucket_json(&request.server_url, bucket_id)
            }
            ExportKind::BucketCsv(bucket_id) => {
                util::export_bucket_csv(&request.server_url, bucket_id)
            }
        };
        (request, result)
    });
    state.export_loaders.push(loader);
}

fn start_export_write(s: &mut AppState, request: ExportWriteRequest) {
    let state = &mut s.pages.buckets;
    let loader = Latest::default();
    if let Some(waker) = state.export_waker.clone() {
        loader.set_waker(waker);
    }
    loader.request(request, |request| {
        let result = util::write_file(&request.path, &request.contents);
        (request, result)
    });
    state.export_write_loaders.push(loader);
}

/// Applies one export-fetch answer on the UI thread. A successful answer
/// only opens the save dialog; the potentially large write itself is another
/// `Latest` request started after the user picks a destination.
pub(crate) fn apply_export_answer(
    s: &mut AppState,
    request: ExportRequest,
    result: Result<String, String>,
    tx: &mut Tx,
) {
    let locale = crate::effective_locale(s);
    match result {
        Ok(contents) => {
            let filename = request.filename.clone();
            let options = rune::FileDialogOptions {
                title: crate::i18n::tr(&locale, "common.export").into(),
                file_name: Some(filename.clone()),
                ..Default::default()
            };
            tx.save_file(options, move |s: &mut AppState, answer, _tx| match answer {
                Ok(Some(path)) => start_export_write(
                    s,
                    ExportWriteRequest {
                        filename,
                        path,
                        contents,
                    },
                ),
                Ok(None) => {
                    finish_export_inflight(&mut s.pages.buckets);
                }
                Err(err) => {
                    let locale = crate::effective_locale(s);
                    finish_export_inflight(&mut s.pages.buckets);
                    s.pages.buckets.export_error = Some(crate::i18n::interpolate(
                        crate::i18n::tr(&locale, "buckets.exportFailed"),
                        &[("error", err.to_string().as_str())],
                    ));
                }
            });
        }
        Err(err) => {
            finish_export_inflight(&mut s.pages.buckets);
            s.pages.buckets.export_error = Some(crate::i18n::interpolate(
                crate::i18n::tr(&locale, "buckets.exportFailed"),
                &[("error", err.as_str())],
            ));
        }
    }
}

pub(crate) fn apply_export_write_answer(
    s: &mut AppState,
    request: ExportWriteRequest,
    result: Result<(), String>,
) {
    finish_export_inflight(&mut s.pages.buckets);
    match result {
        Ok(()) => {
            let locale = crate::effective_locale(s);
            s.pages.buckets.notice = Some(crate::i18n::interpolate(
                crate::i18n::tr(&locale, "buckets.exportedFile"),
                &[("filename", request.filename.as_str())],
            ));
        }
        Err(err) => {
            let locale = crate::effective_locale(s);
            s.pages.buckets.export_error = Some(crate::i18n::interpolate(
                crate::i18n::tr(&locale, "buckets.exportFailed"),
                &[("error", err.as_str())],
            ));
        }
    }
}

fn import_file(s: &mut AppState, path: &std::path::Path) {
    let state = &mut s.pages.buckets;
    // Upstream's file input stays live while a prior import is in flight. A
    // newer pick supersedes the UI generation; the server remains the
    // authority for malformed content rather than any local pre-validation.
    let generation = next_generation(&mut state.import_generation);
    state.importing = true;
    state.import_file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::to_string);
    state.import_success = false;
    state.import_error = None;
    let request = ImportRequest {
        generation,
        server_url: s.server_url.clone(),
        path: path.to_path_buf(),
    };
    state.import_loader.request(request, |request| {
        let result = std::fs::read(&request.path)
            .map_err(|err| err.to_string())
            .and_then(|contents| {
                let filename = request
                    .path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("buckets.json");
                util::import_json(&request.server_url, filename, &contents)
            });
        (request, result)
    });
}

pub(crate) fn apply_import_answer(
    s: &mut AppState,
    request: ImportRequest,
    result: Result<(), String>,
) {
    // An import can partially mutate the server even when a newer selection
    // owns the UI. Reconcile the catalogue for every completed attempt, while
    // only the current generation may change notices.
    s.force_refresh = true;
    if request.generation != s.pages.buckets.import_generation {
        return;
    }
    let locale = crate::effective_locale(s);
    let state = &mut s.pages.buckets;
    // Upstream's `finally` awaits `bucketsStore.loadBuckets()` before clearing
    // the file input. Keep the spinner/file visible until the central core
    // refresh triggered above settles, whether that refresh succeeds or fails.
    state.import_waiting_refresh = Some(request.generation);
    match result {
        Ok(()) => {
            state.import_success = true;
        }
        Err(err) => {
            // Upstream falls back to its localized generic copy only when the
            // server response carries no message; the worker marks exactly
            // that case with the untranslated sentinel.
            state.import_error = Some(if err == util::IMPORT_FAILED_GENERIC {
                crate::i18n::tr(&locale, "buckets.importFailedGeneric").to_string()
            } else {
                err
            });
        }
    }
}

pub(crate) fn finish_import_after_core_refresh(s: &mut AppState) {
    let state = &mut s.pages.buckets;
    let Some(waiting_generation) = state.import_waiting_refresh.take() else {
        return;
    };
    // A newer pick owns the input. Its own completed request will register a
    // fresh wait; an older refresh must not clear its file or spinner early.
    if waiting_generation == state.import_generation {
        state.importing = false;
        state.import_file_name = None;
    }
}

fn delete_host_sequential(server_url: &str, bucket_ids: &[String]) -> DeleteAnswer {
    let mut deleted = Vec::new();
    for bucket_id in bucket_ids {
        match util::delete_bucket(server_url, bucket_id) {
            Ok(()) => deleted.push(bucket_id.clone()),
            // Upstream's awaited loop rejects at the first failed DELETE: later
            // buckets are not attempted, while prior acknowledgements remain
            // removed from the retry selection.
            Err(error) => {
                return DeleteAnswer::Host {
                    deleted,
                    error: Some(error),
                };
            }
        }
    }
    DeleteAnswer::Host {
        deleted,
        error: None,
    }
}

fn start_delete_mutation(s: &mut AppState, request: DeleteRequest) {
    s.pages.buckets.delete_loader.request(request, |request| {
        let answer = match &request {
            DeleteRequest::Bucket {
                server_url,
                bucket_id,
                ..
            } => DeleteAnswer::Bucket(util::delete_bucket(server_url, bucket_id)),
            DeleteRequest::Host {
                server_url,
                bucket_ids,
                ..
            } => delete_host_sequential(server_url, bucket_ids),
        };
        (request, answer)
    });
}

fn begin_delete_bucket(s: &mut AppState, bucket_id: String) {
    if s.pages.buckets.delete_loader.is_busy() {
        return;
    }
    s.pages.buckets.delete_bucket_error = None;
    let generation = next_generation(&mut s.pages.buckets.delete_generation);
    start_delete_mutation(
        s,
        DeleteRequest::Bucket {
            generation,
            server_url: s.server_url.clone(),
            bucket_id,
        },
    );
}

fn begin_delete_host(s: &mut AppState) {
    if s.pages.buckets.delete_loader.is_busy() {
        return;
    }
    let (selection_id, hostname, bucket_ids, bucket_created) = {
        let Some(selection) = s.pages.buckets.confirm_delete_host.as_mut() else {
            return;
        };
        selection.deleting = true;
        selection.error = None;
        (
            selection.selection_id,
            selection.hostname.clone(),
            selection.bucket_ids.clone(),
            selection.bucket_created.clone(),
        )
    };
    let generation = next_generation(&mut s.pages.buckets.delete_generation);
    start_delete_mutation(
        s,
        DeleteRequest::Host {
            generation,
            selection_id,
            server_url: s.server_url.clone(),
            hostname,
            bucket_ids,
            bucket_created,
        },
    );
}

pub(crate) fn apply_delete_answer(s: &mut AppState, request: DeleteRequest, answer: DeleteAnswer) {
    // A delete that was superseded may already have reached the server. Its UI
    // answer is stale, but refreshing the catalogue is not a rollback.
    s.force_refresh = true;
    if let (DeleteRequest::Host { bucket_created, .. }, DeleteAnswer::Host { deleted, .. }) =
        (&request, &answer)
    {
        for bucket_id in deleted {
            s.pages.buckets.delete_host_deleted_created.insert(
                bucket_id.clone(),
                bucket_created.get(bucket_id).copied().flatten(),
            );
        }
    }
    if request.generation() != s.pages.buckets.delete_generation {
        return;
    }
    match (request, answer) {
        (DeleteRequest::Bucket { .. }, DeleteAnswer::Bucket(result)) => match result {
            Ok(()) => {
                s.pages.buckets.delete_bucket_error = None;
                s.pages.buckets.confirm_delete_bucket = None;
            }
            Err(err) => {
                // Upstream cannot reach its hide-modal line when the awaited
                // deletion rejects. Keep the destructive confirmation open
                // rather than misreporting the failure in the export card.
                s.pages.buckets.delete_bucket_error = Some(err);
            }
        },
        (DeleteRequest::Host { selection_id, .. }, DeleteAnswer::Host { deleted, error }) => {
            let Some(selection) = s.pages.buckets.confirm_delete_host.as_mut() else {
                return;
            };
            if selection.selection_id != selection_id {
                return;
            }
            if !deleted.is_empty() {
                selection
                    .bucket_ids
                    .retain(|bucket_id| !deleted.contains(bucket_id));
            }
            match error {
                None => {
                    s.pages.buckets.confirm_delete_host = None;
                }
                Some(error) => {
                    let Some(selection) = s.pages.buckets.confirm_delete_host.as_mut() else {
                        return;
                    };
                    selection.deleting = false;
                    selection.error = Some(error);
                }
            }
        }
        _ => {}
    }
}

fn alert(
    key: &str,
    t: AwTheme,
    bg: Color,
    border: Color,
    fg: Color,
    body: String,
    on_dismiss: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    row()
        .key(format!("alert-{key}"))
        .w_full()
        .center_y()
        .gap(8.0)
        .mt(8.0)
        .px(12.0)
        .py(9.0)
        .radius(ui::RADIUS_OVERLAY)
        .fill(bg)
        .border(1.0, border)
        .border_sides([0.0, 0.0, 0.0, 3.0], fg)
        .child(
            text(body)
                .font(type_::body())
                .color(fg)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .wrap(),
        )
        .child(
            row()
                .key(format!("dismiss-alert-{key}"))
                .role("button")
                .label("Dismiss alert")
                .focusable(true)
                .focus_on_press()
                .press_on_return()
                .cursor(Cursor::Pointer)
                .size(24.0, 24.0)
                .center()
                .radius(ui::RADIUS_CONTROL)
                .focus_ring(2.0, 2.0, t.primary)
                .child(icon(&ui::icons::CLOSE, 13.0).color(fg))
                .on_press(on_dismiss),
        )
}

fn modal_frame(title: String, t: AwTheme, body: El, buttons: El) -> El {
    el().key("modal-scrim")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(t.scrim)
        .center()
        .child(
            col()
                .key("modal-dialog")
                .modal(true, |s: &mut AppState| close_delete_modals(s))
                .role("dialog")
                .label(title.clone())
                .w(500.0)
                .radius(ui::RADIUS_OVERLAY)
                .fill(t.surface)
                .border(1.0, t.border)
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .center_y()
                        .px(16.0)
                        .py(12.0)
                        .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light)
                        .child(text(title).font(type_::section()).color(t.text))
                        .child(
                            el().key("modal-close")
                                .role("button")
                                .label("Close")
                                .focusable(true)
                                .focus_on_press()
                                .press_on_return()
                                .cursor(Cursor::Pointer)
                                .size(28.0, 28.0)
                                .center()
                                .radius(ui::RADIUS_CONTROL)
                                .hover_fill(t.surface_muted)
                                .focus_ring(2.0, 2.0, t.primary)
                                .child(icon(&ui::icons::CLOSE, 14.0).color(t.text_muted))
                                .on_press(|s: &mut AppState, _tx: &mut Tx| close_delete_modals(s)),
                        ),
                )
                .child(body)
                .child(hairline(t.border_light).w_full())
                .child(buttons),
        )
}

fn modal_button(
    key: &'static str,
    label: String,
    fill: Option<Color>,
    enabled: bool,
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let button = el()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(enabled)
        .cursor(if enabled {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .h(ui::CONTROL_HEIGHT)
        .px(12.0)
        .center_y()
        .radius(ui::RADIUS_CONTROL)
        .fill(fill.unwrap_or(t.surface))
        .border(1.0, if fill.is_some() { fill.unwrap() } else { t.border })
        .opacity(if enabled { 1.0 } else { 0.5 })
        .child(text(label).font(type_::control()).color(if !enabled {
            t.text_muted
        } else if fill.is_some() {
            t.on_selection
        } else {
            t.text
        }));
    if enabled {
        button
            .focus_on_press()
            .press_on_return()
            .focus_ring(2.0, 2.0, t.primary)
            .hover_fill(if fill.is_some() {
                fill.unwrap().alpha(0.9)
            } else {
                t.surface_muted
            })
            .on_press(on_press)
    } else {
        button
    }
}

fn rgb_hex(_t: AwTheme, r: u8, g: u8, b: u8) -> Color {
    crate::theme::rgb(r, g, b)
}

// ---------- Development-only bucket tool UI ----------

fn tool_bucket_select(
    picker: BucketToolPicker,
    label: &'static str,
    selected: Option<&str>,
    options: &[String],
    open_menu: Option<&str>,
    t: AwTheme,
) -> El {
    let menu_id = match picker {
        BucketToolPicker::Validate => "tool-select-validate",
        BucketToolPicker::MergeFrom => "tool-select-merge-from",
        BucketToolPicker::MergeTo => "tool-select-merge-to",
    };
    let enabled = !options.is_empty();
    let shown = selected.unwrap_or("");
    let open = open_menu == Some(menu_id);
    let mut button = el()
        .key(format!("{menu_id}-button"))
        .role("combobox")
        .label(label)
        .focusable(enabled)
        .cursor(if enabled {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .w_full()
        .h(31.0)
        .center_y()
        .px(8.0)
        .radius(4.0)
        .fill(if enabled {
            t.surface
        } else {
            rgb_hex(t, 233, 236, 239)
        })
        .border(1.0, rgb_hex(t, 206, 212, 218))
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    text(shown.to_string())
                        .font(type_::small())
                        .color(if enabled { t.text } else { t.text_muted })
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .truncate(),
                )
                .child(text("▾").font(type_::small()).color(t.text_muted)),
        );
    if enabled {
        button = button.focus_on_press().press_on_return().on_press(
            move |s: &mut AppState, _tx: &mut Tx| {
                let state = &mut s.pages.buckets;
                state.open_menu = if state.open_menu.as_deref() == Some(menu_id) {
                    None
                } else {
                    Some(menu_id.to_string())
                };
            },
        );
    }

    let mut wrapper = el().key(menu_id).w_full().h(31.0).child(button);
    if open {
        let height = (options.len() as f32 * 25.0).min(200.0).max(25.0);
        let mut panel = col()
            .key(format!("{menu_id}-popup"))
            .role("listbox")
            .label(label)
            .pin(Some(0.0), Some(31.0), Some(0.0), None)
            .h(height)
            .py(3.0)
            .radius(4.0)
            .fill(t.surface)
            .border(1.0, rgb_hex(t, 173, 181, 189));
        if options.len() as f32 * 25.0 > 200.0 {
            panel = panel.scroll(ScrollSpec::default());
        }
        for option in options {
            let option_id = option.clone();
            let selected_option = selected == Some(option.as_str());
            panel = panel.child(
                el().key(format!("{menu_id}-option-{option}"))
                    .role("option")
                    .label(option.clone())
                    .focusable(true)
                    .focus_on_press()
                    .press_on_return()
                    .cursor(Cursor::Pointer)
                    .w_full()
                    .h(25.0)
                    .center_y()
                    .px(12.0)
                    .fill(if selected_option {
                        rgb_hex(t, 226, 230, 234)
                    } else {
                        t.surface
                    })
                    .hover_fill(rgb_hex(t, 240, 241, 243))
                    .child(
                        text(option.clone())
                            .font(type_::small())
                            .color(t.text)
                            .truncate(),
                    )
                    .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                        choose_tool_bucket(s, picker, option_id.clone());
                    }),
            );
        }
        wrapper = wrapper.child(panel);
    }
    wrapper
}

fn tool_error(key: &'static str, error: &str, t: AwTheme) -> El {
    row()
        .key(key)
        .w_full()
        .mt(8.0)
        .px(12.0)
        .py(8.0)
        .radius(4.0)
        .fill(rgb_hex(t, 248, 215, 218))
        .border(1.0, rgb_hex(t, 245, 198, 203))
        .child(
            text(error.to_string())
                .font(type_::small())
                .color(rgb_hex(t, 114, 28, 36))
                .w_full()
                .wrap(),
        )
}

fn iso_millis_z(timestamp: chrono::DateTime<chrono::Utc>) -> String {
    timestamp.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

/// Browser `Date#toString()` shape used by BucketMerge's interpolation.
/// ICU's parenthesized full timezone display name is not available from
/// chrono's `Local`, but the weekday/date/time/GMT-offset portion is exact.
fn js_date_to_string(timestamp: chrono::DateTime<chrono::Utc>) -> String {
    timestamp
        .with_timezone(&chrono::Local)
        .format("%a %b %d %Y %H:%M:%S GMT%z")
        .to_string()
}

fn js_event_id(id: Option<i64>) -> String {
    // Vue renders an undefined event id as an empty interpolation.
    id.map(|id| id.to_string()).unwrap_or_default()
}

fn json_compact(value: &serde_json::Map<String, serde_json::Value>) -> String {
    serde_json::Value::Object(value.clone()).to_string()
}

#[derive(Clone, Copy)]
enum ValidateSection {
    Duplicates,
    Overlaps,
    Zero,
}

fn validation_disclosure(
    key: &'static str,
    section: ValidateSection,
    open: bool,
    status_icon: &'static Icon,
    status_color: Color,
    summary: String,
    details: Vec<El>,
    t: AwTheme,
) -> El {
    let mut summary_button = row()
        .key(key)
        .role("button")
        .label(summary.clone())
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .w_full()
        .center_y()
        .gap(6.0)
        .py(3.0)
        .child(
            text(if open { "▾" } else { "▸" })
                .font(type_::small())
                .color(t.text),
        )
        .child(icon(status_icon, 13.0).color(status_color))
        .child(text(summary).font(type_::body()).color(t.text));
    summary_button = summary_button.on_press(move |s: &mut AppState, _tx: &mut Tx| {
        let state = &mut s.pages.buckets;
        match section {
            ValidateSection::Duplicates => {
                state.validate_open_duplicates = !state.validate_open_duplicates;
            }
            ValidateSection::Overlaps => {
                state.validate_open_overlaps = !state.validate_open_overlaps;
            }
            ValidateSection::Zero => {
                state.validate_open_zero = !state.validate_open_zero;
            }
        }
    });
    let mut disclosure = col().w_full().child(summary_button);
    if open {
        disclosure = disclosure.child(col().w_full().pl(20.0).pr(8.0).pb(6.0).children(details));
    }
    disclosure
}

fn detail_text(body: String, t: AwTheme) -> El {
    text(body)
        .font(type_::small())
        .color(t.text)
        .w_full()
        .wrap()
}

fn validation_tool(state: &State, bucket_ids: &[String], locale: &str, t: AwTheme) -> El {
    let mut tool = col()
        .key("bucket-validate")
        .w_full()
        .px(8.0)
        .py(8.0)
        .child(
            text(crate::i18n::tr(locale, "ui.bucketValidate.title"))
                .font(type_::h4())
                .color(t.text),
        )
        .child(
            text(crate::i18n::tr(locale, "ui.bucketValidate.intro"))
                .font(type_::small())
                .color(t.text)
                .w_full()
                .wrap()
                .mt(4.0),
        )
        .child(
            text(crate::i18n::tr(locale, "ui.bucketValidate.bucket"))
                .font(type_::h5())
                .color(t.text)
                .mt(8.0),
        )
        .child(el().w_full().mt(4.0).child(tool_bucket_select(
            BucketToolPicker::Validate,
            crate::i18n::tr(locale, "ui.bucketValidate.bucket"),
            state.validate_bucket.as_deref(),
            bucket_ids,
            state.open_menu.as_deref(),
            t,
        )))
        .child(
            text(crate::i18n::tr(locale, "ui.bucketValidate.select"))
                .font(type_::small())
                .color(t.text)
                .mt(6.0),
        );
    if let Some(events) = &state.validate_events {
        tool = tool.child(
            text(format!(
                "{}: {}",
                crate::i18n::tr(locale, "ui.bucketValidate.events"),
                events.len()
            ))
            .font(type_::small())
            .color(t.text)
            .mt(4.0),
        );
    }
    if let Some(error) = &state.validate_error {
        tool = tool.child(tool_error("validate-error", error, t));
    }

    let Some(analysis) = &state.validate_analysis else {
        return tool;
    };
    let Some(events) = &state.validate_events else {
        return tool;
    };

    // Duplicate check. Upstream's detail line accidentally asks for
    // `overlap[0].data` rather than `overlap[0].event.data`; because the
    // overlap part has no such property, JSON.stringify returns undefined and
    // Vue interpolates it as the empty string. Keep that observable behavior.
    let duplicate_count = analysis.duplicates.len();
    let mut duplicate_details = Vec::new();
    if duplicate_count == 0 {
        duplicate_details.push(detail_text(
            crate::i18n::tr(locale, "ui.bucketValidate.noDuplicates").into(),
            t,
        ));
    } else {
        duplicate_details.push(detail_text(
            crate::i18n::interpolate(
                crate::i18n::tr(locale, "ui.bucketValidate.duplicatesFound"),
                &[("count", duplicate_count.to_string().as_str())],
            ),
            t,
        ));
        for (first, second) in &analysis.duplicates {
            let first = &events[*first];
            let second = &events[*second];
            duplicate_details.push(detail_text(
                format!(
                    "{} - (id: {} & {}): ",
                    iso_millis_z(first.timestamp),
                    js_event_id(first.id),
                    js_event_id(second.id)
                ),
                t,
            ));
        }
    }
    tool = tool.child(validation_disclosure(
        "validate-duplicates",
        ValidateSection::Duplicates,
        state.validate_open_duplicates,
        if duplicate_count == 0 {
            &CHECK
        } else {
            &EXCLAMATION_TRIANGLE
        },
        if duplicate_count == 0 {
            rgb_hex(t, 0, 204, 0)
        } else {
            rgb_hex(t, 204, 204, 0)
        },
        format!(
            "{}: {}",
            crate::i18n::tr(locale, "ui.bucketValidate.duplicates"),
            duplicate_count
        ),
        duplicate_details,
        t,
    ));

    let overlap_count = analysis.overlaps.len();
    let overlap_seconds = analysis.overlap_ms / 1000.0;
    let mut overlap_details = Vec::new();
    if overlap_count == 0 {
        overlap_details.push(detail_text(
            crate::i18n::tr(locale, "ui.bucketValidate.noOverlaps").into(),
            t,
        ));
    } else {
        overlap_details.push(detail_text(
            crate::i18n::interpolate(
                crate::i18n::tr(locale, "ui.bucketValidate.overlapsFound"),
                &[("count", overlap_count.to_string().as_str())],
            ),
            t,
        ));
        if analysis.overlap_same_data_ms > 0.0 {
            overlap_details.push(detail_text(
                crate::i18n::interpolate(
                    crate::i18n::tr(locale, "ui.bucketValidate.sameData"),
                    &[(
                        "duration",
                        util::friendly_duration(analysis.overlap_same_data_ms / 1000.0, locale)
                            .as_str(),
                    )],
                ),
                t,
            ));
        }
        for (first_index, second_index) in &analysis.overlaps {
            let first = &events[*first_index];
            let second = &events[*second_index];
            for event in [first, second] {
                overlap_details.push(detail_text(
                    format!(
                        "{}/{} - (id: {}): {}",
                        iso_millis_z(event.timestamp),
                        iso_millis_z(event.timestamp + event.duration),
                        js_event_id(event.id),
                        json_compact(&event.data)
                    ),
                    t,
                ));
            }
        }
    }
    tool = tool.child(validation_disclosure(
        "validate-overlaps",
        ValidateSection::Overlaps,
        state.validate_open_overlaps,
        if overlap_count == 0 {
            &CHECK
        } else {
            &EXCLAMATION_TRIANGLE
        },
        if overlap_count == 0 {
            rgb_hex(t, 0, 204, 0)
        } else {
            rgb_hex(t, 204, 204, 0)
        },
        format!(
            "{} {}",
            crate::i18n::interpolate(
                crate::i18n::tr(locale, "ui.bucketValidate.overlaps"),
                &[("count", overlap_count.to_string().as_str())],
            ),
            util::friendly_duration(overlap_seconds, locale)
        ),
        overlap_details,
        t,
    ));

    let zero_count = analysis.zero_duration.len();
    let mut zero_details = Vec::new();
    if zero_count == 0 {
        zero_details.push(detail_text(
            crate::i18n::tr(locale, "ui.bucketValidate.noZeroDuration").into(),
            t,
        ));
    } else {
        zero_details.push(detail_text(
            crate::i18n::interpolate(
                crate::i18n::tr(locale, "ui.bucketValidate.zeroFound"),
                &[("count", zero_count.to_string().as_str())],
            ),
            t,
        ));
        for index in &analysis.zero_duration {
            let event = &events[*index];
            zero_details.push(detail_text(
                format!(
                    "{}/{} - (id: {}): {}",
                    iso_millis_z(event.timestamp),
                    iso_millis_z(event.timestamp + event.duration),
                    js_event_id(event.id),
                    json_compact(&event.data)
                ),
                t,
            ));
        }
    }
    tool = tool.child(validation_disclosure(
        "validate-zero-duration",
        ValidateSection::Zero,
        state.validate_open_zero,
        if zero_count == 0 {
            &CHECK
        } else {
            &INFO_CIRCLE
        },
        if zero_count == 0 {
            rgb_hex(t, 0, 204, 0)
        } else {
            rgb_hex(t, 0, 153, 255)
        },
        format!(
            "{}: {}",
            crate::i18n::tr(locale, "ui.bucketValidate.zeroDuration"),
            zero_count
        ),
        zero_details,
        t,
    ));
    tool
}

fn merge_column(
    picker: BucketToolPicker,
    title: &'static str,
    help: &'static str,
    selected: Option<&str>,
    events: Option<&Vec<Event>>,
    error: Option<&str>,
    bucket_ids: &[String],
    open_menu: Option<&str>,
    locale: &str,
    t: AwTheme,
) -> El {
    let mut column = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(text(title).font(type_::h5()).color(t.text))
        .child(el().w_full().mt(4.0).child(tool_bucket_select(
            picker, title, selected, bucket_ids, open_menu, t,
        )))
        .child(
            text(help)
                .font(type_::small())
                .color(t.text)
                .w_full()
                .wrap()
                .mt(6.0),
        );
    if let Some(events) = events {
        column = column.child(
            text(format!(
                "{}: {}",
                crate::i18n::tr(locale, "ui.bucketMerge.events"),
                events.len()
            ))
            .font(type_::small())
            .color(t.text)
            .mt(4.0),
        );
    }
    if let Some(error) = error {
        let key = if picker == BucketToolPicker::MergeFrom {
            "merge-from-error"
        } else {
            "merge-to-error"
        };
        column = column.child(tool_error(key, error, t));
    }
    column
}

fn merge_tool(state: &State, bucket_ids: &[String], locale: &str, t: AwTheme) -> El {
    let mut tool = col()
        .key("bucket-merge")
        .w_full()
        .px(8.0)
        .py(8.0)
        .child(
            text(crate::i18n::tr(locale, "ui.bucketMerge.title"))
                .font(type_::h4())
                .color(t.text),
        )
        .child(
            text(crate::i18n::tr(locale, "ui.bucketMerge.intro"))
                .font(type_::small())
                .color(t.text)
                .w_full()
                .wrap()
                .mt(4.0),
        )
        .child(
            row()
                .w_full()
                .items_start()
                .gap(16.0)
                .mt(8.0)
                .child(merge_column(
                    BucketToolPicker::MergeFrom,
                    crate::i18n::tr(locale, "ui.bucketMerge.from"),
                    crate::i18n::tr(locale, "ui.bucketMerge.fromHelp"),
                    state.merge_from.as_deref(),
                    state.merge_events_from.as_ref(),
                    state.merge_error_from.as_deref(),
                    bucket_ids,
                    state.open_menu.as_deref(),
                    locale,
                    t,
                ))
                .child(merge_column(
                    BucketToolPicker::MergeTo,
                    crate::i18n::tr(locale, "ui.bucketMerge.to"),
                    crate::i18n::tr(locale, "ui.bucketMerge.toHelp"),
                    state.merge_to.as_deref(),
                    state.merge_events_to.as_ref(),
                    state.merge_error_to.as_deref(),
                    bucket_ids,
                    state.open_menu.as_deref(),
                    locale,
                    t,
                )),
        );

    if let Some(overlaps) = &state.merge_overlaps
        && !overlaps.is_empty()
    {
        let mut overlap_list = col()
            .w_full()
            .mt(8.0)
            .child(
                text(crate::i18n::tr(locale, "ui.bucketMerge.overlapping"))
                    .font(type_::h4())
                    .color(t.text),
            )
            .child(
                text(crate::i18n::interpolate(
                    crate::i18n::tr(locale, "ui.bucketMerge.overlapFound"),
                    &[("count", overlaps.len().to_string().as_str())],
                ))
                .font(type_::body())
                .color(t.text)
                .mt(4.0),
            );
        if let (Some(events_from), Some(events_to)) =
            (&state.merge_events_from, &state.merge_events_to)
        {
            for (first_index, second_index) in overlaps {
                let first = &events_from[*first_index];
                let second = &events_to[*second_index];
                overlap_list = overlap_list.child(
                    text(format!(
                        "• {} - {} ({}) {} {} - {} ({})",
                        js_date_to_string(first.timestamp),
                        js_date_to_string(first.timestamp + first.duration),
                        js_event_id(first.id),
                        crate::i18n::tr(locale, "ui.bucketMerge.overlapsWith"),
                        js_date_to_string(second.timestamp),
                        js_date_to_string(second.timestamp + second.duration),
                        js_event_id(second.id)
                    ))
                    .font(type_::small())
                    .color(t.text)
                    .w_full()
                    .wrap()
                    .pl(16.0),
                );
            }
        }
        tool = tool.child(overlap_list);
    }

    if let Some(error) = &state.merge_insert_error {
        tool = tool.child(tool_error("merge-insert-error", error, t));
    }
    let valid = merge_selection_valid(state);
    tool.child(el().mt(8.0).child(modal_button(
        "merge-submit",
        crate::i18n::tr(locale, "ui.bucketMerge.merge").into(),
        Some(t.primary),
        valid,
        t,
        |s, _tx| begin_merge_insert(s),
    )))
}

fn bucket_tools(state: &State, bucket_ids: &[String], locale: &str, t: AwTheme) -> El {
    let mut warning = row()
        .w_full()
        .center_y()
        .px(12.0)
        .py(8.0)
        .fill(rgb_hex(t, 255, 243, 205))
        .border(1.0, rgb_hex(t, 255, 238, 186))
        .child(
            text(format!(
                "{} ({}) .",
                crate::i18n::tr(locale, "ui.devOnly.notProduction"),
                crate::i18n::tr(locale, "ui.devOnly.bucketTools")
            ))
            .font(type_::body())
            .color(rgb_hex(t, 133, 100, 4))
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .wrap(),
        )
        .child(
            el().key("hide-bucket-tools")
                .role("button")
                .label(crate::i18n::tr(locale, "ui.devOnly.hide"))
                .focusable(true)
                .focus_on_press()
                .press_on_return()
                .cursor(Cursor::Pointer)
                .px(8.0)
                .py(3.0)
                .radius(4.0)
                .border(1.0, rgb_hex(t, 108, 117, 125))
                .child(
                    text(crate::i18n::tr(locale, "ui.devOnly.hide"))
                        .font(type_::small())
                        .color(rgb_hex(t, 108, 117, 125)),
                )
                .on_press(|s: &mut AppState, _tx: &mut Tx| {
                    s.pages.buckets.bucket_tools_hidden = true;
                }),
        )
        .child(text(".").font(type_::body()).color(rgb_hex(t, 133, 100, 4)));
    warning = warning.radius(4.0);

    col()
        .key("bucket-dev-tools")
        .w_full()
        .mt(16.0)
        .radius(5.0)
        .border(1.0, rgb_hex(t, 170, 170, 170))
        .child(el().w_full().padding(4.0).child(warning))
        .child(
            text(crate::i18n::tr(locale, "buckets.tools"))
                .font(type_::h4())
                .color(t.text)
                .px(8.0)
                .py(8.0),
        )
        .child(hairline(t.border_light).w_full())
        .child(validation_tool(state, bucket_ids, locale, t))
        .child(hairline(t.border_light).w_full())
        .child(merge_tool(state, bucket_ids, locale, t))
}

/// Window-level bucket/host deletion confirmation overlays.
pub fn modal_overlay(s: &AppState, t: AwTheme) -> Option<El> {
    let locale = crate::effective_locale(s);
    let state = &s.pages.buckets;
    if state.confirm_delete_bucket.is_none() && state.confirm_delete_host.is_none() {
        return None;
    }
    let mut root =
        col()
            .key("buckets-delete-modal-root")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));

    // Delete bucket confirmation modal
    if let Some(bucket_id) = state.confirm_delete_bucket.clone() {
        let mut body = col()
            .px(16.0)
            .py(16.0)
            .gap(8.0)
            .child(
                text(crate::i18n::interpolate(
                    crate::i18n::tr(&locale, "buckets.deleteConfirm"),
                    &[("id", bucket_id.as_str())],
                ))
                .font(type_::body())
                .color(t.text),
            )
            .child(
                text(crate::i18n::tr(&locale, "buckets.deletePermanent"))
                    .font(rune::tok::TextStyle {
                        weight: 700.0,
                        ..type_::body()
                    })
                    .color(t.text),
            );
        if let Some(err) = &state.delete_bucket_error {
            body = body.child(
                row()
                    .w_full()
                    .px(20.0)
                    .py(12.0)
                    .radius(4.0)
                    .fill(rgb_hex(t, 248, 215, 218))
                    .border(1.0, rgb_hex(t, 245, 198, 203))
                    .child(
                        text(err.clone())
                            .font(type_::body())
                            .color(rgb_hex(t, 114, 28, 36)),
                    ),
            );
        }
        let id_for_confirm = bucket_id.clone();
        let deleting = state.delete_loader.is_busy();
        let buttons = row()
            .w_full()
            .justify_end()
            .gap(8.0)
            .px(16.0)
            .py(12.0)
            .child(modal_button(
                "delete-cancel",
                crate::i18n::tr(&locale, "common.cancel").into(),
                None,
                true,
                t,
                |s, _tx| close_delete_modals(s),
            ))
            .child(modal_button(
                "delete-confirm",
                if deleting {
                    crate::i18n::tr(&locale, "buckets.deleting").into()
                } else {
                    crate::i18n::tr(&locale, "common.confirm").into()
                },
                Some(t.danger),
                !deleting,
                t,
                move |s, _tx| {
                    begin_delete_bucket(s, id_for_confirm.clone());
                },
            ));
        root = root.child(modal_frame(
            crate::i18n::tr(&locale, "buckets.deleteBucketTitle").into(),
            t,
            body,
            buttons,
        ));
    }

    // Delete host confirmation modal
    if let Some(selection) = &state.confirm_delete_host {
        let mut body = col()
            .px(16.0)
            .py(16.0)
            .gap(8.0)
            .child(
                text(format!(
                    "{} {} {}",
                    crate::i18n::tr(&locale, "buckets.deleteHostConfirmPrefix"),
                    crate::i18n::interpolate(
                        crate::i18n::tr(&locale, "buckets.deleteHostConfirmCount"),
                        &[("count", selection.bucket_ids.len().to_string().as_str())],
                    ),
                    crate::i18n::interpolate(
                        crate::i18n::tr(&locale, "buckets.deleteHostConfirmSuffix"),
                        &[("hostname", selection.hostname.as_str())],
                    )
                ))
                .font(type_::body())
                .color(t.text),
            )
            .child(
                text(crate::i18n::tr(&locale, "buckets.deletePermanent"))
                    .font(rune::tok::TextStyle {
                        weight: 700.0,
                        ..type_::body()
                    })
                    .color(t.text),
            )
            .child(
                text(crate::i18n::tr(&locale, "buckets.bucketsToDelete"))
                    .font(type_::small())
                    .color(t.text_muted),
            );
        let mut id_list = col().w_full().pl(24.0);
        for id in &selection.bucket_ids {
            id_list = id_list.child(
                row()
                    .w_full()
                    .center_y()
                    .gap(6.0)
                    .child(text("•").font(type_::small()).color(t.text_muted))
                    .child(
                        text(id.clone())
                            .font(type_::mono_small())
                            .color(rgb_hex(t, 189, 65, 71)),
                    ),
            );
        }
        // Bootstrap caps this list at 200px rather than letting a large host
        // push the confirmation buttons out of the centered modal viewport.
        if selection.bucket_ids.len() > 10 {
            id_list = id_list.h(200.0).scroll(ScrollSpec::default());
        }
        body = body.child(id_list);
        if let Some(err) = &selection.error {
            body = body.child(
                row()
                    .w_full()
                    .px(20.0)
                    .py(12.0)
                    .radius(4.0)
                    .fill(rgb_hex(t, 248, 215, 218))
                    .border(1.0, rgb_hex(t, 245, 198, 203))
                    .child(
                        text(err.clone())
                            .font(type_::body())
                            .color(rgb_hex(t, 114, 28, 36)),
                    ),
            );
        }
        // Upstream's single-flight `deleting_host` remains true across modal
        // dismissal/reopening while the operation is still in flight.
        let deleting = selection.deleting || state.delete_loader.is_busy();
        let buttons = row()
            .w_full()
            .justify_end()
            .gap(8.0)
            .px(16.0)
            .py(12.0)
            .child(modal_button(
                "delete-host-cancel",
                crate::i18n::tr(&locale, "common.cancel").into(),
                None,
                true,
                t,
                |s, _tx| close_delete_modals(s),
            ))
            .child(modal_button(
                "delete-host-confirm",
                if deleting {
                    crate::i18n::tr(&locale, "buckets.deleting").into()
                } else {
                    crate::i18n::tr(&locale, "common.confirm").into()
                },
                Some(t.danger),
                !deleting,
                t,
                move |s, _tx| {
                    begin_delete_host(s);
                },
            ));
        root = root.child(modal_frame(
            crate::i18n::interpolate(
                crate::i18n::tr(&locale, "buckets.deleteHostTitleNamed"),
                &[("hostname", selection.hostname.as_str())],
            ),
            t,
            body,
            buttons,
        ));
    }

    Some(root)
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>, t: AwTheme) -> El {
    let locale = crate::effective_locale(s);
    // Bootstrap switches to the unit-only span below its md breakpoint.
    let compact_timestamps = cx.window_size().0 < 768.0;
    let state = &s.pages.buckets;
    let kit = crate::theme::control_kit();
    let Some(core) = s.core_ready() else {
        return page_card("page-buckets", t)
            .gap(0.0)
            .child(ui::page_header(
                crate::i18n::tr(&locale, "buckets.title"),
                None,
                el(),
                t,
            ))
            .child(
                row()
                    .key("buckets-loading")
                    .center_y()
                    .gap(8.0)
                    .mt(20.0)
                    .child(Spinner::new().size(16.0).color(t.text_muted).build(&kit))
                    .child(
                        text(crate::i18n::tr(&locale, "buckets.loading"))
                            .font(type_::body())
                            .color(t.text_muted),
                    ),
            );
    };

    let devices = group_devices(core);
    let bucket_ids: Vec<String> = sorted_buckets(core.buckets.values())
        .into_iter()
        .map(|bucket| bucket.id.clone())
        .collect();
    let summary = crate::i18n::interpolate(
        crate::i18n::tr(&locale, "home.overview.sourcesMeta"),
        &[
            ("buckets", &bucket_ids.len().to_string()),
            ("hosts", &devices.len().to_string()),
        ],
    );
    let mut page = page_card("page-buckets", t).gap(0.0).child(
        ui::page_header(
            crate::i18n::tr(&locale, "buckets.title"),
            Some(summary),
            el(),
            t,
        )
        .key("buckets-title"),
    );
    if devices.is_empty() {
        page = page.child(
            ui::empty_state(
                "buckets-empty",
                crate::i18n::tr(&locale, "buckets.noEventsYet"),
                None,
                t,
            )
            .mt(8.0),
        );
    }

    // Upstream has no dedicated empty-state copy: with no devices the list is
    // simply absent and the import/export section remains available below.
    for device in &devices {
        page = page.child(device_card(s, compact_timestamps, device, core, t));
    }

    // Import/export section
    page = page.child(
        text(crate::i18n::tr(&locale, "buckets.importExportTitle"))
            .key("buckets-import-export-title")
            .font(type_::section())
            .color(t.text)
            .mt(16.0)
            .mb(10.0),
    );

    let mut import_card = col()
        .key("import-card")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .radius(ui::RADIUS_OVERLAY)
        .border(1.0, t.border_light)
        .border_layout()
        .fill(t.surface)
        .child(
            el().w_full()
                .child(
                    text(crate::i18n::tr(&locale, "buckets.importBuckets"))
                        .font(type_::strong())
                        .color(t.text)
                        .px(16.0)
                        .py(10.0)
                        .w_full(),
                )
                .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light)
                .border_layout(),
        );
    if state.import_success {
        import_card = import_card.child(el().w_full().px(20.0).pt(12.0).child(alert(
            "import-success",
            t,
            t.success.alpha(0.10),
            t.success.alpha(0.35),
            t.success,
            crate::i18n::tr(&locale, "buckets.importSuccess").to_string(),
            |s, _tx| s.pages.buckets.import_success = false,
        )));
    }
    if let Some(err) = &state.import_error {
        import_card = import_card.child(el().w_full().px(20.0).pt(12.0).child(alert(
            "import-error",
            t,
            t.danger.alpha(0.10),
            t.danger.alpha(0.35),
            t.danger,
            err.clone(),
            |s, _tx| s.pages.buckets.import_error = None,
        )));
    }
    let import_dialog_title = crate::i18n::tr(&locale, "buckets.importBuckets");
    import_card = import_card.child(
        el().w_full().px(20.0).pt(20.0).child(
            el().key("import-dropzone")
                .w_full()
                .h(42.0)
                .radius(ui::RADIUS_CONTROL)
                .border(1.0, t.border)
                .fill(t.surface)
                .hover_fill(t.surface_muted)
                .press_fill(t.recess)
                .focus_ring(2.0, 2.0, t.primary)
                .center_y()
                .cursor(Cursor::Pointer)
                .role("button")
                .label(crate::i18n::tr(&locale, "buckets.importPlaceholder"))
                .focusable(true)
                .focus_on_press()
                .press_on_return()
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .child(
                            text(state.import_file_name.clone().unwrap_or_else(|| {
                                crate::i18n::tr(&locale, "buckets.importPlaceholder").to_string()
                            }))
                            .font(type_::body())
                            .color(if state.import_file_name.is_some() {
                                t.text
                            } else {
                                t.text_muted
                            })
                            .pl(10.0),
                        )
                        .child(spacer())
                        .child(
                            el().center()
                                .h(42.0)
                                .px(12.0)
                                .center_y()
                                .fill(t.surface_muted)
                                .border_sides([0.0, 0.0, 0.0, 1.0], t.border)
                                .child(
                                    text("Browse")
                                        .font(type_::control())
                                        .color(t.text_muted),
                                ),
                        ),
                )
                .on_press(move |_s: &mut AppState, tx: &mut Tx| {
                    // Upstream does not set an `accept` filter on this file
                    // input: any chosen file is posted so aw-server's parse
                    // error remains the authoritative validation copy.
                    let options = rune::FileDialogOptions {
                        title: import_dialog_title.into(),
                        ..Default::default()
                    };
                    tx.open_file(options, |s: &mut AppState, answer, _tx| {
                        if let Ok(Some(path)) = answer {
                            import_file(s, &path);
                        }
                    });
                })
                .on_drop_files(|s: &mut AppState, files, _tx| {
                    if let Some(path) = files.first() {
                        import_file(s, path);
                    }
                }),
        ),
    );
    if state.importing {
        import_card = import_card.child(
            el().w_full().px(20.0).pt(8.0).child(
                row()
                    .center_y()
                    .gap(8.0)
                    .child(Spinner::new().size(13.0).color(t.text_muted).build(&kit))
                    .child(
                        text(crate::i18n::tr(&locale, "buckets.importing"))
                            .font(type_::small())
                            .color(t.text_muted),
                    ),
            ),
        );
    }
    import_card = import_card.child(
        el().px(20.0).pt(16.0).pb(20.0).child(
            text(crate::i18n::tr(&locale, "buckets.importHelpNew"))
                .font(type_::label())
                .color(t.text_muted)
                .w_full()
                .wrap(),
        ),
    );

    let export_glyph = if state.exporting {
        Spinner::new()
            .size(13.0)
            .color(rgb_hex(t, 108, 117, 125))
            .build(&kit)
    } else {
        icon(&ui::icons::EXTERNAL, 13.0).color(t.text_muted)
    };
    let mut export_card = col()
        .key("export-card")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .radius(ui::RADIUS_OVERLAY)
        .border(1.0, t.border_light)
        .border_layout()
        .fill(t.surface)
        .child(
            el().w_full()
                .child(
                    text(crate::i18n::tr(&locale, "buckets.exportBuckets"))
                        .font(type_::strong())
                        .color(t.text)
                        .px(16.0)
                        .py(10.0)
                        .w_full(),
                )
                .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light)
                .border_layout(),
        )
        .child(
            el().px(20.0).pt(20.0).child(
                text(crate::i18n::tr(&locale, "buckets.exportHelp"))
                    .font(type_::label())
                    .color(t.text_muted)
                    .w_full()
                    .wrap(),
            ),
        )
        .child(
            row()
                .w_full()
                .px(20.0)
                .pt(16.0)
                .pb(if state.export_error.is_some() {
                    0.0
                } else {
                    20.0
                })
                .child(
                    el().key("export-all-button")
                        .role("button")
                        .label(crate::i18n::tr(&locale, "buckets.exportAllJson"))
                        .focusable(!state.exporting)
                        .focus_on_press()
                        .press_on_return()
                        .cursor(if state.exporting {
                            Cursor::Default
                        } else {
                            Cursor::Pointer
                        })
                        .h(ui::CONTROL_HEIGHT)
                        .px(11.0)
                        .radius(ui::RADIUS_CONTROL)
                        .border(1.0, t.border)
                        .border_layout()
                        .fill(t.surface)
                        .hover_fill(t.surface_muted)
                        .press_fill(t.recess)
                        .focus_ring(2.0, 2.0, t.primary)
                        .child(
                            row().center_y().gap(7.0).child(export_glyph).child(
                                text(if state.exporting {
                                    crate::i18n::tr(&locale, "buckets.exporting")
                                } else {
                                    crate::i18n::tr(&locale, "buckets.exportAllJson")
                                })
                                .font(type_::tab())
                                .color(t.text_muted),
                            ),
                        )
                        .on_press(|s: &mut AppState, _tx: &mut Tx| {
                            if s.pages.buckets.exporting {
                                return;
                            }
                            start_export(
                                s,
                                "aw-buckets-export.json".to_string(),
                                ExportKind::AllJson,
                            );
                        }),
                ),
        );
    if let Some(err) = &state.export_error {
        export_card = export_card.child(el().w_full().px(20.0).pb(20.0).child(alert(
            "export-error",
            t,
            t.danger.alpha(0.10),
            t.danger.alpha(0.35),
            t.danger,
            err.clone(),
            |s, _tx| s.pages.buckets.export_error = None,
        )));
    }

    page = page.child(
        row()
            .key("buckets-import-export")
            .w_full()
            .items_start()
            .gap(24.0)
            .child(import_card)
            .child(export_card),
    );

    if let Some(notice) = &state.notice {
        page = page.child(alert(
            "export-notice",
            t,
            t.success.alpha(0.10),
            t.success.alpha(0.35),
            t.success,
            notice.clone(),
            |s, _tx| s.pages.buckets.notice = None,
        ));
    }

    page = page.child(
        hairline(t.border_light)
            .key("buckets-watchers-divider")
            .w_full()
            .mt(16.0),
    );

    page = page.child(
        row()
            .key("buckets-more-watchers")
            .w_full()
            .mt(16.0)
            .px(12.0)
            .py(9.0)
            .radius(ui::RADIUS_OVERLAY)
            .fill(t.primary.alpha(0.08))
            .border(1.0, t.primary.alpha(0.25))
            .border_layout()
            .child(
                row()
                    .gap(4.0)
                    .flex_wrap()
                    .child(
                        text(crate::i18n::tr(&locale, "buckets.moreWatchers"))
                            .font(type_::body())
                            .color(t.text),
                    )
                    .child(
                        text(crate::i18n::tr(&locale, "buckets.docsLink"))
                            .font(type_::control())
                            .color(t.primary)
                            .cursor(Cursor::Pointer)
                            .role("link")
                            .label(crate::i18n::tr(&locale, "buckets.docsLink"))
                            .focusable(true)
                            .focus_on_press()
                            .press_on_return()
                            .on_press(|_s: &mut AppState, tx: &mut Tx| {
                                let _ = tx.open_url(
                                    "https://docs.activitywatch.net/en/latest/watchers.html",
                                );
                            }),
                    )
                    .child(text(".").font(type_::body()).color(t.text)),
            ),
    );

    // Upstream wraps these tools in `aw-devonly`: they exist only in a
    // non-production build and the warning can be dismissed for the session.
    // Rust's closest production boundary is the debug-assertions build profile.
    if cfg!(debug_assertions) && !state.bucket_tools_hidden {
        page = page.child(bucket_tools(state, &bucket_ids, &locale, t));
    }

    page
}

// Keep section_title referenced for parity helpers used by other pages.
#[allow(dead_code)]
fn _unused(t: AwTheme) -> El {
    section_title("x", t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn import_request(generation: u64) -> ImportRequest {
        ImportRequest {
            generation,
            server_url: "http://127.0.0.1:5600".into(),
            path: PathBuf::from("buckets.json"),
        }
    }

    #[test]
    fn import_spinner_waits_for_catalog_refresh_before_clearing_file() {
        let mut app = crate::AppState::new("http://server".into());
        app.pages.buckets.import_generation = 1;
        app.pages.buckets.importing = true;
        app.pages.buckets.import_file_name = Some("export.json".into());
        apply_import_answer(&mut app, import_request(1), Ok(()));
        assert!(app.pages.buckets.importing);
        assert_eq!(
            app.pages.buckets.import_file_name.as_deref(),
            Some("export.json")
        );
        finish_import_after_core_refresh(&mut app);
        assert!(!app.pages.buckets.importing);
        assert_eq!(app.pages.buckets.import_file_name, None);
    }

    fn test_bucket(id: &str, kind: &str, hostname: &str) -> Bucket {
        Bucket {
            bid: None,
            id: id.into(),
            _type: kind.into(),
            client: "test-watcher".into(),
            hostname: hostname.into(),
            created: None,
            data: serde_json::Map::new(),
            metadata: aw_models::BucketMetadata::default(),
            events: None,
            last_updated: None,
        }
    }

    fn core_with_buckets(buckets: Vec<Bucket>) -> crate::model::CoreData {
        let mut core = crate::fixtures::core_fixture();
        core.buckets.clear();
        for bucket in buckets {
            core.buckets.insert(bucket.id.clone(), bucket);
        }
        core
    }

    fn tool_event(
        id: i64,
        start_seconds: i64,
        duration_seconds: i64,
        data: serde_json::Value,
    ) -> Event {
        let timestamp = chrono::DateTime::from_timestamp(start_seconds, 0).expect("timestamp");
        Event {
            id: Some(id),
            timestamp,
            duration: chrono::Duration::seconds(duration_seconds),
            data: data.as_object().cloned().unwrap_or_default(),
        }
    }

    #[test]
    fn device_group_prefers_real_uuid_over_hostname_fallback() {
        let mut window = test_bucket("aw-watcher-window_erb-m2", "currentwindow", "erb-m2");
        window.data.insert(
            "device_id".into(),
            serde_json::Value::String("f81d4fae-7dec-11d0-a765-00a0c91e6bf6".into()),
        );
        let afk = test_bucket("aw-watcher-afk_erb-m2", "afkstatus", "erb-m2");
        let core = core_with_buckets(vec![window, afk]);

        let devices = group_devices(&core);

        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].device_id, "f81d4fae-7dec-11d0-a765-00a0c91e6bf6");
    }

    #[test]
    fn device_group_empty_hostname_uses_device_id_as_upstream_group_key() {
        let mut bucket = test_bucket("aw-watcher-window_synced", "currentwindow", "");
        bucket.data.insert(
            "device_id".into(),
            serde_json::Value::String("device-synced".into()),
        );
        let core = core_with_buckets(vec![bucket]);

        let devices = group_devices(&core);

        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].group_key, "device-synced");
    }

    #[test]
    fn device_groups_without_events_sort_before_dated_groups_like_lodash_desc() {
        let mut dated = test_bucket("aw-watcher-window_host", "currentwindow", "host");
        dated.last_updated = chrono::DateTime::parse_from_rfc3339("2026-01-02T03:04:05Z")
            .ok()
            .map(|date| date.with_timezone(&chrono::Utc));
        let empty = test_bucket("aw-stopwatch", "general.stopwatch", "unknown");
        let core = core_with_buckets(vec![dated, empty]);

        let devices = group_devices(&core);

        assert_eq!(devices[0].hostname, "unknown");
        assert_eq!(devices[1].hostname, "host");
    }

    #[test]
    fn device_last_updated_falls_back_to_metadata_end_like_upstream_store() {
        let end = chrono::DateTime::parse_from_rfc3339("2026-01-02T03:04:05Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        let mut bucket = test_bucket("aw-watcher-window_host", "currentwindow", "host");
        bucket.metadata.end = Some(end);
        let core = core_with_buckets(vec![bucket]);

        let devices = group_devices(&core);

        assert_eq!(devices[0].last_updated, Some(end));
    }

    #[test]
    fn android_icon_detection_matches_upstream_bucket_id_rules() {
        let mut android = test_bucket("aw-watcher-android_phone", "currentwindow", "phone");
        android.client = "not-android-client".into();
        let ios = test_bucket("aw-import-screentime_phone", "app", "phone");
        let impostor = test_bucket("custom", "android-ish", "phone");

        assert!(upstream_android_bucket(&android));
        assert!(upstream_android_bucket(&ios));
        assert!(!upstream_android_bucket(&impostor));
    }

    #[test]
    fn device_warning_lists_use_javascript_array_interpolation() {
        let device = DeviceGroup {
            group_key: "host".into(),
            hostname: "host-a".into(),
            hostnames: vec!["host-a".into(), "host-b".into()],
            device_id: "id-a".into(),
            device_ids: vec!["id-a".into(), "id-b".into()],
            buckets: Vec::new(),
            last_updated: None,
        };

        assert_eq!(
            run_checks(&device),
            vec![
                "Device known by several hostnames: host-a,host-b",
                "Device known by several IDs: id-a,id-b",
            ]
        );
    }

    #[test]
    fn uuid_shape_requires_hex_digits_at_upstream_positions() {
        assert!(uuid_shaped("f81d4fae-7dec-11d0-a765-00a0c91e6bf6"));
        assert!(!uuid_shaped("f81d4fae-7dec-11d0-a765-00a0c91e6bfg"));
        assert!(!uuid_shaped("real-uuid-xyz"));
    }

    #[test]
    fn stale_import_answer_does_not_replace_current_ui_state() {
        let mut s = AppState::default();
        s.pages.buckets.import_generation = 2;
        s.pages.buckets.importing = true;

        apply_import_answer(&mut s, import_request(1), Ok(()));

        assert!(s.force_refresh);
        assert!(s.pages.buckets.importing);
        assert!(!s.pages.buckets.import_success);
        assert!(s.pages.buckets.import_error.is_none());
    }

    #[test]
    fn current_import_answer_applies_success_and_refreshes() {
        let mut s = AppState::default();
        s.pages.buckets.import_generation = 2;
        s.pages.buckets.importing = true;

        apply_import_answer(&mut s, import_request(2), Ok(()));

        assert!(s.force_refresh);
        assert!(s.pages.buckets.importing);
        assert_eq!(s.pages.buckets.import_waiting_refresh, Some(2));
        assert!(s.pages.buckets.import_success);
    }

    #[test]
    fn bucket_delete_failure_keeps_confirmation_open_with_error() {
        let mut s = AppState::default();
        s.pages.buckets.delete_generation = 4;
        s.pages.buckets.confirm_delete_bucket = Some("bucket".into());
        let request = DeleteRequest::Bucket {
            generation: 4,
            server_url: s.server_url.clone(),
            bucket_id: "bucket".into(),
        };

        apply_delete_answer(
            &mut s,
            request,
            DeleteAnswer::Bucket(Err("Network Error".into())),
        );

        assert_eq!(
            s.pages.buckets.confirm_delete_bucket.as_deref(),
            Some("bucket")
        );
        assert_eq!(
            s.pages.buckets.delete_bucket_error.as_deref(),
            Some("Network Error")
        );
        assert!(s.pages.buckets.export_error.is_none());
        assert!(s.force_refresh);
    }

    #[test]
    fn bucket_delete_success_closes_confirmation() {
        let mut s = AppState::default();
        s.pages.buckets.delete_generation = 4;
        s.pages.buckets.confirm_delete_bucket = Some("bucket".into());
        s.pages.buckets.delete_bucket_error = Some("old".into());
        let request = DeleteRequest::Bucket {
            generation: 4,
            server_url: s.server_url.clone(),
            bucket_id: "bucket".into(),
        };

        apply_delete_answer(&mut s, request, DeleteAnswer::Bucket(Ok(())));

        assert!(s.pages.buckets.confirm_delete_bucket.is_none());
        assert!(s.pages.buckets.delete_bucket_error.is_none());
    }

    #[test]
    fn reopened_host_delete_selection_excludes_acknowledged_incarnations() {
        let acknowledged = HashMap::from([("a".to_string(), Some(10))]);
        let selected = select_host_buckets_for_delete(
            vec![
                ("a".to_string(), Some(10)),
                ("b".to_string(), Some(20)),
                ("c".to_string(), Some(30)),
            ],
            &acknowledged,
        );
        assert_eq!(selected, vec!["b".to_string(), "c".to_string()]);
    }

    #[test]
    fn acknowledged_stale_host_delete_is_retained_even_without_a_modal() {
        let mut s = AppState::default();
        s.pages.buckets.delete_generation = 3;
        let request = DeleteRequest::Host {
            generation: 3,
            selection_id: 9,
            server_url: s.server_url.clone(),
            hostname: "host".into(),
            bucket_ids: vec!["a".into()],
            bucket_created: HashMap::new(),
        };

        apply_delete_answer(
            &mut s,
            request,
            DeleteAnswer::Host {
                deleted: vec!["a".into()],
                error: None,
            },
        );

        assert_eq!(
            s.pages.buckets.delete_host_deleted_created,
            HashMap::from([("a".to_string(), None)])
        );
    }

    #[test]
    fn host_delete_failure_removes_acknowledged_ids_and_keeps_error() {
        let mut s = AppState::default();
        s.pages.buckets.delete_generation = 3;
        s.pages.buckets.confirm_delete_host = Some(DeleteHost {
            selection_id: 9,
            hostname: "host".into(),
            bucket_ids: vec!["a".into(), "b".into(), "c".into()],
            bucket_created: HashMap::new(),
            error: None,
            deleting: true,
        });
        let request = DeleteRequest::Host {
            generation: 3,
            selection_id: 9,
            server_url: s.server_url.clone(),
            hostname: "host".into(),
            bucket_ids: vec!["a".into(), "b".into(), "c".into()],
            bucket_created: HashMap::new(),
        };

        apply_delete_answer(
            &mut s,
            request,
            DeleteAnswer::Host {
                deleted: vec!["a".into()],
                error: Some("Request failed with status code 500".into()),
            },
        );

        let selection = s.pages.buckets.confirm_delete_host.as_ref().unwrap();
        assert!(!selection.deleting);
        assert_eq!(selection.bucket_ids, vec!["b".to_string(), "c".to_string()]);
        assert_eq!(
            selection.error.as_deref(),
            Some("Request failed with status code 500")
        );
        assert!(s.force_refresh);
    }

    #[test]
    fn host_delete_success_closes_modal() {
        let mut s = AppState::default();
        s.pages.buckets.delete_generation = 3;
        s.pages.buckets.confirm_delete_host = Some(DeleteHost {
            selection_id: 9,
            hostname: "host".into(),
            bucket_ids: vec!["a".into()],
            bucket_created: HashMap::new(),
            error: None,
            deleting: true,
        });
        let request = DeleteRequest::Host {
            generation: 3,
            selection_id: 9,
            server_url: s.server_url.clone(),
            hostname: "host".into(),
            bucket_ids: vec!["a".into()],
            bucket_created: HashMap::new(),
        };

        apply_delete_answer(
            &mut s,
            request,
            DeleteAnswer::Host {
                deleted: vec!["a".into()],
                error: None,
            },
        );

        assert!(s.pages.buckets.confirm_delete_host.is_none());
        assert!(s.force_refresh);
    }

    #[test]
    fn stale_host_delete_answer_cannot_close_a_reopened_selection() {
        let mut s = AppState::default();
        s.pages.buckets.delete_generation = 3;
        s.pages.buckets.confirm_delete_host = Some(DeleteHost {
            selection_id: 10,
            hostname: "host".into(),
            bucket_ids: vec!["replacement".into()],
            bucket_created: HashMap::new(),
            error: None,
            deleting: false,
        });
        let request = DeleteRequest::Host {
            generation: 3,
            selection_id: 9,
            server_url: s.server_url.clone(),
            hostname: "host".into(),
            bucket_ids: vec!["old".into()],
            bucket_created: HashMap::new(),
        };

        apply_delete_answer(
            &mut s,
            request,
            DeleteAnswer::Host {
                deleted: vec!["old".into()],
                error: None,
            },
        );

        let selection = s.pages.buckets.confirm_delete_host.as_ref().unwrap();
        assert_eq!(selection.selection_id, 10);
        assert_eq!(selection.bucket_ids, vec!["replacement".to_string()]);
        assert!(s.force_refresh);
    }

    #[test]
    fn validation_overlap_sweep_matches_upstream_self_pair_semantics() {
        let events = vec![
            tool_event(1, 0, 10, serde_json::json!({})),
            tool_event(2, 5, 10, serde_json::json!({})),
            tool_event(3, 10, 10, serde_json::json!({})),
            // Zero-duration events span no time and never produce pairs.
            tool_event(4, 12, 0, serde_json::json!({})),
        ];

        assert_eq!(
            overlapping_event_indices(&events, &events, true),
            vec![(0, 1), (1, 2)]
        );
    }

    #[test]
    fn merge_cross_mode_compares_same_bucket_requests_as_distinct_lists() {
        let left = vec![tool_event(1, 0, 10, serde_json::json!({}))];
        let right = vec![tool_event(1, 0, 10, serde_json::json!({}))];

        assert_eq!(
            overlapping_event_indices(&left, &right, false),
            vec![(0, 0)]
        );
    }

    #[test]
    fn validation_json_equality_uses_the_browser_number_type() {
        assert!(json_js_equal(
            &serde_json::json!({"n": 1, "nested": [2.0]}),
            &serde_json::json!({"n": 1.0, "nested": [2]})
        ));
        assert!(json_js_equal(
            &serde_json::json!(9007199254740992_u64),
            &serde_json::json!(9007199254740993_u64)
        ));
        assert!(!json_js_equal(
            &serde_json::json!({"n": 1}),
            &serde_json::json!({"n": 2})
        ));
    }

    #[test]
    fn validation_analysis_counts_duplicates_overlap_duration_and_zero_events() {
        let data = serde_json::json!({"app": "Code"});
        let events = vec![
            tool_event(1, 0, 10, data.clone()),
            tool_event(2, 0, 10, data.clone()),
            tool_event(3, 5, 2, data.clone()),
            tool_event(4, 20, 0, serde_json::json!({})),
        ];

        let analysis = analyze_validation_events(&events);

        assert_eq!(analysis.overlaps.len(), 3);
        assert_eq!(analysis.duplicates, vec![(0, 1)]);
        assert_eq!(analysis.zero_duration, vec![3]);
        assert_eq!(analysis.overlap_ms, 14_000.0);
        assert_eq!(analysis.overlap_same_data_ms, 14_000.0);
    }

    #[test]
    fn merge_validation_requires_loaded_distinct_nonoverlapping_inputs() {
        let mut state = State::default();
        state.merge_from = Some("from".into());
        state.merge_to = Some("to".into());
        state.merge_loaded_from = Some("from".into());
        state.merge_loaded_to = Some("to".into());
        state.merge_events_from = Some(vec![tool_event(1, 0, 10, serde_json::json!({}))]);
        state.merge_events_to = Some(vec![tool_event(2, 10, 10, serde_json::json!({}))]);
        recompute_merge_overlaps(&mut state);
        assert!(merge_selection_valid(&state));

        state.merge_to = Some("from".into());
        state.merge_loaded_to = Some("from".into());
        recompute_merge_overlaps(&mut state);
        assert!(!merge_selection_valid(&state));
    }

    #[test]
    fn tool_events_answers_are_generation_scoped() {
        let mut s = AppState::default();
        s.pages.buckets.validate_events_generation = 2;
        let stale = BucketToolEventsAnswer {
            picker: BucketToolPicker::Validate,
            generation: 1,
            bucket_id: "bucket".into(),
        };
        apply_tool_events_answer(
            &mut s,
            stale,
            Ok(vec![tool_event(1, 0, 1, serde_json::json!({}))]),
        );
        assert!(s.pages.buckets.validate_events.is_none());

        let current = BucketToolEventsAnswer {
            picker: BucketToolPicker::Validate,
            generation: 2,
            bucket_id: "bucket".into(),
        };
        apply_tool_events_answer(
            &mut s,
            current,
            Ok(vec![tool_event(1, 0, 0, serde_json::json!({}))]),
        );
        assert_eq!(s.pages.buckets.validate_loaded.as_deref(), Some("bucket"));
        assert_eq!(
            s.pages
                .buckets
                .validate_analysis
                .as_ref()
                .map(|analysis| analysis.zero_duration.len()),
            Some(1)
        );
    }

    #[test]
    fn export_inflight_tracks_overlapping_operations_independently() {
        let mut state = State::default();
        begin_export_inflight(&mut state);
        begin_export_inflight(&mut state);

        finish_export_inflight(&mut state);
        assert!(state.exporting);
        finish_export_inflight(&mut state);
        assert!(!state.exporting);
    }

    #[test]
    fn overlapping_export_write_answers_finish_independent_operations() {
        let mut s = AppState::default();
        begin_export_inflight(&mut s.pages.buckets);
        begin_export_inflight(&mut s.pages.buckets);
        let first = ExportWriteRequest {
            filename: "first.json".into(),
            path: PathBuf::from("first.json"),
            contents: "{}".into(),
        };
        let second = ExportWriteRequest {
            filename: "second.json".into(),
            path: PathBuf::from("second.json"),
            contents: "{}".into(),
        };

        apply_export_write_answer(&mut s, first, Ok(()));
        assert!(s.pages.buckets.exporting);
        apply_export_write_answer(&mut s, second, Ok(()));
        assert!(!s.pages.buckets.exporting);
    }

    #[test]
    fn current_export_write_answer_preserves_notice_text() {
        let mut s = AppState::default();
        begin_export_inflight(&mut s.pages.buckets);
        let request = ExportWriteRequest {
            filename: "aw-buckets-export.json".into(),
            path: PathBuf::from("aw-buckets-export.json"),
            contents: "{}".into(),
        };

        apply_export_write_answer(&mut s, request, Ok(()));

        assert!(!s.pages.buckets.exporting);
        assert_eq!(
            s.pages.buckets.notice.as_deref(),
            Some("Exported aw-buckets-export.json")
        );
    }

    #[test]
    fn buckets_page_catalog_keys_exist_upstream() {
        for key in [
            "buckets.title",
            "buckets.thisDevice",
            "buckets.lastUpdatedInline",
            "buckets.noEventsYet",
            "buckets.noEvents",
            "buckets.openBucket",
            "buckets.moreActionsFor",
            "buckets.deleteAllForHost",
            "buckets.deleteAllTitle",
            "buckets.exportBucketJson",
            "buckets.exportEventsCsv",
            "buckets.deleteBucket",
            "buckets.deleteBucketTitle",
            "buckets.deleteConfirm",
            "buckets.deletePermanent",
            "buckets.deleteHostConfirmPrefix",
            "buckets.deleteHostConfirmCount",
            "buckets.deleteHostConfirmSuffix",
            "buckets.deleteHostTitleNamed",
            "buckets.bucketsToDelete",
            "buckets.deleting",
            "buckets.importExportTitle",
            "buckets.importBuckets",
            "buckets.importSuccess",
            "buckets.importPlaceholder",
            "buckets.importing",
            "buckets.importHelpNew",
            "buckets.importFailedGeneric",
            "buckets.exportBuckets",
            "buckets.exportHelp",
            "buckets.exportAllJson",
            "buckets.exporting",
            "buckets.exportFailed",
            "buckets.moreWatchers",
            "buckets.docsLink",
            "buckets.tools",
            "ui.buckets.id",
            "ui.devOnly.notProduction",
            "ui.devOnly.bucketTools",
            "ui.devOnly.hide",
            "ui.bucketValidate.title",
            "ui.bucketValidate.intro",
            "ui.bucketValidate.bucket",
            "ui.bucketValidate.select",
            "ui.bucketValidate.events",
            "ui.bucketValidate.duplicates",
            "ui.bucketValidate.noDuplicates",
            "ui.bucketValidate.duplicatesFound",
            "ui.bucketValidate.overlaps",
            "ui.bucketValidate.noOverlaps",
            "ui.bucketValidate.overlapsFound",
            "ui.bucketValidate.sameData",
            "ui.bucketValidate.zeroDuration",
            "ui.bucketValidate.noZeroDuration",
            "ui.bucketValidate.zeroFound",
            "ui.bucketMerge.title",
            "ui.bucketMerge.intro",
            "ui.bucketMerge.from",
            "ui.bucketMerge.fromHelp",
            "ui.bucketMerge.to",
            "ui.bucketMerge.toHelp",
            "ui.bucketMerge.events",
            "ui.bucketMerge.overlapping",
            "ui.bucketMerge.overlapFound",
            "ui.bucketMerge.overlapsWith",
            "ui.bucketMerge.merge",
            "common.more",
            "common.cancel",
            "common.confirm",
            "common.export",
        ] {
            assert_ne!(
                crate::i18n::tr("en", key),
                key,
                "missing upstream catalog key: {key}"
            );
        }
    }

    #[test]
    fn import_generic_error_is_translated_at_the_ui_seam() {
        let mut s = AppState::default();
        s.pages.buckets.import_generation = 1;
        s.pages.buckets.importing = true;

        apply_import_answer(
            &mut s,
            import_request(1),
            Err(util::IMPORT_FAILED_GENERIC.to_string()),
        );

        assert_eq!(
            s.pages.buckets.import_error.as_deref(),
            Some(crate::i18n::tr("en", "buckets.importFailedGeneric"))
        );
    }

    #[test]
    fn import_server_message_is_not_rewritten() {
        let mut s = AppState::default();
        s.pages.buckets.import_generation = 1;
        s.pages.buckets.importing = true;

        apply_import_answer(&mut s, import_request(1), Err("server says no".to_string()));

        assert_eq!(
            s.pages.buckets.import_error.as_deref(),
            Some("server says no")
        );
    }
    #[test]
    fn delete_modal_outside_click_cancels_like_upstream() {
        let mut app = AppState::new("http://server".into());
        app.route = crate::routes::Route::Buckets;
        app.pages.buckets.confirm_delete_bucket = Some("aw-watcher-window_host".into());
        let mut rt = rune::Runtime::new(
            app,
            |s: &AppState, cx: &mut Cx<AppState>| {
                crate::shell::shell(s, cx, crate::theme::theme(false))
            },
            (900.0, 700.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(0.016);
        assert!(rt.find("modal-dialog").is_some());
        rt.pointer_move(20.0, 20.0);
        rt.pointer_down(20.0, 20.0);
        rt.pointer_up(20.0, 20.0);
        for _ in 0..4 {
            rt.frame(0.016);
        }
        assert!(rt.find("modal-dialog").is_none());
        assert!(rt.state.pages.buckets.confirm_delete_bucket.is_none());
    }
}
