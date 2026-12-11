use rust_embed::RustEmbed;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use rocket::http::uri::{Origin, Segments};
use rocket::http::{ContentType, Status};
use rocket::request::Request;
use rocket::response::{self, Responder, Response};
use rocket::serde::json::Json;
use rocket::State;
use unicode_normalization::UnicodeNormalization;

use crate::config::AWConfig;

use aw_datastore::Datastore;
use aw_models::Info;

#[derive(RustEmbed)]
#[folder = "$AW_WEBUI_DIR"]
struct EmbeddedAssets;

pub struct AssetResolver {
    asset_path: Option<PathBuf>,
}

impl AssetResolver {
    pub fn new(asset_path: Option<PathBuf>) -> Self {
        Self { asset_path }
    }

    fn resolve(&self, file_path: &str) -> Option<Vec<u8>> {
        if let Some(asset_path) = &self.asset_path {
            let content = std::fs::read(asset_path.join(file_path));
            if let Ok(data) = content {
                return Some(data);
            }
        }
        Some(EmbeddedAssets::get(file_path)?.data.to_vec())
    }

    /// Whether `index.html` resolves, from `--webpath` or the embedded bundle.
    pub fn has_index(&self) -> bool {
        self.resolve("index.html").is_some()
    }

    /// The web UI entry point, or an explanatory page (503) when this build
    /// has no web UI assets, instead of Rocket's bare 404.
    fn index_or_placeholder(&self) -> (Status, ContentType, Vec<u8>) {
        match self.resolve("index.html") {
            Some(data) => (Status::Ok, ContentType::HTML, data),
            None => {
                let checked = self
                    .asset_path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "(none; --webpath not set)".to_string());
                let html = missing_index_html(&checked);
                (
                    Status::ServiceUnavailable,
                    ContentType::HTML,
                    html.into_bytes(),
                )
            }
        }
    }
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn flask_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&#34;")
        .replace('\'', "&#39;")
}

fn missing_index_html(checked_path: &str) -> String {
    let escaped = html_escape(checked_path);
    format!(
        "<!DOCTYPE html><html><head><title>ActivityWatch: web UI missing</title></head>\
<body><h1>The web UI is not installed</h1>\
<p>aw-server is running, but this build has no <code>index.html</code>, \
neither embedded nor in the <code>--webpath</code> directory that was checked: \
<code>{escaped}</code>.</p>\
<p>The API still works: <a href=\"/api/0/info\">/api/0/info</a>. \
Build with <code>AW_WEBUI_DIR</code> pointing at a built aw-webui, or pass \
<code>--webpath</code>. See the <a href=\"https://docs.activitywatch.net/\">docs</a>.</p>\
</body></html>"
    )
}

// The Datastore is just a cheap handle to the DB worker thread (a crossbeam
// channel sender), which serializes all DB access internally. No mutex is
// needed here — wrapping it in one would serialize all HTTP requests, letting
// a slow query block every heartbeat.
pub struct ServerState {
    pub datastore: Datastore,
    /// Read-only handle on the same database for `/api/0/query`, so query
    /// reads never queue behind heartbeats on the writer's worker (#805).
    /// `None` for in-memory or encrypted databases; queries then use
    /// `datastore`. See `query_datastore`.
    pub reader: Option<Datastore>,
    pub asset_resolver: AssetResolver,
    pub device_id: String,
    /// Cache of query results for finished past periods (see `query_cache`).
    pub query_cache: std::sync::Arc<query_cache::QueryCache>,
    /// Set to false via config (`query_cache = false`) to bypass the cache.
    pub query_cache_enabled: bool,
    /// Time budget for one query request (`query_timeout_secs` in the config);
    /// `None` means unlimited.
    pub query_timeout: Option<std::time::Duration>,
    /// Serializes the read-modify-invalidate sequence in the event write
    /// handlers. Without it, two concurrent replacements of the same event
    /// could each invalidate only their own view of the old range and leave an
    /// intermediate period cached (see `bucket_events_create`).
    pub write_lock: std::sync::Mutex<()>,
    /// Serializes "any pending write overlaps this query? then flush the
    /// writer" in the query endpoint, so a second query cannot slip between a
    /// first one's check and its commit and read the old WAL snapshot.
    pub flush_lock: std::sync::Mutex<()>,
}

