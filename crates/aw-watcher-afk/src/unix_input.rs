//! Linux input-activity monitor matching aw-watcher-afk's pynput/evdev listeners.
//!
//! The pure aggregation state is platform independent so the exact activity
//! semantics can be tested without X11, uinput, or accessibility permissions.
//! The Linux backend below feeds it from an X11 global input listener plus
//! optional evdev gamepad readers.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// A key whose release was missed must not pin the session to "not AFK"
/// forever. Mirrors `_HELD_KEY_MAX_AGE` in upstream listeners.py.
pub const HELD_KEY_MAX_AGE: Duration = Duration::from_secs(300);

/// Activity state equivalent to upstream's KeyboardListener, MouseListener,
/// and GamepadListener as consumed by LastInputUnix.seconds_since_last_input().
/// It intentionally records no key identity outside process memory and emits no
/// input event payload; identity exists only to pair presses with releases.
#[derive(Debug)]
pub struct ActivityTracker<K> {
    new_event: AtomicBool,
    last_activity: Mutex<Instant>,
    held_keys: Mutex<HashMap<K, Instant>>,
}

impl<K: Eq + Hash> ActivityTracker<K> {
    pub fn new(now: Instant) -> Self {
        Self {
            new_event: AtomicBool::new(false),
            last_activity: Mutex::new(now),
            held_keys: Mutex::new(HashMap::new()),
        }
    }

    /// Any non-key input event that upstream's listeners report as activity:
    /// mouse movement, mouse button press, scroll, or gamepad button press.
    pub fn input_activity(&self) {
        self.new_event.store(true, Ordering::SeqCst);
    }

    /// A key press. Auto-repeat refreshes the held timestamp, while the first
    /// press establishes physical held state. Both cases count as activity.
    pub fn key_press(&self, key: K, now: Instant) {
        self.held_keys.lock().unwrap().insert(key, now);
        self.input_activity();
    }

    pub fn key_release(&self, key: &K) {
        self.held_keys.lock().unwrap().remove(key);
    }

    /// Restarted listeners have no reliable pressed-key state. Upstream clears
    /// held keys and resets the idle baseline to the restart time.
    pub fn reset_after_listener_restart(&self, now: Instant) {
        self.held_keys.lock().unwrap().clear();
        self.new_event.store(false, Ordering::SeqCst);
        *self.last_activity.lock().unwrap() = now;
    }

    fn held_key_active(&self, now: Instant) -> bool {
        let mut held = self.held_keys.lock().unwrap();
        let cutoff = now.checked_sub(HELD_KEY_MAX_AGE);
        if let Some(cutoff) = cutoff {
            held.retain(|_, pressed_at| *pressed_at >= cutoff);
        }
        !held.is_empty()
    }

    /// Consume the listener event flag and return seconds since activity,
    /// including upstream's rule that a physically held key is ongoing activity
    /// even when it produces no repeated press callbacks.
    pub fn seconds_since_last_input(&self, now: Instant) -> f64 {
        let has_new_event = self.new_event.swap(false, Ordering::SeqCst);
        if has_new_event || self.held_key_active(now) {
            *self.last_activity.lock().unwrap() = now;
        }
        now.duration_since(*self.last_activity.lock().unwrap())
            .as_secs_f64()
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::{ActivityTracker, Instant};
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, OnceLock};
    use std::thread;

    type Tracker = ActivityTracker<rdev::Key>;

    pub struct UnixInputMonitor {
        tracker: Arc<Tracker>,
        keyboard_mouse: Mutex<Option<KeyboardMouseHandle>>,
        gamepads: Mutex<GamepadRegistry>,
    }

    struct KeyboardMouseHandle {
        alive: Arc<AtomicBool>,
        error: Arc<Mutex<Option<String>>>,
    }

    #[derive(Default)]
    struct GamepadRegistry {
        devices: HashMap<PathBuf, Arc<AtomicBool>>,
        ever_started: bool,
        scanned: bool,
    }

    impl UnixInputMonitor {
        fn new() -> Self {
            Self {
                tracker: Arc::new(ActivityTracker::new(Instant::now())),
                keyboard_mouse: Mutex::new(None),
                gamepads: Mutex::new(GamepadRegistry::default()),
            }
        }

