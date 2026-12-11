//! Native updater check, prompt, progress, install, and explicit-restart UI.
//!
//! The network, signature verification, and install work all run through
//! `Latest` background workers. This module owns only state transitions and
//! the small always-on-top progress window corresponding to aw-tauri's
//! `update-progress` window.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use rune::tok::TextStyle;
use rune::{
    col, el, row, spacer, text, Cursor, Cx, El, Latest, SharedWindowSpec, Tx, WindowHandle,
};

use crate::theme::{self, awtype, AwTheme};
use crate::updater::{
    action_for_offer, check_for_update, download_and_verify_offer, eligibility, Eligibility,
    UpdateAvailability, UpdateOffer, UpdaterConfig,
};
use crate::updater_install::install_verified_download;
use crate::updater_runtime::{MinisignVerifier, ReqwestUpdateTransport};
use crate::AppState;

pub const WINDOW_KEY: &str = "update-progress";

pub type UpdateCheckAnswer = Result<UpdateAvailability, String>;
pub type UpdateInstallAnswer = Result<(), String>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UpdaterPhase {
    #[default]
    Idle,
    Checking,
    Prompt,
    Downloading,
    Installing,
    Ready,
    Error,
}

#[derive(Clone, Debug, Default)]
pub struct UpdateProgress {
    pub revision: u64,
    pub downloaded: u64,
    pub total: Option<u64>,
    pub percent: Option<f64>,
    pub installing: bool,
}

impl UpdateProgress {
    fn update(&mut self, downloaded: u64, total: Option<u64>, percent: Option<f64>) {
        self.revision += 1;
        self.downloaded = downloaded;
        self.total = total;
        self.percent = percent;
    }
}

pub struct UpdaterState {
    pub config: Option<UpdaterConfig>,
    pub check_loader: Latest<UpdateCheckAnswer>,
    pub install_loader: Latest<UpdateInstallAnswer>,
    pub phase: UpdaterPhase,
    pub offer: Option<UpdateOffer>,
    pub progress: Arc<Mutex<UpdateProgress>>,
    pub observed_progress_revision: u64,
    pub error: Option<String>,
    pub window: Option<WindowHandle>,
}