impl ServerState {
    /// Build a state with the default (enabled) query cache.
    pub fn new(datastore: Datastore, asset_resolver: AssetResolver, device_id: String) -> Self {
        Self {
            datastore,
            reader: None,
            asset_resolver,
            device_id,
            query_cache: std::sync::Arc::new(query_cache::QueryCache::new()),
            query_cache_enabled: true,
            query_timeout: Some(std::time::Duration::from_secs(300)),
            write_lock: std::sync::Mutex::new(()),
            flush_lock: std::sync::Mutex::new(()),
        }
    }

    /// The datastore queries read from: the reader when there is one.
    pub fn query_datastore(&self) -> &Datastore {
        self.reader.as_ref().unwrap_or(&self.datastore)
    }

    /// Call after anything that creates, deletes, renames or imports buckets:
    /// drops cached query results (the bucket list changed what queries
    /// resolve to). The reader's bucket cache is refreshed lazily on the next
    /// read via the `buckets_changed()` auto-reload in `handle_request`; an
    /// explicit synchronous `reader.reload_buckets()` here would block the
    /// endpoint handler thread waiting for the reader worker, which may be
    /// processing a long-running query.
    pub fn bucket_list_changed(&self) {
        self.query_cache.clear();
    }
}

#[macro_use]
mod util;
mod apikey;
mod bucket;
mod cors;
mod export;
mod extension_cors;
mod hostcheck;
mod import;
mod query;
pub mod query_cache;
mod settings;

#[cfg(target_os = "android")]
pub(crate) use settings::settings_datastore_key;
pub use util::HttpErrorJson;

#[get("/")]
fn root_index(state: &State<ServerState>) -> (Status, (ContentType, Vec<u8>)) {
    let (status, content_type, body) = state.asset_resolver.index_or_placeholder();
    (status, (content_type, body))
}

#[get("/css/<file..>")]
fn root_css(file: PathBuf, state: &State<ServerState>) -> Option<(ContentType, Vec<u8>)> {
    get_file(Path::new("css").join(file), state)
}

#[get("/fonts/<file..>")]
fn root_fonts(file: PathBuf, state: &State<ServerState>) -> Option<(ContentType, Vec<u8>)> {
    get_file(Path::new("fonts").join(file), state)
}

#[get("/js/<file..>")]
fn root_js(file: PathBuf, state: &State<ServerState>) -> Option<(ContentType, Vec<u8>)> {
    get_file(Path::new("js").join(file), state)
}

#[get("/static/<file..>")]
fn root_static(file: PathBuf, state: &State<ServerState>) -> Option<(ContentType, Vec<u8>)> {
    get_file(Path::new("static").join(file), state)
}

#[get("/favicon.ico")]
fn root_favicon(state: &State<ServerState>) -> Option<(ContentType, Vec<u8>)> {
    get_file("favicon.ico".into(), state)
}

#[get("/dark.css")]
fn root_dark(state: &State<ServerState>) -> Option<(ContentType, Vec<u8>)> {
    get_file("dark.css".into(), state)
}

#[get("/logo.png")]
fn root_logo(state: &State<ServerState>) -> Option<(ContentType, Vec<u8>)> {
    get_file("logo.png".into(), state)
}

#[get("/manifest.json")]
fn root_manifest(state: &State<ServerState>) -> Option<(ContentType, Vec<u8>)> {
    get_file("manifest.json".into(), state)
}

#[get("/")]
fn server_info(config: &State<AWConfig>, state: &State<ServerState>) -> Json<Info> {
    Json(Info {
        hostname: crate::hostname::hostname_string(),
        version: crate::version::version_string(),
        testing: config.testing,
        profile: crate::config::get_profile().to_string(),
        device_id: state.device_id.clone(),
    })
}

fn custom_static_names(config: &AWConfig) -> Vec<String> {
    let mut names = config.custom_static.keys().cloned().collect::<Vec<_>>();
    names.sort();
    names
}

struct RequestHost(String);

