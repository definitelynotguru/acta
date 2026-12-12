//! Native shell notifications whose delivery depends on the installed app bundle.

fn sibling_icon(executable: &std::path::Path) -> Option<std::path::PathBuf> {
    let icon = executable
        .parent()?
        .join("assets")
        .join("activitywatch.ico");
    icon.exists().then_some(icon)
}

fn identity() -> rune_notify::Identity {
    let identity = rune_notify::Identity::new("net.activitywatch.ActivityWatch", "Acta");
    #[cfg(windows)]
    let identity = std::env::current_exe()
        .ok()
        .and_then(|exe| sibling_icon(&exe))
        .map_or(identity.clone(), |icon| identity.icon(icon));
    identity
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn retain_winrt_apartment() {
    use std::cell::Cell;
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};

    thread_local! {
        static RETAINED: Cell<bool> = const { Cell::new(false) };
    }
    if RETAINED.get() {
        return;
    }
    // rune-notify correctly balances its own RoInitialize calls, but its toast
    // objects intentionally outlive each post. Keep one process-lifetime WinRT
    // reference on every thread that can post so those objects never survive an
    // apartment teardown/recreation cycle.
    match unsafe { RoInitialize(RO_INIT_MULTITHREADED) } {
        Ok(()) => RETAINED.set(true),
        Err(err) => {
            // RPC_E_CHANGED_MODE means the thread already belongs to an apartment
            // owned by the windowing/WebView stack, so there is nothing to retain.
            log::debug!("WinRT notification apartment initialization: {err}");
            RETAINED.set(true);
        }
    }
}

#[cfg(not(windows))]
fn retain_winrt_apartment() {}

/// Register the process identity before any window opens. On Windows this is
/// also what makes `available()` true; checking availability before registering
/// permanently suppresses every toast.
pub fn register_identity() {
    retain_winrt_apartment();
    let _ = rune_notify::register(&identity());
}

/// Match aw-tauri's first-run welcome notification. Delivery is best-effort:
/// unbundled development binaries cannot post through macOS notification center.
pub fn welcome_first_run() {
    register_identity();
    if !rune_notify::available() {
        return;
    }
    let notification = rune_notify::Notification::new("welcome", "Acta")
        .body("Welcome to Acta! Click on the tray icon to launch the dashboard");
    let _ = rune_notify::post(&notification);
}

/// Post a notification forwarded by aw-notify's output-only JSON-lines mode.
/// Delivery remains best-effort because unbundled development binaries cannot
/// always post through the platform notification center.
pub fn post_module_notification(title: &str, message: &str) {
    register_identity();
    if !rune_notify::available() {
        return;
    }
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    title.hash(&mut hasher);
    message.hash(&mut hasher);
    let notification =
        rune_notify::Notification::new(format!("aw-notify-{:x}", hasher.finish()), title)
            .body(message);
    let _ = rune_notify::post(&notification);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_layout_icon_is_discovered_only_when_present() {
        let temp = tempfile::tempdir().unwrap();
        let exe = temp.path().join("aw-app.exe");
        assert_eq!(sibling_icon(&exe), None);
        std::fs::create_dir_all(temp.path().join("assets")).unwrap();
        let icon = temp.path().join("assets").join("activitywatch.ico");
        std::fs::write(&icon, b"icon").unwrap();
        assert_eq!(sibling_icon(&exe), Some(icon));
    }
}
