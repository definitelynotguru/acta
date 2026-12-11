pub mod util;

use crate::theme::awtype as type_;
use aw_models::Bucket;
use rune::{Color, Cursor, Cx, El, Icon, Tx, col, el, hairline, icon, row, spacer, text};

use crate::AppState;
use crate::routes::Route;
use crate::shell::{page_card, page_title, section_title};
use crate::theme::AwTheme;

use util::{compact_relative_time, friendly_time, is_recent, sorted_buckets};

const ROW_H: f32 = 33.0;
const HEADER_H: f32 = 48.0;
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

#[derive(Default)]
pub struct State {
    /// `host:<hostname>` or `bucket:<id>` of the currently open kebab menu.
    pub open_menu: Option<String>,
    pub confirm_delete_bucket: Option<String>,
    pub confirm_delete_host: Option<DeleteHost>,
    pub import_success: bool,
    pub import_error: Option<String>,
    pub importing: bool,
    pub export_error: Option<String>,
    pub exporting: bool,
    /// Transient notice after a file was written, e.g. `Exported aw-buckets-export.json`.
    pub notice: Option<String>,
}

pub struct DeleteHost {
    pub hostname: String,
    pub bucket_ids: Vec<String>,
    pub error: Option<String>,
    pub deleting: bool,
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
        .label(label)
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

fn kebab(key: String, menu_id: String, title: &'static str, t: AwTheme) -> El {
    el().key(key)
        .role("button")
        .label(title)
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
    hostname: String,
    hostnames: Vec<String>,
    device_id: String,
    device_ids: Vec<String>,
    buckets: Vec<Bucket>,
    last_updated: Option<chrono::DateTime<chrono::Utc>>,
}

fn group_devices(core: &crate::model::CoreData) -> Vec<DeviceGroup> {
    let mut groups: std::collections::HashMap<String, Vec<Bucket>> =
        std::collections::HashMap::new();
    for bucket in core.buckets.values() {
        let key = if bucket.hostname.is_empty() {
            "unknown".to_string()
        } else {
            bucket.hostname.clone()
        };
        groups.entry(key).or_default().push(bucket.clone());
    }
    let mut devices: Vec<DeviceGroup> = groups
        .into_iter()
        .map(|(_, buckets)| {
            let mut hostnames: Vec<String> = buckets
                .iter()
                .map(|b| {
                    if b.hostname.is_empty() {
                        b.data
                            .get("hostname")
                            .and_then(|v| v.as_str())
                            .unwrap_or("unknown")
                            .to_string()
                    } else {
                        b.hostname.clone()
                    }
                })
                .collect();
            hostnames.sort();
            hostnames.dedup();
            let mut device_ids: Vec<String> = buckets
                .iter()
                .map(|b| {
                    b.data
                        .get("device_id")
                        .and_then(|v| v.as_str())
                        .map(str::to_string)
                        .unwrap_or_else(|| b.hostname.clone())
                })
                .collect();
            device_ids.sort();
            device_ids.dedup();
            let hostname_set: std::collections::HashSet<String> =
                hostnames.iter().map(|h| h.to_lowercase()).collect();
            let uuid_like =
                |id: &str| id.len() == 36 && id.chars().filter(|c| *c == '-').count() == 4;
            let device_id = device_ids
                .iter()
                .find(|id| uuid_like(id))
                .cloned()
                .or_else(|| {
                    device_ids
                        .iter()
                        .find(|id| !hostname_set.contains(&id.to_lowercase()))
                        .cloned()
                })
                .or_else(|| device_ids.first().cloned())
                .unwrap_or_default();
            let last_updated = buckets.iter().filter_map(|b| b.last_updated).max();
            DeviceGroup {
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
    // Sort by last_updated descending, current device first.
    devices.sort_by_key(|d| std::cmp::Reverse(d.last_updated));
    if let Some(pos) = devices.iter().position(|d| d.hostname == core.hostname) {
        let current = devices.remove(pos);
        devices.insert(0, current);
    }
    devices
}

fn run_checks(device: &DeviceGroup) -> Vec<String> {
    let mut messages = Vec::new();
    if device.hostnames.len() > 1 {
        messages.push(format!(
            "Device known by several hostnames: {}",
            device.hostnames.join(", ")
        ));
    }
    if device.device_ids.len() > 1 {
        messages.push(format!(
            "Device known by several IDs: {}",
            device.device_ids.join(", ")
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

fn device_card(
    s: &AppState,
    device: &DeviceGroup,
    core: &crate::model::CoreData,
    t: AwTheme,
) -> El {
    let state = &s.pages.buckets;
    let unknown = device.hostname == "unknown";
    let is_current = core.hostname == device.hostname;
    let android = device
        .buckets
        .iter()
        .any(|b| b._type.contains("android") || b.client.contains("android"));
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
            .gap(6.0)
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
    let has_events = device.buckets.iter().any(|b| b.last_updated.is_some());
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
                .items_start()
                .gap(8.0)
                .child(
                    icon(device_glyph, 17.0)
                        .color(if unknown {
                            t.text_muted
                        } else {
                            rgb_hex(t, 108, 117, 125)
                        })
                        .pt(3.0),
                )
                .child(name_col),
        )
        .child(kebab(
            format!("kebab-host-{}", device.hostname),
            host_menu_id.clone(),
            "More actions",
            t,
        ));

    let mut card = col()
        .key(format!("device-{}", device.hostname))
        .w_full()
        .padding(CARD_PAD)
        .radius(6.0)
        .fill(if unknown {
            rgb_hex(t, 251, 251, 251)
        } else {
            t.surface
        })
        .border(1.0, t.border_light)
        .child(header)
        .child(el().h(6.0));

    // Bucket rows
    let rows = sorted_buckets(device.buckets.iter());
    let mut open_menu_top: Option<(String, f32)> = None;
    for (index, bucket) in rows.iter().enumerate() {
        let menu_id = format!("bucket:{}", bucket.id);
        if state.open_menu.as_deref() == Some(menu_id.as_str()) {
            open_menu_top = Some((
                menu_id.clone(),
                CARD_PAD + HEADER_H + index as f32 * ROW_H + ROW_H - 4.0,
            ));
        }
        card = card.child(bucket_row(s, bucket, t));
    }

    // Host-level open menu (top right of the card)
    if state.open_menu.as_deref() == Some(host_menu_id.as_str()) {
        let host = device.hostname.clone();
        let ids: Vec<String> = device.buckets.iter().map(|b| b.id.clone()).collect();
        let menu = menu_panel(
            format!("menu-host-{host}"),
            CARD_PAD + 30.0,
            t,
            vec![menu_item(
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
            )],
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
                    move |s: &mut AppState, tx: &mut Tx| {
                        s.pages.buckets.open_menu = None;
                        let id = id_for_json.clone();
                        export_with_save_dialog(
                            s,
                            tx,
                            format!("aw-bucket-export-{id}.json"),
                            move |server_url| util::export_bucket_json(server_url, &id),
                        );
                    },
                ),
                menu_item(
                    format!("menu-export-csv-{bucket_id}"),
                    "Export events as CSV".to_string(),
                    Some(&DOWNLOAD),
                    false,
                    t,
                    move |s: &mut AppState, tx: &mut Tx| {
                        s.pages.buckets.open_menu = None;
                        let id = id_for_csv.clone();
                        export_with_save_dialog(
                            s,
                            tx,
                            format!("aw-events-export-{id}.csv"),
                            move |server_url| util::export_bucket_csv(server_url, &id),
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

    el().w_full().pb(10.0).child(card)
}

fn bucket_row(_s: &AppState, bucket: &Bucket, t: AwTheme) -> El {
    let id = bucket.id.clone();
    let updated = match bucket.last_updated {
        Some(ts) => text(compact_relative_time(ts))
            .font(type_::SMALL)
            .color(if is_recent(ts) {
                t.success
            } else {
                t.text_muted
            }),
        None => text("no events").font(type_::SMALL).color(t.text_muted),
    };
    let menu_id = format!("bucket:{}", bucket.id);
    el().key(format!("row-{id}"))
        .w_full()
        .h(ROW_H)
        .hover_fill(rgb_hex(t, 245, 245, 245))
        .border_sides([1.0, 0.0, 0.0, 0.0], rgb_hex(t, 222, 226, 230))
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    text(id.clone())
                        .font(type_::MONO_SMALL)
                        .color(t.text)
                        .key(format!("link-{id}"))
                        .role("link")
                        .label(format!("Open bucket: {id}"))
                        .focusable(true)
                        .focus_on_press()
                        .press_on_return()
                        .cursor(Cursor::Pointer)
                        .px(4.0)
                        .py(6.0)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                            crate::pages::bucket_detail::prefetch(s, &id);
                            s.route = Route::Bucket { id: id.clone() };
                        }),
                )
                .child(updated.px(6.0))
                .child(kebab(format!("kebab-{menu_id}"), menu_id, "More", t)),
        )
}

fn export_with_save_dialog(
    s: &mut AppState,
    tx: &mut Tx,
    filename: String,
    fetch: impl Fn(&str) -> Result<String, String> + 'static,
) {
    let server_url = s.server_url.clone();
    s.pages.buckets.exporting = true;
    s.pages.buckets.export_error = None;
    let result = fetch(&server_url);
    s.pages.buckets.exporting = false;
    match result {
        Ok(contents) => {
            let options = rune::FileDialogOptions {
                title: "Export".into(),
                file_name: Some(filename.clone()),
                ..Default::default()
            };
            tx.save_file(options, move |s: &mut AppState, answer, _tx| match answer {
                Ok(Some(path)) => match util::write_file(&path, &contents) {
                    Ok(()) => {
                        s.pages.buckets.notice = Some(format!("Exported {}", filename));
                    }
                    Err(err) => {
                        s.pages.buckets.export_error = Some(format!("Export failed: {err}"));
                    }
                },
                Ok(None) => {}
                Err(err) => {
                    s.pages.buckets.export_error = Some(format!("Export failed: {err}"));
                }
            });
        }
        Err(err) => {
            s.pages.buckets.export_error = Some(format!("Export failed: {err}"));
        }
    }
}

fn import_file(s: &mut AppState, path: &std::path::Path) {
    let state = &mut s.pages.buckets;
    state.importing = true;
    state.import_success = false;
    state.import_error = None;
    let result = std::fs::read_to_string(path)
        .map_err(|err| err.to_string())
        .and_then(|text| util::import_json(&s.server_url, &text));
    let state = &mut s.pages.buckets;
    state.importing = false;
    match result {
        Ok(()) => {
            state.import_success = true;
            s.force_refresh = true;
        }
        Err(err) => {
            state.import_error = Some(err);
        }
    }
}

fn alert(_t: AwTheme, bg: Color, border: Color, fg: Color, body: String) -> El {
    let key = format!("dismiss-alert-{body}");
    row()
        .w_full()
        .center_y()
        .mt(8.0)
        .px(12.0)
        .py(8.0)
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
                .key(key)
                .role("button")
                .label("Dismiss alert")
                .focusable(true)
                .focus_on_press()
                .press_on_return()
                .cursor(Cursor::Pointer)
                .px(4.0)
                .on_press(|s: &mut AppState, _tx: &mut Tx| {
                    s.pages.buckets.import_success = false;
                    s.pages.buckets.import_error = None;
                    s.pages.buckets.export_error = None;
                    s.pages.buckets.notice = None;
                }),
        )
}

fn modal_frame(title: String, t: AwTheme, body: El, buttons: El) -> El {
    el().key("modal-scrim")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .modal(true, |s: &mut AppState| {
            s.pages.buckets.confirm_delete_bucket = None;
            s.pages.buckets.confirm_delete_host = None;
        })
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
                .w(480.0)
                .radius(6.0)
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
                                .on_press(|s: &mut AppState, _tx: &mut Tx| {
                                    s.pages.buckets.confirm_delete_bucket = None;
                                    s.pages.buckets.confirm_delete_host = None;
                                }),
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
    t: AwTheme,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    el().key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .px(12.0)
        .py(6.0)
        .radius(4.0)
        .fill(fill.unwrap_or(t.surface))
        .hover_fill(if fill.is_some() {
            fill.unwrap()
        } else {
            t.surface_muted
        })
        .border(1.0, t.border)
        .child(text(label).font(type_::BODY).color(if fill.is_some() {
            Color::WHITE
        } else {
            t.text
        }))
        .on_press(on_press)
}

fn rgb_hex(_t: AwTheme, r: u8, g: u8, b: u8) -> Color {
    crate::theme::rgb(r, g, b)
}

pub fn view(s: &AppState, _cx: &mut Cx<AppState>, t: AwTheme) -> El {
    let state = &s.pages.buckets;
    let Some(core) = s.core_ready() else {
        return page_card("page-buckets", t)
            .child(page_title("Buckets", t))
            .child(
                text("Loading buckets…")
                    .font(type_::BODY)
                    .color(t.text_muted)
                    .mt(14.0),
            );
    };

    let devices = group_devices(core);
    let mut page = page_card("page-buckets", t)
        .gap(0.0)
        .child(page_title("Buckets", t).mb(12.0));

    if devices.is_empty() {
        page = page.child(text("No buckets yet").font(type_::BODY).color(t.text_muted));
    }
    for device in &devices {
        page = page.child(device_card(s, device, core, t));
    }

    // Import/export section
    page = page.child(
        text("Import and export buckets")
            .font(type_::H4)
            .color(t.text)
            .mt(16.0)
            .mb(8.0),
    );

    let mut import_card = col()
        .key("import-card")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .radius(6.0)
        .border(1.0, t.border_light)
        .fill(t.surface)
        .child(
            el().w_full()
                .fill(rgb_hex(t, 247, 247, 247))
                .child(
                    text("Import buckets")
                        .font(type_::BODY)
                        .color(t.text)
                        .px(16.0)
                        .py(9.0)
                        .w_full(),
                )
                .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light),
        );
    if state.import_success {
        import_card = import_card.child(alert(
            t,
            rgb_hex(t, 212, 237, 218),
            rgb_hex(t, 195, 230, 203),
            rgb_hex(t, 21, 87, 36),
            "Import completed successfully!".to_string(),
        ));
    }
    if let Some(err) = &state.import_error {
        import_card = import_card.child(alert(
            t,
            rgb_hex(t, 248, 215, 218),
            rgb_hex(t, 245, 198, 203),
            rgb_hex(t, 114, 28, 36),
            err.clone(),
        ));
    }
    import_card = import_card.child(
        el().w_full().px(12.0).pt(10.0).child(
            el().key("import-dropzone")
                .w_full()
                .h(38.0)
                .radius(4.0)
                .border(1.0, rgb_hex(t, 206, 212, 218))
                .fill(t.surface)
                .center_y()
                .cursor(Cursor::Pointer)
                .role("button")
                .label("Choose or drop a file here...")
                .focusable(true)
                .focus_on_press()
                .press_on_return()
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .child(
                            text(if state.importing {
                                "Importing..."
                            } else {
                                "Choose or drop a file here..."
                            })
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
                .on_press(|_s: &mut AppState, tx: &mut Tx| {
                    let options = rune::FileDialogOptions {
                        title: "Import buckets".into(),
                        ..Default::default()
                    }
                    .filter("JSON", &["json"]);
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
                })
                .accepts_extensions(&["json"]),
        ),
    );
    import_card = import_card.child(
        el().px(12.0).py(10.0).child(
            text("Provide a JSON file exported from a single bucket or from multiple buckets. Import fails if a bucket with the same ID already exists.")
                .font(type_::SMALL)
                .color(t.text_muted)
                .w_full()
                .wrap(),
        ),
    );

    let mut export_card = col()
        .key("export-card")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .radius(6.0)
        .border(1.0, t.border_light)
        .fill(t.surface)
        .child(
            el().w_full().fill(rgb_hex(t, 247, 247, 247)).child(
                text("Export buckets")
                    .font(type_::BODY)
                    .color(t.text)
                    .px(16.0)
                    .py(9.0)
                    .w_full(),
            )
            .border_sides([0.0, 0.0, 1.0, 0.0], t.border_light),
        )
        .child(
            el().px(12.0).pt(10.0).child(
                text("Download every bucket on this server as a single JSON file. Use this for backups.")
                    .font(type_::SMALL)
                    .color(t.text_muted)
                    .w_full()
                    .wrap(),
            ),
        )
        .child(
            row().w_full().px(12.0).py(10.0).child(
                el()
                    .key("export-all-button")
                    .role("button")
                    .label("Export all buckets as JSON")
                    .focusable(true)
                    .focus_on_press()
                    .press_on_return()
                    .cursor(Cursor::Pointer)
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
                            .child(icon(&DOWNLOAD, 13.0).color(rgb_hex(t, 108, 117, 125)))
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
                    .on_press(|s: &mut AppState, tx: &mut Tx| {
                        export_with_save_dialog(s, tx, "aw-buckets-export.json".to_string(), |server_url| {
                            util::export_all_json(server_url)
                        });
                    }),
            ),
        );
    if let Some(err) = &state.export_error {
        export_card = export_card.child(alert(
            t,
            rgb_hex(t, 248, 215, 218),
            rgb_hex(t, 245, 198, 203),
            rgb_hex(t, 114, 28, 36),
            err.clone(),
        ));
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
            t,
            rgb_hex(t, 212, 237, 218),
            rgb_hex(t, 195, 230, 203),
            rgb_hex(t, 21, 87, 36),
            notice.clone(),
        ));
    }

    page = page.child(hairline(t.border_light).w_full().mt(16.0));

    page = page.child(
        row()
            .w_full()
            .mt(12.0)
            .px(14.0)
            .py(10.0)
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
                        text("the docs.")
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
                    ),
            ),
    );

    // Delete bucket confirmation modal
    if let Some(bucket_id) = state.confirm_delete_bucket.clone() {
        let body = col()
            .px(16.0)
            .py(14.0)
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
        let id_for_confirm = bucket_id.clone();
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
                t,
                |s, _tx| {
                    s.pages.buckets.confirm_delete_bucket = None;
                },
            ))
            .child(modal_button(
                "delete-confirm",
                "Confirm".into(),
                Some(t.danger),
                t,
                move |s, _tx| {
                    if let Err(err) = util::delete_bucket(&s.server_url.clone(), &id_for_confirm) {
                        s.pages.buckets.export_error = Some(err);
                    }
                    s.pages.buckets.confirm_delete_bucket = None;
                    s.force_refresh = true;
                },
            ));
        page = page.child(modal_frame("Delete bucket?".into(), t, body, buttons));
    }

