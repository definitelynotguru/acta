use rust_embed::RustEmbed;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use rocket::fs::{FileServer, NamedFile};
use rocket::http::uri::Origin;
use rocket::http::{ContentType, Status};
use rocket::request::Request;
use rocket::response::{self, Responder, Response};
use rocket::serde::json::Json;
use rocket::State;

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

enum CustomStaticRootResponse {
    File(NamedFile),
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
    if let Some(file) = file {
        if let Ok(file) = NamedFile::open(file).await {
            return CustomStaticRootResponse::File(file);
        }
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

    let mut rocket = rocket::custom(config.to_rocket_config())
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

    // for each custom static directory, mount it at the given name
    for (name, dir) in custom_static {
        info!(
            "Serving /pages/{} custom static directory from {}",
            name, dir
        );
        rocket = rocket.mount(&format!("/pages/{name}"), FileServer::from(dir));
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

/// Flask's custom-static endpoint used the same error for an unknown watcher
/// and for a missing file inside a registered watcher. Rocket's `FileServer`
/// produces the 404 in both cases, so reconstruct that public body here.
#[catch(404)]
fn custom_static_not_found(req: &Request) -> (ContentType, String) {
    let segments = req.uri().path().segments().collect::<Vec<_>>();
    let name = segments.get(1).copied().unwrap_or_default();
    let path = if segments.len() > 2 {
        segments[2..].join("/")
    } else {
        "index.html".to_string()
    };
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