#[rocket::async_trait]
impl<'r> rocket::request::FromRequest<'r> for RequestHost {
    type Error = std::convert::Infallible;

    async fn from_request(req: &'r Request<'_>) -> rocket::request::Outcome<Self, Self::Error> {
        rocket::request::Outcome::Success(Self(
            req.headers()
                .get_one("host")
                .unwrap_or("localhost")
                .to_string(),
        ))
    }
}

struct FlaskRedirect {
    location: String,
}

impl<'r> Responder<'r, 'static> for FlaskRedirect {
    fn respond_to(self, _req: &'r Request<'_>) -> response::Result<'static> {
        let body = format!(
            "<!doctype html>\n<html lang=en>\n<title>Redirecting...</title>\n<h1>Redirecting...</h1>\n<p>You should be redirected automatically to the target URL: <a href=\"{0}\">{0}</a>. If not, click the link.\n",
            flask_escape(&self.location)
        );
        let len = body.len();
        Response::build()
            .status(Status::PermanentRedirect)
            .header(ContentType::HTML)
            .raw_header("Location", self.location)
            .sized_body(len, std::io::Cursor::new(body))
            .ok()
    }
}

struct CustomStaticMissing {
    body: String,
}

impl<'r> Responder<'r, 'static> for CustomStaticMissing {
    fn respond_to(self, _req: &'r Request<'_>) -> response::Result<'static> {
        let len = self.body.len();
        Response::build()
            .status(Status::NotFound)
            .header(ContentType::HTML)
            .sized_body(len, std::io::Cursor::new(self.body))
            .ok()
    }
}

fn flask_redirect_location(host: &str, uri: &Origin<'_>) -> String {
    let mut location = format!("http://{host}{}/", uri.path());
    if let Some(query) = uri.query() {
        location.push('?');
        location.push_str(query.as_str());
    }
    location
}

fn custom_static_missing_body(name: &str, path: &str) -> String {
    format!(
        "Static content: {} of watcher: {} not found!",
        flask_escape(path),
        flask_escape(name)
    )
}

enum CustomStaticIndexResponse {
    Names(Json<Vec<String>>),
    Redirect(FlaskRedirect),
}

impl<'r> Responder<'r, 'static> for CustomStaticIndexResponse {
    fn respond_to(self, req: &'r Request<'_>) -> response::Result<'static> {
        match self {
            Self::Names(json) => json.respond_to(req),
            Self::Redirect(redirect) => redirect.respond_to(req),
        }
    }
}

fn adler32(bytes: &[u8]) -> u32 {
    const MOD: u32 = 65_521;
    let mut a = 1u32;
    let mut b = 0u32;
    for byte in bytes {
        a = (a + u32::from(*byte)) % MOD;
        b = (b + a) % MOD;
    }
    (b << 16) | a
}

fn python_float_string(value: f64) -> String {
    let rendered = value.to_string();
    if !rendered.contains(['.', 'e', 'E']) {
        format!("{rendered}.0")
    } else {
        rendered
    }
}

fn http_date(timestamp: i64) -> String {
    chrono::DateTime::from_timestamp(timestamp, 0)
        .map(|dt| dt.format("%a, %d %b %Y %H:%M:%S GMT").to_string())
        .unwrap_or_else(|| "Thu, 01 Jan 1970 00:00:00 GMT".to_string())
}

fn is_http_token(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte))
}

fn content_disposition(filename: &str) -> String {
    if filename.is_ascii() {
        if is_http_token(filename) {
            format!("inline; filename={filename}")
        } else {
            let escaped = filename.replace('\\', "\\\\").replace('"', "\\\"");
            format!("inline; filename=\"{escaped}\"")
        }
    } else {
        let simple: String = filename
            .nfkd()
            .filter(|ch| ch.is_ascii())
            .collect::<String>();
        let mut quoted = String::new();
        for byte in filename.as_bytes() {
            let ch = *byte as char;
            if ch.is_ascii_alphanumeric() || "!#$&+-.^_`|~".contains(ch) {
                quoted.push(ch);
            } else {
                quoted.push_str(&format!("%{byte:02X}"));
            }
        }
        format!("inline; filename={simple}; filename*=UTF-8''{quoted}")
    }
}

