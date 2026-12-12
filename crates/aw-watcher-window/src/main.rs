mod config;
mod platform_window;
mod privacy;
mod research;
mod transform;

use aw_client_rust::blocking::AwClient;
use aw_models::Event;
use chrono::{Duration, Utc};
use clap::Parser;
use config::FileConfig;
use privacy::compile_privacy_rules;
use std::collections::HashSet;
#[cfg(target_os = "macos")]
use std::process::{Child, Command, ExitStatus};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::sleep;

static INTERRUPTED: AtomicBool = AtomicBool::new(false);

fn interrupted() -> bool {
    INTERRUPTED.load(Ordering::SeqCst)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn install_interrupt_handler() {
    use std::ffi::c_int;

    extern "C" fn handle_sigint(_signal: c_int) {
        INTERRUPTED.store(true, Ordering::SeqCst);
    }

    type SignalHandler = extern "C" fn(c_int);
    unsafe extern "C" {
        fn signal(signum: c_int, handler: SignalHandler) -> usize;
    }

    const SIGINT: c_int = 2;
    unsafe {
        signal(SIGINT, handle_sigint);
    }
}

#[cfg(target_os = "windows")]
fn install_interrupt_handler() {
    type HandlerRoutine = extern "system" fn(u32) -> i32;

    extern "system" fn handle_console_ctrl(ctrl_type: u32) -> i32 {
        const CTRL_C_EVENT: u32 = 0;
        const CTRL_BREAK_EVENT: u32 = 1;
        if ctrl_type == CTRL_C_EVENT || ctrl_type == CTRL_BREAK_EVENT {
            INTERRUPTED.store(true, Ordering::SeqCst);
            1
        } else {
            0
        }
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetConsoleCtrlHandler(handler: Option<HandlerRoutine>, add: i32) -> i32;
    }

    unsafe {
        SetConsoleCtrlHandler(Some(handle_console_ctrl), 1);
    }
}

#[cfg(target_os = "macos")]
fn install_interrupt_handler() {}
use transform::{compile_exclusion_pattern, transform_window};

#[derive(Parser, Debug)]
#[command(
    about = "A cross platform window watcher for Activitywatch.\nSupported on: Linux (X11), macOS and Windows."
)]
struct Args {
    #[arg(long)]
    host: Option<String>,
    #[arg(long)]
    port: Option<u16>,
    #[arg(long)]
    testing: bool,
    /// Exclude all window titles.
    #[arg(long)]
    exclude_title: bool,
    /// Exclude window titles by regular expression. Can specify multiple times.
    #[arg(long, num_args = 1.., action = clap::ArgAction::Append)]
    exclude_titles: Vec<String>,
    /// Exclude apps/window classes by regular expression — matching windows are not logged at all.
    #[arg(long, num_args = 1.., action = clap::ArgAction::Append)]
    exclude_apps: Vec<String>,
    #[arg(long)]
    verbose: bool,
    #[arg(long)]
    poll_time: Option<f64>,
    /// (macOS only) strategy to use for retrieving the active window.
    #[arg(long, value_parser = ["jxa", "applescript", "swift"])]
    strategy: Option<String>,
    /// Enable Research Edition mode.
    #[arg(long, conflicts_with = "no_research")]
    research: bool,
    /// Disable Research Edition mode, even when enabled in the config file.
    #[arg(long)]
    no_research: bool,
}

#[derive(Debug, Clone)]
struct Settings {
    host: Option<String>,
    port: Option<u16>,
    testing: bool,
    verbose: bool,
    exclude_title: bool,
    exclude_titles: Vec<String>,
    exclude_apps: Vec<String>,
    poll_time: f64,
    strategy: String,
    research_enabled: bool,
    research_category_map: Vec<(String, String)>,
    research_app_category_map: Vec<(String, String)>,
    privacy_filter_rules: Vec<config::RawPrivacyRule>,
}