        fn ensure_keyboard_mouse_listener(&self) {
            let mut guard = self.keyboard_mouse.lock().unwrap();
            let alive = guard
                .as_ref()
                .is_some_and(|handle| handle.alive.load(Ordering::SeqCst));
            if alive {
                return;
            }

            if guard.is_some() {
                if let Some(error) = guard
                    .as_ref()
                    .and_then(|handle| handle.error.lock().unwrap().take())
                {
                    eprintln!("Input listeners died ({error}), reinitializing...");
                } else {
                    eprintln!("Input listeners died (X server restart?), reinitializing...");
                }
                // This is upstream's huge-AFK-gap avoidance after an X server or
                // listener restart. It also clears potentially stale held keys.
                self.tracker.reset_after_listener_restart(Instant::now());
            }

            let alive = Arc::new(AtomicBool::new(true));
            let error = Arc::new(Mutex::new(None));
            let thread_alive = Arc::clone(&alive);
            let thread_error = Arc::clone(&error);
            let tracker = Arc::clone(&self.tracker);
            let spawned = thread::Builder::new()
                .name("aw-watcher-afk-input".into())
                .spawn(move || {
                    let result = rdev::listen(move |event| {
                        let now = Instant::now();
                        match event.event_type {
                            rdev::EventType::KeyPress(key) => tracker.key_press(key, now),
                            rdev::EventType::KeyRelease(key) => tracker.key_release(&key),
                            rdev::EventType::MouseMove { .. }
                            | rdev::EventType::ButtonPress(_)
                            | rdev::EventType::Wheel { .. } => tracker.input_activity(),
                            rdev::EventType::ButtonRelease(_) => {}
                        }
                    });
                    if let Err(err) = result {
                        *thread_error.lock().unwrap() = Some(format!("{err:?}"));
                    }
                    thread_alive.store(false, Ordering::SeqCst);
                });
            if let Err(err) = spawned {
                alive.store(false, Ordering::SeqCst);
                *error.lock().unwrap() = Some(format!("thread spawn failed: {err}"));
            }
            *guard = Some(KeyboardMouseHandle { alive, error });
        }

        fn gamepad_keys(keys: &evdev::AttributeSetRef<evdev::KeyCode>) -> bool {
            // Linux's BTN_JOYSTICK is an alias of BTN_TRIGGER (both 0x120),
            // so the evdev crate exposes only the canonical BTN_TRIGGER name.
            const GAMEPAD_BUTTONS: [evdev::KeyCode; 7] = [
                evdev::KeyCode::BTN_SOUTH,
                evdev::KeyCode::BTN_EAST,
                evdev::KeyCode::BTN_NORTH,
                evdev::KeyCode::BTN_WEST,
                evdev::KeyCode::BTN_TRIGGER,
                evdev::KeyCode::BTN_THUMB,
                evdev::KeyCode::BTN_TOP,
            ];
            GAMEPAD_BUTTONS.iter().any(|key| keys.contains(*key))
        }

        fn refresh_gamepads(&self) {
            let mut registry = self.gamepads.lock().unwrap();

            let had_dead_reader = registry
                .devices
                .values()
                .any(|alive| !alive.load(Ordering::SeqCst));
            if had_dead_reader {
                registry
                    .devices
                    .retain(|_, alive| alive.load(Ordering::SeqCst));
                if registry.ever_started {
                    eprintln!("Gamepad listener died (device removed?), reinitializing...");
                    self.tracker.reset_after_listener_restart(Instant::now());
                }
            }

            // Upstream enumerates /dev/input when the listener is started and
            // again only after a reader dies. A machine that had no gamepad at
            // startup does not hotplug-detect one on a later poll.
            if registry.scanned && !had_dead_reader {
                return;
            }
            registry.scanned = true;

            for (path, mut device) in evdev::enumerate() {
                let is_gamepad = device
                    .supported_keys()
                    .is_some_and(|keys| Self::gamepad_keys(keys));
                if !is_gamepad || registry.devices.contains_key(&path) {
                    continue;
                }

                let alive = Arc::new(AtomicBool::new(true));
                let thread_alive = Arc::clone(&alive);
                let tracker = Arc::clone(&self.tracker);
                let thread_path = path.clone();
                let spawned = thread::Builder::new()
                    .name(format!("aw-watcher-afk-gamepad-{}", path.display()))
                    .spawn(move || {
                        loop {
                            match device.fetch_events() {
                                Ok(events) => {
                                    for event in events {
                                        if event.event_type() == evdev::EventType::KEY
                                            && event.value() == 1
                                        {
                                            tracker.input_activity();
                                        }
                                    }
                                }
                                Err(_) => break,
                            }
                        }
                        thread_alive.store(false, Ordering::SeqCst);
                    });
                if spawned.is_ok() {
                    registry.devices.insert(path, alive);
                    registry.ever_started = true;
                } else {
                    eprintln!(
                        "Unable to start gamepad listener for {}: thread spawn failed",
                        thread_path.display()
                    );
                }
            }
        }

