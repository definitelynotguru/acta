#![deny(unsafe_code)]
#![windows_subsystem = "windows"]

use aw_app::lifecycle::{ModuleManager, ModuleRunState, ModuleSnapshot, ModuleStatusEvent};
use aw_app::{AppState, free_port, server, spec};
use aw_app::{app_config, app_profile, autostart, shell_logging};
use rune::{App, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec};
use std::time::{Duration, Instant};

struct Args {
    server: Option<String>,
    listen: std::net::SocketAddr,
    listen_explicit: bool,
    testing: bool,
    profile: Option<String>,
    verbose: bool,
    daemon: bool,
    mini: bool,
    rune_args: Vec<String>,
}

fn parse_args() -> Args {
    parse_args_from(std::env::args().skip(1).collect())
}

fn parse_args_from(argv: Vec<String>) -> Args {
    let mut server: Option<String> = None;
    let mut listen: std::net::SocketAddr =
        "127.0.0.1:5600".parse().expect("default listen address");
    let mut listen_explicit = false;
    let mut testing = false;
    let mut profile: Option<String> = None;
    let mut verbose = false;
    let mut daemon = false;
    let mut mini = false;
    let mut rune_args = Vec::new();
    let mut args = argv.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--server" => server = args.next(),
            "--testing" => testing = true,
            "--profile" => profile = args.next(),
            "--verbose" | "-v" => verbose = true,
            "--daemon" => daemon = true,
            "--mini" => mini = true,
            "--port" => {
                if let Some(value) = args.next() {
                    listen.set_port(value.parse().expect("invalid --port"));
                    listen_explicit = true;
                }
            }
            "--listen" => {
                if let Some(value) = args.next() {
                    listen = value.parse().expect("invalid --listen address");
                    listen_explicit = true;
                }
            }
            _ => rune_args.push(arg),
        }
    }
    assert!(!(daemon && mini), "--daemon conflicts with --mini");
    Args {
        server,
        listen,
        listen_explicit,
        testing,
        profile,
        verbose,
        daemon,
        mini,
        rune_args,
    }
}

fn tray_icon() -> TrayIcon {
    const SIZE: u32 = 44;
    let center = (SIZE as f32 - 1.0) * 0.5;
    let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let dist = (dx * dx + dy * dy).sqrt();
            let ring = (1.5 - (dist - 13.0).abs()).clamp(0.0, 1.0);
            let dot = (5.0 - dist).clamp(0.0, 1.0);
            let alpha = (ring.max(dot) * 255.0).round() as u8;
            let idx = ((y * SIZE + x) * 4) as usize;
            pixels[idx..idx + 4].copy_from_slice(&[245, 245, 245, alpha]);
        }
    }
    TrayIcon::rgba(SIZE, SIZE, pixels).template(true)
}

static TRAY: std::sync::Mutex<Option<Tray>> = std::sync::Mutex::new(None);
static MODULE_MANAGER: std::sync::Mutex<Option<ModuleManager>> = std::sync::Mutex::new(None);
static TRAY_MENU_SIGNATURE: std::sync::Mutex<
    Option<(bool, bool, bool, Vec<(String, ModuleRunState)>)>,
> = std::sync::Mutex::new(None);
static AUTOSTART_ENABLED: std::sync::Mutex<Option<bool>> = std::sync::Mutex::new(None);
static NOTIFY_ENABLED: std::sync::Mutex<Option<bool>> = std::sync::Mutex::new(None);
static SUPPORTER: std::sync::Mutex<Option<bool>> = std::sync::Mutex::new(None);
static SERVER_URL: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
static DATASTORE: std::sync::Mutex<Option<aw_datastore::Datastore>> = std::sync::Mutex::new(None);
static APP_HANDLE: std::sync::Mutex<Option<rune::AppHandle<AppState>>> =
    std::sync::Mutex::new(None);
static MINI_MODE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static MODULES_SHUTDOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|err| err.into_inner())
}

fn module_state_token(state: &ModuleRunState) -> &'static str {
    match state {
        ModuleRunState::NeverStarted => "never",
        ModuleRunState::Running => "running",
        ModuleRunState::Stopped => "stopped",
        ModuleRunState::Restarting => "restarting",
    }
}

fn module_menu_id(name: &str, state: &ModuleRunState) -> String {
    format!("module:{}:{name}", module_state_token(state))
}

fn parse_module_menu_id(id: &str) -> Option<(&str, ModuleRunState)> {
    for (token, state) in [
        ("never", ModuleRunState::NeverStarted),
        ("running", ModuleRunState::Running),
        ("stopped", ModuleRunState::Stopped),
        ("restarting", ModuleRunState::Restarting),
    ] {
        let prefix = format!("module:{token}:");
        if let Some(name) = id.strip_prefix(&prefix) {
            return (!name.is_empty()).then_some((name, state));
        }
    }
    None
}