fn flask_content_type_and_encoding(path: &Path) -> (String, Option<&'static str>) {
    let filename = path
        .file_name()
        .and_then(OsStr::to_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    let mut typed_name = filename.as_str();
    let mut encoding = None;
    for (suffix, value) in [(".gz", "gzip"), (".bz2", "bzip2"), (".xz", "xz")] {
        if let Some(stripped) = typed_name.strip_suffix(suffix) {
            typed_name = stripped;
            encoding = Some(value);
            break;
        }
    }
    let extension = typed_name.rsplit_once('.').map(|(_, extension)| extension);
    let mimetype = match extension {
        Some("html") | Some("htm") => "text/html".to_string(),
        Some("css") => "text/css".to_string(),
        Some("js") | Some("mjs") => "text/javascript".to_string(),
        Some("json") => "application/json".to_string(),
        Some("png") => "image/png".to_string(),
        Some("jpg") | Some("jpeg") => "image/jpeg".to_string(),
        Some("gif") => "image/gif".to_string(),
        Some("svg") => "image/svg+xml".to_string(),
        Some("wasm") => "application/wasm".to_string(),
        Some("ico") => "image/x-icon".to_string(),
        Some("txt") => "text/plain".to_string(),
        Some("xml") => "application/xml".to_string(),
        Some("pdf") => "application/pdf".to_string(),
        Some("mp4") => "video/mp4".to_string(),
        Some("webm") => "video/webm".to_string(),
        Some("woff") => "font/woff".to_string(),
        Some("woff2") => "font/woff2".to_string(),
        Some("ttf") => "font/ttf".to_string(),
        Some("otf") => "font/otf".to_string(),
        Some("eot") => "application/vnd.ms-fontobject".to_string(),
        Some("tar") => "application/x-tar".to_string(),
        Some(extension) => ContentType::from_extension(extension)
            .map(|content_type| {
                let media_type = content_type.media_type();
                format!("{}/{}", media_type.top(), media_type.sub())
            })
            .unwrap_or_else(|| "application/octet-stream".to_string()),
        None => "application/octet-stream".to_string(),
    };
    let content_type = if mimetype.starts_with("text/")
        || matches!(
            mimetype.as_str(),
            "application/ecmascript"
                | "application/javascript"
                | "application/sql"
                | "application/xml"
                | "application/xml-dtd"
                | "application/xml-external-parsed-entity"
        )
        || mimetype.ends_with("+xml")
    {
        format!("{mimetype}; charset=utf-8")
    } else {
        mimetype
    };
    (content_type, encoding)
}

fn flask_etag(path: &Path, mtime: f64, size: usize) -> String {
    let check = adler32(path.as_os_str().to_string_lossy().as_bytes());
    format!("\"{}-{}-{}\"", python_float_string(mtime), size, check)
}

fn etag_matches(header: &str, etag: &str) -> bool {
    header.split(',').any(|candidate| {
        let candidate = candidate.trim();
        candidate == "*"
            || candidate == etag
            || candidate
                .strip_prefix("W/")
                .is_some_and(|weak| weak == etag)
    })
}

fn parse_http_date_timestamp(value: &str) -> Option<i64> {
    let normalized = value.trim().replace("GMT", "+0000");
    if let Ok(date) = chrono::DateTime::parse_from_rfc2822(&normalized) {
        return Some(date.timestamp());
    }
    for format in [
        "%A, %d-%b-%y %H:%M:%S GMT",
        "%a, %d-%b-%y %H:%M:%S GMT",
        "%a %b %e %H:%M:%S %Y",
    ] {
        if let Ok(date) = chrono::NaiveDateTime::parse_from_str(value.trim(), format) {
            return Some(date.and_utc().timestamp());
        }
    }
    None
}

fn if_modified_since_matches(header: &str, mtime_seconds: i64) -> bool {
    parse_http_date_timestamp(header).is_some_and(|timestamp| timestamp >= mtime_seconds)
}

fn strong_etag_matches(header: &str, etag: &str) -> bool {
    header.split(',').any(|candidate| {
        let candidate = candidate.trim();
        candidate == "*" || candidate == etag
    })
}

fn has_parseable_etags(header: &str) -> bool {
    header.split(',').any(|candidate| {
        let candidate = candidate.trim();
        candidate == "*"
            || (candidate.len() >= 2 && candidate.starts_with('"') && candidate.ends_with('"'))
            || (candidate.len() >= 4 && candidate.starts_with("W/\"") && candidate.ends_with('"'))
    })
}

fn if_range_matches(header: &str, etag: &str, mtime_seconds: i64) -> bool {
    let trimmed = header.trim();
    if trimmed.starts_with('"') || trimmed.starts_with("W/") {
        etag_matches(trimmed, etag)
    } else {
        if_modified_since_matches(trimmed, mtime_seconds)
    }
}

fn parse_single_range(header: &str, size: usize) -> Option<(usize, usize)> {
    let spec = header.strip_prefix("bytes=")?.trim();
    if spec.is_empty() || spec.contains(',') {
        return None;
    }
    let (start, end) = spec.split_once('-')?;
    if size == 0 {
        return None;
    }
    let (start, end) = if start.is_empty() {
        if end.is_empty() || !end.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let suffix = end.parse::<usize>().ok()?;
        if suffix == 0 {
            (0, size - 1)
        } else {
            (size.saturating_sub(suffix), size - 1)
        }
    } else {
        if !start.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let start = start.parse::<usize>().ok()?;
        let end = if end.is_empty() {
            size - 1
        } else {
            if !end.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            end.parse::<usize>().ok()?.min(size - 1)
        };
        (start, end)
    };
    if start >= size || start > end {
        return None;
    }
    Some((start, end))
}

fn flask_range_not_satisfiable_body() -> &'static str {
    "<!doctype html>\n<html lang=en>\n<title>416 Requested Range Not Satisfiable</title>\n<h1>Requested Range Not Satisfiable</h1>\n<p>The server cannot provide the requested range.</p>\n"
}