        pub fn seconds_since_last_input(&self) -> f64 {
            // Upstream checks/restarts listeners on every poll before consuming
            // their event flags. Gamepad hotplug is likewise discovered here.
            self.ensure_keyboard_mouse_listener();
            self.refresh_gamepads();
            self.tracker.seconds_since_last_input(Instant::now())
        }
    }

    static MONITOR: OnceLock<UnixInputMonitor> = OnceLock::new();

    pub fn seconds_since_last_input() -> f64 {
        MONITOR
            .get_or_init(UnixInputMonitor::new)
            .seconds_since_last_input()
    }
}

#[cfg(target_os = "linux")]
pub use linux::seconds_since_last_input;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mouse_button_press_is_activity_but_release_is_not_represented() {
        let start = Instant::now();
        let tracker: ActivityTracker<&str> = ActivityTracker::new(start);
        tracker.input_activity();
        assert_eq!(
            tracker.seconds_since_last_input(start + Duration::from_secs(4)),
            0.0
        );
        assert_eq!(
            tracker.seconds_since_last_input(start + Duration::from_secs(6)),
            2.0
        );
    }

    #[test]
    fn held_key_is_activity_without_repeated_presses() {
        let start = Instant::now();
        let tracker = ActivityTracker::new(start);
        tracker.key_press("key", start);
        assert_eq!(
            tracker.seconds_since_last_input(start + Duration::from_secs(1)),
            0.0
        );
        // Even though the first poll consumed the press event, the key is held.
        assert_eq!(
            tracker.seconds_since_last_input(start + Duration::from_secs(30)),
            0.0
        );
    }

    #[test]
    fn key_release_allows_idle_time_to_accumulate() {
        let start = Instant::now();
        let tracker = ActivityTracker::new(start);
        tracker.key_press("key", start);
        tracker.key_release(&"key");
        assert_eq!(
            tracker.seconds_since_last_input(start + Duration::from_secs(1)),
            0.0
        );
        assert_eq!(
            tracker.seconds_since_last_input(start + Duration::from_secs(6)),
            5.0
        );
    }

    #[test]
    fn stale_missed_release_expires_after_five_minutes() {
        let start = Instant::now();
        let tracker = ActivityTracker::new(start);
        tracker.key_press("key", start);
        assert_eq!(tracker.seconds_since_last_input(start), 0.0);
        assert_eq!(
            tracker.seconds_since_last_input(start + HELD_KEY_MAX_AGE + Duration::from_secs(1)),
            301.0
        );
    }

    #[test]
    fn repeated_press_refreshes_stale_cutoff() {
        let start = Instant::now();
        let tracker = ActivityTracker::new(start);
        tracker.key_press("key", start);
        tracker.key_press("key", start + Duration::from_secs(299));
        assert_eq!(
            tracker.seconds_since_last_input(start + Duration::from_secs(300)),
            0.0
        );
    }

    #[test]
    fn listener_restart_clears_events_and_reanchors_activity() {
        let start = Instant::now();
        let tracker = ActivityTracker::new(start);
        tracker.key_press("key", start);
        tracker.reset_after_listener_restart(start + Duration::from_secs(10));
        assert_eq!(
            tracker.seconds_since_last_input(start + Duration::from_secs(12)),
            2.0
        );
    }
}