fn menu_signature(
    snapshot: &[ModuleSnapshot],
    autostart_enabled: bool,
) -> (bool, bool, bool, Vec<(String, ModuleRunState)>) {
    (
        autostart_enabled,
        cached_notify_enabled(),
        cached_supporter(),
        snapshot
            .iter()
            .map(|module| (module.name.clone(), module.state.clone()))
            .collect(),
    )
}

fn modules_submenu(snapshot: &[ModuleSnapshot]) -> TrayItem {
    // Match aw-tauri: alphabetical modules started at least once come first as checkboxes,
    // then never-started discovered modules as plain actions.
    let mut sorted = snapshot.iter().collect::<Vec<_>>();
    sorted.sort_by(|left, right| left.name.cmp(&right.name));
    let started = sorted
        .iter()
        .copied()
        .filter(|module| module.state != ModuleRunState::NeverStarted);
    let never_started = sorted
        .iter()
        .copied()
        .filter(|module| module.state == ModuleRunState::NeverStarted);
    let items = started
        .map(|module| {
            TrayItem::check(
                module_menu_id(&module.name, &module.state),
                &module.name,
                module.state == ModuleRunState::Running,
            )
        })
        .chain(never_started.map(|module| {
            TrayItem::action(module_menu_id(&module.name, &module.state), &module.name)
        }));
    TrayItem::submenu("Modules", items)
}

fn tray_menu_with_autostart(snapshot: &[ModuleSnapshot], autostart_enabled: bool) -> Vec<TrayItem> {
    tray_menu_with_toggles(
        snapshot,
        autostart_enabled,
        cached_notify_enabled(),
        cached_supporter(),
    )
}

fn tray_menu_with_toggles(
    snapshot: &[ModuleSnapshot],
    autostart_enabled: bool,
    notify_enabled: bool,
    supporter: bool,
) -> Vec<TrayItem> {
    let mut items = vec![
        TrayItem::action("open", "Open Acta"),
        TrayItem::action("api", "Open Server API"),
        TrayItem::Separator,
        modules_submenu(snapshot),
        TrayItem::Separator,
        TrayItem::check("notify", "Enable notifications", notify_enabled),
        TrayItem::check("autostart", "Start at login", autostart_enabled),
        TrayItem::action("config_folder", "Open config folder"),
        TrayItem::action("log_folder", "Open log folder"),
        TrayItem::Separator,
    ];
    if !supporter {
        items.push(TrayItem::action("support", "Support ActivityWatch"));
    }
    items.push(TrayItem::action("quit", "Quit Acta"));
    items
}

fn tray_menu(snapshot: &[ModuleSnapshot]) -> Vec<TrayItem> {
    tray_menu_with_autostart(snapshot, false)
}

fn datastore() -> Option<aw_datastore::Datastore> {
    lock(&DATASTORE).clone()
}

fn read_notify_enabled(server_url: &str) -> bool {
    if let Some(datastore) = datastore() {
        return datastore
            .get_key_value("settings.aw-notify")
            .ok()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
            .and_then(|value| value.get("enabled")?.as_bool())
            .unwrap_or(false);
    }
    aw_app::api::client_for(server_url)
        .and_then(|client| {
            client
                .get_setting("aw-notify")
                .map_err(|err| err.to_string())
        })
        .ok()
        .and_then(|value| value.get("enabled")?.as_bool())
        .unwrap_or(false)
}

fn write_notify_enabled(server_url: &str, enabled: bool) -> Result<(), String> {
    if let Some(datastore) = datastore() {
        return datastore
            .set_json_field_and_commit(
                "settings.aw-notify",
                "enabled",
                serde_json::Value::Bool(enabled),
            )
            .map_err(|err| format!("{err:?}"));
    }
    let client = aw_app::api::client_for(server_url)?;
    let mut value = client
        .get_setting("aw-notify")
        .unwrap_or_else(|_| serde_json::json!({}));
    if !value.is_object() {
        value = serde_json::json!({});
    }
    value["enabled"] = serde_json::Value::Bool(enabled);
    client
        .set_setting("aw-notify", &value)
        .map_err(|err| err.to_string())
}

fn cached_notify_enabled() -> bool {
    lock(&NOTIFY_ENABLED).unwrap_or(false)
}

fn read_supporter(server_url: &str) -> bool {
    if let Some(datastore) = datastore() {
        return datastore
            .get_key_value("settings.supporter")
            .ok()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
            .map(|value| value.as_bool() == Some(true))
            .unwrap_or(false);
    }
    aw_app::api::client_for(server_url)
        .and_then(|client| {
            client
                .get_setting("supporter")
                .map_err(|err| err.to_string())
        })
        .ok()
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
}

fn cached_supporter() -> bool {
    lock(&SUPPORTER).unwrap_or(false)
}

