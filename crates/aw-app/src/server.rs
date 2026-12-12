use std::net::TcpStream;
use std::time::{Duration, Instant};

use aw_server_upstream::{config, device_id, dirs, endpoints};
use tokio::sync::Notify;

pub struct EmbeddedServerOptions<'a> {
    pub profile: &'a str,
    pub host: &'a str,
    pub port: u16,
    pub database_path: Option<std::path::PathBuf>,
    /// Test/embedding override for `[auth] api_key`. `Some("")` disables a
    /// key loaded from the user config, matching upstream's empty-key rule.
    pub api_key: Option<String>,
}

impl<'a> EmbeddedServerOptions<'a> {
    pub fn new(profile: &'a str, host: &'a str, port: u16) -> Self {
        Self {
            profile,
            host,
            port,
            database_path: None,
            api_key: None,
        }
    }
}

/// A running embedded server. Dropping the shutdown sender inside `shutdown` asks Rocket to
/// finish in-flight requests and then joins its runtime thread.
pub struct EmbeddedServer {
    pub url: String,
    /// Cloneable worker handle for settings fields that aw-tauri writes
    /// transactionally inside the server process rather than through REST.
    pub datastore: aw_datastore::Datastore,
    reader: Option<aw_datastore::Datastore>,
    /// Authentication key configured for the embedded server, when enabled.
    /// Callers must not log or display it; it is only used to bootstrap local clients.
    pub api_key: Option<String>,
    shutdown: std::sync::Arc<Notify>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl EmbeddedServer {
    pub fn shutdown(self) -> Result<(), String> {
        self.request_shutdown();
        self.wait()
    }

    /// Ask Rocket to shut down without consuming the handle. Daemon mode uses a
    /// clone of this notify handle from its Unix-signal listener, then joins the
    /// server worker from the main thread.
    pub fn request_shutdown(&self) {
        self.shutdown.notify_one();
    }

    /// Cloneable shutdown trigger for a process signal handler.
    pub fn shutdown_trigger(&self) -> std::sync::Arc<Notify> {
        self.shutdown.clone()
    }

    /// Block until the Rocket worker exits, normally because Rocket handled a
    /// process signal or because `shutdown` was requested. Used by daemon mode,
    /// where the server lifetime is the process lifetime.
    pub fn wait(mut self) -> Result<(), String> {
        if let Some(thread) = self.thread.take() {
            thread
                .join()
                .map_err(|_| "embedded server thread panicked".to_string())?;
        }
        // Close the reader before the writer so it cannot pin an old WAL
        // snapshot during the writer's final checkpoint. Explicit Close
        // responses also prevent the datastore workers from logging a
        // spurious RecvError when their request senders are dropped.
        if let Some(reader) = &self.reader {
            reader.close();
        }
        self.datastore.close();
        Ok(())
    }
}

impl Drop for EmbeddedServer {
    fn drop(&mut self) {
        self.shutdown.notify_one();
    }
}

/// Starts the vendored ActivityWatch server in-process on a background Tokio runtime.
///
/// The interface is deliberately small: callers receive the base URL once the listener
/// answers, while profile/config/datastore/reader/cache/Rocket lifecycle details stay inside.
pub fn spawn_embedded(profile: &str, host: &str, port: u16) -> Result<String, String> {
    spawn_embedded_with_options(EmbeddedServerOptions::new(profile, host, port))
}

pub fn spawn_embedded_with_options(options: EmbeddedServerOptions<'_>) -> Result<String, String> {
    let server = spawn_embedded_controlled(options)?;
    let url = server.url.clone();
    // The application server intentionally lives for the process lifetime. Tests use
    // `spawn_embedded_controlled` when they need explicit shutdown.
    std::mem::forget(server);
    Ok(url)
}

pub fn spawn_embedded_controlled(
    options: EmbeddedServerOptions<'_>,
) -> Result<EmbeddedServer, String> {
    let EmbeddedServerOptions {
        profile,
        host,
        port,
        database_path,
        api_key: api_key_override,
    } = options;
    if host != "127.0.0.1" && host != "localhost" {
        return Err("embedded server currently supports loopback hosts only".into());
    }

    let mut server_config = config::create_config(profile, None);
    if let Some(api_key) = api_key_override {
        server_config.auth.api_key = Some(api_key);
    }
    let api_key = server_config
        .auth
        .api_key
        .clone()
        .filter(|key| !key.is_empty());
    server_config.address = if host == "localhost" {
        "127.0.0.1".into()
    } else {
        host.into()
    };
    server_config.port = port;

    let db_path = match database_path {
        Some(path) => path.to_string_lossy().into_owned(),
        None => dirs::db_path(profile)
            .map_err(|_| "could not resolve ActivityWatch database path".to_string())?
            .to_string_lossy()
            .into_owned(),
    };

    let legacy_import = aw_datastore::LegacyImportOptions {
        enabled: profile == "default",
        ..Default::default()
    };
    let datastore =
        aw_datastore::Datastore::new_with_legacy_import_opts(db_path.clone(), legacy_import);
    datastore
        .get_buckets()
        .map_err(|err| format!("datastore initialization failed: {err:?}"))?;
    let datastore_handle = datastore.clone();

    let reader = aw_datastore::Datastore::open_reader(db_path).ok();
    let reader_handle = reader.clone();
    let mut server_state = endpoints::ServerState::new(
        datastore,
        endpoints::AssetResolver::new(None),
        device_id::get_device_id(),
    );
    server_state.reader = reader;
    server_state.query_cache_enabled = server_config.query_cache;
    server_state.query_timeout = server_config.query_timeout();
    if server_state.reader.is_some() {
        server_state.query_cache.register_reader();
    }

    let shutdown_notify = std::sync::Arc::new(Notify::new());
    let shutdown_rx = shutdown_notify.clone();
    let thread = std::thread::Builder::new()
        .name("aw-embedded-server".into())
        .spawn(move || {
            let runtime = match tokio::runtime::Runtime::new() {
                Ok(runtime) => runtime,
                Err(err) => {
                    log::error!("embedded server runtime failed: {err}");
                    return;
                }
            };
            runtime.block_on(async move {
                match endpoints::build_rocket(server_state, server_config)
                    .ignite()
                    .await
                {
                    Ok(rocket) => {
                        let shutdown = rocket.shutdown();
                        let server_task = tokio::spawn(async move {
                            if let Err(err) = rocket.launch().await {
                                log::error!("embedded server stopped with error: {err}");
                            }
                        });
                        shutdown_rx.notified().await;
                        shutdown.notify();
                        let _ = server_task.await;
                    }
                    Err(err) => log::error!("embedded server failed to ignite: {err}"),
                }
            });
        })
        .map_err(|err| format!("failed to spawn embedded server thread: {err}"))?;

    let authority = format!("{}:{port}", server_config_host(host));
    wait_for_listener(&authority, Duration::from_secs(5))?;
    Ok(EmbeddedServer {
        url: format!("http://{authority}"),
        datastore: datastore_handle,
        reader: reader_handle,
        api_key,
        shutdown: shutdown_notify,
        thread: Some(thread),
    })
}

fn server_config_host(host: &str) -> &str {
    if host == "localhost" {
        "127.0.0.1"
    } else {
        host
    }
}

fn wait_for_listener(authority: &str, timeout: Duration) -> Result<(), String> {
    let deadline = Instant::now() + timeout;
    let mut last_error = String::new();
    while Instant::now() < deadline {
        match TcpStream::connect(authority) {
            Ok(_) => return Ok(()),
            Err(err) => {
                last_error = err.to_string();
                std::thread::sleep(Duration::from_millis(25));
            }
        }
    }
    Err(format!(
        "embedded server did not start listening on {authority}: {last_error}"
    ))
}

/// Append a dashboard bootstrap token to a loopback server URL without logging it.
pub fn url_with_api_key(url: &str, api_key: Option<&str>) -> String {
    let Some(api_key) = api_key.filter(|key| !key.is_empty()) else {
        return url.to_string();
    };
    let mut parsed = match url::Url::parse(url) {
        Ok(parsed) => parsed,
        Err(_) => return url.to_string(),
    };
    parsed.query_pairs_mut().append_pair("token", api_key);
    parsed.into()
}

#[cfg(test)]
mod tests {
    #[test]
    fn dashboard_url_bootstraps_nonempty_api_key() {
        assert_eq!(
            super::url_with_api_key("http://127.0.0.1:5600", Some("secret")),
            "http://127.0.0.1:5600/?token=secret"
        );
        assert_eq!(
            super::url_with_api_key("http://127.0.0.1:5600", Some("")),
            "http://127.0.0.1:5600"
        );
    }
}
