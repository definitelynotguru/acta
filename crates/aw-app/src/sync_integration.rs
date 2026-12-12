//! ActivityWatch sync integration for the application shell.
//!
//! This module deliberately follows the vendored `aw-sync` implementation instead of
//! inventing another synchronization protocol. Sync itself is folder-based: the app
//! discovers the upstream config locations, runs one upstream-compatible one-shot sync
//! pass, and exposes the resulting lifecycle as a small UI-facing state machine.
//!
//! The production runner currently invokes the upstream `aw-sync` executable because
//! `aw-app` does not declare a direct dependency on the `aw-sync` crate. The runner is
//! behind the public [`SyncRunner`] seam so an in-process `aw_sync::sync_run` adapter can
//! be dropped in without changing the state machine when that dependency is available.

use std::env;
use std::fs;
use std::io::Read;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use rune::{Color, Live, LiveText};
use serde::{Deserialize, Serialize};

const CLIENT_HOST: &str = "127.0.0.1";
const OUTPUT_TAIL_LIMIT: usize = 16 * 1024;

/// The five states exposed to the UI. There is intentionally no separate
/// "cancelled" state: cancellation is reported as an error diagnostic so the
/// state machine remains small and matches the requested upstream integration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SyncStatus {
    Disabled,
    Configured,
    Running,
    Success,
    Error,
}

/// Which upstream `aw-sync` subcommand produced the current lifecycle state.
/// `None` means the state only describes local configuration discovery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SyncOperation {
    Sync,
    StatusCheck,
}

/// UI-consumable lifecycle state. `updated_at` always changes with `status`;
/// `started_at`/`finished_at` describe the most recent sync pass or status check.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyncState {
    pub status: SyncStatus,
    #[serde(default)]
    pub operation: Option<SyncOperation>,
    pub updated_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub message: String,
    pub diagnostics: Vec<String>,
}

impl SyncState {
    fn new(status: SyncStatus, message: impl Into<String>, diagnostics: Vec<String>) -> Self {
        Self {
            status,
            operation: None,
            updated_at: Utc::now(),
            started_at: None,
            finished_at: None,
            message: message.into(),
            diagnostics,
        }
    }

    fn disabled(reason: impl Into<String>, diagnostics: Vec<String>) -> Self {
        Self::new(SyncStatus::Disabled, reason, diagnostics)
    }

    fn configured(peer_count: usize, sync_dir: &Path, diagnostics: Vec<String>) -> Self {
        let peers = match peer_count {
            0 => "no peer databases currently visible".to_string(),
            1 => "1 peer database visible".to_string(),
            n => format!("{n} peer databases visible"),
        };
        Self::new(
            SyncStatus::Configured,
            format!("sync folder {} ready; {peers}", sync_dir.display()),
            diagnostics,
        )
    }

    fn running(message: impl Into<String>, operation: SyncOperation) -> Self {
        let mut state = Self::new(SyncStatus::Running, message, Vec::new());
        state.operation = Some(operation);
        state.started_at = Some(Utc::now());
        state
    }

    fn success(outcome: &SyncOutcome) -> Self {
        let mut state = Self::new(
            SyncStatus::Success,
            outcome.summary.message.clone(),
            outcome.diagnostics.clone(),
        );
        state.operation = Some(SyncOperation::Sync);
        state.started_at = outcome.summary.started_at;
        state.finished_at = outcome.summary.finished_at.or(Some(Utc::now()));
        state
    }

    fn status_success(report: String, started_at: DateTime<Utc>) -> Self {
        let mut state = Self::new(
            SyncStatus::Success,
            "sync status check completed",
            vec![report],
        );
        state.operation = Some(SyncOperation::StatusCheck);
        state.started_at = Some(started_at);
        state.finished_at = Some(Utc::now());
        state
    }

    fn error(
        message: impl Into<String>,
        diagnostics: Vec<String>,
        started_at: Option<DateTime<Utc>>,
        operation: SyncOperation,
    ) -> Self {
        let mut state = Self::new(SyncStatus::Error, message, diagnostics);
        state.operation = Some(operation);
        state.started_at = started_at;
        state.finished_at = Some(Utc::now());
        state
    }
}

/// Live labels a Rune view can bind without rerunning the whole view. The
/// state machine publishes them from the sync worker, so completion and
/// cancellation repaint immediately instead of waiting for the app's periodic
/// server refresh.
#[derive(Clone, Debug)]
pub struct SyncLive {
    pub status: LiveText,
    pub detail: LiveText,
    pub primary_action: LiveText,
    /// Canonical Bootstrap action colours used by the upstream web UI. They are
    /// live rather than theme-derived so a background worker can restore the
    /// enabled button chrome when it finishes without a full view rebuild.
    pub status_fill: Live<Color>,
    pub primary_fill: Live<Color>,
    pub check_fill: Live<Color>,
    pub cancel_fill: Live<Color>,
}

impl SyncLive {
    fn for_state(state: &SyncState, configuration: &SyncConfiguration) -> Self {
        let live = Self {
            status: LiveText::new(""),
            detail: LiveText::new(""),
            primary_action: LiveText::new(""),
            status_fill: Live::new(crate::theme::rgb(108, 117, 125)),
            primary_fill: Live::new(crate::theme::rgb(0, 123, 255)),
            check_fill: Live::new(Color::TRANSPARENT),
            cancel_fill: Live::new(crate::theme::rgb(108, 117, 125)),
        };
        live.publish(state, configuration);
        live
    }

    fn publish(&self, state: &SyncState, configuration: &SyncConfiguration) {
        self.status.set_instant(live_status_text(state));
        self.detail.set_instant(live_detail_text(state));
        self.primary_action
            .set_instant(if state.status == SyncStatus::Running {
                match state.operation {
                    Some(SyncOperation::StatusCheck) => "Checking…",
                    _ => "Syncing…",
                }
            } else {
                "Sync now"
            });

        let primary = crate::theme::rgb(0, 123, 255);
        let success = crate::theme::rgb(40, 167, 69);
        let danger = crate::theme::rgb(220, 53, 69);
        let muted = crate::theme::rgb(108, 117, 125);
        self.status_fill.snap(match state.status {
            SyncStatus::Disabled => muted,
            SyncStatus::Configured | SyncStatus::Running => primary,
            SyncStatus::Success => success,
            SyncStatus::Error => danger,
        });
        self.primary_fill.snap(
            if matches!(state.status, SyncStatus::Running | SyncStatus::Disabled) {
                muted
            } else {
                primary
            },
        );
        let status_check_available =
            configuration.executable.is_some() && configuration.profile_error.is_none();
        self.check_fill.snap(
            if state.status == SyncStatus::Running || !status_check_available {
                muted
            } else {
                Color::TRANSPARENT
            },
        );
        self.cancel_fill
            .snap(if state.status == SyncStatus::Running {
                danger
            } else {
                muted
            });
    }
}

fn live_status_text(state: &SyncState) -> String {
    match (state.status, state.operation) {
        (SyncStatus::Disabled, _) => "Sync disabled".into(),
        (SyncStatus::Configured, _) => "Ready to sync".into(),
        (SyncStatus::Running, Some(SyncOperation::StatusCheck)) => "Checking sync status…".into(),
        (SyncStatus::Running, _) => "Syncing…".into(),
        (SyncStatus::Success, Some(SyncOperation::StatusCheck)) => "Status check complete".into(),
        (SyncStatus::Success, _) => "Sync complete".into(),
        (SyncStatus::Error, _) if state.message == "sync cancelled" => "Sync cancelled".into(),
        (SyncStatus::Error, Some(SyncOperation::StatusCheck)) => "Status check failed".into(),
        (SyncStatus::Error, _) => "Sync failed".into(),
    }
}

fn live_detail_text(state: &SyncState) -> String {
    let mut detail = state.message.clone();
    if let Some(started) = state.started_at {
        detail.push_str(&format!("\nStarted: {}", started.to_rfc3339()));
    }
    if let Some(finished) = state.finished_at {
        detail.push_str(&format!("\nFinished: {}", finished.to_rfc3339()));
    }
    if !state.diagnostics.is_empty() {
        detail.push_str("\n\n");
        detail.push_str(&state.diagnostics.join("\n"));
    }
    detail
}