fn refresh_supporter_cache() {
    if let Some(server_url) = lock(&SERVER_URL).clone() {
        *lock(&SUPPORTER) = Some(read_supporter(&server_url));
    }
}

const WAYLAND_WATCHERS: [&str; 2] = ["aw-watcher-window-wayland", "aw-awatcher"];
const WAYLAND_REPLACED_MODULES: [&str; 2] = ["aw-watcher-window", "aw-watcher-afk"];

fn is_wayland_session() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
        || std::env::var("XDG_SESSION_TYPE")
            .map(|value| value.eq_ignore_ascii_case("wayland"))
            .unwrap_or(false)
}

/// aw-qt's dynamic Wayland substitution. The persisted module list remains
/// untouched; only the process-start list is rewritten for the current session.
fn apply_wayland_substitutions(
    modules: &[String],
    available: &std::collections::HashSet<String>,
    is_wayland: bool,
) -> Vec<String> {
    if !is_wayland {
        return modules.to_vec();
    }
    let explicit = modules
        .iter()
        .filter(|name| WAYLAND_WATCHERS.contains(&name.as_str()))
        .cloned()
        .collect::<Vec<_>>();
    if !explicit.is_empty()
        && !explicit.iter().any(|name| available.contains(name))
        && !modules
            .iter()
            .any(|name| WAYLAND_REPLACED_MODULES.contains(&name.as_str()))
    {
        return modules.to_vec();
    }
    let watcher = explicit
        .iter()
        .find(|name| available.contains(*name))
        .cloned()
        .or_else(|| {
            WAYLAND_WATCHERS
                .iter()
                .copied()
                .find(|name| available.contains(*name))
                .map(str::to_string)
        });
    let Some(watcher) = watcher else {
        return modules.to_vec();
    };

    let mut result = Vec::new();
    let mut inserted = modules.iter().any(|name| name == &watcher);
    for name in modules {
        if WAYLAND_WATCHERS.contains(&name.as_str()) && name != &watcher {
            continue;
        }
        if WAYLAND_REPLACED_MODULES.contains(&name.as_str()) {
            if !inserted {
                result.push(watcher.clone());
                inserted = true;
            }
        } else {
            result.push(name.clone());
        }
    }
    result
}

fn autostart_names(listed: &[String], notify_enabled: bool) -> Vec<String> {
    let mut names = listed
        .iter()
        .filter(|name| name.as_str() != "aw-notify")
        .cloned()
        .collect::<Vec<_>>();
    if notify_enabled && !names.iter().any(|name| name == "aw-notify") {
        names.push("aw-notify".to_string());
    }
    names
}

fn refresh_autostart_cache() -> bool {
    let enabled = match autostart::autostart_status() {
        Ok(status) => {
            if !status.diagnostics.is_empty() {
                log::debug!("autostart diagnostics: {}", status.diagnostics.join("; "));
            }
            status.enabled
        }
        Err(err) => {
            eprintln!("failed to read autostart state: {err}");
            lock(&AUTOSTART_ENABLED).unwrap_or(false)
        }
    };
    *lock(&AUTOSTART_ENABLED) = Some(enabled);
    enabled
}

fn cached_autostart_enabled() -> bool {
    lock(&AUTOSTART_ENABLED).unwrap_or_else(refresh_autostart_cache)
}

fn notification_summary(module_name: &str, message: &str) -> String {
    let first_line = message.lines().next().unwrap_or(message).trim();
    format!("{module_name}: {first_line}")
}

fn handle_module_status_event(event: ModuleStatusEvent) {
    let mini = MINI_MODE.load(std::sync::atomic::Ordering::SeqCst);
    match event {
        ModuleStatusEvent::Warning { name, message } => {
            if mini {
                aw_app::shell_notifications::post_module_notification(
                    "Acta",
                    &notification_summary(&name, &message),
                );
                return;
            }
            let Some(app) = lock(&APP_HANDLE).clone() else {
                log::warn!("{name}: {message}");
                return;
            };
            app.update(move |s, tx| {
                aw_app::module_alert::record_warning(s, tx, name, message);
            });
        }
        ModuleStatusEvent::Recovered { name } => {
            if mini {
                aw_app::shell_notifications::post_module_notification(
                    "Acta",
                    &format!("{name}: running again"),
                );
                return;
            }
            let Some(app) = lock(&APP_HANDLE).clone() else {
                log::info!("{name}: recovered and running again");
                return;
            };
            app.update(move |s, _tx| {
                aw_app::module_alert::record_recovered(s, name);
            });
        }
    }
}