impl Settings {
    fn from_args_and_config(args: Args, config: FileConfig) -> Result<Self, String> {
        let poll_time = args.poll_time.unwrap_or(config.poll_time);
        if !poll_time.is_finite() || poll_time < 0.0 {
            return Err("poll_time must be a non-negative finite number".to_string());
        }
        let research_enabled = if args.research {
            true
        } else if args.no_research {
            false
        } else {
            config.research_enabled
        };
        Ok(Self {
            host: args.host,
            port: args.port,
            testing: args.testing,
            verbose: args.verbose,
            // argparse's store_true cannot unset a true config value either.
            exclude_title: args.exclude_title || config.exclude_title,
            // Empty means absent here because clap requires at least one value
            // whenever the flag itself is present. Thus CLI patterns replace
            // config patterns, matching argparse action="extend" post-processing.
            exclude_titles: if args.exclude_titles.is_empty() {
                config.exclude_titles
            } else {
                args.exclude_titles
            },
            exclude_apps: if args.exclude_apps.is_empty() {
                config.exclude_apps
            } else {
                args.exclude_apps
            },
            poll_time,
            strategy: args.strategy.unwrap_or(config.strategy_macos),
            research_enabled,
            research_category_map: config.research_category_map,
            research_app_category_map: config.research_app_category_map,
            privacy_filter_rules: config.privacy_filter_rules,
        })
    }
}

fn verbose_logging_enabled(verbose: bool) -> bool {
    verbose
        || std::env::var("LOG_LEVEL")
            .map(|level| level.eq_ignore_ascii_case("debug"))
            .unwrap_or(false)
}

fn compute_pulsetime(poll_time: f64) -> f64 {
    (poll_time * 1.5).max(poll_time + 1.0)
}

fn floor_to_milliseconds(timestamp: chrono::DateTime<Utc>) -> chrono::DateTime<Utc> {
    timestamp - Duration::nanoseconds((timestamp.timestamp_subsec_nanos() % 1_000_000) as i64)
}

fn connect(settings: &Settings) -> Result<(AwClient, f64), Box<dyn std::error::Error>> {
    // Match aw-client-python and the other native watchers: host and port fall
    // back independently to the active aw-client.toml profile. Supplying only
    // one CLI value must not discard the configured value of the other.
    let config = aw_client_rust::config::load_config(settings.testing);
    let host = settings
        .host
        .clone()
        .filter(|host| !host.is_empty())
        .unwrap_or_else(|| config.hostname.clone());
    let port = settings
        .port
        .filter(|port| *port != 0)
        .unwrap_or(config.port);
    let client = AwClient::new(&host, port, "aw-watcher-window")?;
    Ok((client, config.commit_interval))
}

#[cfg(unix)]
fn parent_died() -> bool {
    unsafe extern "C" {
        fn getppid() -> i32;
    }
    // SAFETY: getppid has no memory-safety preconditions and simply returns the
    // current parent process id.
    unsafe { getppid() == 1 }
}

#[cfg(not(unix))]
fn parent_died() -> bool {
    // Windows parent-death detection requires Win32 process-handle support not
    // exposed by active-win-pos-rs. Keeping this false is fail-operational, but
    // the platform gap is documented in the final parity report.
    false
}

fn sleep_with_parent_checks(mut seconds: f64) -> bool {
    while seconds > 0.0 {
        let chunk = seconds.min(1.0);
        sleep(std::time::Duration::from_secs_f64(chunk));
        seconds -= chunk;
        if parent_died() {
            return true;
        }
    }
    parent_died()
}

/// Upstream's X-connection loop chunks sleeps at one second but subtracts a
/// whole second per chunk (`remaining -= 1.0`), even when the final chunk was
/// shorter. Keep that small timing quirk rather than "fixing" it differently.
fn sleep_xconn_backoff_with_parent_checks(mut seconds: f64) -> bool {
    while seconds > 0.0 {
        sleep(std::time::Duration::from_secs_f64(seconds.min(1.0)));
        seconds -= 1.0;
        if parent_died() {
            return true;
        }
    }
    parent_died()
}