/// Where the sync-folder path came from, using the same precedence as upstream:
/// explicit CLI/app choice, then `AW_SYNC_DIR`, then `~/ActivityWatchSync`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SyncDirSource {
    Override,
    Environment,
    Default,
}

/// Upstream folder layout for a discovered staging database.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SyncPeerLayout {
    /// `{sync_root}/{hostname}/{device_id}/sync.db` (or legacy `test.db`).
    ThreeLevel,
    /// `{sync_root}/{device_id}/sync.db` (or legacy `test.db`).
    TwoLevel,
}

/// A database file visible in the sync folder. Scanning is read-only and does
/// not open sqlite files; actual peer selection/import remains `aw-sync`'s job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncPeer {
    pub hostname: String,
    pub device_id: String,
    pub path: PathBuf,
    pub size: u64,
    pub layout: SyncPeerLayout,
    pub selected: bool,
    pub skip_reason: Option<String>,
}

/// Read-only discovery result for upstream-compatible sync configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyncConfiguration {
    pub profile: String,
    pub server_host: String,
    pub server_port: u16,
    pub server_config_path: PathBuf,
    pub server_config_exists: bool,
    pub server_api_key_configured: bool,
    pub sync_config_path: PathBuf,
    pub sync_config_exists: bool,
    /// Profile validation failure, kept separately because the read-only
    /// status doctor remains useful when only the default sync folder is missing.
    pub profile_error: Option<String>,
    /// Upstream `[daemon] pull` from `aw-sync/config.toml`. One-shot
    /// `aw-sync sync` always does both pull and push; this value is exposed
    /// because it is the only upstream aw-sync config knob today.
    pub daemon_pull: bool,
    pub sync_dir: PathBuf,
    pub sync_dir_source: SyncDirSource,
    pub sync_dir_exists: bool,
    /// Upstream's persisted `last-sync-report.json` location when the platform
    /// data dir can be resolved read-only.
    pub last_report_path: Option<PathBuf>,
    pub peers: Vec<SyncPeer>,
    pub executable: Option<PathBuf>,
    pub disabled_reason: Option<String>,
    pub diagnostics: Vec<String>,
}

impl SyncConfiguration {
    pub fn configured(&self) -> bool {
        self.disabled_reason.is_none()
    }

    pub fn selected_peer_count(&self) -> usize {
        self.peers.iter().filter(|peer| peer.selected).count()
    }

    fn executable_plan(&self) -> Result<SyncPlan, String> {
        let executable = self
            .executable
            .clone()
            .ok_or_else(|| "aw-sync executable was not found".to_string())?;
        let report_path = self.last_report_path.clone().unwrap_or_else(|| {
            // Platform data-dir resolution is available on every supported desktop
            // target. The temporary fallback keeps the runner total on unusual
            // embedding platforms; upstream aw-sync itself will report the underlying
            // data-dir error if it cannot resolve its normal path.
            let unique = format!(
                "aw-app-sync-report-{}-{}.json",
                std::process::id(),
                Utc::now().timestamp_nanos_opt().unwrap_or_default()
            );
            env::temp_dir().join(unique)
        });
        Ok(SyncPlan {
            executable,
            profile: self.profile.clone(),
            host: self.server_host.clone(),
            port: self.server_port,
            server_config_path: self.server_config_path.clone(),
            sync_dir: self.sync_dir.clone(),
            report_path,
        })
    }

    /// Build the exact inputs needed for one upstream one-shot pass.
    pub fn run_plan(&self) -> Result<SyncPlan, String> {
        if let Some(reason) = &self.disabled_reason {
            return Err(reason.clone());
        }
        self.executable_plan()
    }

    /// Build inputs for upstream's read-only status doctor. Unlike `sync`, the
    /// doctor is specifically useful when the default shared folder is missing,
    /// so only an invalid profile or missing executable prevents it.
    pub fn status_plan(&self) -> Result<SyncPlan, String> {
        if let Some(error) = &self.profile_error {
            return Err(format!("sync status unavailable: {error}"));
        }
        self.executable_plan()
    }
}

/// Options used to discover configuration. The default is upstream-compatible.
/// Explicit path fields exist for embedding and tests; they do not represent a
/// new upstream config format.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncIntegrationOptions {
    pub profile: String,
    pub host: String,
    /// Explicit server port. Like upstream's `--port`, this wins over the
    /// port read from the local server config.
    pub port: Option<u16>,
    pub server_config_path: Option<PathBuf>,
    pub sync_config_dir: Option<PathBuf>,
    pub sync_dir: Option<PathBuf>,
    pub executable: Option<PathBuf>,
    /// Local server's device ID, used only to keep the UI's peer list aligned
    /// with upstream selection. It is not passed to aw-sync, which reads the
    /// authoritative ID from the server itself.
    pub own_device_id: Option<String>,
}

impl Default for SyncIntegrationOptions {
    fn default() -> Self {
        Self {
            profile: "default".into(),
            host: CLIENT_HOST.into(),
            port: None,
            server_config_path: None,
            sync_config_dir: None,
            sync_dir: None,
            executable: None,
            own_device_id: None,
        }
    }
}

/// Everything needed to execute one sync pass. The process runner passes these
/// values to upstream `aw-sync` without changing the process environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncPlan {
    pub executable: PathBuf,
    pub profile: String,
    pub host: String,
    pub port: u16,
    pub server_config_path: PathBuf,
    pub sync_dir: PathBuf,
    pub report_path: PathBuf,
}

/// Cancellation token shared with a runner. The upstream crate exposes no
/// cancel-token API today, so in-process cancellation is limited to what a
/// runner can provide. The process runner implements real cancellation by
/// killing and reaping the child `aw-sync` process.
#[derive(Clone, Debug)]
pub struct CancellationToken {
    cancelled: Arc<AtomicBool>,
}

impl CancellationToken {
    pub fn new() -> Self {
        Self {
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

impl Default for CancellationToken {
    fn default() -> Self {
        Self::new()
    }
}

/// Counts and timestamps parsed from upstream `last-sync-report.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyncRunSummary {
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub mode: Option<String>,
    pub events_pulled: i64,
    pub events_pushed: i64,
    pub peers_imported: usize,
    pub peers_skipped: usize,
    pub peers_failed: usize,
    pub warnings: Vec<String>,
    pub message: String,
}

/// Result of one completed sync pass.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyncOutcome {
    pub summary: SyncRunSummary,
    pub diagnostics: Vec<String>,
    pub output_tail: String,
}

/// Runner seam. Tests can inject a fake in-process runner; a future direct
/// crate adapter can call `aw_sync::sync_run` here without touching UI state.
pub type SyncRunner =
    Arc<dyn Fn(SyncPlan, CancellationToken) -> Result<SyncOutcome, String> + Send + Sync>;

/// Runner seam for upstream's read-only `aw-sync status` doctor command. The
/// string is upstream's human-readable report (stdout plus any log tail).
pub type SyncStatusRunner =
    Arc<dyn Fn(SyncPlan, CancellationToken) -> Result<String, String> + Send + Sync>;

struct Inner {
    state: SyncState,
    configuration: SyncConfiguration,
    active_cancel: Option<CancellationToken>,
}

/// Application-facing sync controller. It is internally synchronized, so a
/// Rune page can clone it into event handlers while the sync pass runs off the
/// UI thread.
#[derive(Clone)]
pub struct SyncIntegration {
    options: SyncIntegrationOptions,
    runner: SyncRunner,
    status_runner: SyncStatusRunner,
    live: SyncLive,
    inner: Arc<Mutex<Inner>>,
}

impl SyncIntegration {
    /// Discover upstream configuration and use the production `aw-sync` process runners.
    pub fn discover(options: SyncIntegrationOptions) -> Self {
        Self::with_runners(
            options,
            Arc::new(run_aw_sync_process),
            Arc::new(run_aw_sync_status_process),
        )
    }

