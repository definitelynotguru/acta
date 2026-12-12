//! ActivityWatch module process lifecycle.
//!
//! The public seam is intentionally small: discovery, snapshots,
//! start/stop/toggle, polling, and shutdown. Process spawning, output tails,
//! crash generations, stale exits, and restart backoff stay inside the module.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

const STABLE_UPTIME: Duration = Duration::from_secs(60);
const OUTPUT_TAIL_BYTES: usize = 16 * 1024;
const MAX_RESTARTS: u32 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModuleRunState {
    NeverStarted,
    Running,
    Stopped,
    Restarting,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleSnapshot {
    pub name: String,
    pub state: ModuleRunState,
    pub pid: Option<u32>,
    pub restart_count: u32,
}

/// A desktop notification emitted by aw-notify's `--output-only` JSON-lines
/// stream. The shell posts it so the daemon can stay output-only, matching
/// aw-tauri's parent-side notification ownership.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleNotification {
    pub title: String,
    pub message: String,
}

/// Crash/recovery status intended for the replaceable module-alert window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModuleStatusEvent {
    Warning { name: String, message: String },
    Recovered { name: String },
}

/// Events drained from module monitor threads since the previous poll.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModuleEvents {
    pub notifications: Vec<ModuleNotification>,
    pub status_events: Vec<ModuleStatusEvent>,
}

#[derive(Debug)]
struct Module {
    path: PathBuf,
    state: ModuleRunState,
    pid: Option<u32>,
    started_at: Option<Instant>,
    restart_count: u32,
    generation: u64,
    pending_shutdown: bool,
    args: Option<Vec<String>>,
}

#[derive(Debug)]
enum ModuleMessage {
    Started {
        name: String,
        pid: u32,
        generation: u64,
    },
    Stopped {
        name: String,
        pid: u32,
        generation: u64,
        success: bool,
        stdout: Vec<u8>,
        stderr: Vec<u8>,
    },
    Restart {
        name: String,
        generation: u64,
        restart_count: u32,
    },
    Notification {
        title: String,
        message: String,
    },
}

pub struct ModuleManager {
    server_port: u16,
    profile: String,
    modules: BTreeMap<String, Module>,
    tx: Sender<ModuleMessage>,
    rx: Receiver<ModuleMessage>,
    restart_base_delay: Duration,
    stable_uptime: Duration,
    last_output: BTreeMap<String, (Vec<u8>, Vec<u8>)>,
}

fn push_unique(paths: &mut Vec<PathBuf>, path: PathBuf) {
    if !paths.contains(&path) {
        paths.push(path);
    }
}

/// Install-relative module roots, following aw-tauri's bundle layouts. These
/// are runtime-only discovery roots and are not persisted to config.toml.
fn install_discovery_paths(exe: &Path) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(exe_dir) = exe.parent() {
        push_unique(&mut paths, exe_dir.to_path_buf());
        #[cfg(target_os = "macos")]
        if let Some(contents) = exe_dir.parent() {
            let resources = contents.join("Resources");
            push_unique(&mut paths, resources.join("modules"));
            push_unique(&mut paths, resources);
        }
        #[cfg(target_os = "linux")]
        if let Some(prefix) = exe_dir.parent() {
            let resource = prefix.join("lib").join("aw-tauri");
            push_unique(&mut paths, resource.join("modules"));
            push_unique(&mut paths, resource);
        }
        #[cfg(target_os = "windows")]
        if exe_dir
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("aw-tauri"))
        {
            if let Some(app_dir) = exe_dir.parent() {
                push_unique(&mut paths, app_dir.to_path_buf());
            }
        }
    }
    #[cfg(target_os = "linux")]
    if let Some(appdir) = std::env::var_os("APPDIR") {
        let resource = PathBuf::from(appdir)
            .join("usr")
            .join("lib")
            .join("aw-tauri");
        push_unique(&mut paths, resource.join("modules"));
        push_unique(&mut paths, resource);
    }
    paths
}