struct FlaskFile {
    path: PathBuf,
}

fn flask_file_response(
    status: Status,
    disposition: String,
    content_type: String,
    content_encoding: Option<&'static str>,
    mtime_seconds: i64,
    etag: String,
    content_range: Option<String>,
    body: Vec<u8>,
) -> response::Result<'static> {
    let mut response = Response::build();
    response
        .status(status)
        .raw_header("Content-Disposition", disposition)
        .raw_header("Content-Type", content_type)
        .raw_header("Last-Modified", http_date(mtime_seconds))
        .raw_header("Cache-Control", "no-cache")
        .raw_header("ETag", etag);
    if let Some(encoding) = content_encoding {
        response.raw_header("Content-Encoding", encoding);
    }
    if content_range.is_some() {
        response.raw_header("Accept-Ranges", "bytes");
    }
    if let Some(content_range) = content_range {
        response.raw_header("Content-Range", content_range);
    }
    let len = body.len();
    response.sized_body(len, std::io::Cursor::new(body)).ok()
}

impl<'r> Responder<'r, 'static> for FlaskFile {
    fn respond_to(self, req: &'r Request<'_>) -> response::Result<'static> {
        let not_found = || {
            Response::build()
                .status(Status::NotFound)
                .header(ContentType::HTML)
                .sized_body(
                    flask_default_not_found_body().len(),
                    std::io::Cursor::new(flask_default_not_found_body()),
                )
                .ok()
        };

        let Ok(metadata) = std::fs::metadata(&self.path) else {
            return not_found();
        };
        if !metadata.is_file() {
            return not_found();
        }
        let Ok(bytes) = std::fs::read(&self.path) else {
            return not_found();
        };
        let size = bytes.len();
        let modified = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .unwrap_or_default();
        let mtime = modified.as_secs() as f64 + f64::from(modified.subsec_nanos()) / 1e9;
        let mtime_seconds = modified.as_secs() as i64;
        let etag = flask_etag(&self.path, mtime, size);
        let filename = self
            .path
            .file_name()
            .and_then(OsStr::to_str)
            .unwrap_or_default()
            .to_string();
        let disposition = content_disposition(&filename);

        let (content_type, content_encoding) = flask_content_type_and_encoding(&self.path);

        if size > 0 {
            if let Some(range_header) = req.headers().get_one("Range") {
                let if_range_allows = req
                    .headers()
                    .get_one("If-Range")
                    .is_none_or(|if_range| if_range_matches(if_range, &etag, mtime_seconds));
                if if_range_allows {
                    let Some((start, end)) = parse_single_range(range_header, size) else {
                        let body = flask_range_not_satisfiable_body();
                        return Response::build()
                            .status(Status::RangeNotSatisfiable)
                            .header(ContentType::HTML)
                            .raw_header("Content-Range", format!("bytes */{size}"))
                            .sized_body(body.len(), std::io::Cursor::new(body))
                            .ok();
                    };
                    return flask_file_response(
                        Status::PartialContent,
                        disposition,
                        content_type,
                        content_encoding,
                        mtime_seconds,
                        etag,
                        Some(format!("bytes {start}-{end}/{size}")),
                        bytes[start..=end].to_vec(),
                    );
                }
            }
        }

        let mut unmodified = req
            .headers()
            .get_one("If-Modified-Since")
            .is_some_and(|header| if_modified_since_matches(header, mtime_seconds));
        if let Some(header) = req.headers().get_one("If-None-Match") {
            if has_parseable_etags(header) {
                unmodified = etag_matches(header, &etag);
            }
        }
        let if_match = req.headers().get_one("If-Match");
        if let Some(header) = if_match {
            if has_parseable_etags(header) {
                unmodified = !strong_etag_matches(header, &etag);
            }
        }

        if unmodified {
            if if_match.is_some_and(has_parseable_etags) {
                return flask_file_response(
                    Status::PreconditionFailed,
                    disposition,
                    content_type,
                    content_encoding,
                    mtime_seconds,
                    etag,
                    None,
                    bytes,
                );
            }
            let mut response = Response::build();
            response
                .status(Status::NotModified)
                .raw_header("Content-Disposition", disposition)
                .raw_header("Cache-Control", "no-cache")
                .raw_header("ETag", etag);
            return response.ok();
        }

        flask_file_response(
            Status::Ok,
            disposition,
            content_type,
            content_encoding,
            mtime_seconds,
            etag,
            None,
            bytes,
        )
    }
}