fn sleep_with_interrupt_checks(mut seconds: f64) -> bool {
    while seconds > 0.0 {
        let chunk = seconds.min(1.0);
        sleep(std::time::Duration::from_secs_f64(chunk));
        seconds -= chunk;
        if interrupted() {
            return true;
        }
    }
    interrupted()
}

#[cfg(target_os = "linux")]
fn warn_wayland_once() {
    let xdg_session = std::env::var("XDG_SESSION_TYPE")
        .unwrap_or_default()
        .to_lowercase();
    let wayland_display = std::env::var("WAYLAND_DISPLAY").unwrap_or_default();
    if xdg_session == "wayland" || !wayland_display.is_empty() {
        eprintln!(
            "Wayland session detected (XDG_SESSION_TYPE={:?}, WAYLAND_DISPLAY={:?}). aw-watcher-window upstream uses X11/Xlib and will only track XWayland apps — native Wayland windows will show as 'unknown'. For full Wayland support see aw-watcher-window-wayland: https://github.com/ActivityWatch/aw-watcher-window-wayland",
            if xdg_session.is_empty() {
                "unset"
            } else {
                &xdg_session
            },
            if wayland_display.is_empty() {
                "unset"
            } else {
                &wayland_display
            },
        );
    }
}

#[cfg(target_os = "macos")]
fn accessibility_process_trusted() -> bool {
    unsafe extern "C" {
        fn AXIsProcessTrusted() -> bool;
    }
    // SAFETY: AXIsProcessTrusted is a thread-safe query with no memory-safety
    // preconditions; it only reports the current process's TCC state.
    unsafe { AXIsProcessTrusted() }
}

#[cfg(target_os = "macos")]
fn background_ensure_permissions() {
    std::thread::spawn(|| {
        if accessibility_process_trusted() {
            return;
        }
        // Same title, body, buttons and settings URL as macos_permissions.py.
        let script = r#"set choice to button returned of (display alert "Missing accessibility permissions" message "To let ActivityWatch capture window titles grant it accessibility permissions. \n If you've already given ActivityWatch accessibility permissions and are still seeing this dialog, try removing and re-adding them." buttons {"Open accessibility settings", "Close"} default button "Close")
if choice is "Open accessibility settings" then open location "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility""#;
        let _ = Command::new("osascript").arg("-e").arg(script).output();
    });
}

#[cfg(target_os = "macos")]
fn build_swift_command(
    binpath: &str,
    server_address: &str,
    bucket_id: &str,
    client_hostname: &str,
    client_name: &str,
    exclude_title: bool,
    exclude_titles: &[String],
    exclude_apps: &[String],
    research_enabled: bool,
    research_category_map: &[(String, String)],
    research_app_category_map: &[(String, String)],
) -> Vec<String> {
    let mut command = vec![
        binpath.to_string(),
        server_address.to_string(),
        bucket_id.to_string(),
        client_hostname.to_string(),
        client_name.to_string(),
    ];
    if exclude_title {
        command.push("--exclude-title".to_string());
    }
    for title in exclude_titles {
        command.push("--exclude-titles".to_string());
        command.push(title.clone());
    }
    for app in exclude_apps {
        command.push("--exclude-apps".to_string());
        command.push(app.clone());
    }
    if research_enabled {
        command.push("--research".to_string());
        for (pattern, category) in research_category_map {
            command.push("--research-category".to_string());
            command.push(pattern.clone());
            command.push(category.clone());
        }
        for (app_name, category) in research_app_category_map {
            command.push("--research-app-category".to_string());
            command.push(app_name.clone());
            command.push(category.clone());
        }
    }
    command
}

#[cfg(target_os = "macos")]
fn swift_helper_exit_status(status: ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return 128 + signal;
        }
    }
    1
}