impl ModuleManager {
    /// Discover modules in the executable's directory, PATH, and supplied roots.
    /// Earlier roots win when duplicate module names exist.
    pub fn discover(server_port: u16, extra_roots: &[PathBuf]) -> Self {
        let mut roots = extra_roots.to_vec();
        if let Ok(exe) = std::env::current_exe() {
            for dir in install_discovery_paths(&exe) {
                if !roots.contains(&dir) {
                    roots.insert(0, dir);
                }
            }
        }
        if let Some(path) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path) {
                if !roots.contains(&dir) {
                    roots.push(dir);
                }
            }
        }
        Self::with_modules(server_port, discover_in(&roots))
    }

    /// Construct a manager over an explicit module map. This is the small
    /// testing/embedding seam; production callers should use `discover`.
    pub fn with_module_paths(server_port: u16, modules: BTreeMap<String, PathBuf>) -> Self {
        Self::with_modules(server_port, modules)
    }

    fn with_modules(server_port: u16, modules: BTreeMap<String, PathBuf>) -> Self {
        let (tx, rx) = channel();
        let modules = modules
            .into_iter()
            .map(|(name, path)| {
                (
                    name,
                    Module {
                        path,
                        state: ModuleRunState::NeverStarted,
                        pid: None,
                        started_at: None,
                        restart_count: 0,
                        generation: 0,
                        pending_shutdown: false,
                        args: None,
                    },
                )
            })
            .collect::<BTreeMap<_, _>>();
        let manager = Self {
            server_port,
            profile: "default".to_string(),
            modules,
            tx,
            rx,
            restart_base_delay: Duration::from_secs(2),
            stable_uptime: STABLE_UPTIME,
            last_output: BTreeMap::new(),
        };
        manager
    }

    #[cfg(test)]
    fn set_restart_base_delay(&mut self, delay: Duration) {
        self.restart_base_delay = delay;
    }

    #[cfg(test)]
    fn set_stable_uptime(&mut self, uptime: Duration) {
        self.stable_uptime = uptime;
    }

    pub fn snapshot(&self) -> Vec<ModuleSnapshot> {
        self.modules
            .iter()
            .map(|(name, module)| ModuleSnapshot {
                name: name.clone(),
                state: module.state.clone(),
                pid: module.pid,
                restart_count: module.restart_count,
            })
            .collect()
    }

    /// Profile inherited by child modules. Like aw-qt's `export_profile`,
    /// named profiles set AW_PROFILE while the default profile deliberately
    /// leaves it unset so legacy unsuffixed directories remain in use.
    pub fn set_profile(&mut self, profile: impl Into<String>) {
        self.profile = profile.into();
    }

    pub fn module_names(&self) -> Vec<String> {
        self.modules.keys().cloned().collect()
    }

    /// Set the baseline arguments used when this module is started without an
    /// explicit invocation (tray click or crash restart), matching aw-tauri's
    /// `[module_args]` / inline autostart-args behavior.
    pub fn set_default_args(&mut self, name: &str, args: Vec<String>) -> bool {
        let Some(module) = self.modules.get_mut(name) else {
            return false;
        };
        module.args = Some(args);
        true
    }

    pub fn start(&mut self, name: &str, args: Option<Vec<String>>) -> bool {
        self.start_inner(name, args, true)
    }

    fn start_inner(&mut self, name: &str, args: Option<Vec<String>>, manual: bool) -> bool {
        let Some(module) = self.modules.get_mut(name) else {
            return false;
        };
        if module.state == ModuleRunState::Running || module.state == ModuleRunState::Restarting {
            return false;
        }
        if manual {
            module.restart_count = 0;
        }
        module.generation += 1;
        module.pending_shutdown = false;
        module.args = args.or_else(|| module.args.clone());
        module.state = ModuleRunState::Restarting;
        if name == "aw-notify" {
            spawn_notify_module(
                name.to_string(),
                module.path.clone(),
                module.args.clone(),
                self.server_port,
                self.profile.clone(),
                module.generation,
                self.tx.clone(),
            );
        } else {
            spawn_module(
                name.to_string(),
                module.path.clone(),
                module.args.clone(),
                self.server_port,
                self.profile.clone(),
                module.generation,
                self.tx.clone(),
            );
        }
        true
    }

    pub fn stop(&mut self, name: &str) -> bool {
        let Some(module) = self.modules.get_mut(name) else {
            return false;
        };
        module.pending_shutdown = true;
        if let Some(pid) = module.pid {
            terminate_pid(pid);
        }
        true
    }

    pub fn toggle(&mut self, name: &str) -> Option<bool> {
        let module = self.modules.get(name)?;
        if module.state == ModuleRunState::Running {
            self.stop(name);
            Some(false)
        } else {
            self.start(name, None);
            Some(true)
        }
    }

    pub fn shutdown_all(&mut self) {
        let names = self.module_names();
        for name in names {
            self.stop(&name);
        }
    }

    pub fn last_output_tail(&self, name: &str) -> Option<(Vec<u8>, Vec<u8>)> {
        self.last_output.get(name).cloned()
    }

    /// Drain process events. Intended for the Rune poll loop; non-blocking.
    /// Returns notifications forwarded by special module handlers since the
    /// previous poll.
    pub fn poll(&mut self) -> ModuleEvents {
        let mut events = ModuleEvents::default();
        while let Ok(message) = self.rx.try_recv() {
            match message {
                ModuleMessage::Started {
                    name,
                    pid,
                    generation,
                } => {
                    if let Some(module) = self.modules.get_mut(&name) {
                        if module.generation == generation {
                            let recovered = module.restart_count > 0;
                            module.state = ModuleRunState::Running;
                            module.pid = Some(pid);
                            module.started_at = Some(Instant::now());
                            if recovered {
                                events
                                    .status_events
                                    .push(ModuleStatusEvent::Recovered { name: name.clone() });
                            }
                        }
                    }
                }
                ModuleMessage::Stopped {
                    name,
                    pid,
                    generation,
                    success,
                    stdout,
                    stderr,
                } => {
                    self.last_output.insert(name.clone(), (stdout, stderr));
                    let mut restart = None;
                    let mut warning = None;
                    if let Some(module) = self.modules.get_mut(&name) {
                        if module.generation != generation || module.pid != Some(pid) {
                            continue;
                        }
                        module.pid = None;
                        module.state = ModuleRunState::Stopped;
                        if module
                            .started_at
                            .take()
                            .is_some_and(|started| started.elapsed() >= self.stable_uptime)
                        {
                            module.restart_count = 0;
                        }
                        if !success && !module.pending_shutdown {
                            if module.restart_count < MAX_RESTARTS {
                                restart = Some((module.generation, module.restart_count));
                            } else {
                                module.pending_shutdown = true;
                                warning = Some(format!(
                                    "Couldn’t restart after several tries, so it was left stopped.\n\n\
                                     Open the ActivityWatch tray menu and choose Open log folder, \
                                     then check the log for “{name}” for the error details."
                                ));
                            }
                        }
                    }
                    if let Some((generation, restart_count)) = restart {
                        let delay = self.restart_base_delay * 2u32.saturating_pow(restart_count);
                        let attempt = restart_count + 1;
                        events.status_events.push(ModuleStatusEvent::Warning {
                            name: name.clone(),
                            message: format!(
                                "Stopped unexpectedly. Restarting in {} seconds…\n\
                                 Automatic retry {attempt} of {MAX_RESTARTS} — you don’t need to do anything yet.",
                                delay.as_secs()
                            ),
                        });
                        schedule_restart(name, generation, restart_count, delay, self.tx.clone());
                    } else if let Some(message) = warning {
                        events.status_events.push(ModuleStatusEvent::Warning {
                            name: name.clone(),
                            message,
                        });
                    }
                }
                ModuleMessage::Restart {
                    name,
                    generation,
                    restart_count,
                } => {
                    let should_start = self.modules.get(&name).is_some_and(|module| {
                        module.generation == generation
                            && !module.pending_shutdown
                            && module.state == ModuleRunState::Stopped
                    });
                    if should_start {
                        if let Some(module) = self.modules.get_mut(&name) {
                            module.restart_count = restart_count + 1;
                        }
                        self.start_inner(&name, None, false);
                    }
                }
                ModuleMessage::Notification { title, message } => {
                    events
                        .notifications
                        .push(ModuleNotification { title, message });
                }
            }
        }
        events
    }
}

