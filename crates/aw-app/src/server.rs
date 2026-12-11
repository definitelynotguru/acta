use std::net::TcpStream;
use std::time::{Duration, Instant};

use aw_server_upstream::{config, device_id, dirs, endpoints};

/// Starts the vendored ActivityWatch server in-process on a background Tokio runtime.
///
/// The interface is deliberately small: callers receive the base URL once the listener
/// answers, while profile/config/datastore/reader/cache/Rocket lifecycle details stay inside.
pub fn spawn_embedded(profile: &str, host: &str, port: u16) -> Result<String, String> {
    if host != "127.0.0.1" && host != "localhost" {
        return Err("embedded server currently supports loopback hosts only".into());
    }

    let mut server_config = config::create_config(profile, None);
    server_config.address = if host == "localhost" {
        "127.0.0.1".into()
    } else {
        host.into()
    };
    server_config.port = port;

    let db_path = dirs::db_path(profile)
        .map_err(|_| "could not resolve ActivityWatch database path".to_string())?
        .to_string_lossy()
        .into_owned();

    let legacy_import = aw_datastore::LegacyImportOptions {
        enabled: profile == "default",
        ..Default::default()
    };
    let datastore =
        aw_datastore::Datastore::new_with_legacy_import_opts(db_path.clone(), legacy_import);
    datastore
        .get_buckets()
        .map_err(|err| format!("datastore initialization failed: {err:?}"))?;

    let reader = aw_datastore::Datastore::open_reader(db_path).ok();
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

    std::thread::Builder::new()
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
                        if let Err(err) = rocket.launch().await {
                            log::error!("embedded server stopped with error: {err}");
                        }
                    }
                    Err(err) => log::error!("embedded server failed to ignite: {err}"),
                }
            });
        })
        .map_err(|err| format!("failed to spawn embedded server thread: {err}"))?;

    let authority = format!("{}:{port}", server_config_host(host));
    wait_for_listener(&authority, Duration::from_secs(5))?;
    Ok(format!("http://{authority}"))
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