impl Default for UpdaterState {
    fn default() -> Self {
        Self {
            config: None,
            check_loader: Latest::default(),
            install_loader: Latest::default(),
            phase: UpdaterPhase::Idle,
            offer: None,
            progress: Arc::new(Mutex::new(UpdateProgress::default())),
            observed_progress_revision: 0,
            error: None,
            window: None,
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|err| err.into_inner())
}

fn select_app_version(packaged: Option<&str>, crate_version: &str) -> String {
    packaged
        .filter(|version| !version.trim().is_empty())
        .unwrap_or(crate_version)
        .to_string()
}

pub fn configure(s: &mut AppState, auto_download: bool) {
    s.updater.config = Some(UpdaterConfig::acta(
        select_app_version(option_env!("AW_VERSION"), env!("CARGO_PKG_VERSION")),
        auto_download,
    ));
}

pub fn begin_check(s: &mut AppState) {
    if s.updater.phase != UpdaterPhase::Idle || s.updater.check_loader.is_pending() {
        return;
    }
    let Some(config) = s.updater.config.clone() else {
        return;
    };
    if eligibility(
        &config,
        std::env::var(crate::updater::DISABLE_ENV_VAR)
            .ok()
            .as_deref(),
    ) != Eligibility::Ready
    {
        return;
    }
    s.updater.phase = UpdaterPhase::Checking;
    s.updater.error = None;
    s.updater.check_loader.request(config, |config| {
        let transport = ReqwestUpdateTransport::new()?;
        check_for_update(
            &config,
            &transport,
            std::env::var(crate::updater::DISABLE_ENV_VAR)
                .ok()
                .as_deref(),
        )
        .map_err(|err| err.to_string())
    });
}

fn start_install(s: &mut AppState, tx: &mut Tx) {
    let Some(config) = s.updater.config.clone() else {
        return;
    };
    let Some(offer) = s.updater.offer.clone() else {
        return;
    };
    if s.updater.install_loader.is_pending() {
        return;
    }
    s.updater.phase = UpdaterPhase::Downloading;
    s.updater.error = None;
    {
        let mut progress = lock(&s.updater.progress);
        *progress = UpdateProgress::default();
    }
    s.updater.observed_progress_revision = 0;
    open_or_focus(s, tx);

    let progress = s.updater.progress.clone();
    let executable = std::env::current_exe().unwrap_or_default();
    let appimage = std::env::var_os("APPIMAGE").map(PathBuf::from);
    s.updater.install_loader.request(
        (config, offer, progress, executable, appimage),
        |(config, offer, progress, executable, appimage)| {
            let transport = ReqwestUpdateTransport::new()?;
            let verifier = MinisignVerifier::new(config.public_key.clone());
            let worker_progress = progress.clone();
            let downloaded =
                download_and_verify_offer(&config, &offer, &transport, &verifier, &mut |update| {
                    lock(&worker_progress).update(update.downloaded, update.total, update.percent);
                })
                .map_err(|err| err.to_string())?;
            {
                let mut progress = lock(&progress);
                let downloaded_bytes = progress.downloaded;
                let total = progress.total;
                let percent = progress.percent.or(Some(100.0));
                progress.update(downloaded_bytes, total, percent);
                progress.installing = true;
            }
            install_verified_download(&downloaded, &executable, appimage.as_deref())
                .map_err(|err| err.to_string())
        },
    );
}

pub fn apply_check_answer(s: &mut AppState, answer: UpdateCheckAnswer, tx: &mut Tx) {
    match answer {
        Ok(UpdateAvailability::Ready(offer)) => {
            let action = action_for_offer(
                &offer,
                s.updater.config.as_ref().is_some_and(|c| c.auto_download),
            );
            s.updater.offer = Some(offer);
            match action {
                crate::updater::UpdateAction::AutomaticDownload { notification_body } => {
                    crate::shell_notifications::post_module_notification(
                        "Acta Update",
                        &notification_body,
                    );
                    start_install(s, tx);
                }
                crate::updater::UpdateAction::PromptUser { .. } => {
                    s.updater.phase = UpdaterPhase::Prompt;
                    open_or_focus(s, tx);
                }
            }
        }
        Ok(UpdateAvailability::UpToDate) | Ok(UpdateAvailability::Disabled(_)) => {
            s.updater.phase = UpdaterPhase::Idle;
        }
        Err(error) => {
            log::warn!("update check failed: {error}");
            s.updater.phase = UpdaterPhase::Idle;
            s.updater.error = Some(error);
        }
    }
}

pub fn apply_install_answer(s: &mut AppState, answer: UpdateInstallAnswer, tx: &mut Tx) {
    match answer {
        Ok(()) => {
            s.updater.phase = UpdaterPhase::Ready;
            s.updater.error = None;
        }
        Err(error) => {
            s.updater.phase = UpdaterPhase::Error;
            s.updater.error = Some(error);
        }
    }
    open_or_focus(s, tx);
}

/// Returns true when a newer worker progress snapshot was observed.
pub fn observe_progress(s: &mut AppState) -> bool {
    let revision = lock(&s.updater.progress).revision;
    if revision == s.updater.observed_progress_revision {
        return false;
    }
    s.updater.observed_progress_revision = revision;
    true
}

fn dialog_button(
    label: &'static str,
    primary: bool,
    t: AwTheme,
    action: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    text(label)
        .font(TextStyle::new(12.5, 600.0).lh(17.0))
        .color(if primary {
            theme::rgb(255, 255, 255)
        } else {
            t.text
        })
        .px(12.0)
        .py(6.0)
        .radius(5.0)
        .fill(if primary { t.primary } else { t.surface })
        .border(1.0, if primary { t.primary } else { t.border })
        .cursor(Cursor::Pointer)
        .role("button")
        .label(label)
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .on_press(action)
}

fn progress_bar(t: AwTheme, percent: Option<f64>) -> El {
    let fraction = percent
        .map(|percent| (percent / 100.0).clamp(0.0, 1.0) as f32)
        .unwrap_or(0.25);
    col()
        .w_full()
        .h(8.0)
        .radius(4.0)
        .fill(t.border_light)
        .child(el().h_full().w_frac(fraction).radius(4.0).fill(t.primary))
}

fn status_text(s: &AppState) -> (String, String) {
    let progress = lock(&s.updater.progress).clone();
    match s.updater.phase {
        UpdaterPhase::Checking => (
            "Checking for updates".into(),
            "Contacting the Acta release feed…".into(),
        ),
        UpdaterPhase::Prompt => {
            let offer = s.updater.offer.clone();
            (
                "Update Available".into(),
                offer
                    .as_ref()
                    .map(|offer| offer.prompt_body())
                    .unwrap_or_else(|| "A new version is available.".into()),
            )
        }
        UpdaterPhase::Downloading if progress.installing => (
            "Acta Update".into(),
            "Download finished. Installing update…".into(),
        ),
        UpdaterPhase::Downloading => {
            let status = if let (Some(percent), Some(total)) = (progress.percent, progress.total) {
                format!(
                    "Downloading… {:.0}% ({} of {} bytes)",
                    percent, progress.downloaded, total
                )
            } else {
                format!("Downloading… {} bytes", progress.downloaded)
            };
            ("Acta Update".into(), status)
        }
        UpdaterPhase::Installing => (
            "Acta Update".into(),
            "Download finished. Installing update…".into(),
        ),
        UpdaterPhase::Ready => {
            let version = s
                .updater
                .offer
                .as_ref()
                .map(|offer| offer.version_text.clone())
                .unwrap_or_else(|| "unknown".into());
            (
                "Update Ready".into(),
                format!("Update v{version} has been installed.\n\nRestart Acta now to apply it?"),
            )
        }
        UpdaterPhase::Error => (
            "Update Failed".into(),
            format!(
                "Failed to install update:\n\n{}",
                s.updater.error.as_deref().unwrap_or("unknown error")
            ),
        ),
        UpdaterPhase::Idle => ("Acta Update".into(), "No update is in progress.".into()),
    }
}

pub fn view(s: &AppState, _cx: &mut Cx<AppState>) -> El {
    let t = theme::theme(false);
    let (heading, body) = status_text(s);
    let version = s
        .updater
        .offer
        .as_ref()
        .map(|offer| format!("Version {}", offer.version_text));
    let progress = lock(&s.updater.progress).clone();
    let mut content = col()
        .key("update-progress-content")
        .w_full()
        .h_full()
        .fill(theme::rgb(245, 245, 247))
        .padding(18.0)
        .gap(12.0)
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    text(heading)
                        .font(TextStyle::new(15.0, 650.0).lh(20.0))
                        .color(t.text),
                )
                .child(spacer())
                .child(
                    text(version.unwrap_or_default())
                        .font(awtype::SMALL)
                        .color(t.text_muted),
                ),
        )
        .child(
            text(body)
                .font(TextStyle::new(12.5, 400.0).lh(18.0))
                .color(t.text_muted)
                .w_full()
                .wrap(),
        );

    if matches!(
        s.updater.phase,
        UpdaterPhase::Downloading | UpdaterPhase::Installing
    ) {
        let installing = s.updater.phase == UpdaterPhase::Installing || progress.installing;
        content = content.child(progress_bar(t, progress.percent)).child(
            text(if installing {
                "Installing…"
            } else {
                "You will be asked to restart when it is ready."
            })
            .font(awtype::SMALL)
            .color(t.text_muted),
        );
    }

    content = content.child(spacer());
    match s.updater.phase {
        UpdaterPhase::Prompt => {
            content = content.child(
                row()
                    .w_full()
                    .justify_end()
                    .gap(8.0)
                    .child(dialog_button(
                        "Not Now",
                        false,
                        t,
                        |s: &mut AppState, tx: &mut Tx| {
                            s.updater.phase = UpdaterPhase::Idle;
                            s.updater.offer = None;
                            tx.close_window();
                        },
                    ))
                    .child(dialog_button(
                        "Download",
                        true,
                        t,
                        |s: &mut AppState, tx: &mut Tx| {
                            start_install(s, tx);
                        },
                    )),
            );
        }
        UpdaterPhase::Ready => {
            content = content.child(
                row()
                    .w_full()
                    .justify_end()
                    .gap(8.0)
                    .child(dialog_button(
                        "Later",
                        false,
                        t,
                        |_s: &mut AppState, tx: &mut Tx| {
                            tx.close_window();
                        },
                    ))
                    .child(dialog_button(
                        "Restart Now",
                        true,
                        t,
                        |_s: &mut AppState, tx: &mut Tx| {
                            tx.relaunch();
                        },
                    )),
            );
        }
        UpdaterPhase::Error => {
            content = content.child(row().w_full().justify_end().child(dialog_button(
                "Close",
                false,
                t,
                |_s: &mut AppState, tx: &mut Tx| {
                    tx.close_window();
                },
            )));
        }
        _ => {}
    }

    content
}