#[cfg(unix)]
fn spawn_crash_watchdog(parent_pid: u32, module_pgpid: u32) -> Option<u32> {
    use std::os::unix::process::CommandExt;
    // The module is its own process-group leader. This watchdog stays outside
    // that group, so a normal single-module shutdown can kill the module group
    // without killing the watchdog before its cleanup message is sent.
    let script = format!(
        "trap '' TERM; while kill -0 {parent_pid} 2>/dev/null; do sleep 1; done; kill -TERM -{module_pgpid} 2>/dev/null"
    );
    match Command::new("/bin/sh")
        .args(["-c", &script])
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => Some(child.id()),
        Err(err) => {
            log::warn!("failed to start module crash watchdog: {err}");
            None
        }
    }
}

#[cfg(unix)]
fn stop_crash_watchdog(pid: Option<u32>) {
    if let Some(pid) = pid {
        let _ = Command::new("kill")
            .args(["-s", "TERM", &pid.to_string()])
            .status();
    }
}

fn apply_profile_env(command: &mut Command, profile: &str) {
    if profile == "default" {
        command.env_remove("AW_PROFILE");
    } else {
        command.env("AW_PROFILE", profile);
    }
}

fn spawn_module(
    name: String,
    path: PathBuf,
    custom_args: Option<Vec<String>>,
    server_port: u16,
    profile: String,
    generation: u64,
    tx: Sender<ModuleMessage>,
) {
    std::thread::spawn(move || {
        let mut command = Command::new(&path);
        apply_profile_env(&mut command, &profile);
        if let Some(args) = &custom_args {
            command.args(args);
        } else if server_port != 5600 {
            command.args(["--port", &server_port.to_string()]);
        }
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        crate::process::hide_console_window(&mut command);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(_) => return,
        };
        let pid = child.id();
        #[cfg(unix)]
        let crash_watchdog = spawn_crash_watchdog(std::process::id(), pid);
        if tx
            .send(ModuleMessage::Started {
                name: name.clone(),
                pid,
                generation,
            })
            .is_err()
        {
            return;
        }
        let stdout = child
            .stdout
            .take()
            .map(|pipe| std::thread::spawn(move || read_tail(pipe)));
        let stderr = child
            .stderr
            .take()
            .map(|pipe| std::thread::spawn(move || read_tail(pipe)));
        let status = child.wait();
        #[cfg(unix)]
        stop_crash_watchdog(crash_watchdog);
        let stdout = stdout
            .and_then(|thread| thread.join().ok())
            .unwrap_or_default();
        let stderr = stderr
            .and_then(|thread| thread.join().ok())
            .unwrap_or_default();
        let _ = tx.send(ModuleMessage::Stopped {
            name,
            pid,
            generation,
            success: status.map(|status| status.success()).unwrap_or(false),
            stdout,
            stderr,
        });
    });
}