#[cfg(target_os = "macos")]
static SWIFT_CHILD_PID: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
#[cfg(target_os = "macos")]
static SWIFT_SHUTDOWN_SIGNAL: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

#[cfg(target_os = "macos")]
extern "C" fn terminate_swift_helper(signal_number: i32) {
    unsafe extern "C" {
        fn kill(pid: i32, signal: i32) -> i32;
    }
    SWIFT_SHUTDOWN_SIGNAL.store(signal_number, std::sync::atomic::Ordering::SeqCst);
    let pid = SWIFT_CHILD_PID.load(std::sync::atomic::Ordering::SeqCst);
    if pid > 0 {
        // SAFETY: kill is async-signal-safe and only delivers the same termination
        // signal to the child process id captured immediately after spawn. Upstream
        // terminates the helper with SIGTERM after the parent's KeyboardInterrupt.
        let forwarded = if signal_number == 2 {
            15
        } else {
            signal_number
        };
        unsafe { kill(pid, forwarded) };
    }
}

#[cfg(target_os = "macos")]
fn install_swift_termination_handler() {
    unsafe extern "C" {
        fn signal(signal: i32, handler: usize) -> usize;
    }
    const SIGINT: i32 = 2;
    const SIGTERM: i32 = 15;
    let handler = terminate_swift_helper as *const () as usize;
    // SAFETY: registers a small async-signal-safe handler for this process. The
    // handler only stores the signal number atomically, reads a pid, and calls kill(2).
    unsafe {
        signal(SIGINT, handler);
        signal(SIGTERM, handler);
    }
}

#[cfg(target_os = "macos")]
fn swift_helper_status_after_sigint(status: ExitStatus, sigint_requested: bool) -> i32 {
    if sigint_requested {
        #[cfg(unix)]
        {
            use std::os::unix::process::ExitStatusExt;
            if matches!(status.signal(), Some(2 | 15)) || matches!(status.code(), Some(130 | 143)) {
                return 0;
            }
        }
    }
    swift_helper_exit_status(status)
}

#[cfg(target_os = "macos")]
fn run_swift_helper(mut command: Vec<String>) -> Result<i32, String> {
    if command.is_empty() || command[0].is_empty() {
        return Err("macOS Swift helper was not built".into());
    }
    SWIFT_SHUTDOWN_SIGNAL.store(0, std::sync::atomic::Ordering::SeqCst);
    install_swift_termination_handler();
    let program = command.remove(0);
    let mut child: Child = Command::new(program)
        .args(command)
        .spawn()
        .map_err(|err| format!("failed to start Swift helper: {err}"))?;
    #[cfg(target_os = "macos")]
    {
        let pid = child.id() as i32;
        SWIFT_CHILD_PID.store(pid, std::sync::atomic::Ordering::SeqCst);
        let pending_signal = SWIFT_SHUTDOWN_SIGNAL.load(std::sync::atomic::Ordering::SeqCst);
        if pending_signal != 0 {
            unsafe extern "C" {
                fn kill(pid: i32, signal: i32) -> i32;
            }
            // Close the spawn/registration race when the supervisor signaled only
            // this parent process before the child pid was visible to the handler.
            let forwarded = if pending_signal == 2 {
                15
            } else {
                pending_signal
            };
            unsafe { kill(pid, forwarded) };
        }
    }
    let status = match child.wait() {
        Ok(status) => status,
        Err(err) => {
            let _ = child.kill();
            return Err(format!("failed while waiting for Swift helper: {err}"));
        }
    };
    #[cfg(target_os = "macos")]
    {
        SWIFT_CHILD_PID.store(0, std::sync::atomic::Ordering::SeqCst);
        let shutdown_signal = SWIFT_SHUTDOWN_SIGNAL.load(std::sync::atomic::Ordering::SeqCst);
        return Ok(swift_helper_status_after_sigint(
            status,
            shutdown_signal == 2,
        ));
    }
    #[allow(unreachable_code)]
    Ok(swift_helper_exit_status(status))
}

