pub mod util;

use std::path::PathBuf;

use crate::theme::awtype as type_;
use aw_models::Bucket;
use rune::{
    Color, Cursor, Cx, El, Icon, Latest, ScrollSpec, Tx, col, el, hairline, icon, row, spacer, text,
};
use rune_kit::{Kit, Spinner};

use crate::AppState;
use crate::routes::Route;
use crate::shell::{page_card, page_title, section_title};
use crate::theme::AwTheme;

use util::{compact_relative_time, friendly_time, is_recent, sorted_buckets};

const ROW_H: f32 = 33.0;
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportKind {
    AllJson,
    BucketJson(String),
    BucketCsv(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportRequest {
    pub generation: u64,
    pub server_url: String,
    pub kind: ExportKind,
    pub filename: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportWriteRequest {
    pub generation: u64,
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
        server_url: String,
        hostname: String,
        bucket_ids: Vec<String>,
    },
}

impl DeleteRequest {
    pub fn generation(&self) -> u64 {
        match self {
            Self::Bucket { generation, .. } | Self::Host { generation, .. } => *generation,
        }
    }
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
    pub export_error: Option<String>,
    pub exporting: bool,
    /// Transient notice after a file was written, e.g. `Exported aw-buckets-export.json`.
    pub notice: Option<String>,
    /// Background file read + server import. The answer carries the complete
    /// request so central polling can discard answers for superseded picks.
    pub import_loader: Latest<(ImportRequest, Result<(), String>)>,
    /// Background server fetch of the raw export body. Those bytes are handed
    /// to the save dialog only after this loader answers.
    pub export_loader: Latest<(ExportRequest, Result<String, String>)>,
    /// Background write of the generated export to the path chosen in the
    /// save dialog.
    pub export_write_loader: Latest<(ExportWriteRequest, Result<(), String>)>,
    /// Background single-bucket or host-wide delete. Host deletion preserves
    /// upstream partial-failure semantics by attempting every selected bucket.
    pub delete_loader: Latest<(DeleteRequest, Result<(), String>)>,
    pub import_generation: u64,
    pub export_generation: u64,
    pub delete_generation: u64,
}

pub struct DeleteHost {
    pub hostname: String,
    pub bucket_ids: Vec<String>,
    pub error: Option<String>,
    pub deleting: bool,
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
    content = content.child(text(label.clone()).font(type_::BODY).color(color));
    el().key(key)
        .role("menuitem")
        .label(label.clone())
        .help(label)
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .w_full()
        .px(12.0)
        .py(7.0)
        .hover_fill(t.surface_muted)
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
        .w(210.0)
        .py(4.0)
        .radius(4.0)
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
        .px(8.0)
        .py(3.0)
        .radius(4.0)
        .hover_fill(rgb_hex(t, 240, 241, 243))
        .child(icon(&ELLIPSIS_V, 13.0).color(rgb_hex(t, 108, 117, 125)))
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
    devices.sort_by(|left, right| match (left.last_updated, right.last_updated) {
        (None, None) => std::cmp::Ordering::Equal,
        (None, Some(_)) => std::cmp::Ordering::Less,
        (Some(_), None) => std::cmp::Ordering::Greater,
        (Some(left), Some(right)) => right.cmp(&left),
    });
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
    // small 19.2px, `.mb-2` 8px, with this column's 1px gaps.
    let mut height = 24.0 + 1.0 + 19.2;
    if !device.device_id.is_empty() && device.hostname != device.device_id {
        height += 1.0 + 19.2;
    }
    height + 8.0
}

fn device_card(
    s: &AppState,
    device: &DeviceGroup,
    core: &crate::model::CoreData,
    t: AwTheme,
) -> El {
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
    let mut name_col = col().gap(1.0).child(
        row()
            .center_y()
            .gap(8.0)
            .child(
                text(device.hostname.clone())
                    .font(rune::tok::TextStyle {
                        weight: 700.0,
                        ..type_::BODY
                    })
                    .color(t.text),
            )
            .children(if is_current {
                vec![
                    text("this device")
                        .font(rune::tok::TextStyle {
                            weight: 700.0,
                            ..type_::SMALL
                        })
                        .color(Color::WHITE)
                        .px(5.0)
                        .py(1.0)
                        .radius(4.0)
                        .fill(rgb_hex(t, 23, 162, 184)),
                ]
            } else {
                vec![]
            }),
    );
    if !device.device_id.is_empty() && device.hostname != device.device_id {
        name_col = name_col.child(
            text(format!("ID: {}", device.device_id))
                .font(type_::SMALL)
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
                    .child(text("Last updated").font(type_::SMALL).color(t.text_muted))
                    .child(text(friendly_time(updated)).font(type_::SMALL).color(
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
            text("No events recorded yet")
                .font(type_::SMALL)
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
                .child(icon(device_glyph, 19.0).color(if unknown {
                    t.text_muted
                } else {
                    rgb_hex(t, 108, 117, 125)
                }))
                .child(name_col),
        )
        .child(kebab(
            format!("kebab-host-{}", device.hostname),
            host_menu_id.clone(),
            format!("More actions for {}", device.hostname),
            t,
        ));

    let mut card = col()
        .key(format!("device-{}", device.hostname))
        .w_full()
        .padding(CARD_PAD)
        .radius(4.0)
        .fill(if unknown {
            rgb_hex(t, 251, 251, 251)
        } else {
            t.surface
        })
        .border(1.0, t.border_light)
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
        card = card.child(bucket_row(s, bucket, t));
    }

    // Host-level open menu (top right of the card)
    if state.open_menu.as_deref() == Some(host_menu_id.as_str()) {
        let host = device.hostname.clone();
        let ids: Vec<String> = device.buckets.iter().map(|b| b.id.clone()).collect();
        let bucket_count = ids.len();
        let menu = menu_panel(
            format!("menu-host-{host}"),
            CARD_PAD + 28.0,
            t,
            vec![
                menu_item(
                    format!("menu-delete-host-{host}"),
                    "Delete all buckets for this host".to_string(),
                    Some(&TRASH),
                    true,
                    t,
                    move |s: &mut AppState, _tx: &mut Tx| {
                        s.pages.buckets.open_menu = None;
                        s.pages.buckets.confirm_delete_host = Some(DeleteHost {
                            hostname: host.clone(),
                            bucket_ids: ids.clone(),
                            error: None,
                            deleting: false,
                        });
                    },
                )
                .help(format!(
                    "Delete all {} buckets for {}",
                    bucket_count, device.hostname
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
                    "Export bucket as JSON".to_string(),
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
                    "Export events as CSV".to_string(),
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
                    "Delete bucket".to_string(),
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
                .mt(6.0)
                .px(8.0)
                .py(4.0)
                .gap(5.0)
                .radius(4.0)
                .fill(rgb_hex(t, 255, 243, 205))
                .border(1.0, rgb_hex(t, 255, 238, 186))
                .child(icon(&EXCLAMATION_TRIANGLE, 12.0).color(rgb_hex(t, 133, 100, 4)))
                .child(text(msg).font(type_::SMALL).color(rgb_hex(t, 133, 100, 4))),
        );
    }

    el().w_full().pb(16.0).child(card)
}

fn bucket_row(_s: &AppState, bucket: &Bucket, t: AwTheme) -> El {
    let id = bucket.id.clone();
    let (updated_text, updated_color) = match bucket_last_updated(bucket) {
        Some(ts) => (
            compact_relative_time(ts),
            if is_recent(ts) {
                t.success
            } else {
                t.text_muted
            },
        ),
        None => ("no events".to_string(), t.text_muted),
    };
    let updated = text(updated_text.clone())
        .font(type_::SMALL)
        .color(updated_color);
    // Same underline construction as rune-kit's link control, but kept inline
    // because upstream places the timestamp at the far edge inside the anchor:
    // the kit control's trailing slot does not flex to the right edge.
    let underline_bottom =
        ((type_::MONO_SMALL.line_height - type_::MONO_SMALL.size) * 0.5 - 1.0).max(0.0);
    let label_wrap = el()
        .key(format!("link-label-{id}"))
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .a11y_hidden()
        .child(
            text(id.clone())
                .font(type_::MONO_SMALL)
                .color(t.text)
                .truncate(),
        )
        .child(
            el().key(format!("link-underline-{id}"))
                .pin(Some(0.0), None, Some(0.0), Some(underline_bottom))
                .h(1.0)
                .fill(t.text)
                .a11y_hidden()
                .group_opacity(0.0, 1.0),
        );
    let menu_id = format!("bucket:{}", bucket.id);
    let link_id = id.clone();
    let link = el()
        .key(format!("link-{id}"))
        .role("link")
        .label(format!("{id} {updated_text}"))
        .help(format!("Open bucket: {id}"))
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .hover_group()
        // Upstream `.bucket-link`: the id and timestamp are one anchor with
        // 0.4rem/0.3rem padding; only the kebab is a sibling outside it.
        .px(4.8)
        .py(6.4)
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
        .h(ROW_H)
        .hover_fill(rgb_hex(t, 245, 245, 245))
        .border_sides([1.0, 0.0, 0.0, 0.0], rgb_hex(t, 222, 226, 230))
        .child(row().w_full().center_y().child(link).child(kebab(
            format!("kebab-{menu_id}"),
            menu_id,
            "More".to_string(),
            t,
        )))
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
    if state.exporting || state.export_loader.is_pending() || state.export_write_loader.is_pending()
    {
        return;
    }
    let generation = next_generation(&mut state.export_generation);
    state.exporting = true;
    state.export_error = None;
    let request = ExportRequest {
        generation,
        server_url: s.server_url.clone(),
        kind,
        filename,
    };
    state.export_loader.request(request, |request| {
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
}

fn start_export_write(s: &mut AppState, request: ExportWriteRequest) {
    s.pages
        .buckets
        .export_write_loader
        .request(request, |request| {
            let result = util::write_file(&request.path, &request.contents);
            (request, result)
        });
}

/// Applies the export-generation answer on the UI thread. A successful answer
/// only opens the save dialog; the potentially large write itself is another
/// `Latest` request started after the user picks a destination.
pub(crate) fn apply_export_answer(
    s: &mut AppState,
    request: ExportRequest,
    result: Result<String, String>,
    tx: &mut Tx,
) {
    if request.generation != s.pages.buckets.export_generation {
        return;
    }
    match result {
        Ok(contents) => {
            let filename = request.filename.clone();
            let generation = request.generation;
            let options = rune::FileDialogOptions {
                title: "Export".into(),
                file_name: Some(filename.clone()),
                ..Default::default()
            };
            tx.save_file(options, move |s: &mut AppState, answer, _tx| {
                if s.pages.buckets.export_generation != generation {
                    return;
                }
                match answer {
                    Ok(Some(path)) => start_export_write(
                        s,
                        ExportWriteRequest {
                            generation,
                            filename,
                            path,
                            contents,
                        },
                    ),
                    Ok(None) => {
                        s.pages.buckets.exporting = false;
                    }
                    Err(err) => {
                        s.pages.buckets.exporting = false;
                        s.pages.buckets.export_error = Some(format!("Export failed: {err}"));
                    }
                }
            });
        }
        Err(err) => {
            s.pages.buckets.exporting = false;
            s.pages.buckets.export_error = Some(format!("Export failed: {err}"));
        }
    }
}

pub(crate) fn apply_export_write_answer(
    s: &mut AppState,
    request: ExportWriteRequest,
    result: Result<(), String>,
) {
    if request.generation != s.pages.buckets.export_generation {
        return;
    }
    s.pages.buckets.exporting = false;
    match result {
        Ok(()) => {
            s.pages.buckets.notice = Some(format!("Exported {}", request.filename));
        }
        Err(err) => {
            s.pages.buckets.export_error = Some(format!("Export failed: {err}"));
        }
    }
}

fn import_file(s: &mut AppState, path: &std::path::Path) {
    let state = &mut s.pages.buckets;
    if state.importing || state.import_loader.is_pending() {
        return;
    }
    let generation = next_generation(&mut state.import_generation);
    state.importing = true;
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
    let state = &mut s.pages.buckets;
    state.importing = false;
    match result {
        Ok(()) => {
            state.import_success = true;
        }
        Err(err) => {
            state.import_error = Some(err);
        }
    }
}

fn start_delete_mutation(s: &mut AppState, request: DeleteRequest) {
    s.pages.buckets.delete_loader.request(request, |request| {
        let result = match &request {
            DeleteRequest::Bucket {
                server_url,
                bucket_id,
                ..
            } => util::delete_bucket(server_url, bucket_id),
            DeleteRequest::Host {
                server_url,
                bucket_ids,
                ..
            } => util::delete_buckets(server_url, bucket_ids),
        };
        (request, result)
    });
}

fn begin_delete_bucket(s: &mut AppState, bucket_id: String) {
    if s.pages.buckets.delete_loader.is_pending() {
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
    if s.pages.buckets.delete_loader.is_pending() {
        return;
    }
    let (hostname, bucket_ids) = {
        let Some(selection) = s.pages.buckets.confirm_delete_host.as_mut() else {
            return;
        };
        selection.deleting = true;
        selection.error = None;
        (selection.hostname.clone(), selection.bucket_ids.clone())
    };
    let generation = next_generation(&mut s.pages.buckets.delete_generation);
    start_delete_mutation(
        s,
        DeleteRequest::Host {
            generation,
            server_url: s.server_url.clone(),
            hostname,
            bucket_ids,
        },
    );
}

pub(crate) fn apply_delete_answer(
    s: &mut AppState,
    request: DeleteRequest,
    result: Result<(), String>,
) {
    // A delete that was superseded may already have reached the server. Its UI
    // answer is stale, but refreshing the catalogue is not a rollback.
    s.force_refresh = true;
    if request.generation() != s.pages.buckets.delete_generation {
        return;
    }
    match request {
        DeleteRequest::Bucket { .. } => match result {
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
        DeleteRequest::Host { .. } => match result {
            Ok(()) => {
                s.pages.buckets.confirm_delete_host = None;
            }
            Err(error) => {
                if let Some(selection) = s.pages.buckets.confirm_delete_host.as_mut() {
                    selection.deleting = false;
                    selection.error = Some(error);
                }
            }
        },
    }
}

fn alert(
    key: &str,
    _t: AwTheme,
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
        .mt(8.0)
        .px(20.0)
        .py(12.0)
        .radius(4.0)
        .fill(bg)
        .border(1.0, border)
        .child(
            text(body)
                .font(type_::BODY)
                .color(fg)
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .child(
            text("×")
                .font(type_::BODY)
                .color(fg)
                .key(format!("dismiss-alert-{key}"))
                .role("button")
                .label("Dismiss alert")
                .focusable(true)
                .focus_on_press()
                .press_on_return()
                .cursor(Cursor::Pointer)
                .px(4.0)
                .on_press(on_dismiss),
        )
}

fn modal_frame(title: String, t: AwTheme, body: El, buttons: El) -> El {
    el().key("modal-scrim")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .modal(true, |s: &mut AppState| close_delete_modals(s))
        .fill(Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.45,
        })
        .center()
        .child(
            col()
                .key("modal-dialog")
                .role("dialog")
                .label(title.clone())
                .w(500.0)
                .radius(5.0)
                .fill(t.surface)
                .border(1.0, t.border_light)
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .center_y()
                        .px(16.0)
                        .py(12.0)
                        .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light)
                        .child(text(title).font(type_::H5).color(t.text))
                        .child(
                            text("×")
                                .font(type_::BODY)
                                .color(t.text_muted)
                                .key("modal-close")
                                .role("button")
                                .label("Close")
                                .focusable(true)
                                .focus_on_press()
                                .press_on_return()
                                .cursor(Cursor::Pointer)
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
        .px(12.0)
        .py(6.0)
        .radius(4.0)
        .fill(fill.unwrap_or(t.surface))
        .border(1.0, t.border)
        .child(text(label).font(type_::BODY).color(if !enabled {
            t.text_muted
        } else if fill.is_some() {
            Color::WHITE
        } else {
            t.text
        }));
    if enabled {
        button
            .focus_on_press()
            .press_on_return()
            .hover_fill(if fill.is_some() {
                fill.unwrap()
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

pub fn view(s: &AppState, _cx: &mut Cx<AppState>, t: AwTheme) -> El {
    let state = &s.pages.buckets;
    let kit = Kit::neutral(false);
    let Some(core) = s.core_ready() else {
        return page_card("page-buckets", t)
            .child(page_title("Buckets", t))
            .child(
                row()
                    .center_y()
                    .gap(8.0)
                    .mt(14.0)
                    .child(Spinner::new().size(16.0).color(t.text_muted).build(&kit))
                    .child(
                        text("Loading buckets…")
                            .font(type_::BODY)
                            .color(t.text_muted),
                    ),
            );
    };

    let devices = group_devices(core);
    let mut page = page_card("page-buckets", t)
        .gap(0.0)
        .child(page_title("Buckets", t).mb(12.0));

    // Upstream has no dedicated empty-state copy: with no devices the list is
    // simply absent and the import/export section remains available below.
    for device in &devices {
        page = page.child(device_card(s, device, core, t));
    }

    // Import/export section
    page = page.child(
        text("Import and export buckets")
            .font(type_::H4)
            .color(t.text)
            .mt(24.0)
            .mb(8.0),
    );

    let mut import_card = col()
        .key("import-card")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .radius(4.0)
        .border(1.0, t.border_light)
        .fill(t.surface)
        .child(
            el().w_full()
                .fill(rgb_hex(t, 247, 247, 247))
                .child(
                    text("Import buckets")
                        .font(type_::BODY)
                        .color(t.text)
                        .px(20.0)
                        .py(12.0)
                        .w_full(),
                )
                .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light),
        );
    if state.import_success {
        import_card = import_card.child(el().w_full().px(20.0).pt(12.0).child(alert(
            "import-success",
            t,
            rgb_hex(t, 212, 237, 218),
            rgb_hex(t, 195, 230, 203),
            rgb_hex(t, 21, 87, 36),
            "Import completed successfully!".to_string(),
            |s, _tx| s.pages.buckets.import_success = false,
        )));
    }
    if let Some(err) = &state.import_error {
        import_card = import_card.child(el().w_full().px(20.0).pt(12.0).child(alert(
            "import-error",
            t,
            rgb_hex(t, 248, 215, 218),
            rgb_hex(t, 245, 198, 203),
            rgb_hex(t, 114, 28, 36),
            err.clone(),
            |s, _tx| s.pages.buckets.import_error = None,
        )));
    }
    import_card = import_card.child(
        el().w_full().px(20.0).pt(20.0).child(
            el().key("import-dropzone")
                .w_full()
                .h(38.0)
                .radius(4.0)
                .border(1.0, rgb_hex(t, 206, 212, 218))
                .fill(t.surface)
                .center_y()
                .cursor(if state.importing {
                    Cursor::Default
                } else {
                    Cursor::Pointer
                })
                .role("button")
                .label("Choose or drop a file here...")
                .focusable(!state.importing)
                .focus_on_press()
                .press_on_return()
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .child(
                            text("Choose or drop a file here...")
                                .font(type_::BODY)
                                .color(t.text_muted)
                                .pl(10.0),
                        )
                        .child(spacer())
                        .child(
                            el().center()
                                .h(38.0)
                                .px(12.0)
                                .fill(rgb_hex(t, 233, 236, 239))
                                .border_sides([0.0, 0.0, 0.0, 1.0], rgb_hex(t, 206, 212, 218))
                                .child(
                                    text("Browse")
                                        .font(type_::BODY)
                                        .color(rgb_hex(t, 73, 80, 87)),
                                ),
                        ),
                )
                .on_press(|s: &mut AppState, tx: &mut Tx| {
                    if s.pages.buckets.importing {
                        return;
                    }
                    // Upstream does not set an `accept` filter on this file
                    // input: any chosen file is posted so aw-server's parse
                    // error remains the authoritative validation copy.
                    let options = rune::FileDialogOptions {
                        title: "Import buckets".into(),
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
                    .child(text("Importing...").font(type_::SMALL).color(t.text_muted)),
            ),
        );
    }
    import_card = import_card.child(
        el().px(20.0).pt(8.0).pb(20.0).child(
            text("Provide a JSON file exported from a single bucket or from multiple buckets. Import fails if a bucket with the same ID already exists.")
                .font(type_::SMALL)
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
        icon(&DOWNLOAD, 13.0).color(rgb_hex(t, 108, 117, 125))
    };
    let mut export_card = col()
        .key("export-card")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .radius(4.0)
        .border(1.0, t.border_light)
        .fill(t.surface)
        .child(
            el().w_full().fill(rgb_hex(t, 247, 247, 247)).child(
                text("Export buckets")
                    .font(type_::BODY)
                    .color(t.text)
                    .px(20.0)
                    .py(12.0)
                    .w_full(),
            )
            .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light),
        )
        .child(
            el().px(20.0).pt(20.0).child(
                text("Download every bucket on this server as a single JSON file. Use this for backups.")
                    .font(type_::SMALL)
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
                .pb(if state.export_error.is_some() { 0.0 } else { 20.0 })
                .child(
                el()
                    .key("export-all-button")
                    .role("button")
                    .label("Export all buckets as JSON")
                    .focusable(!state.exporting)
                    .focus_on_press()
                    .press_on_return()
                    .cursor(if state.exporting {
                        Cursor::Default
                    } else {
                        Cursor::Pointer
                    })
                    .px(10.0)
                    .py(5.0)
                    .radius(4.0)
                    .border(1.0, rgb_hex(t, 108, 117, 125))
                    .fill(t.surface)
                    .hover_fill(t.surface_muted)
                    .child(
                        row()
                            .center_y()
                            .gap(6.0)
                            .child(export_glyph)
                            .child(
                                text(if state.exporting {
                                    "Exporting..."
                                } else {
                                    "Export all buckets as JSON"
                                })
                                .font(type_::LABEL)
                                .color(rgb_hex(t, 108, 117, 125)),
                            ),
                    )
                    .on_press(|s: &mut AppState, _tx: &mut Tx| {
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
            rgb_hex(t, 248, 215, 218),
            rgb_hex(t, 245, 198, 203),
            rgb_hex(t, 114, 28, 36),
            err.clone(),
            |s, _tx| s.pages.buckets.export_error = None,
        )));
    }

    page = page.child(
        row()
            .w_full()
            .items_start()
            .gap(0.0)
            .child(import_card)
            .child(export_card),
    );

    if let Some(notice) = &state.notice {
        page = page.child(alert(
            "export-notice",
            t,
            rgb_hex(t, 212, 237, 218),
            rgb_hex(t, 195, 230, 203),
            rgb_hex(t, 21, 87, 36),
            notice.clone(),
            |s, _tx| s.pages.buckets.notice = None,
        ));
    }

    page = page.child(hairline(t.border_light).w_full().mt(16.0));

    page = page.child(
        row()
            .w_full()
            .mt(16.0)
            .px(20.0)
            .py(12.0)
            .radius(4.0)
            .fill(t.info)
            .border(1.0, rgb_hex(t, 190, 229, 235))
            .child(
                row()
                    .gap(4.0)
                    .child(
                        text("Are you looking to collect more data? Check out")
                            .font(type_::BODY)
                            .color(rgb_hex(t, 12, 84, 96)),
                    )
                    .child(
                        text("the docs")
                            .font(type_::BODY)
                            .color(t.primary)
                            .cursor(Cursor::Pointer)
                            .role("link")
                            .label("the docs")
                            .on_press(|_s: &mut AppState, tx: &mut Tx| {
                                let _ = tx.open_url(
                                    "https://docs.activitywatch.net/en/latest/watchers.html",
                                );
                            }),
                    )
                    .child(text(".").font(type_::BODY).color(rgb_hex(t, 12, 84, 96))),
            ),
    );

    // Delete bucket confirmation modal
    if let Some(bucket_id) = state.confirm_delete_bucket.clone() {
        let mut body = col()
            .px(16.0)
            .py(16.0)
            .gap(8.0)
            .child(
                text(format!(
                    "Are you sure you want to delete bucket \"{bucket_id}\"?"
                ))
                .font(type_::BODY)
                .color(t.text),
            )
            .child(
                text("This is permanent and cannot be undone!")
                    .font(rune::tok::TextStyle {
                        weight: 700.0,
                        ..type_::BODY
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
                            .font(type_::BODY)
                            .color(rgb_hex(t, 114, 28, 36)),
                    ),
            );
        }
        let id_for_confirm = bucket_id.clone();
        let deleting = state.delete_loader.is_pending();
        let buttons = row()
            .w_full()
            .justify_end()
            .gap(8.0)
            .px(16.0)
            .py(12.0)
            .child(modal_button(
                "delete-cancel",
                "Cancel".into(),
                None,
                true,
                t,
                |s, _tx| close_delete_modals(s),
            ))
            .child(modal_button(
                "delete-confirm",
                if deleting {
                    "Deleting...".into()
                } else {
                    "Confirm".into()
                },
                Some(t.danger),
                !deleting,
                t,
                move |s, _tx| {
                    begin_delete_bucket(s, id_for_confirm.clone());
                },
            ));
        page = page.child(modal_frame("Delete bucket?".into(), t, body, buttons));
    }

    // Delete host confirmation modal
    if let Some(selection) = &state.confirm_delete_host {
        let mut body = col()
            .px(16.0)
            .py(16.0)
            .gap(8.0)
            .child(
                text(format!(
                    "Are you sure you want to delete all {} buckets for host \"{}\"?",
                    selection.bucket_ids.len(),
                    selection.hostname
                ))
                .font(type_::BODY)
                .color(t.text),
            )
            .child(
                text("This is permanent and cannot be undone!")
                    .font(rune::tok::TextStyle {
                        weight: 700.0,
                        ..type_::BODY
                    })
                    .color(t.text),
            )
            .child(
                text("Buckets that will be deleted:")
                    .font(type_::SMALL)
                    .color(t.text_muted),
            );
        let mut id_list = col().w_full().pl(24.0);
        for id in &selection.bucket_ids {
            id_list = id_list.child(
                row()
                    .w_full()
                    .center_y()
                    .gap(6.0)
                    .child(text("•").font(type_::SMALL).color(t.text_muted))
                    .child(
                        text(id.clone())
                            .font(type_::MONO_SMALL)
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
                            .font(type_::BODY)
                            .color(rgb_hex(t, 114, 28, 36)),
                    ),
            );
        }
        let deleting = selection.deleting;
        let buttons = row()
            .w_full()
            .justify_end()
            .gap(8.0)
            .px(16.0)
            .py(12.0)
            .child(modal_button(
                "delete-host-cancel",
                "Cancel".into(),
                None,
                true,
                t,
                |s, _tx| close_delete_modals(s),
            ))
            .child(modal_button(
                "delete-host-confirm",
                if deleting {
                    "Deleting...".into()
                } else {
                    "Confirm".into()
                },
                Some(t.danger),
                !deleting,
                t,
                move |s, _tx| {
                    begin_delete_host(s);
                },
            ));
        page = page.child(modal_frame(
            format!("Delete all buckets for {}?", selection.hostname),
            t,
            body,
            buttons,
        ));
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
        assert!(!s.pages.buckets.importing);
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

        apply_delete_answer(&mut s, request, Err("Network Error".into()));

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

        apply_delete_answer(&mut s, request, Ok(()));

        assert!(s.pages.buckets.confirm_delete_bucket.is_none());
        assert!(s.pages.buckets.delete_bucket_error.is_none());
    }

    #[test]
    fn host_delete_failure_keeps_modal_with_partial_failure_error() {
        let mut s = AppState::default();
        s.pages.buckets.delete_generation = 3;
        s.pages.buckets.confirm_delete_host = Some(DeleteHost {
            hostname: "host".into(),
            bucket_ids: vec!["a".into(), "b".into()],
            error: None,
            deleting: true,
        });
        let request = DeleteRequest::Host {
            generation: 3,
            server_url: s.server_url.clone(),
            hostname: "host".into(),
            bucket_ids: vec!["a".into(), "b".into()],
        };

        apply_delete_answer(
            &mut s,
            request,
            Err("Deletion failed. Some buckets may not have been deleted.".into()),
        );

        let selection = s.pages.buckets.confirm_delete_host.as_ref().unwrap();
        assert!(!selection.deleting);
        assert_eq!(
            selection.error.as_deref(),
            Some("Deletion failed. Some buckets may not have been deleted.")
        );
        assert!(s.force_refresh);
    }

    #[test]
    fn host_delete_success_closes_modal() {
        let mut s = AppState::default();
        s.pages.buckets.delete_generation = 3;
        s.pages.buckets.confirm_delete_host = Some(DeleteHost {
            hostname: "host".into(),
            bucket_ids: vec!["a".into()],
            error: None,
            deleting: true,
        });
        let request = DeleteRequest::Host {
            generation: 3,
            server_url: s.server_url.clone(),
            hostname: "host".into(),
            bucket_ids: vec!["a".into()],
        };

        apply_delete_answer(&mut s, request, Ok(()));

        assert!(s.pages.buckets.confirm_delete_host.is_none());
        assert!(s.force_refresh);
    }

    #[test]
    fn stale_export_write_answer_is_discarded() {
        let mut s = AppState::default();
        s.pages.buckets.export_generation = 2;
        s.pages.buckets.exporting = true;
        let request = ExportWriteRequest {
            generation: 1,
            filename: "old.json".into(),
            path: PathBuf::from("old.json"),
            contents: "{}".into(),
        };

        apply_export_write_answer(&mut s, request, Ok(()));

        assert!(s.pages.buckets.exporting);
        assert!(s.pages.buckets.notice.is_none());
    }

    #[test]
    fn current_export_write_answer_preserves_notice_text() {
        let mut s = AppState::default();
        s.pages.buckets.export_generation = 2;
        s.pages.buckets.exporting = true;
        let request = ExportWriteRequest {
            generation: 2,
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
}