    /// Discover configuration with an injected sync runner. This is the seam used by
    /// tests and by a future direct `aw-sync` crate adapter.
    pub fn with_runner(options: SyncIntegrationOptions, runner: SyncRunner) -> Self {
        Self::with_runners(options, runner, Arc::new(run_aw_sync_status_process))
    }

    /// Discover configuration with injected runners for both upstream subcommands.
    pub fn with_runners(
        options: SyncIntegrationOptions,
        runner: SyncRunner,
        status_runner: SyncStatusRunner,
    ) -> Self {
        let configuration = discover_configuration(&options);
        let state = state_for_configuration(&configuration);
        let live = SyncLive::for_state(&state, &configuration);
        Self {
            options,
            runner,
            status_runner,
            live,
            inner: Arc::new(Mutex::new(Inner {
                state,
                configuration,
                active_cancel: None,
            })),
        }
    }

    /// Live labels suitable for direct Rune `live_text_reflow` bindings.
    pub fn live(&self) -> SyncLive {
        self.live.clone()
    }

    pub fn state(&self) -> SyncState {
        self.inner
            .lock()
            .expect("sync integration poisoned")
            .state
            .clone()
    }

    pub fn configuration(&self) -> SyncConfiguration {
        self.inner
            .lock()
            .expect("sync integration poisoned")
            .configuration
            .clone()
    }

    /// Re-read config and peer layout. A running pass is not interrupted or
    /// rewritten; only its underlying configuration snapshot is refreshed.
    pub fn reload(&self) -> SyncConfiguration {
        let configuration = discover_configuration(&self.options);
        let mut inner = self.inner.lock().expect("sync integration poisoned");
        inner.configuration = configuration.clone();
        if inner.state.status != SyncStatus::Running {
            inner.state = state_for_configuration(&configuration);
            self.live.publish(&inner.state, &inner.configuration);
        }
        configuration
    }

    /// Start a one-shot upstream sync pass. Returns `Ok(false)` when one is
    /// already running; otherwise the pass runs on a background thread.
    pub fn sync_now(&self) -> Result<bool, String> {
        let configuration = self.reload();
        let plan = configuration.run_plan()?;
        let token = CancellationToken::new();
        let runner = self.runner.clone();
        let inner_for_thread = self.inner.clone();
        let live_for_thread = self.live.clone();

        {
            let mut inner = self.inner.lock().expect("sync integration poisoned");
            if inner.state.status == SyncStatus::Running {
                return Ok(false);
            }
            inner.state = SyncState::running(
                format!("syncing with {} using aw-sync", plan.sync_dir.display()),
                SyncOperation::Sync,
            );
            self.live.publish(&inner.state, &inner.configuration);
            inner.active_cancel = Some(token.clone());
        }

        let spawn_result = thread::Builder::new()
            .name("aw-sync-pass".into())
            .spawn(move || {
                let started_at = Utc::now();
                let result = runner(plan, token.clone());
                let mut inner = inner_for_thread.lock().expect("sync integration poisoned");
                inner.active_cancel = None;
                match result {
                    Ok(outcome) if token.is_cancelled() => {
                        inner.state = SyncState::error(
                            "sync cancelled",
                            outcome.diagnostics,
                            Some(started_at),
                            SyncOperation::Sync,
                        );
                    }
                    Ok(outcome) => inner.state = SyncState::success(&outcome),
                    Err(error) if token.is_cancelled() || error.contains("cancelled") => {
                        inner.state = SyncState::error(
                            "sync cancelled",
                            vec![error],
                            Some(started_at),
                            SyncOperation::Sync,
                        );
                    }
                    Err(error) => {
                        inner.state = SyncState::error(
                            error.clone(),
                            vec![error],
                            Some(started_at),
                            SyncOperation::Sync,
                        );
                    }
                }
                live_for_thread.publish(&inner.state, &inner.configuration);
            });
        if let Err(error) = spawn_result {
            let message = format!("could not start sync worker: {error}");
            let mut inner = self.inner.lock().expect("sync integration poisoned");
            inner.active_cancel = None;
            inner.state = SyncState::error(
                message.clone(),
                vec![message.clone()],
                Some(Utc::now()),
                SyncOperation::Sync,
            );
            self.live.publish(&inner.state, &inner.configuration);
            return Err(message);
        }
        Ok(true)
    }

    /// Alias with daemon-style naming; upstream `sync` is still a one-shot pass.
    pub fn start(&self) -> Result<bool, String> {
        self.sync_now()
    }

    /// Run upstream's read-only `aw-sync status` doctor. It validates server
    /// reachability, classifies the sync folder, and prints the last persisted
    /// pass without creating staging databases or writing events.
    pub fn check_status(&self) -> Result<bool, String> {
        let configuration = self.reload();
        let plan = configuration.status_plan()?;
        let token = CancellationToken::new();
        let runner = self.status_runner.clone();
        let inner_for_thread = self.inner.clone();
        let live_for_thread = self.live.clone();

        {
            let mut inner = self.inner.lock().expect("sync integration poisoned");
            if inner.state.status == SyncStatus::Running {
                return Ok(false);
            }
            inner.state = SyncState::running(
                format!("checking sync status for {}", plan.sync_dir.display()),
                SyncOperation::StatusCheck,
            );
            self.live.publish(&inner.state, &inner.configuration);
            inner.active_cancel = Some(token.clone());
        }

        let spawn_result = thread::Builder::new()
            .name("aw-sync-status".into())
            .spawn(move || {
                let started_at = Utc::now();
                let result = runner(plan, token.clone());
                let mut inner = inner_for_thread.lock().expect("sync integration poisoned");
                inner.active_cancel = None;
                match result {
                    Ok(report) if token.is_cancelled() => {
                        inner.state = SyncState::error(
                            "sync cancelled",
                            vec![report],
                            Some(started_at),
                            SyncOperation::StatusCheck,
                        );
                    }
                    Ok(report) => {
                        inner.state = SyncState::status_success(report, started_at);
                    }
                    Err(error) if token.is_cancelled() || error.contains("cancelled") => {
                        inner.state = SyncState::error(
                            "sync cancelled",
                            vec![error],
                            Some(started_at),
                            SyncOperation::StatusCheck,
                        );
                    }
                    Err(error) => {
                        inner.state = SyncState::error(
                            error.clone(),
                            vec![error],
                            Some(started_at),
                            SyncOperation::StatusCheck,
                        );
                    }
                }
                live_for_thread.publish(&inner.state, &inner.configuration);
            });
        if let Err(error) = spawn_result {
            let message = format!("could not start sync status worker: {error}");
            let mut inner = self.inner.lock().expect("sync integration poisoned");
            inner.active_cancel = None;
            inner.state = SyncState::error(
                message.clone(),
                vec![message.clone()],
                Some(Utc::now()),
                SyncOperation::StatusCheck,
            );
            self.live.publish(&inner.state, &inner.configuration);
            return Err(message);
        }
        Ok(true)
    }

    /// Request cancellation. The production runner kills and reaps the child
    /// process; custom/in-process runners must observe the token themselves.
    pub fn cancel(&self) -> bool {
        let token = {
            let mut inner = self.inner.lock().expect("sync integration poisoned");
            let token = inner.active_cancel.clone();
            if let Some(token) = &token {
                token.cancel();
                if inner.state.status == SyncStatus::Running {
                    inner.state.message =
                        "cancellation requested; waiting for aw-sync to stop".into();
                    inner.state.updated_at = Utc::now();
                    self.live.publish(&inner.state, &inner.configuration);
                }
            }
            token
        };
        token.is_some()
    }

    /// Best-effort cleanup hook for application shutdown. Cancellation is
    /// asynchronous; `wait_until_idle` can be used when a bounded wait is wanted.
    pub fn shutdown(&self) {
        self.cancel();
    }