/// Tracks upstream's privacy-critical heartbeat-chain state. Once any poll is
/// suppressed by `exclude_apps` or a privacy drop, the next emitted heartbeat
/// must use pulsetime zero even if its data matches the pre-exclusion event.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct HeartbeatChainState {
    broken_by_exclusion: bool,
}

impl HeartbeatChainState {
    fn mark_excluded(&mut self) {
        self.broken_by_exclusion = true;
    }

    fn pulsetime_for_send(&mut self, poll_time: f64) -> f64 {
        if self.broken_by_exclusion {
            self.broken_by_exclusion = false;
            0.0
        } else {
            compute_pulsetime(poll_time)
        }
    }
}

/// Extra delay on top of the normal poll sleep after sustained polling errors.
/// Mirrors `min(poll_time * 2 ** min(repeats, 10), 60) - poll_time`, floored at
/// zero because upstream's `while extra > 0` treats negative values as no delay.
fn error_backoff_extra(poll_time: f64, error_repeats: u64) -> f64 {
    if error_repeats <= 1 {
        return 0.0;
    }
    (poll_time * 2f64.powi(error_repeats.min(10) as i32))
        .min(60.0)
        .max(poll_time)
        - poll_time
}

const REPEATED_ERROR_SUMMARY_EVERY: u64 = 100;
const MAX_SEEN_ERRORS: usize = 50;

#[allow(clippy::too_many_arguments)]
fn heartbeat_loop(
    queue: &aw_client_rust::queue::RequestQueue,
    bucket_id: &str,
    poll_time: f64,
    strategy: &str,
    verbose: bool,
    exclude_title: bool,
    exclude_titles: &[fancy_regex::Regex],
    exclude_apps: &[fancy_regex::Regex],
    research_enabled: bool,
    research_category_map: &[(String, String)],
    research_app_category_map: &[(String, String)],
    privacy_filter_rules: &[privacy::CompiledPrivacyRule],
) {
    let mut seen_errors: HashSet<String> = HashSet::new();
    let mut error_repeats = 0u64;
    let mut xconn_error_logged = false;
    let mut xconn_backoff = poll_time;
    let mut heartbeat_chain = HeartbeatChainState::default();

    loop {
        if interrupted() {
            eprintln!("aw-watcher-window stopped by keyboard interrupt");
            break;
        }
        if parent_died() {
            eprintln!("window-watcher stopped because parent process died");
            break;
        }

        let mut current_window = None;
        match platform_window::get_current_window(strategy) {
            Ok(window) => {
                current_window = window;
                if verbose {
                    eprintln!("current window: {current_window:?}");
                }
                seen_errors.clear();
                error_repeats = 0;
                xconn_error_logged = false;
                xconn_backoff = poll_time;
            }
            Err(err) if err.kind == platform_window::WindowErrorKind::Fatal => {
                eprintln!("Fatal error, stopping: {err}");
                break;
            }
            Err(err) if err.kind == platform_window::WindowErrorKind::XConnection => {
                if !xconn_error_logged {
                    xconn_error_logged = true;
                    let xauth = std::env::var("XAUTHORITY").unwrap_or_default();
                    eprintln!(
                        "Cannot connect to X display: {err}. Most likely cause: aw-watcher-window is running as a different user or with sudo. Fix: run it as the display owner, or point XAUTHORITY to the correct .Xauthority file (currently {}). See: https://docs.activitywatch.net/en/latest/faq.html",
                        if xauth.is_empty() { "unset" } else { &xauth }
                    );
                }
                // Unlike transient per-window errors, upstream's X connection
                // backoff replaces the normal poll sleep and doubles from
                // poll_time to a 60 second cap. Chunking keeps parent-death
                // detection responsive.
                if sleep_xconn_backoff_with_parent_checks(xconn_backoff) {
                    eprintln!("window-watcher stopped because parent process died");
                    break;
                }
                xconn_backoff = (xconn_backoff * 2.0).min(60.0);
                continue;
            }
            Err(err) => {
                // Protocol/backend detail is retained in the complete message;
                // dedupe it as upstream dedupes (exception type, message).
                if !seen_errors.contains(&err.message) && seen_errors.len() < MAX_SEEN_ERRORS {
                    seen_errors.insert(err.message.clone());
                    eprintln!("Exception thrown while trying to get active window: {err}");
                } else if error_repeats % REPEATED_ERROR_SUMMARY_EVERY == 0 {
                    eprintln!(
                        "Still failing to get active window ({error_repeats} repeats): {err}"
                    );
                }
                error_repeats += 1;

                // Match upstream's sustained-failure backoff: no extra delay for the
                // first transient error, exponential extra delay afterwards, capped so
                // total poll spacing never exceeds 60 seconds.
                if error_repeats > 1 {
                    let extra = error_backoff_extra(poll_time, error_repeats);
                    if sleep_with_parent_checks(extra) {
                        eprintln!("window-watcher stopped because parent process died");
                        break;
                    }
                }
            }
        }

        if current_window.is_none() {
            if verbose {
                eprintln!("Unable to fetch window, trying again on next poll");
            }
        } else if let Some(window) = current_window {
            let transformed = transform_window(
                &window,
                exclude_title,
                exclude_titles,
                exclude_apps,
                research_enabled,
                research_category_map,
                research_app_category_map,
                privacy_filter_rules,
            );

            if transformed.is_none() {
                if verbose {
                    eprintln!(
                        "Window excluded (privacy filter or exclude_apps), skipping heartbeat"
                    );
                }
                heartbeat_chain.mark_excluded();
            } else if let Some(data) = transformed {
                // aw-core's Event constructor floors timestamps to whole
                // milliseconds for database compatibility. Apply the same
                // conversion at the event boundary rather than leaking Rust's
                // nanosecond clock shape into heartbeat merging.
                let event = Event::new(floor_to_milliseconds(Utc::now()), Duration::zero(), data);
                let heartbeat_pulsetime = heartbeat_chain.pulsetime_for_send(poll_time);
                if let Err(err) = queue.heartbeat(bucket_id, &event, heartbeat_pulsetime) {
                    eprintln!("heartbeat queue write failed: {err}");
                }
            }
        }

        if sleep_with_interrupt_checks(poll_time) {
            eprintln!("aw-watcher-window stopped by keyboard interrupt");
            break;
        }
    }
}