    // Delete host confirmation modal
    if let Some(selection) = &state.confirm_delete_host {
        let mut body = col()
            .px(16.0)
            .py(14.0)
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
                    .font(type_::LABEL)
                    .color(t.text_muted),
            );
        for id in &selection.bucket_ids {
            body = body.child(
                text(id.clone())
                    .font(type_::LABEL.mono())
                    .color(t.text_muted),
            );
        }
        if let Some(err) = &selection.error {
            body = body.child(text(err.clone()).font(type_::BODY).color(t.danger));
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
                t,
                |s, _tx| {
                    s.pages.buckets.confirm_delete_host = None;
                },
            ))
            .child(modal_button(
                "delete-host-confirm",
                if deleting {
                    "Deleting...".into()
                } else {
                    "Confirm".into()
                },
                Some(t.danger),
                t,
                move |s, _tx| {
                    let Some(selection) = s.pages.buckets.confirm_delete_host.take() else {
                        return;
                    };
                    let mut error = None;
                    for id in &selection.bucket_ids {
                        if let Err(err) = util::delete_bucket(&s.server_url.clone(), id) {
                            error = Some(
                                "Deletion failed. Some buckets may not have been deleted."
                                    .to_string(),
                            );
                            log::warn!("delete bucket {id}: {err}");
                        }
                    }
                    if let Some(error) = error {
                        s.pages.buckets.confirm_delete_host = Some(DeleteHost {
                            error: Some(error),
                            ..selection
                        });
                    }
                    s.force_refresh = true;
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