fn spawn_notify_module(
    name: String,
    path: PathBuf,
    custom_args: Option<Vec<String>>,
    server_port: u16,
    profile: String,
    generation: u64,
    tx: Sender<ModuleMessage>,
) {
    std::thread::spawn(move || {
        let mut command = Command::new(&path);
        apply_profile_env(&mut command, &profile);
        // aw-tauri always owns notification delivery: the daemon emits JSON
        // lines instead of posting platform notifications itself.
        let mut args = vec!["--output-only".to_string()];
        if server_port != 5600 {
            args.push("--port".to_string());
            args.push(server_port.to_string());
        }
        if let Some(custom) = &custom_args {
            args.extend_from_slice(custom);
        }
        command.args(&args);
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        crate::process::hide_console_window(&mut command);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(_) => return,
        };
        let pid = child.id();
        #[cfg(unix)]
        let crash_watchdog = spawn_crash_watchdog(std::process::id(), pid);
        if tx
            .send(ModuleMessage::Started {
                name: name.clone(),
                pid,
                generation,
            })
            .is_err()
        {
            return;
        }
        let stderr = child
            .stderr
            .take()
            .map(|pipe| std::thread::spawn(move || read_tail(pipe)));
        if let Some(stdout) = child.stdout.take() {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else {
                    break;
                };
                if !line.starts_with('{') {
                    continue;
                }
                let Ok(value) = serde_json::from_str::<serde_json::Value>(&line) else {
                    continue;
                };
                let Some(title) = value.get("title").and_then(|v| v.as_str()) else {
                    continue;
                };
                let Some(message) = value.get("message").and_then(|v| v.as_str()) else {
                    continue;
                };
                let _ = tx.send(ModuleMessage::Notification {
                    title: title.to_string(),
                    message: message.to_string(),
                });
            }
        }
        let status = child.wait();
        #[cfg(unix)]
        stop_crash_watchdog(crash_watchdog);
        let stderr = stderr
            .and_then(|thread| thread.join().ok())
            .unwrap_or_default();

        // Older external aw-notify builds did not understand --output-only.
        // Preserve aw-tauri's compatibility fallback: in that one case restart
        // the module through the generic handler and let it post natively.
        if status.as_ref().ok().and_then(|status| status.code()) == Some(2)
            && String::from_utf8_lossy(&stderr).contains("No such option: --output-only")
        {
            spawn_module(
                name,
                path,
                custom_args,
                server_port,
                profile,
                generation,
                tx,
            );
            return;
        }

        let _ = tx.send(ModuleMessage::Stopped {
            name,
            pid,
            generation,
            success: status.map(|status| status.success()).unwrap_or(false),
            // stdout was consumed as a streaming JSON-lines protocol.
            stdout: Vec::new(),
            stderr,
        });
    });
}

