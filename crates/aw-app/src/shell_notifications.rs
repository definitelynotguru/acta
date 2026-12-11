//! Native shell notifications whose delivery depends on the installed app bundle.

/// Match aw-tauri's first-run welcome notification. Delivery is best-effort:
/// unbundled development binaries cannot post through macOS notification center.
pub fn welcome_first_run() {
    if !rune_notify::available() {
        return;
    }
    let identity = rune_notify::Identity::new("net.activitywatch.ActivityWatch", "Acta");
    let _ = rune_notify::register(&identity);
    let notification = rune_notify::Notification::new("welcome", "Acta")
        .body("Welcome to Acta! Click on the tray icon to launch the dashboard");
    let _ = rune_notify::post(&notification);
}

/// Post a notification forwarded by aw-notify's output-only JSON-lines mode.
/// Delivery remains best-effort because unbundled development binaries cannot
/// always post through the platform notification center.
pub fn post_module_notification(title: &str, message: &str) {
    if !rune_notify::available() {
        return;
    }
    let identity = rune_notify::Identity::new("net.activitywatch.ActivityWatch", "Acta");
    let _ = rune_notify::register(&identity);
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    title.hash(&mut hasher);
    message.hash(&mut hasher);
    let notification =
        rune_notify::Notification::new(format!("aw-notify-{:x}", hasher.finish()), title)
            .body(message);
    let _ = rune_notify::post(&notification);
}