enum CustomStaticFileResponse {
    File(FlaskFile),
    Missing(CustomStaticMissing),
}

impl<'r> Responder<'r, 'static> for CustomStaticFileResponse {
    fn respond_to(self, req: &'r Request<'_>) -> response::Result<'static> {
        match self {
            Self::File(file) => file.respond_to(req),
            Self::Missing(missing) => missing.respond_to(req),
        }
    }
}

fn flask_safe_relative_path(segments: &[&str]) -> Option<PathBuf> {
    if cfg!(windows)
        && segments
            .iter()
            .any(|segment| segment.contains('\\') || segment.contains(':'))
    {
        return None;
    }
    let mut normalized = Vec::new();
    for segment in segments {
        match *segment {
            "" | "." => {}
            ".." => {
                if matches!(normalized.last(), Some(last) if *last != "..") {
                    normalized.pop();
                } else {
                    normalized.push("..");
                }
            }
            segment => normalized.push(segment),
        }
    }
    if normalized.first() == Some(&"..") {
        return None;
    }
    let mut path = PathBuf::new();
    for segment in normalized {
        path.push(segment);
    }
    Some(path)
}

#[get("/pages/<name>/<path..>", rank = 2)]
fn custom_static_file(
    config: &State<AWConfig>,
    name: &str,
    path: Segments<'_, rocket::http::uri::fmt::Path>,
) -> CustomStaticFileResponse {
    let segments = path.clone().collect::<Vec<_>>();
    let display_path = segments.join("/");
    let Some(root) = config.custom_static.get(name) else {
        return CustomStaticFileResponse::Missing(CustomStaticMissing {
            body: custom_static_missing_body(name, &display_path),
        });
    };
    let Some(relative) = flask_safe_relative_path(&segments) else {
        return CustomStaticFileResponse::Missing(CustomStaticMissing {
            body: flask_default_not_found_body().to_string(),
        });
    };
    let file = Path::new(root).join(relative);
    if !file.is_file() {
        return CustomStaticFileResponse::Missing(CustomStaticMissing {
            body: flask_default_not_found_body().to_string(),
        });
    }
    CustomStaticFileResponse::File(FlaskFile { path: file })
}