fn schedule_restart(
    name: String,
    generation: u64,
    restart_count: u32,
    delay: Duration,
    tx: Sender<ModuleMessage>,
) {
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        let _ = tx.send(ModuleMessage::Restart {
            name,
            generation,
            restart_count,
        });
    });
}

fn read_tail(mut pipe: impl Read) -> Vec<u8> {
    let mut tail = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        match pipe.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                tail.extend_from_slice(&chunk[..n]);
                if tail.len() > OUTPUT_TAIL_BYTES {
                    let excess = tail.len() - OUTPUT_TAIL_BYTES;
                    tail.drain(..excess);
                }
            }
        }
    }
    tail
}

#[cfg(unix)]
fn terminate_pid(pid: u32) {
    use nix::sys::signal::{Signal, killpg};
    use nix::unistd::Pid;

    let _ = killpg(Pid::from_raw(pid as i32), Signal::SIGTERM);
}

#[cfg(windows)]
fn terminate_pid(pid: u32) {
    let mut command = Command::new("taskkill");
    crate::process::hide_console_window(&mut command);
    let _ = command
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .status();
}

fn excluded_module(name: &str) -> bool {
    matches!(
        name,
        "aw-tauri"
            | "aw-app"
            | "aw-client"
            | "aw-cli"
            | "aw-qt"
            | "aw-server"
            | "aw-server-rust"
            | "aw-watcher-window-macos"
    )
}

pub(crate) fn discover_in(roots: &[PathBuf]) -> BTreeMap<String, PathBuf> {
    let mut found = BTreeMap::new();
    let mut visited = std::collections::HashSet::new();
    for root in roots {
        let mut stack = vec![root.clone()];
        while let Some(dir) = stack.pop() {
            let Ok(canonical) = dir.canonicalize() else {
                continue;
            };
            if !visited.insert(canonical) {
                continue;
            }
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let Some(name) = entry.file_name().to_str().map(str::to_string) else {
                    continue;
                };
                if !name.starts_with("aw-") {
                    continue;
                }
                let path = entry.path();
                let Ok(metadata) = std::fs::metadata(&path) else {
                    continue;
                };
                if metadata.is_dir() {
                    stack.push(path);
                    continue;
                }
                if !metadata.is_file() {
                    continue;
                }
                #[cfg(windows)]
                let module_name = name.strip_suffix(".exe").map(str::to_lowercase);
                #[cfg(not(windows))]
                let module_name = Some(name.clone());
                let Some(module_name) = module_name else {
                    continue;
                };
                if excluded_module(&module_name) || !is_executable(&path) {
                    continue;
                }
                found.entry(module_name).or_insert(path);
            }
        }
    }
    found
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|metadata| metadata.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(windows)]
fn is_executable(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "exe")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::OnceLock;

    const TEST_HELPER_SOURCE: &str = r#"