pub fn open_or_focus(s: &mut AppState, tx: &mut Tx) {
    if let Some(handle) = &s.updater.window {
        handle.open();
        return;
    }
    let spec = SharedWindowSpec::new(WINDOW_KEY, "Acta Update", (420.0, 240.0), view)
        .options(
            rune::WindowOptions::default()
                .always_on_top(true)
                .resizable(false),
        )
        .on_close(|s: &mut AppState, _tx| {
            s.updater.window = None;
        });
    let handle: WindowHandle = tx.open_shared_window(spec);
    s.updater.window = Some(handle);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packaged_version_overrides_crate_version_when_nonempty() {
        assert_eq!(select_app_version(Some("0.14.0b5"), "0.1.0"), "0.14.0b5");
        assert_eq!(select_app_version(Some(""), "0.1.0"), "0.1.0");
        assert_eq!(select_app_version(None, "0.1.0"), "0.1.0");
    }

    #[test]
    fn progress_revisions_change_when_worker_updates() {
        let mut progress = UpdateProgress::default();
        assert_eq!(progress.revision, 0);
        progress.update(100, Some(1000), Some(10.0));
        assert_eq!(progress.revision, 1);
        assert_eq!(progress.downloaded, 100);
        assert_eq!(progress.total, Some(1000));
    }
}