fn compile_patterns(patterns: &[String]) -> Result<Vec<fancy_regex::Regex>, String> {
    patterns
        .iter()
        .map(|pattern| {
            compile_exclusion_pattern(pattern)
                .map_err(|err| format!("Invalid regex pattern: {pattern}: {err}"))
        })
        .collect()
}

fn run() -> Result<(), String> {
    let args = Args::parse();
    let file_config = config::load_config()?;
    let settings = Settings::from_args_and_config(args, file_config)?;

    #[cfg(target_os = "linux")]
    {
        warn_wayland_once();
        if std::env::var("DISPLAY").unwrap_or_default().is_empty() {
            return Err("DISPLAY environment variable not set".to_string());
        }
    }

    #[cfg(target_os = "macos")]
    {
        if !matches!(settings.strategy.as_str(), "jxa" | "applescript" | "swift") {
            return Err(format!("invalid strategy '{}'", settings.strategy));
        }
        background_ensure_permissions();
    }

    install_interrupt_handler();

    let macos_swift_mode = cfg!(target_os = "macos") && settings.strategy == "swift";
    // In the Python watcher the swift helper receives raw patterns and compiles
    // them with NSRegularExpression; the Python process itself only compiles
    // patterns for the in-process strategies. Preserve that distinction so a
    // valid Swift regex is not rejected by the Rust regex crate before spawn.
    let exclude_titles = if macos_swift_mode {
        Vec::new()
    } else {
        compile_patterns(&settings.exclude_titles)?
    };
    let exclude_apps = if macos_swift_mode {
        Vec::new()
    } else {
        compile_patterns(&settings.exclude_apps)?
    };
    let privacy_filter_rules = compile_privacy_rules(&settings.privacy_filter_rules);

    let (client, commit_interval) = connect(&settings).map_err(|err| err.to_string())?;
    let bucket_id = format!("aw-watcher-window_{}", client.hostname);
    let queue = client
        .request_queue(settings.testing)
        .map_err(|err| err.to_string())?;
    queue.set_commit_interval(commit_interval);
    queue.register_bucket(&bucket_id, "currentwindow");

    eprintln!("aw-watcher-window started");

    #[cfg(target_os = "macos")]
    if settings.strategy == "swift" {
        // Gate on the configured rules, not just compiled ones, so no title can leak
        // through the separate helper when privacy filtering was requested.
        if !settings.privacy_filter_rules.is_empty() {
            return Err(
                "privacy_filter is configured, but the macOS swift strategy sends heartbeats from a separate binary and cannot apply those rules. Refusing to start so window titles are not leaked. Use --strategy jxa or --strategy applescript."
                    .to_string(),
            );
        }
        let server_address = client.baseurl.as_str().trim_end_matches('/').to_string();
        let command = build_swift_command(
            env!("AW_WATCHER_WINDOW_SWIFT_HELPER"),
            &server_address,
            &bucket_id,
            &client.hostname,
            &client.name,
            settings.exclude_title,
            &settings.exclude_titles,
            &settings.exclude_apps,
            settings.research_enabled,
            &settings.research_category_map,
            &settings.research_app_category_map,
        );
        let status = run_swift_helper(command)?;
        if status != 0 {
            return Err(format!("Swift helper exited with status {status}"));
        }
        return Ok(());
    }

    heartbeat_loop(
        &queue,
        &bucket_id,
        settings.poll_time,
        &settings.strategy,
        verbose_logging_enabled(settings.verbose),
        settings.exclude_title,
        &exclude_titles,
        &exclude_apps,
        settings.research_enabled,
        &settings.research_category_map,
        &settings.research_app_category_map,
        &privacy_filter_rules,
    );
    Ok(())
}