enum CustomStaticRootResponse {
    File(FlaskFile),
    Missing(CustomStaticMissing),
    Redirect(FlaskRedirect),
}

impl<'r> Responder<'r, 'static> for CustomStaticRootResponse {
    fn respond_to(self, req: &'r Request<'_>) -> response::Result<'static> {
        match self {
            Self::File(file) => file.respond_to(req),
            Self::Missing(missing) => missing.respond_to(req),
            Self::Redirect(redirect) => redirect.respond_to(req),
        }
    }
}

#[get("/pages/<name>")]
async fn custom_static_root(
    config: &State<AWConfig>,
    uri: &Origin<'_>,
    host: RequestHost,
    name: &str,
) -> CustomStaticRootResponse {
    if !uri.path().ends_with('/') {
        return CustomStaticRootResponse::Redirect(FlaskRedirect {
            location: flask_redirect_location(&host.0, uri),
        });
    }

    let file = config
        .custom_static
        .get(name)
        .map(|dir| Path::new(dir).join("index.html"));
    if let Some(file) = file.filter(|file| file.is_file()) {
        return CustomStaticRootResponse::File(FlaskFile { path: file });
    }

    if config.custom_static.contains_key(name) {
        return CustomStaticRootResponse::Missing(CustomStaticMissing {
            body: flask_default_not_found_body().to_string(),
        });
    }

    CustomStaticRootResponse::Missing(CustomStaticMissing {
        body: custom_static_missing_body(name, "index.html"),
    })
}

#[get("/pages")]
fn custom_static_index(
    config: &State<AWConfig>,
    uri: &Origin<'_>,
    host: RequestHost,
) -> CustomStaticIndexResponse {
    if !uri.path().ends_with('/') {
        return CustomStaticIndexResponse::Redirect(FlaskRedirect {
            location: flask_redirect_location(&host.0, uri),
        });
    }
    CustomStaticIndexResponse::Names(Json(custom_static_names(config)))
}

fn get_file(file: PathBuf, state: &State<ServerState>) -> Option<(ContentType, Vec<u8>)> {
    let asset = state.asset_resolver.resolve(&file.display().to_string())?;

    let content_type = file
        .extension()
        .and_then(OsStr::to_str)
        .and_then(ContentType::from_extension)
        .unwrap_or(ContentType::Bytes);

    Some((content_type, asset))
}

pub fn build_rocket(server_state: ServerState, config: AWConfig) -> rocket::Rocket<rocket::Build> {
    info!(
        "Starting aw-server-rust at {}:{}",
        config.address, config.port
    );
    let cors = cors::cors(&config);
    let extension_cors = extension_cors::ExtensionCorsScope::new(&config);
    let hostcheck = hostcheck::HostCheck::new(&config);
    let apikey = apikey::ApiKeyCheck::new(&config);
    let custom_static = config.custom_static.clone();

    let rocket = rocket::custom(config.to_rocket_config())
        .attach(cors.clone())
        // Attached before the other request fairings so a blocked extension
        // request is rewritten to the 403 route before they inspect the path.
        .attach(extension_cors)
        .attach(hostcheck)
        .attach(apikey)
        .manage(cors)
        .manage(server_state)
        .manage(config)
        .mount(
            "/",
            routes![
                root_index,
                root_favicon,
                root_fonts,
                root_css,
                root_js,
                root_static,
                custom_static_index,
                custom_static_root,
                custom_static_file,
                // custom static files
                root_dark,
                root_logo,
                root_manifest
            ],
        )
        .mount("/api/0/info", routes![server_info])
        .mount(
            "/api/0/buckets",
            routes![
                bucket::bucket_new,
                bucket::bucket_delete,
                bucket::buckets_get,
                bucket::bucket_get,
                bucket::bucket_events_get,
                bucket::bucket_events_get_csv,
                bucket::bucket_events_create,
                bucket::bucket_events_heartbeat,
                bucket::bucket_event_count,
                bucket::bucket_events_get_single,
                bucket::bucket_events_delete_by_id,
                bucket::bucket_events_delete_many,
                bucket::bucket_export
            ],
        )
        .mount("/api/0/query", routes![query::query])
        .mount(
            "/api/0/import",
            routes![import::bucket_import_json, import::bucket_import_form],
        )
        .mount("/api/0/export", routes![export::buckets_export])
        .mount(
            "/api/0/settings",
            routes![
                settings::setting_get,
                settings::setting_set,
                settings::setting_delete,
                settings::settings_get,
            ],
        )
        .mount("/", rocket_cors::catch_all_options_routes())
        .register(
            "/api",
            catchers![api_bad_request, api_not_found, api_unprocessable],
        )
        .register("/pages", catchers![custom_static_not_found]);

    for (name, dir) in custom_static {
        info!(
            "Serving /pages/{} custom static directory from {}",
            name, dir
        );
    }
    rocket
}