fn refresh_modules_menu(poll: bool) {
    // Hold the signature cache across the whole compare-and-set so an older poll cannot
    // overwrite a newer menu after a tray event and the polling thread race.
    let mut signature_cache = lock(&TRAY_MENU_SIGNATURE);
    let (snapshot, notifications) = {
        let mut manager_slot = lock(&MODULE_MANAGER);
        let Some(manager) = manager_slot.as_mut() else {
            return;
        };
        let module_events = if poll {
            manager.poll()
        } else {
            Default::default()
        };
        (manager.snapshot(), module_events)
    };
    for notification in notifications.notifications {
        aw_app::shell_notifications::post_module_notification(
            &notification.title,
            &notification.message,
        );
    }
    for event in notifications.status_events {
        handle_module_status_event(event);
    }
    let autostart_enabled = cached_autostart_enabled();
    let signature = menu_signature(&snapshot, autostart_enabled);
    if signature_cache.as_ref() == Some(&signature) {
        return;
    }
    let menu = tray_menu_with_autostart(&snapshot, autostart_enabled);
    if let Some(tray) = lock(&TRAY).as_ref() {
        tray.set_menu(menu);
    }
    *signature_cache = Some(signature);
}

fn toggle_module_menu(id: &str) {
    let Some((name, expected_state)) = parse_module_menu_id(id) else {
        return;
    };
    if name == "aw-notify" {
        toggle_notifications_menu();
        return;
    }
    let toggled = {
        let mut manager_slot = lock(&MODULE_MANAGER);
        let Some(manager) = manager_slot.as_mut() else {
            return;
        };
        let current = manager
            .snapshot()
            .into_iter()
            .find(|module| module.name == name);
        // A menu event carries the state it was rendered for. If the process has since
        // exited, crashed, or another click already started a transition, ignore the stale
        // event rather than blindly reversing the newer state.
        if current.is_none_or(|module| module.state != expected_state) {
            None
        } else {
            manager.toggle(name)
        }
    };
    if let Some(enabled) = toggled {
        if let Err(err) = app_config::persist_module_autostart(name, enabled) {
            eprintln!("could not save autostart change for {name}: {err}");
        }
        refresh_modules_menu(false);
    }
}

fn open_path(path: &std::path::Path) {
    let result = {
        #[cfg(target_os = "macos")]
        {
            std::process::Command::new("open").arg(path).spawn()
        }
        #[cfg(target_os = "windows")]
        {
            std::process::Command::new("explorer").arg(path).spawn()
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            std::process::Command::new("xdg-open").arg(path).spawn()
        }
    };
    if let Err(err) = result {
        eprintln!("failed to open {}: {err}", path.display());
    }
}

fn open_config_folder() {
    let path = app_config::config_path();
    open_path(path.parent().unwrap_or(path.as_path()));
}

fn open_log_folder() {
    let path = shell_logging::log_path();
    open_path(path.parent().unwrap_or(path.as_path()));
}

fn toggle_notifications_menu() {
    let Some(server_url) = lock(&SERVER_URL).clone() else {
        return;
    };
    let desired = !read_notify_enabled(&server_url);
    if let Err(err) = write_notify_enabled(&server_url, desired) {
        eprintln!("failed to write aw-notify enabled state: {err}");
        return;
    }
    *lock(&NOTIFY_ENABLED) = Some(desired);
    {
        let mut manager_slot = lock(&MODULE_MANAGER);
        if let Some(manager) = manager_slot.as_mut() {
            if desired {
                manager.start("aw-notify", None);
            } else {
                manager.stop("aw-notify");
            }
        }
    }
    refresh_modules_menu(false);
}

fn toggle_autostart_menu() {
    let current = match autostart::autostart_status() {
        Ok(status) => status.enabled,
        Err(err) => {
            eprintln!("failed to read autostart state: {err}");
            return;
        }
    };
    let desired = !current;
    let result = if desired {
        autostart::enable()
    } else {
        autostart::disable()
    };
    match result.and_then(|_| autostart::autostart_status().map(|status| status.enabled)) {
        Ok(actual) => {
            if let Err(err) = app_config::persist_autostart_enabled(actual) {
                eprintln!("could not save autostart enabled state: {err}");
                // Config and OS must not disagree. Roll the OS entry back just as
                // aw-tauri does when its config write fails.
                let rollback = if current {
                    autostart::enable()
                } else {
                    autostart::disable()
                };
                if let Err(rollback_err) = rollback {
                    eprintln!(
                        "failed to roll back autostart after config write failure: {rollback_err}"
                    );
                }
                *lock(&AUTOSTART_ENABLED) = Some(current);
            } else {
                *lock(&AUTOSTART_ENABLED) = Some(actual);
                if actual != desired {
                    eprintln!("autostart is still {actual} after requesting {desired}");
                }
            }
        }
        Err(err) => {
            eprintln!("failed to set autostart to {desired}: {err}");
            *lock(&AUTOSTART_ENABLED) = Some(current);
        }
    }
    refresh_modules_menu(false);
}

fn poll_modules_forever() {
    loop {
        refresh_modules_menu(true);
        std::thread::sleep(Duration::from_millis(150));
    }
}