    pub fn wait_until_idle(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if self.state().status != SyncStatus::Running {
                return true;
            }
            thread::sleep(Duration::from_millis(10));
        }
        self.state().status != SyncStatus::Running
    }
}

fn state_for_configuration(configuration: &SyncConfiguration) -> SyncState {
    if let Some(reason) = &configuration.disabled_reason {
        SyncState::disabled(reason.clone(), configuration.diagnostics.clone())
    } else {
        SyncState::configured(
            configuration.selected_peer_count(),
            &configuration.sync_dir,
            configuration.diagnostics.clone(),
        )
    }
}

/// Discover upstream-compatible config paths and values. This function is
/// read-only: it never creates config files, sync folders, device IDs, or databases.
pub fn discover_configuration(options: &SyncIntegrationOptions) -> SyncConfiguration {
    let mut diagnostics = Vec::new();
    let (server_config_path, sync_config_path, profile_error) = upstream_config_paths(options);
    if let Some(error) = &profile_error {
        diagnostics.push(error.clone());
    }

    let server_config_exists = server_config_path.is_file();
    // Match aw-sync's util::get_server_config caller contract: local config is
    // read only for loopback targets, never for a caller-selected remote host.
    let loopback_target = is_loopback_host(&options.host);
    let server = if loopback_target && server_config_exists {
        parse_server_config(&server_config_path, &mut diagnostics)
    } else {
        ServerConfigValues::default()
    };
    let server_port = options
        .port
        .or(server.port)
        .unwrap_or(if options.profile == "testing" {
            5666
        } else {
            5600
        });

    let sync_config_exists = sync_config_path.is_file();
    let daemon_pull = if sync_config_exists {
        parse_sync_config(&sync_config_path, &mut diagnostics).unwrap_or(false)
    } else {
        false
    };

    let (sync_dir, sync_dir_source) = resolve_sync_dir(options);
    let sync_dir_exists = sync_dir.is_dir();
    let (mut peers, mut scan_diagnostics) = scan_sync_peers(&sync_dir);
    if let Some(own_device_id) = &options.own_device_id {
        peers.retain(|peer| &peer.device_id != own_device_id);
    }
    diagnostics.append(&mut scan_diagnostics);

    let executable = resolve_executable(options);
    if executable.is_none() {
        diagnostics.push("aw-sync executable was not found beside the app or on PATH".into());
    }
    let last_report_path = upstream_last_report_path(&options.profile);
    if last_report_path.is_none() {
        diagnostics.push("could not resolve the upstream aw-sync report path".into());
    }

    let disabled_reason = compute_disabled_reason(
        profile_error.clone(),
        executable.is_some(),
        sync_dir_source,
        sync_dir_exists,
        &sync_dir,
    );

    SyncConfiguration {
        profile: options.profile.clone(),
        server_host: options.host.clone(),
        server_port,
        server_config_path,
        server_config_exists,
        server_api_key_configured: server.api_key_configured,
        sync_config_path,
        sync_config_exists,
        profile_error,
        daemon_pull,
        sync_dir,
        sync_dir_source,
        sync_dir_exists,
        last_report_path,
        peers,
        executable,
        disabled_reason,
        diagnostics,
    }
}

fn compute_disabled_reason(
    profile_error: Option<String>,
    executable_available: bool,
    sync_dir_source: SyncDirSource,
    sync_dir_exists: bool,
    sync_dir: &Path,
) -> Option<String> {
    if let Some(error) = profile_error {
        Some(format!("sync disabled: {error}"))
    } else if !executable_available {
        Some("sync disabled because the upstream aw-sync executable is unavailable".into())
    } else if sync_dir_source == SyncDirSource::Default && !sync_dir_exists {
        Some(format!(
            "sync disabled because {} does not exist; configure a shared sync folder first",
            sync_dir.display()
        ))
    } else {
        None
    }
}

fn upstream_config_paths(options: &SyncIntegrationOptions) -> (PathBuf, PathBuf, Option<String>) {
    let mut error = None;
    if let Err(profile_error) = aw_server_upstream::dirs::validate_profile(&options.profile) {
        error = Some(profile_error);
    }

    let root = aw_server_upstream::dirs::user_config_root();
    if root.is_none() && error.is_none() {
        error = Some("could not resolve the platform config directory".into());
    }
    let (default_server, default_sync) = match root {
        Some(root) => {
            let appname = aw_server_upstream::dirs::appname_for(&options.profile);
            let server_dir = aw_server_upstream::dirs::module_dir_readonly(
                root.clone(),
                &appname,
                "aw-server-rust",
            );
            let sync_config_dir =
                aw_server_upstream::dirs::module_dir_readonly(root, &appname, "aw-sync");
            (
                server_dir.join(aw_server_upstream::dirs::config_filename(&options.profile)),
                sync_config_dir.join("config.toml"),
            )
        }
        None => (
            PathBuf::from("config.toml"),
            PathBuf::from("aw-sync/config.toml"),
        ),
    };
    (
        options.server_config_path.clone().unwrap_or(default_server),
        options
            .sync_config_dir
            .as_ref()
            .map(|dir| dir.join("config.toml"))
            .unwrap_or(default_sync),
        error,
    )
}

/// The exact location upstream `aw-sync` uses for `last-sync-report.json`:
/// `AW_SYNC_LAST_REPORT` when set, otherwise the aw-server data module for the
/// same profile, then `aw-sync/`.
/// Resolution is read-only, mirroring upstream `data_dir_path` without
/// creating or migrating directories here.
#[cfg(not(target_os = "android"))]
fn upstream_last_report_path(profile: &str) -> Option<PathBuf> {
    if let Ok(path) = env::var("AW_SYNC_LAST_REPORT") {
        if !path.is_empty() {
            return Some(PathBuf::from(path));
        }
    }
    let root = aw_server_upstream::dirs::user_data_root()?;
    let appname = aw_server_upstream::dirs::appname_for(profile);
    Some(
        aw_server_upstream::dirs::module_dir_readonly(root, &appname, "aw-server-rust")
            .join("aw-sync")
            .join("last-sync-report.json"),
    )
}

#[cfg(target_os = "android")]
fn upstream_last_report_path(_profile: &str) -> Option<PathBuf> {
    None
}

fn is_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<IpAddr>()
            .is_ok_and(|address| address.is_loopback())
}