fn main() {
    if let Err(err) = run() {
        eprintln!("{err}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(argv: &[&str]) -> Args {
        Args::try_parse_from(argv).unwrap()
    }

    #[test]
    fn pulsetime_scales_exactly_like_upstream() {
        assert_eq!(compute_pulsetime(1.0), 2.0);
        assert_eq!(compute_pulsetime(2.0), 3.0);
        assert_eq!(compute_pulsetime(5.0), 7.5);
    }

    #[test]
    fn event_timestamps_floor_to_milliseconds_like_aw_core() {
        let timestamp = Utc::now() + Duration::nanoseconds(999);
        let floored = floor_to_milliseconds(timestamp);
        assert_eq!(floored.timestamp_subsec_nanos() % 1_000_000, 0);
        assert!(floored <= timestamp);
    }

    #[test]
    fn error_backoff_matches_upstream_shape() {
        assert_eq!(error_backoff_extra(1.0, 1), 0.0);
        assert_eq!(error_backoff_extra(1.0, 2), 3.0);
        assert_eq!(error_backoff_extra(1.0, 3), 7.0);
        // At repeat 10 the total interval reaches the 60 second cap: 59 extra
        // seconds plus the normal 1 second poll sleep.
        assert_eq!(error_backoff_extra(1.0, 10), 59.0);
        assert_eq!(error_backoff_extra(1.0, 100), 59.0);
        // A user-selected long poll interval is never stretched beyond itself.
        assert_eq!(error_backoff_extra(120.0, 2), 0.0);
    }

    #[test]
    fn exclusion_breaks_heartbeat_chain_for_exactly_one_send() {
        let mut chain = HeartbeatChainState::default();
        assert_eq!(chain.pulsetime_for_send(1.0), 2.0);
        chain.mark_excluded();
        chain.mark_excluded();
        assert_eq!(chain.pulsetime_for_send(1.0), 0.0);
        assert_eq!(chain.pulsetime_for_send(1.0), 2.0);
    }

    #[test]
    fn cli_multiple_patterns_are_flattened_and_replace_config() {
        let parsed = args(&[
            "aw-watcher-window",
            "--exclude-titles",
            "one",
            "two",
            "--exclude-titles",
            "three",
            "--exclude-apps",
            " Terminal ",
        ]);
        let settings = Settings::from_args_and_config(
            parsed,
            FileConfig {
                exclude_titles: vec!["config".into()],
                ..FileConfig::default()
            },
        )
        .unwrap();
        assert_eq!(settings.exclude_titles, ["one", "two", "three"]);
        assert_eq!(settings.exclude_apps, [" Terminal "]);
    }

    #[test]
    fn absent_cli_patterns_use_config() {
        let settings = Settings::from_args_and_config(
            args(&["aw-watcher-window"]),
            FileConfig {
                exclude_titles: vec!["config-title".into()],
                exclude_apps: vec!["config-app".into()],
                ..FileConfig::default()
            },
        )
        .unwrap();
        assert_eq!(settings.exclude_titles, ["config-title"]);
        assert_eq!(settings.exclude_apps, ["config-app"]);
    }

    #[test]
    fn config_true_exclude_title_cannot_be_disabled() {
        let settings = Settings::from_args_and_config(
            args(&["aw-watcher-window"]),
            FileConfig {
                exclude_title: true,
                ..FileConfig::default()
            },
        )
        .unwrap();
        assert!(settings.exclude_title);
    }

    #[test]
    fn research_cli_overrides_config_in_both_directions() {
        let enabled = Settings::from_args_and_config(
            args(&["aw-watcher-window", "--research"]),
            FileConfig::default(),
        )
        .unwrap();
        assert!(enabled.research_enabled);
        let disabled = Settings::from_args_and_config(
            args(&["aw-watcher-window", "--no-research"]),
            FileConfig {
                research_enabled: true,
                ..FileConfig::default()
            },
        )
        .unwrap();
        assert!(!disabled.research_enabled);
        assert!(
            Args::try_parse_from(["aw-watcher-window", "--research", "--no-research"]).is_err()
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn swift_sigint_shutdown_is_clean_like_upstream_keyboardinterrupt() {
        use std::os::unix::process::ExitStatusExt;
        let sigint_status = ExitStatus::from_raw(2);
        assert_eq!(swift_helper_status_after_sigint(sigint_status, true), 0);
        assert_eq!(swift_helper_status_after_sigint(sigint_status, false), 130);
        // Upstream handles the parent's KeyboardInterrupt by terminating the
        // helper with SIGTERM, so either helper termination shape is clean once
        // the user interrupted the parent.
        let sigterm_status = ExitStatus::from_raw(15);
        assert_eq!(swift_helper_status_after_sigint(sigterm_status, true), 0);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn swift_command_matches_upstream_argument_shape() {
        let command = build_swift_command(
            "/tmp/helper",
            "http://127.0.0.1:5600",
            "aw-watcher-window_host",
            "host",
            "aw-watcher-window",
            true,
            &["secret".into()],
            &["1Password".into()],
            true,
            &[("docs.google.com".into(), "Work".into())],
            &[("Microsoft Outlook".into(), "Communication".into())],
        );
        assert_eq!(
            command,
            [
                "/tmp/helper",
                "http://127.0.0.1:5600",
                "aw-watcher-window_host",
                "host",
                "aw-watcher-window",
                "--exclude-title",
                "--exclude-titles",
                "secret",
                "--exclude-apps",
                "1Password",
                "--research",
                "--research-category",
                "docs.google.com",
                "Work",
                "--research-app-category",
                "Microsoft Outlook",
                "Communication"
            ]
        );
    }
}