use std::env;
use std::fs;
use std::process;
use std::thread;
use std::time::Duration;

fn sidecar(extension: &str) -> std::path::PathBuf {
    env::current_exe().unwrap().with_extension(extension)
}

fn write_args() {
    let args = env::args().skip(1).collect::<Vec<_>>().join("\n");
    fs::write(sidecar("args"), format!("{args}\n")).unwrap();
}

fn main() {
    let mode = fs::read_to_string(sidecar("mode")).unwrap_or_else(|_| "exit0".to_string());
    match mode.trim() {
        "exit0" => {}
        "exit3" => process::exit(3),
        "sleep30" => thread::sleep(Duration::from_secs(30)),
        "bigoutput" => {
            println!("{}", "x".repeat(40000));
            eprintln!("tail-marker");
        }
        "args" => write_args(),
        "notify" => {
            write_args();
            println!("{{\"title\":\"Focus\",\"message\":\"Back to work\"}}");
        }
        "crashonce" => {
            let count = sidecar("count");
            if count.exists() {
                process::exit(0);
            }
            fs::write(count, "1\n").unwrap();
            process::exit(3);
        }
        other => {
            eprintln!("unknown lifecycle test helper mode: {other}");
            process::exit(2);
        }
    }
}
"#;

    struct LifecycleTestHelper {
        _dir: tempfile::TempDir,
        binary: PathBuf,
    }

    static TEST_HELPER: OnceLock<LifecycleTestHelper> = OnceLock::new();

    fn test_helper_binary() -> &'static Path {
        &TEST_HELPER
            .get_or_init(|| {
                let dir = tempfile::tempdir().unwrap();
                let source = dir.path().join("lifecycle_test_helper.rs");
                std::fs::write(&source, TEST_HELPER_SOURCE).unwrap();
                let binary = dir.path().join(format!(
                    "lifecycle-test-helper{}",
                    std::env::consts::EXE_SUFFIX
                ));
                let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
                let output = Command::new(rustc)
                    .arg("--edition=2021")
                    .arg("-O")
                    .arg(&source)
                    .arg("-o")
                    .arg(&binary)
                    .output()
                    .unwrap();
                assert!(
                    output.status.success(),
                    "failed to compile lifecycle test helper: {}",
                    String::from_utf8_lossy(&output.stderr)
                );
                LifecycleTestHelper { _dir: dir, binary }
            })
            .binary
            .as_path()
    }

    fn module_path(dir: &Path, name: &str) -> PathBuf {
        dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
    }

    fn executable(dir: &Path, name: &str, mode: &str) -> PathBuf {
        let path = module_path(dir, name);
        std::fs::copy(test_helper_binary(), &path).unwrap();
        std::fs::write(path.with_extension("mode"), mode).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = std::fs::metadata(&path).unwrap().permissions();
            permissions.set_mode(0o755);
            std::fs::set_permissions(&path, permissions).unwrap();
        }
        path
    }

    fn manager_with(dir: &Path, mode: &str) -> ModuleManager {
        let path = executable(dir, "aw-watcher-test", mode);
        let mut modules = BTreeMap::new();
        modules.insert("aw-watcher-test".to_string(), path);
        let mut manager = ModuleManager::with_module_paths(5600, modules);
        manager.set_restart_base_delay(Duration::from_millis(5));
        manager
    }

    fn wait_for(mut predicate: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if predicate() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("condition not reached");
    }

    #[test]
    fn start_and_clean_exit_update_snapshot() {
        let tempdir = tempfile::tempdir().unwrap();
        let mut manager = manager_with(tempdir.path(), "exit0");
        assert!(manager.start("aw-watcher-test", Some(vec![])));
        wait_for(|| {
            manager.poll();
            manager.snapshot()[0].state == ModuleRunState::Stopped
        });
        assert_eq!(manager.snapshot()[0].restart_count, 0);
    }

    #[test]
    fn crash_restarts_then_stops_at_retry_cap() {
        let tempdir = tempfile::tempdir().unwrap();
        let mut manager = manager_with(tempdir.path(), "exit3");
        assert!(manager.start("aw-watcher-test", Some(vec![])));
        wait_for(|| {
            manager.poll();
            manager.snapshot()[0].restart_count == MAX_RESTARTS
                && manager.snapshot()[0].state == ModuleRunState::Stopped
        });
        std::thread::sleep(Duration::from_millis(50));
        manager.poll();
        assert_eq!(manager.snapshot()[0].restart_count, MAX_RESTARTS);
        assert_eq!(manager.snapshot()[0].state, ModuleRunState::Stopped);
    }

    #[test]
    fn manual_start_resets_crash_retry_count() {
        let tempdir = tempfile::tempdir().unwrap();
        let mut manager = manager_with(tempdir.path(), "exit3");
        assert!(manager.start("aw-watcher-test", Some(vec![])));
        wait_for(|| {
            manager.poll();
            manager.snapshot()[0].restart_count >= 1
                && manager.snapshot()[0].state == ModuleRunState::Stopped
        });
        assert!(manager.start("aw-watcher-test", Some(vec![])));
        let snapshot = manager.snapshot();
        assert_eq!(snapshot[0].restart_count, 0);
    }

    #[test]
    fn stop_suppresses_automatic_restart() {
        let tempdir = tempfile::tempdir().unwrap();
        let mut manager = manager_with(tempdir.path(), "sleep30");
        assert!(manager.start("aw-watcher-test", Some(vec![])));
        wait_for(|| {
            manager.poll();
            manager.snapshot()[0].state == ModuleRunState::Running
        });
        assert!(manager.stop("aw-watcher-test"));
        wait_for(|| {
            manager.poll();
            manager.snapshot()[0].state == ModuleRunState::Stopped
        });
        std::thread::sleep(Duration::from_millis(20));
        manager.poll();
        assert_eq!(manager.snapshot()[0].restart_count, 0);
    }

    #[cfg(unix)]
    #[test]
    fn terminate_pid_targets_only_the_module_process_group() {
        use std::os::unix::process::CommandExt;

        let mut child = Command::new("sh")
            .args(["-c", "sleep 30"])
            .process_group(0)
            .spawn()
            .unwrap();
        terminate_pid(child.id());
        let mut exited = false;
        for _ in 0..100 {
            if child.try_wait().unwrap().is_some() {
                exited = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(exited, "module process group did not terminate");
    }

    #[test]
    fn discovery_finds_executables_and_excludes_shell_binaries() {
        let tempdir = tempfile::tempdir().unwrap();
        executable(tempdir.path(), "aw-watcher-window", "exit0");
        executable(tempdir.path(), "aw-server", "exit0");
        std::fs::write(tempdir.path().join("aw-not-executable"), "#!/bin/sh\n").unwrap();
        let found = discover_in(&[tempdir.path().to_path_buf()]);
        assert!(found.contains_key("aw-watcher-window"));
        assert!(!found.contains_key("aw-server"));
        assert!(!found.contains_key("aw-not-executable"));
    }

    #[test]
    fn output_tail_is_bounded() {
        let tempdir = tempfile::tempdir().unwrap();
        let mut manager = manager_with(tempdir.path(), "bigoutput");
        assert!(manager.start("aw-watcher-test", Some(vec![])));
        wait_for(|| {
            manager.poll();
            manager.snapshot()[0].state == ModuleRunState::Stopped
        });
        let (stdout, stderr) = manager.last_output_tail("aw-watcher-test").unwrap();
        assert!(stdout.len() <= OUTPUT_TAIL_BYTES);
        assert!(String::from_utf8_lossy(&stderr).contains("tail-marker"));
    }

    #[test]
    fn configured_default_args_are_used_for_start_and_restart() {
        let tempdir = tempfile::tempdir().unwrap();
        let out = module_path(tempdir.path(), "aw-watcher-test").with_extension("args");
        let mut manager = manager_with(tempdir.path(), "args");
        assert!(manager.set_default_args(
            "aw-watcher-test",
            vec!["--custom".into(), "quoted value".into()]
        ));
        assert!(manager.start("aw-watcher-test", None));
        wait_for(|| {
            manager.poll();
            manager.snapshot()[0].state == ModuleRunState::Stopped
        });
        assert_eq!(
            std::fs::read_to_string(&out).unwrap(),
            "--custom\nquoted value\n"
        );
    }

    #[test]
    fn notify_module_uses_output_only_and_streams_notifications() {
        let tempdir = tempfile::tempdir().unwrap();
        let out = module_path(tempdir.path(), "aw-notify").with_extension("args");
        let path = executable(tempdir.path(), "aw-notify", "notify");
        let mut modules = BTreeMap::new();
        modules.insert("aw-notify".to_string(), path);
        let mut manager = ModuleManager::with_module_paths(5666, modules);
        manager.set_restart_base_delay(Duration::from_millis(5));
        assert!(manager.start(
            "aw-notify",
            Some(vec!["--config".into(), "custom.toml".into()])
        ));
        let mut notifications = Vec::new();
        wait_for(|| {
            notifications.extend(manager.poll().notifications);
            manager.snapshot()[0].state == ModuleRunState::Stopped
        });
        notifications.extend(manager.poll().notifications);
        assert_eq!(
            std::fs::read_to_string(&out).unwrap(),
            "--output-only\n--port\n5666\n--config\ncustom.toml\n"
        );
        assert_eq!(notifications.len(), 1);
        assert_eq!(notifications[0].title, "Focus");
        assert_eq!(notifications[0].message, "Back to work");
    }

    #[test]
    fn crash_restart_emits_warning_and_recovery_status_events() {
        let tempdir = tempfile::tempdir().unwrap();
        let mut manager = manager_with(tempdir.path(), "crashonce");
        assert!(manager.start("aw-watcher-test", Some(vec![])));
        let mut events = Vec::new();
        wait_for(|| {
            events.extend(manager.poll().status_events);
            events
                .iter()
                .any(|event| matches!(event, ModuleStatusEvent::Recovered { .. }))
        });
        assert!(events.iter().any(|event| matches!(
            event,
            ModuleStatusEvent::Warning { message, .. }
                if message.contains("Stopped unexpectedly. Restarting in")
        )));
    }

    #[test]
    fn restart_limit_emits_stopped_status_event() {
        let tempdir = tempfile::tempdir().unwrap();
        let mut manager = manager_with(tempdir.path(), "exit3");
        assert!(manager.start("aw-watcher-test", Some(vec![])));
        let mut events = Vec::new();
        wait_for(|| {
            events.extend(manager.poll().status_events);
            events.iter().any(|event| {
                matches!(
                    event,
                    ModuleStatusEvent::Warning { message, .. }
                        if message.contains("Couldn’t restart after several tries")
                )
            })
        });
    }

    #[test]
    fn profile_env_exported_for_named_profiles_and_unset_for_default() {
        let mut named = Command::new("sh");
        named.env("AW_PROFILE", "inherited");
        apply_profile_env(&mut named, "research");
        assert!(named.get_envs().any(|(key, value)| {
            key == "AW_PROFILE" && value == Some(std::ffi::OsStr::new("research"))
        }));

        let mut default = Command::new("sh");
        default.env("AW_PROFILE", "inherited");
        apply_profile_env(&mut default, "default");
        assert!(
            default
                .get_envs()
                .any(|(key, value)| { key == "AW_PROFILE" && value.is_none() })
        );
    }
}