fn resolve_sync_dir(options: &SyncIntegrationOptions) -> (PathBuf, SyncDirSource) {
    if let Some(path) = &options.sync_dir {
        return (path.clone(), SyncDirSource::Override);
    }
    if let Ok(path) = env::var("AW_SYNC_DIR") {
        if !path.is_empty() {
            return (PathBuf::from(path), SyncDirSource::Environment);
        }
    }
    let home = env::var_os("HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("USERPROFILE").map(PathBuf::from));
    (
        home.unwrap_or_else(|| PathBuf::from("~"))
            .join("ActivityWatchSync"),
        SyncDirSource::Default,
    )
}

fn resolve_executable(options: &SyncIntegrationOptions) -> Option<PathBuf> {
    if let Some(path) = &options.executable {
        return Some(path.clone());
    }
    if let Ok(path) = env::var("AW_SYNC_BIN") {
        if !path.is_empty() {
            return Some(PathBuf::from(path));
        }
    }

    let binary = if cfg!(windows) {
        "aw-sync.exe"
    } else {
        "aw-sync"
    };
    if let Ok(current) = env::current_exe() {
        if let Some(parent) = current.parent() {
            let sibling = parent.join(binary);
            if sibling.is_file() {
                return Some(sibling);
            }
            // `cargo test` executables live in target/<profile>/deps while the
            // workspace binary is target/<profile>/aw-sync.
            if let Some(target_profile) = parent.parent() {
                let workspace_binary = target_profile.join(binary);
                if workspace_binary.is_file() {
                    return Some(workspace_binary);
                }
            }
        }
    }

    env::var_os("PATH").and_then(|paths| {
        env::split_paths(&paths).find_map(|dir| {
            let candidate = dir.join(binary);
            candidate.is_file().then_some(candidate)
        })
    })
}

#[derive(Default)]
struct ServerConfigValues {
    port: Option<u16>,
    api_key_configured: bool,
}

/// Read the two fields aw-sync consumes from aw-server's config shape:
/// top-level `port` and `[auth].api_key`. This is intentionally a read-only,
/// narrow parser; the upstream file is simple TOML and aw-sync remains the
/// authoritative parser when executing.
fn parse_server_config(path: &Path, diagnostics: &mut Vec<String>) -> ServerConfigValues {
    let mut values = ServerConfigValues::default();
    let body = match fs::read_to_string(path) {
        Ok(body) => body,
        Err(error) => {
            diagnostics.push(format!(
                "could not read server config {}: {error}",
                path.display()
            ));
            return values;
        }
    };
    let mut section = String::new();
    for (line_number, raw) in body.lines().enumerate() {
        let line = strip_toml_comment(raw).trim().to_string();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line.trim_matches(['[', ']']).trim().to_string();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            diagnostics.push(format!(
                "ignored malformed TOML line {} in {}",
                line_number + 1,
                path.display()
            ));
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        if section.is_empty() && key == "port" {
            match value.parse::<u16>() {
                Ok(port) => values.port = Some(port),
                Err(_) => diagnostics.push(format!(
                    "invalid port in {}; using the upstream default",
                    path.display()
                )),
            }
        } else if section == "auth" && key == "api_key" {
            values.api_key_configured = parse_toml_string(value).is_some_and(|s| !s.is_empty());
        }
    }
    values
}

fn parse_sync_config(path: &Path, diagnostics: &mut Vec<String>) -> Option<bool> {
    let body = match fs::read_to_string(path) {
        Ok(body) => body,
        Err(error) => {
            diagnostics.push(format!(
                "could not read aw-sync config {}: {error}",
                path.display()
            ));
            return None;
        }
    };
    let mut section = String::new();
    let mut pull = false;
    for raw in body.lines() {
        let line = strip_toml_comment(raw).trim().to_string();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line.trim_matches(['[', ']']).trim().to_string();
            continue;
        }
        if section == "daemon" {
            if let Some((key, value)) = line.split_once('=') {
                if key.trim() == "pull" {
                    pull = value.trim() == "true";
                }
            }
        }
    }
    Some(pull)
}

fn strip_toml_comment(line: &str) -> String {
    let mut result = String::new();
    let mut in_string = false;
    let mut escaped = false;
    for ch in line.chars() {
        if escaped {
            result.push(ch);
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_string => {
                result.push(ch);
                escaped = true;
            }
            '"' => {
                result.push(ch);
                in_string = !in_string;
            }
            '#' if !in_string => break,
            _ => result.push(ch),
        }
    }
    result
}

fn parse_toml_string(value: &str) -> Option<String> {
    let value = value.trim();
    if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
        Some(
            value[1..value.len() - 1]
                .replace("\\\"", "\"")
                .replace("\\\\", "\\"),
        )
    } else {
        None
    }
}

/// Read-only scan of both upstream layouts. Selection mirrors aw-sync's visible
/// duplicate rule (`sync.db` beats sibling `test.db`; otherwise largest file per
/// device ID), but no datastore is opened and no file is created or changed.
pub fn scan_sync_peers(sync_root: &Path) -> (Vec<SyncPeer>, Vec<String>) {
    let mut diagnostics = Vec::new();
    let mut peers = Vec::new();
    if !sync_root.exists() {
        return (peers, diagnostics);
    }
    let entries = match fs::read_dir(sync_root) {
        Ok(entries) => entries,
        Err(error) => {
            diagnostics.push(format!(
                "could not scan sync folder {}: {error}",
                sync_root.display()
            ));
            return (peers, diagnostics);
        }
    };

    for first in entries.flatten() {
        let first_path = first.path();
        if !first_path.is_dir() || is_dot_dir(&first_path) {
            continue;
        }
        let first_name = first.file_name().to_string_lossy().to_string();

        // Legacy/advanced two-level layout: files directly inside this folder.
        if let Ok(files) = fs::read_dir(&first_path) {
            for file in files.flatten() {
                let path = file.path();
                if path.is_file() && path.extension().and_then(|ext| ext.to_str()) == Some("db") {
                    peers.push(SyncPeer {
                        hostname: String::new(),
                        device_id: first_name.clone(),
                        size: file.metadata().map(|meta| meta.len()).unwrap_or(0),
                        path,
                        layout: SyncPeerLayout::TwoLevel,
                        selected: true,
                        skip_reason: None,
                    });
                }
            }
        }

        // Android/current three-level layout: device folders inside hostname folders.
        if let Ok(devices) = fs::read_dir(&first_path) {
            for device in devices.flatten() {
                let device_path = device.path();
                if !device_path.is_dir() || is_dot_dir(&device_path) {
                    continue;
                }
                let device_id = device.file_name().to_string_lossy().to_string();
                if let Ok(files) = fs::read_dir(&device_path) {
                    for file in files.flatten() {
                        let path = file.path();
                        if path.is_file()
                            && path.extension().and_then(|ext| ext.to_str()) == Some("db")
                        {
                            peers.push(SyncPeer {
                                hostname: first_name.clone(),
                                device_id: device_id.clone(),
                                size: file.metadata().map(|meta| meta.len()).unwrap_or(0),
                                path,
                                layout: SyncPeerLayout::ThreeLevel,
                                selected: true,
                                skip_reason: None,
                            });
                        }
                    }
                }
            }
        }
    }

    collapse_duplicate_devices(&mut peers);
    peers.sort_by(|a, b| a.path.cmp(&b.path));
    (peers, diagnostics)
}

fn is_dot_dir(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with('.'))
}

fn collapse_duplicate_devices(peers: &mut Vec<SyncPeer>) {
    let device_ids: Vec<String> = {
        let mut ids = peers
            .iter()
            .map(|peer| peer.device_id.clone())
            .collect::<Vec<_>>();
        ids.sort();
        ids.dedup();
        ids
    };
    for device_id in device_ids {
        let indexes: Vec<usize> = peers
            .iter()
            .enumerate()
            .filter_map(|(index, peer)| (peer.device_id == device_id).then_some(index))
            .collect();
        if indexes.len() < 2 {
            continue;
        }
        let mut winner = indexes[0];
        for index in indexes.iter().copied().skip(1) {
            let current = &peers[index];
            let best = &peers[winner];
            let current_shadowed = current.path.file_name().and_then(|n| n.to_str())
                == Some("test.db")
                && peers.iter().any(|other| {
                    other.device_id == device_id
                        && other.path.parent() == current.path.parent()
                        && other.path.file_name().and_then(|n| n.to_str()) == Some("sync.db")
                });
            let best_shadowed = best.path.file_name().and_then(|n| n.to_str()) == Some("test.db")
                && peers.iter().any(|other| {
                    other.device_id == device_id
                        && other.path.parent() == best.path.parent()
                        && other.path.file_name().and_then(|n| n.to_str()) == Some("sync.db")
                });
            let replace = match (current_shadowed, best_shadowed) {
                (true, false) => false,
                (false, true) => true,
                _ => {
                    current.size > best.size
                        || (current.size == best.size && current.path > best.path)
                }
            };
            if replace {
                winner = index;
            }
        }
        let winner_path = peers[winner].path.clone();
        for index in indexes {
            if index != winner {
                peers[index].selected = false;
                peers[index].skip_reason = Some(format!(
                    "duplicate device_id {device_id}; kept {}",
                    winner_path.display()
                ));
            }
        }
    }
}