fn start_module_polling() {
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        std::thread::spawn(poll_modules_forever);
    });
}

fn shutdown_modules_on_quit() {
    if MODULES_SHUTDOWN.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let mut manager_slot = lock(&MODULE_MANAGER);
    let Some(manager) = manager_slot.as_mut() else {
        return;
    };
    manager.shutdown_all();
    // `shutdown_all` only sends termination requests. Give the monitor threads a short,
    // bounded chance to report exits through the non-blocking channel so well-behaved
    // watchers are reaped before the process exits. Repeat the request occasionally while
    // waiting: a click just before quit can still be inside spawn and only receive its pid
    // after the first shutdown request. Modules that ignore SIGTERM are not force-killed
    // because ModuleManager exposes no force/stop-and-wait seam.
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut last_shutdown = Instant::now();
    loop {
        manager.poll();
        let snapshot = manager.snapshot();
        let active = snapshot
            .iter()
            .filter(|module| module.pid.is_some() || module.state == ModuleRunState::Restarting)
            .map(|module| module.name.clone())
            .collect::<Vec<_>>();
        if active.is_empty() {
            break;
        }
        if snapshot.iter().any(|module| module.pid.is_some())
            && last_shutdown.elapsed() >= Duration::from_millis(250)
        {
            manager.shutdown_all();
            last_shutdown = Instant::now();
        }
        if Instant::now() >= deadline {
            eprintln!(
                "timed out waiting for ActivityWatch modules to stop: {}",
                active.join(", ")
            );
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn server_port(server_url: &str, fallback: u16) -> u16 {
    url::Url::parse(server_url)
        .ok()
        .and_then(|url| url.port_or_known_default())
        .unwrap_or(fallback)
}

fn initialize_modules(
    server_url: &str,
    fallback_port: u16,
    config: &app_config::UserConfig,
    profile: &str,
) -> Vec<ModuleSnapshot> {
    let port = server_port(server_url, fallback_port);
    let mut manager = ModuleManager::discover(port, &config.discovery_paths);
    manager.set_profile(profile);
    let configured_args = app_config::configured_module_args(config);
    for (name, args) in &configured_args {
        manager.set_default_args(name, args.clone());
    }
    let notify_enabled = read_notify_enabled(server_url);
    *lock(&NOTIFY_ENABLED) = Some(notify_enabled);
    *lock(&SUPPORTER) = Some(read_supporter(server_url));
    let listed = config
        .autostart
        .modules
        .iter()
        .map(|entry| entry.name().to_string())
        .collect::<Vec<_>>();
    let requested = autostart_names(&listed, notify_enabled);
    let available = manager.module_names().into_iter().collect();
    for name in apply_wayland_substitutions(&requested, &available, is_wayland_session()) {
        manager.start(&name, None);
    }
    let snapshot = manager.snapshot();
    *lock(&MODULE_MANAGER) = Some(manager);
    snapshot
}

fn install_tray(
    app: &App<AppState>,
    server_url: String,
    fallback_port: u16,
    config: &app_config::UserConfig,
    datastore: Option<aw_datastore::Datastore>,
    apply_config_to_os: bool,
    profile: &str,
) {
    *lock(&SERVER_URL) = Some(server_url.clone());
    *lock(&DATASTORE) = datastore;
    let initial_snapshot = initialize_modules(&server_url, fallback_port, config, profile);
    if apply_config_to_os {
        if let Err(err) = if config.autostart.enabled {
            autostart::enable()
        } else {
            autostart::disable()
        } {
            eprintln!("failed to apply initial login item state: {err}");
        }
    }
    let initial_autostart = refresh_autostart_cache();
    *lock(&TRAY_MENU_SIGNATURE) = Some(menu_signature(&initial_snapshot, initial_autostart));

    let app_handle = app.handle();
    *lock(&APP_HANDLE) = Some(app_handle.clone());
    let spec = TraySpec::new("ai.activitywatch.rune", "Acta", tray_icon())
        .tooltip("Acta")
        .menu(tray_menu_with_autostart(
            &initial_snapshot,
            initial_autostart,
        ));
    match Tray::new(spec, move |event| match event {
        TrayEvent::MenuOpened => {
            refresh_autostart_cache();
            refresh_supporter_cache();
            refresh_modules_menu(true);
        }
        TrayEvent::Menu(id) => match id.as_str() {
            "open" => app_handle.open(),
            "api" => {
                let server_url = server_url.clone();
                app_handle.update(move |_s, tx| {
                    let _ = tx.open_url(&server_url);
                });
            }
            "quit" => app_handle.quit(),
            "notify" => toggle_notifications_menu(),
            "autostart" => toggle_autostart_menu(),
            "config_folder" => open_config_folder(),
            "log_folder" => open_log_folder(),
            "support" => {
                let _ = app_handle.update(|_s, tx| {
                    let _ = tx.open_url("https://activitywatch.net/go/?src=tray");
                });
            }
            _ => toggle_module_menu(&id),
        },
        _ => {}
    }) {
        Ok(tray) => {
            *lock(&TRAY) = Some(tray);
            start_module_polling();
        }
        Err(err) => eprintln!("ActivityWatch tray unavailable: {err}"),
    }
}

fn headless_requested(args: &[String]) -> bool {
    args.iter().any(|arg| {
        matches!(
            arg.as_str(),
            "--snap"
                | "--tree"
                | "--script"
                | "--list-scenes"
                | "--list-windows"
                | "--trace"
                | "--strip"
                | "--video"
                | "--html"
                | "--desktop"
        )
    })
}

fn main() {
    // Windows toast identity must exist before windows open; registering it
    // here also keeps taskbar grouping and later notification availability
    // from depending on which notification happens to fire first.
    aw_app::shell_notifications::register_identity();
    let Args {
        server,
        listen,
        listen_explicit,
        testing,
        profile,
        verbose,
        daemon,
        mini,
        rune_args,
    } = parse_args();
    MINI_MODE.store(mini, std::sync::atomic::Ordering::SeqCst);
    let profile = app_profile::resolve_profile(profile.as_deref(), testing)
        .expect("invalid ActivityWatch profile");
    // Single-threaded startup: no server, tray, watcher, or Rune threads exist yet.
    app_profile::export_profile(&profile);
    let headless = headless_requested(&rune_args);
    if !headless && !rune::single_instance(&app_profile::single_instance_id(&profile)) {
        // Rune has forwarded this launch to the running instance. Exit before
        // binding the server port or starting another watcher set.
        return;
    }
    if let Err(err) = shell_logging::setup_verbose(verbose) {
        eprintln!("{err}");
    }
    let config_path = app_config::config_path();
    let config_preexisted = config_path.exists();
    let mut config = app_config::load_or_create_at(&config_path);
    if config_preexisted {
        // After the first install-created file exists, the OS is authoritative:
        // startup managers and OS settings can disable the entry outside the app,
        // and upstream preserves that choice by writing it back into config.
        match autostart::autostart_status().map(|status| status.enabled) {
            Ok(actual) if actual != config.autostart.enabled => {
                if let Err(err) = app_config::persist_autostart_enabled_at(&config_path, actual) {
                    eprintln!("could not synchronize autostart config from OS: {err}");
                } else {
                    config.autostart.enabled = actual;
                }
            }
            Ok(_) => {}
            Err(err) => eprintln!("failed to read login item state: {err}"),
        }
    }
    let listen = if listen_explicit || server.is_some() {
        listen
    } else {
        let mut configured = listen;
        configured.set_port(if app_profile::is_testing(&profile) {
            5666
        } else {
            config.port
        });
        configured
    };
    let (server_url, embedded_server, fallback_port) = if let Some(server) = server {
        (server, None, listen.port())
    } else {
        let host = listen.ip().to_string();
        let port = if listen.port() == 0 {
            free_port(&host)
        } else {
            listen.port()
        };
        let embedded = server::spawn_embedded_controlled(server::EmbeddedServerOptions::new(
            &profile, &host, port,
        ))
        .expect("start embedded server");
        let url = server::url_with_api_key(&embedded.url, embedded.api_key.as_deref());
        (url, Some(embedded), port)
    };

    if !config_preexisted && !daemon {
        aw_app::shell_notifications::welcome_first_run();
    }

    if daemon {
        *lock(&SERVER_URL) = Some(server_url.clone());
        *lock(&DATASTORE) = embedded_server
            .as_ref()
            .map(|server| server.datastore.clone());
        initialize_modules(&server_url, fallback_port, &config, &profile);
        // Even without a tray, the module manager needs a poll loop for crash
        // restarts and aw-notify's parent-owned notification forwarding.
        start_module_polling();
        log::info!("ActivityWatch daemon running at {server_url}");
        if let Some(embedded_server) = embedded_server {
            // Rocket's own SIGTERM handling can stop accepting connections without
            // completing its launch future on macOS. Drive the same explicit
            // graceful-shutdown path used by the tray instead, then join the worker.
            #[cfg(unix)]
            {
                use signal_hook::consts::{SIGINT, SIGTERM};
                use signal_hook::iterator::Signals;
                let trigger = embedded_server.shutdown_trigger();
                if let Ok(mut signals) = Signals::new([SIGINT, SIGTERM]) {
                    std::thread::spawn(move || {
                        if signals.forever().next().is_some() {
                            trigger.notify_one();
                        }
                    });
                }
            }
            if let Err(err) = embedded_server.wait() {
                eprintln!("embedded server failed: {err}");
            }
        } else {
            // An externally hosted daemon still owns its module set. Park until
            // the process receives a signal; crash watchdogs keep modules from
            // outliving a hard termination.
            loop {
                std::thread::park();
            }
        }
        shutdown_modules_on_quit();
        return;
    }

    let update_auto_download = config.updates.auto_download;
    // Upstream installs its one-shot updater check in full GUI setup; daemon
    // and mini modes bypass that setup entirely.
    let updates_enabled = !headless && !mini;
    let app = App::new(spec())
        .args(rune_args)
        .on_close_request(aw_app::category_close_request)
        .on_quit_request(aw_app::category_quit_request)
        .on_focus(aw_app::window_focus_changed)
        .on_visibility(aw_app::window_visibility_changed)
        .on_popup_menu(aw_app::set_popup_menu_request)
        .settle_ready(std::time::Duration::from_secs(5), |s| {
            !aw_app::async_work_busy(s)
        });
    if !headless {
        let datastore = embedded_server
            .as_ref()
            .map(|server| server.datastore.clone());
        install_tray(
            &app,
            server_url.clone(),
            fallback_port,
            &config,
            datastore,
            !config_preexisted,
            &profile,
        );
    }
    let handle = app.handle();
    let show_main_window = !mini
        && ((!config_preexisted) || (config.autostart.enabled && !config.autostart.minimized));
    if !headless && !show_main_window {
        handle.hide();
    }
    app.init(move || {
        let mut state = AppState::new(server_url);
        state.set_route(aw_app::cached_landing_route());
        state.landing_applied = true;
        aw_app::updater_ui::configure(&mut state, update_auto_download);
        if let Some(embedded_server) = embedded_server {
            state.with_embedded_server(embedded_server)
        } else {
            state
        }
    })
    .on_quit(|s, _tx| {
        shutdown_modules_on_quit();
        if let Some(server) = s.embedded_server.take() {
            if let Err(err) = server.shutdown() {
                eprintln!("embedded server shutdown failed: {err}");
            }
        }
    })
    .on_ready(move |_| {
        handle.update(move |s, tx| {
            tx.instant();
            s.begin_refresh(0.0);
            if updates_enabled {
                aw_app::updater_ui::begin_check(s);
            }
        });
    })
    .run();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn module(name: &str, state: ModuleRunState) -> ModuleSnapshot {
        ModuleSnapshot {
            name: name.to_string(),
            state,
            pid: None,
            restart_count: 0,
        }
    }

    fn submenu_items(menu: &[TrayItem]) -> &[TrayItem] {
        match &menu[3] {
            TrayItem::Submenu { label, items, .. } => {
                assert_eq!(label, "Modules");
                items
            }
            _ => panic!("fourth tray item must be the Modules submenu"),
        }
    }

    #[test]
    fn modules_menu_sorts_and_groups_started_checkboxes_before_never_started_actions() {
        let snapshot = vec![
            module("aw-z-never", ModuleRunState::NeverStarted),
            module("aw-b-stopped", ModuleRunState::Stopped),
            module("aw-c-never", ModuleRunState::NeverStarted),
            module("aw-a-running", ModuleRunState::Running),
        ];
        let menu = tray_menu(&snapshot);
        let items = submenu_items(&menu);
        let rendered = items
            .iter()
            .map(|item| match item {
                TrayItem::Action { id, label, .. } => (id.clone(), label.clone(), "action", false),
                TrayItem::Check {
                    id, label, checked, ..
                } => (id.clone(), label.clone(), "check", *checked),
                _ => panic!("module entries must be actions or checks"),
            })
            .collect::<Vec<_>>();

        assert_eq!(
            rendered,
            vec![
                (
                    "module:running:aw-a-running".to_string(),
                    "aw-a-running".to_string(),
                    "check",
                    true
                ),
                (
                    "module:stopped:aw-b-stopped".to_string(),
                    "aw-b-stopped".to_string(),
                    "check",
                    false
                ),
                (
                    "module:never:aw-c-never".to_string(),
                    "aw-c-never".to_string(),
                    "action",
                    false
                ),
                (
                    "module:never:aw-z-never".to_string(),
                    "aw-z-never".to_string(),
                    "action",
                    false
                ),
            ]
        );
    }

    #[test]
    fn module_menu_ids_round_trip_state_and_names_containing_colons() {
        let id = module_menu_id("aw-watcher:odd", &ModuleRunState::Restarting);
        assert_eq!(id, "module:restarting:aw-watcher:odd");
        assert_eq!(
            parse_module_menu_id(&id),
            Some(("aw-watcher:odd", ModuleRunState::Restarting))
        );
        assert_eq!(parse_module_menu_id("open"), None);
        assert_eq!(parse_module_menu_id("module:running:"), None);
    }

    #[test]
    fn notify_autostart_and_utility_items_follow_upstream_tray_order() {
        let menu = tray_menu_with_toggles(&[], true, true, false);
        match &menu[5] {
            TrayItem::Check {
                id, label, checked, ..
            } => {
                assert_eq!(id, "notify");
                assert_eq!(label, "Enable notifications");
                assert!(*checked);
            }
            other => panic!("sixth tray item must be the notifications checkbox: {other:?}"),
        }
        match &menu[6] {
            TrayItem::Check {
                id, label, checked, ..
            } => {
                assert_eq!(id, "autostart");
                assert_eq!(label, "Start at login");
                assert!(*checked);
            }
            other => panic!("seventh tray item must be the autostart checkbox: {other:?}"),
        }
        let ids = menu
            .iter()
            .filter_map(|item| match item {
                TrayItem::Action { id, .. } => Some(id.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert!(ids.contains(&"config_folder"));
        assert!(ids.contains(&"log_folder"));
        assert!(ids.contains(&"support"));
    }

    #[test]
    fn notify_opt_in_controls_aw_notify_independent_of_config_listing() {
        let listed = vec!["aw-watcher-afk".to_string(), "aw-notify".to_string()];
        assert_eq!(
            autostart_names(&listed, false),
            vec!["aw-watcher-afk".to_string()]
        );
        assert_eq!(
            autostart_names(&["aw-watcher-afk".to_string()], true),
            vec!["aw-watcher-afk".to_string(), "aw-notify".to_string()]
        );
    }

    #[test]
    fn server_port_uses_explicit_or_scheme_default_and_falls_back() {
        assert_eq!(server_port("http://127.0.0.1:5599", 5600), 5599);
        assert_eq!(server_port("http://example.test", 5600), 80);
        assert_eq!(server_port("https://example.test", 5600), 443);
        assert_eq!(server_port("not a url", 5601), 5601);
    }

    #[test]
    fn upstream_shell_flags_parse_before_rune_passthrough() {
        let args = parse_args_from(vec![
            "--testing".into(),
            "--port".into(),
            "5711".into(),
            "--verbose".into(),
            "--mini".into(),
            "--snap".into(),
        ]);
        assert!(args.testing);
        assert!(args.verbose);
        assert!(args.mini);
        assert!(!args.daemon);
        assert_eq!(args.listen.port(), 5711);
        assert_eq!(args.rune_args, vec!["--snap".to_string()]);
    }

    #[test]
    fn headless_flags_still_cover_scene_and_snapshot_modes() {
        assert!(headless_requested(&["--snap".to_string()]));
        assert!(headless_requested(&["--script".to_string()]));
        assert!(headless_requested(&["--desktop".to_string()]));
        assert!(!headless_requested(&["--normal-window".to_string()]));
    }
    #[test]
    fn wayland_substitution_replaces_x11_watchers_at_first_replaced_position() {
        let modules = vec![
            "aw-sync".to_string(),
            "aw-watcher-afk".to_string(),
            "aw-watcher-window".to_string(),
        ];
        let available = std::collections::HashSet::from(["aw-awatcher".to_string()]);
        assert_eq!(
            apply_wayland_substitutions(&modules, &available, true),
            vec!["aw-sync".to_string(), "aw-awatcher".to_string()]
        );
    }

    #[test]
    fn wayland_substitution_preserves_explicit_available_watcher() {
        let modules = vec![
            "aw-watcher-window".to_string(),
            "aw-watcher-window-wayland".to_string(),
        ];
        let available = std::collections::HashSet::from([
            "aw-watcher-window-wayland".to_string(),
            "aw-awatcher".to_string(),
        ]);
        assert_eq!(
            apply_wayland_substitutions(&modules, &available, true),
            vec!["aw-watcher-window-wayland".to_string()]
        );
    }

    #[test]
    fn wayland_substitution_does_not_invent_watchers_for_explicit_empty_selection() {
        let modules = Vec::new();
        let available = std::collections::HashSet::from(["aw-awatcher".to_string()]);
        assert!(apply_wayland_substitutions(&modules, &available, true).is_empty());
    }

    #[test]
    fn wayland_substitution_keeps_unavailable_explicit_selection_without_x11_modules() {
        let modules = vec!["aw-watcher-window-wayland".to_string()];
        let available = std::collections::HashSet::from(["aw-awatcher".to_string()]);
        assert_eq!(
            apply_wayland_substitutions(&modules, &available, true),
            modules
        );
    }

    #[test]
    fn wayland_substitution_drops_unavailable_explicit_selection_when_replacing_x11() {
        let modules = vec![
            "aw-watcher-window-wayland".to_string(),
            "aw-watcher-window".to_string(),
        ];
        let available = std::collections::HashSet::from(["aw-awatcher".to_string()]);
        assert_eq!(
            apply_wayland_substitutions(&modules, &available, true),
            vec!["aw-awatcher".to_string()]
        );
    }
}