#[catch(400)]
fn api_bad_request(req: &Request) -> util::HttpErrorJson {
    util::api_error_json(Status::BadRequest, req)
}

#[catch(404)]
fn api_not_found(req: &Request) -> util::HttpErrorJson {
    util::api_error_json(Status::NotFound, req)
}

fn flask_default_not_found_body() -> &'static str {
    "<!doctype html>\n<html lang=en>\n<title>404 Not Found</title>\n<h1>Not Found</h1>\n<p>The requested URL was not found on the server. If you entered the URL manually please check your spelling and try again.</p>\n"
}

/// Unknown custom-static watchers used Flask's fixed plain-text 404 body.
/// Missing files inside a registered watcher fall through `send_from_directory`
/// to Flask's default HTML 404 instead.
#[catch(404)]
fn custom_static_not_found(req: &Request) -> (ContentType, String) {
    let segments = req.uri().path().segments().collect::<Vec<_>>();
    let name = segments.get(1).copied().unwrap_or_default();
    let path = if segments.len() > 2 {
        segments[2..].join("/")
    } else {
        "index.html".to_string()
    };
    if req
        .rocket()
        .state::<AWConfig>()
        .is_some_and(|config| config.custom_static.contains_key(name))
    {
        return (
            ContentType::HTML,
            flask_default_not_found_body().to_string(),
        );
    }
    (ContentType::HTML, custom_static_missing_body(name, &path))
}

#[catch(422)]
fn api_unprocessable(req: &Request) -> util::HttpErrorJson {
    util::api_error_json(Status::UnprocessableEntity, req)
}

mod tests {
    #[test]
    fn test_filesystem_resolver() {
        let resolver = super::AssetResolver::new(Some(".".into()));

        let content = resolver.resolve("Cargo.toml").unwrap();

        assert!(String::from_utf8(content).unwrap().contains("aw-server"));
    }

    #[test]
    fn test_missing_index_html_content() {
        // Test the placeholder HTML generation directly — independent of whether
        // this build has embedded assets.
        let html = super::missing_index_html("/nonexistent-webpath");
        assert!(html.contains("/nonexistent-webpath"));
        assert!(html.contains("/api/0/info"));
    }

    #[test]
    fn test_missing_index_html_escapes_path() {
        let html = super::missing_index_html("/path/<evil>&\"chars\"");
        assert!(!html.contains("<evil>"));
        assert!(html.contains("&lt;evil&gt;"));
        assert!(html.contains("&amp;"));
        assert!(html.contains("&quot;"));
    }

    #[test]
    fn test_resolver_without_asset() {
        let resolver = super::AssetResolver::new(Some(".".into()));

        let content = resolver.resolve("Cargo.json");

        assert!(content.is_none());
    }

    #[test]
    fn test_has_index_matches_placeholder() {
        let resolver = super::AssetResolver::new(Some("/nonexistent-webpath".into()));
        let (status, _, _) = resolver.index_or_placeholder();
        assert_eq!(
            resolver.has_index(),
            status == rocket::http::Status::Ok,
            "has_index() must agree with what / serves"
        );
    }
}