/// Execute one upstream `aw-sync` subcommand with the shared global options.
/// Environment overrides are applied to the child only, never to the app
/// process. Cancellation kills and reaps the child, then joins its output
/// reader threads so no process or pipe worker is left behind.
fn run_aw_sync_command(
    plan: &SyncPlan,
    token: &CancellationToken,
    subcommand: &str,
    override_report_path: bool,
) -> Result<(ExitStatus, String, DateTime<Utc>), String> {
    if token.is_cancelled() {
        return Err("sync cancelled before start".into());
    }
    let mut command = Command::new(&plan.executable);
    command
        .arg("--host")
        .arg(&plan.host)
        .arg("--port")
        .arg(plan.port.to_string())
        .arg("--config")
        .arg(&plan.server_config_path)
        .arg("--profile")
        .arg(&plan.profile)
        .arg(subcommand)
        .env("AW_SYNC_DIR", &plan.sync_dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if override_report_path {
        // This is normally the same path upstream would choose itself. Setting
        // it explicitly keeps the runner aligned when the app's profile was
        // resolved by the shell rather than by aw-sync's own environment.
        command.env("AW_SYNC_LAST_REPORT", &plan.report_path);
    }
    crate::process::hide_console_window(&mut command);

    let spawned_at = Utc::now();
    let mut child = command
        .spawn()
        .map_err(|error| format!("failed to start {}: {error}", plan.executable.display()))?;
    let mut stdout_reader = child.stdout.take().map(spawn_output_reader);
    let mut stderr_reader = child.stderr.take().map(spawn_output_reader);

    let status = loop {
        if token.is_cancelled() {
            kill_and_reap(&mut child);
            if let Some(handle) = stdout_reader.take() {
                let _ = join_output_reader(handle);
            }
            if let Some(handle) = stderr_reader.take() {
                let _ = join_output_reader(handle);
            }
            return Err("sync cancelled".into());
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => thread::sleep(Duration::from_millis(25)),
            Err(error) => {
                kill_and_reap(&mut child);
                if let Some(handle) = stdout_reader.take() {
                    let _ = join_output_reader(handle);
                }
                if let Some(handle) = stderr_reader.take() {
                    let _ = join_output_reader(handle);
                }
                return Err(format!("failed while waiting for aw-sync: {error}"));
            }
        }
    };

    let stdout = stdout_reader
        .take()
        .map(join_output_reader)
        .unwrap_or_default();
    let stderr = stderr_reader
        .take()
        .map(join_output_reader)
        .unwrap_or_default();
    Ok((status, tail_output(&(stdout + &stderr)), spawned_at))
}

/// Production runner: execute the upstream one-shot `aw-sync sync` command.
/// Database access remains entirely inside upstream aw-sync and the server
/// HTTP API. The report path is upstream's persistent `last-sync-report.json`;
/// unlike a temporary harness override it remains available to `aw-sync status`
/// and the next desktop/mobile sync client, matching upstream behavior.
pub fn run_aw_sync_process(
    plan: SyncPlan,
    token: CancellationToken,
) -> Result<SyncOutcome, String> {
    let (status, output_tail, spawned_at) = run_aw_sync_command(&plan, &token, "sync", true)?;
    let report_body = fs::read_to_string(&plan.report_path).ok();
    let parsed_summary = report_body
        .as_deref()
        .and_then(|body| serde_json::from_str::<serde_json::Value>(body).ok())
        .map(|report| summarize_report(&report, output_tail.clone()));
    // A persistent report can exist from an older pass. Only summaries whose
    // own upstream start timestamp belongs to this child are authoritative;
    // otherwise a failed early spawn would look like a successful stale sync.
    let report_is_current = parsed_summary.as_ref().is_some_and(|summary| {
        summary
            .started_at
            .is_some_and(|started| started + chrono::TimeDelta::seconds(2) >= spawned_at)
    });
    let summary = if report_is_current {
        parsed_summary
    } else {
        None
    };

    if !status.success() {
        let mut detail = format!("aw-sync exited with {status}");
        if let Some(summary) = &summary {
            if !summary.warnings.is_empty() {
                detail.push_str(&format!("; {}", summary.warnings.join("; ")));
            }
        }
        if !output_tail.is_empty() {
            detail.push_str(&format!("; output: {output_tail}"));
        }
        return Err(detail);
    }

    let summary = summary.unwrap_or_else(|| SyncRunSummary {
        started_at: None,
        finished_at: Some(Utc::now()),
        mode: Some("both".into()),
        events_pulled: 0,
        events_pushed: 0,
        peers_imported: 0,
        peers_skipped: 0,
        peers_failed: 0,
        warnings: Vec::new(),
        message: "aw-sync completed successfully, but no current sync report was produced".into(),
    });
    let mut diagnostics = summary.warnings.clone();
    if report_body.is_none() {
        diagnostics.push("upstream last-sync-report.json was not written".into());
    } else if !report_is_current {
        diagnostics.push("upstream last-sync-report.json was not updated by this pass".into());
    }
    Ok(SyncOutcome {
        summary,
        diagnostics,
        output_tail,
    })
}

/// Production runner for upstream's read-only `aw-sync status` doctor command.
/// No report-path override is set: status intentionally reads the persistent
/// upstream report location shared with other sync clients.
pub fn run_aw_sync_status_process(
    plan: SyncPlan,
    token: CancellationToken,
) -> Result<String, String> {
    let (status, output_tail, _) = run_aw_sync_command(&plan, &token, "status", false)?;
    if status.success() {
        if output_tail.is_empty() {
            Ok("aw-sync status completed without output".into())
        } else {
            Ok(output_tail)
        }
    } else {
        let mut detail = format!("aw-sync status exited with {status}");
        if !output_tail.is_empty() {
            detail.push_str(&format!("; output: {output_tail}"));
        }
        Err(detail)
    }
}

fn spawn_output_reader(mut pipe: impl Read + Send + 'static) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut kept = String::new();
        let mut buffer = [0_u8; 4096];
        loop {
            match pipe.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => {
                    kept.push_str(&String::from_utf8_lossy(&buffer[..count]));
                    if kept.len() > OUTPUT_TAIL_LIMIT {
                        kept = kept.split_off(output_tail_start(&kept, OUTPUT_TAIL_LIMIT));
                    }
                }
                Err(_) => break,
            }
        }
        kept
    })
}

fn join_output_reader(handle: thread::JoinHandle<String>) -> String {
    handle.join().unwrap_or_default()
}

fn kill_and_reap(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

fn output_tail_start(output: &str, limit: usize) -> usize {
    let mut start = output.len().saturating_sub(limit);
    while start < output.len() && !output.is_char_boundary(start) {
        start += 1;
    }
    start
}

fn tail_output(output: &str) -> String {
    output[output_tail_start(output, OUTPUT_TAIL_LIMIT)..]
        .trim()
        .to_string()
}

fn parse_report_time(value: Option<&serde_json::Value>) -> Option<DateTime<Utc>> {
    value
        .and_then(|value| value.as_str())
        .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
        .map(|value| value.with_timezone(&Utc))
}

fn report_events_new(bucket: &serde_json::Value) -> i64 {
    bucket
        .get("events_new")
        .and_then(|value| value.as_i64())
        .unwrap_or(0)
}

fn summarize_report(report: &serde_json::Value, fallback_message: String) -> SyncRunSummary {
    let peers = report
        .get("peers")
        .and_then(|value| value.as_array())
        .cloned()
        .unwrap_or_default();
    let pushed = report
        .get("pushed")
        .and_then(|value| value.as_array())
        .cloned()
        .unwrap_or_default();
    let warnings = report
        .get("warnings")
        .and_then(|value| value.as_array())
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value.as_str().map(str::to_string))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let events_pulled = peers
        .iter()
        .flat_map(|peer| {
            peer.get("buckets")
                .and_then(|value| value.as_array())
                .cloned()
                .unwrap_or_default()
        })
        .map(|bucket| report_events_new(&bucket))
        .sum();
    let events_pushed = pushed.iter().map(report_events_new).sum();
    let peers_imported = peers
        .iter()
        .filter(|peer| {
            peer.get("outcome")
                .and_then(|outcome| outcome.get("kind"))
                .and_then(|kind| kind.as_str())
                == Some("imported")
        })
        .count();
    let peers_skipped = peers
        .iter()
        .filter(|peer| {
            peer.get("outcome")
                .and_then(|outcome| outcome.get("kind"))
                .and_then(|kind| kind.as_str())
                == Some("skipped")
        })
        .count();
    let peers_failed = peers
        .iter()
        .filter(|peer| {
            peer.get("outcome")
                .and_then(|outcome| outcome.get("kind"))
                .and_then(|kind| kind.as_str())
                == Some("failed")
        })
        .count();
    let mode = report
        .get("mode")
        .and_then(|value| value.as_str())
        .unwrap_or("both")
        .to_string();
    let peer_count = peers.len();
    let mut message = match mode.as_str() {
        "pull" => format!(
            "Pulled {events_pulled} new events from {peers_imported}/{peer_count} peers ({peers_skipped} skipped, {peers_failed} failed)"
        ),
        "push" => format!(
            "Pushed {events_pushed} new events across {} bucket(s)",
            pushed.len()
        ),
        _ => format!(
            "Synced {events_pulled} events in from {peers_imported}/{peer_count} peers ({peers_skipped} skipped, {peers_failed} failed); pushed {events_pushed} events"
        ),
    };
    if !warnings.is_empty() {
        message.push_str("; ");
        message.push_str(&warnings.join("; "));
    }
    if peer_count == 0 && pushed.is_empty() && !fallback_message.is_empty() {
        // Keep the upstream summary authoritative, but preserve process output in
        // diagnostics rather than replacing the report-derived message.
    }
    SyncRunSummary {
        started_at: parse_report_time(report.get("started")),
        finished_at: parse_report_time(report.get("finished")),
        mode: Some(mode),
        events_pulled,
        events_pushed,
        peers_imported,
        peers_skipped,
        peers_failed,
        warnings,
        message,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;
    use std::sync::atomic::AtomicUsize;

    fn tempdir(label: &str) -> tempfile::TempDir {
        tempfile::Builder::new()
            .prefix(&format!("aw-app-sync-{label}-"))
            .tempdir()
            .unwrap()
    }

    #[test]
    fn parses_upstream_server_config_shape_readonly() {
        let dir = tempdir("server-config");
        let path = dir.path().join("config.toml");
        fs::write(&path, "port = 5612\n[auth]\napi_key = \"secret#value\"\n").unwrap();
        let before = fs::read_to_string(&path).unwrap();
        let mut diagnostics = Vec::new();
        let parsed = parse_server_config(&path, &mut diagnostics);
        assert_eq!(parsed.port, Some(5612));
        assert!(parsed.api_key_configured);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
    }

    #[test]
    fn missing_server_config_uses_upstream_default_ports() {
        let dir = tempdir("defaults");
        let mut options = SyncIntegrationOptions {
            server_config_path: Some(dir.path().join("missing.toml")),
            sync_config_dir: Some(dir.path().join("sync-config")),
            sync_dir: Some(dir.path().join("sync")),
            executable: Some(dir.path().join("aw-sync")),
            ..Default::default()
        };
        fs::create_dir_all(options.sync_dir.as_ref().unwrap()).unwrap();
        fs::write(options.executable.as_ref().unwrap(), "").unwrap();
        let config = discover_configuration(&options);
        assert_eq!(config.server_port, 5600);
        options.profile = "testing".into();
        let testing = discover_configuration(&options);
        assert_eq!(testing.server_port, 5666);
    }

    #[test]
    fn own_device_is_not_listed_as_a_sync_peer() {
        let dir = tempdir("own-device");
        let root = dir.path().join("sync");
        let own = root.join("laptop").join("device-own");
        fs::create_dir_all(&own).unwrap();
        fs::write(own.join("sync.db"), b"own").unwrap();
        let executable = dir.path().join("aw-sync");
        fs::write(&executable, "").unwrap();
        let options = SyncIntegrationOptions {
            sync_dir: Some(root),
            executable: Some(executable),
            server_config_path: Some(dir.path().join("server.toml")),
            sync_config_dir: Some(dir.path().join("sync-config")),
            own_device_id: Some("device-own".into()),
            ..Default::default()
        };
        assert!(discover_configuration(&options).peers.is_empty());
    }

    #[test]
    fn parses_aw_sync_daemon_pull_shape() {
        let dir = tempdir("sync-config");
        fs::create_dir_all(dir.path()).unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "# aw-sync config\n[daemon]\npull = true\n").unwrap();
        let mut diagnostics = Vec::new();
        assert_eq!(parse_sync_config(&path, &mut diagnostics), Some(true));
        assert!(diagnostics.is_empty());
    }

    #[test]
    fn scans_three_and_two_level_peers_without_touching_files() {
        let dir = tempdir("scan");
        let root = dir.path();
        let three = root.join("laptop").join("device-a");
        fs::create_dir_all(&three).unwrap();
        fs::write(three.join("sync.db"), b"1234").unwrap();
        fs::write(three.join("test.db"), b"12345678").unwrap();
        let two = root.join("device-b");
        fs::create_dir_all(&two).unwrap();
        fs::write(two.join("sync.db"), b"12").unwrap();

        let (peers, diagnostics) = scan_sync_peers(root);
        assert!(diagnostics.is_empty());
        assert_eq!(peers.len(), 3);
        let device_a_sync = peers
            .iter()
            .find(|p| p.path.ends_with("sync.db") && p.device_id == "device-a")
            .unwrap();
        assert!(device_a_sync.selected);
        assert_eq!(device_a_sync.layout, SyncPeerLayout::ThreeLevel);
        let legacy = peers.iter().find(|p| p.path.ends_with("test.db")).unwrap();
        assert!(!legacy.selected);
        assert!(
            legacy
                .skip_reason
                .as_deref()
                .unwrap()
                .contains("duplicate device_id")
        );
        assert_eq!(
            peers
                .iter()
                .filter(|p| p.device_id == "device-b" && p.selected)
                .count(),
            1
        );
    }

    #[test]
    fn default_missing_sync_folder_is_disabled_but_explicit_folder_is_configured() {
        let dir = tempdir("states");
        let executable = dir.path().join("aw-sync");
        fs::write(&executable, "").unwrap();
        let missing = dir.path().join("missing-sync");
        let options = SyncIntegrationOptions {
            sync_dir: Some(missing.clone()),
            executable: Some(executable),
            server_config_path: Some(dir.path().join("server.toml")),
            sync_config_dir: Some(dir.path().join("sync-config")),
            ..Default::default()
        };
        let explicit = discover_configuration(&options);
        assert!(
            explicit.configured(),
            "explicit sync dir may be created by aw-sync"
        );

        // Only SyncDirSource::Default requires the folder to already exist;
        // explicit and AW_SYNC_DIR-provided paths may be created by aw-sync.
        let reason = compute_disabled_reason(
            None,
            true,
            SyncDirSource::Default,
            false,
            &dir.path().join("default-missing"),
        );
        assert!(reason.is_some_and(|reason| reason.contains("does not exist")));
        assert!(
            compute_disabled_reason(None, true, SyncDirSource::Override, false, &missing).is_none()
        );
    }

    #[test]
    fn injected_runner_drives_success_state_machine() {
        let dir = tempdir("success");
        fs::create_dir_all(dir.path().join("sync")).unwrap();
        let executable = dir.path().join("aw-sync");
        fs::write(&executable, "").unwrap();
        let options = SyncIntegrationOptions {
            sync_dir: Some(dir.path().join("sync")),
            executable: Some(executable),
            server_config_path: Some(dir.path().join("server.toml")),
            sync_config_dir: Some(dir.path().join("sync-config")),
            ..Default::default()
        };
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_clone = calls.clone();
        let runner: SyncRunner = Arc::new(move |_plan, _token| {
            calls_clone.fetch_add(1, Ordering::SeqCst);
            Ok(SyncOutcome {
                summary: SyncRunSummary {
                    started_at: Some(Utc::now()),
                    finished_at: Some(Utc::now()),
                    mode: Some("both".into()),
                    events_pulled: 2,
                    events_pushed: 3,
                    peers_imported: 1,
                    peers_skipped: 0,
                    peers_failed: 0,
                    warnings: Vec::new(),
                    message: "synced".into(),
                },
                diagnostics: Vec::new(),
                output_tail: String::new(),
            })
        });
        let integration = SyncIntegration::with_runner(options, runner);
        assert_eq!(integration.state().status, SyncStatus::Configured);
        assert_eq!(integration.sync_now().unwrap(), true);
        assert!(integration.wait_until_idle(Duration::from_secs(2)));
        let state = integration.state();
        assert_eq!(state.status, SyncStatus::Success);
        assert_eq!(state.message, "synced");
        assert!(state.started_at.is_some());
        assert!(state.finished_at.is_some());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn status_check_runner_drives_validation_state_and_live_labels() {
        let dir = tempdir("status-check");
        fs::create_dir_all(dir.path().join("sync")).unwrap();
        let executable = dir.path().join("aw-sync");
        fs::write(&executable, "").unwrap();
        let options = SyncIntegrationOptions {
            sync_dir: Some(dir.path().join("sync")),
            executable: Some(executable),
            server_config_path: Some(dir.path().join("server.toml")),
            sync_config_dir: Some(dir.path().join("sync-config")),
            ..Default::default()
        };
        let sync_runner: SyncRunner =
            Arc::new(|_plan, _token| Err("sync runner should not be used by status check".into()));
        let barrier = Arc::new(Barrier::new(2));
        let runner_barrier = barrier.clone();
        let status_runner: SyncStatusRunner = Arc::new(move |_plan, _token| {
            runner_barrier.wait();
            Ok("aw-sync status\nserver: reachable".into())
        });
        let integration = SyncIntegration::with_runners(options, sync_runner, status_runner);

        assert_eq!(integration.check_status().unwrap(), true);
        assert_eq!(integration.state().status, SyncStatus::Running);
        assert_eq!(
            integration.live().status.get().as_ref(),
            "Checking sync status…"
        );
        assert_eq!(
            integration.live().check_fill.get(),
            crate::theme::rgb(108, 117, 125)
        );
        barrier.wait();
        assert!(integration.wait_until_idle(Duration::from_secs(2)));

        assert_eq!(integration.live().check_fill.get(), Color::TRANSPARENT);
        let state = integration.state();
        assert_eq!(state.status, SyncStatus::Success);
        assert_eq!(state.operation, Some(SyncOperation::StatusCheck));
        assert!(state.diagnostics[0].contains("server: reachable"));
        assert_eq!(
            integration.live().status.get().as_ref(),
            "Status check complete"
        );
        assert!(integration.live().detail.get().contains("aw-sync status"));
    }

    #[test]
    fn explicit_port_wins_over_server_config_like_upstream_cli() {
        let dir = tempdir("port-precedence");
        let server_config = dir.path().join("server.toml");
        fs::write(&server_config, "port = 5612\n").unwrap();
        let options = SyncIntegrationOptions {
            port: Some(5701),
            server_config_path: Some(server_config),
            sync_config_dir: Some(dir.path().join("sync-config")),
            sync_dir: Some(dir.path().join("sync")),
            executable: Some(dir.path().join("aw-sync")),
            ..Default::default()
        };
        let config = discover_configuration(&options);
        assert_eq!(config.server_port, 5701);
    }

    #[test]
    fn status_plan_is_available_when_default_sync_folder_is_missing() {
        let dir = tempdir("status-plan");
        let executable = dir.path().join("aw-sync");
        fs::write(&executable, "").unwrap();
        let missing = dir.path().join("missing-default");
        let configuration = SyncConfiguration {
            profile: "default".into(),
            server_host: "127.0.0.1".into(),
            server_port: 5600,
            server_config_path: dir.path().join("server.toml"),
            server_config_exists: false,
            server_api_key_configured: false,
            sync_config_path: dir.path().join("aw-sync.toml"),
            sync_config_exists: false,
            profile_error: None,
            daemon_pull: false,
            sync_dir: missing,
            sync_dir_source: SyncDirSource::Default,
            sync_dir_exists: false,
            last_report_path: Some(dir.path().join("last-sync-report.json")),
            peers: Vec::new(),
            executable: Some(executable),
            disabled_reason: Some("sync disabled because the default folder is missing".into()),
            diagnostics: Vec::new(),
        };
        assert!(configuration.run_plan().is_err());
        assert!(configuration.status_plan().is_ok());
    }

    #[test]
    fn cancellation_turns_into_error_state() {
        let dir = tempdir("cancel");
        fs::create_dir_all(dir.path().join("sync")).unwrap();
        let executable = dir.path().join("aw-sync");
        fs::write(&executable, "").unwrap();
        let options = SyncIntegrationOptions {
            sync_dir: Some(dir.path().join("sync")),
            executable: Some(executable),
            server_config_path: Some(dir.path().join("server.toml")),
            sync_config_dir: Some(dir.path().join("sync-config")),
            ..Default::default()
        };
        let runner: SyncRunner = Arc::new(move |_plan, token| {
            while !token.is_cancelled() {
                thread::sleep(Duration::from_millis(5));
            }
            Err("sync cancelled".into())
        });
        let integration = SyncIntegration::with_runner(options, runner);
        assert_eq!(integration.sync_now().unwrap(), true);
        thread::sleep(Duration::from_millis(20));
        assert!(integration.cancel());
        assert!(integration.wait_until_idle(Duration::from_secs(2)));
        let state = integration.state();
        assert_eq!(state.status, SyncStatus::Error);
        assert_eq!(state.message, "sync cancelled");
    }

    #[test]
    fn report_summary_matches_upstream_counts_and_message() {
        let report = serde_json::json!({
            "started": "2025-01-01T00:00:00Z",
            "finished": "2025-01-01T00:00:01Z",
            "mode": "both",
            "peers": [{
                "device_id": "peer",
                "hostname": "phone",
                "path": "/sync/phone/peer/sync.db",
                "outcome": {"kind": "imported"},
                "buckets": [{"bucket_id": "b", "events_new": 2, "resumed_at": null}]
            }],
            "pushed": [{"bucket_id": "local", "events_new": 3, "resumed_at": null}],
            "warnings": ["warning"]
        });
        let summary = summarize_report(&report, String::new());
        assert_eq!(summary.events_pulled, 2);
        assert_eq!(summary.events_pushed, 3);
        assert_eq!(summary.peers_imported, 1);
        assert!(
            summary
                .message
                .contains("Synced 2 events in from 1/1 peers")
        );
        assert!(summary.message.ends_with("warning"));
    }

    #[cfg(unix)]
    #[test]
    fn process_runner_uses_upstream_env_and_reads_report() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempdir("process");
        let script = dir.path().join("aw-sync");
        fs::write(
            &script,
            r#"#!/bin/sh
CDPATH= cd -- "$(dirname -- "$0")" || exit 1
now=$(date -u +%Y-%m-%dT%H:%M:%SZ)
cat > "$AW_SYNC_LAST_REPORT" <<JSON
{"started":"$now","finished":"$now","mode":"both","peers":[],"pushed":[],"warnings":[]}
JSON
printf '%s' "$AW_SYNC_DIR" > aw-sync-dir-seen
exit 0
"#,
        )
        .unwrap();
        let mut permissions = fs::metadata(&script).unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&script, permissions).unwrap();

        let plan = SyncPlan {
            executable: script,
            profile: "default".into(),
            host: "127.0.0.1".into(),
            port: 5600,
            server_config_path: dir.path().join("server.toml"),
            sync_dir: dir.path().join("shared"),
            report_path: dir.path().join("report.json"),
        };
        let outcome = run_aw_sync_process(plan, CancellationToken::new()).unwrap();
        assert_eq!(outcome.summary.mode.as_deref(), Some("both"));
        assert_eq!(
            fs::read_to_string(dir.path().join("aw-sync-dir-seen")).unwrap(),
            dir.path().join("shared").to_string_lossy()
        );
        assert!(
            dir.path().join("report.json").is_file(),
            "the upstream persistent report remains available to status and other clients"
        );
    }
}
