use serde_json::{Map, Value};
use std::sync::Mutex;

/// Backend-independent input event fed into the aggregator.
///
/// Only event classes and key identities are represented here. The text produced
/// by a key is deliberately absent: aw-watcher-input counts activity and is not
/// a keylogger.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum InputEvent {
    KeyPress,
    KeyRelease,
    MouseMove {
        x: f64,
        y: f64,
        /// Whether the source platform reports pointer coordinates as
        /// floating-point values (true on macOS, false on X11/Windows).
        floating_coordinates: bool,
    },
    ButtonPress,
    Wheel {
        delta_x: i64,
        delta_y: i64,
    },
}

/// The exact data shape stored in the `os.hid.input` bucket.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct InputData {
    pub presses: u64,
    pub clicks: u64,
    pub delta_x: f64,
    pub delta_y: f64,
    pub scroll_x: u64,
    pub scroll_y: u64,
    /// Whether deltaX/deltaY have entered Python's float representation.
    /// They start each window as integer zero and become floating-point when
    /// a floating-coordinate platform processes mouse movement.
    pub mouse_deltas_are_floats: bool,
}

fn insert_distance(data: &mut Map<String, Value>, key: &str, value: f64, floating: bool) {
    // Preserve Python's int/float distinction. X11 and Windows coordinates
    // are ints, while macOS CGPoint coordinates are floats even when integral.
    if floating || value.fract() != 0.0 {
        data.insert(key.into(), Value::from(value));
    } else {
        data.insert(key.into(), Value::from(value as u64));
    }
}

impl InputData {
    pub fn is_all_zero(&self) -> bool {
        // Python checks `v == 0`, where integer zero and floating-point zero
        // compare equal. The representation marker is therefore deliberately
        // ignored here.
        self.presses == 0
            && self.clicks == 0
            && self.delta_x == 0.0
            && self.delta_y == 0.0
            && self.scroll_x == 0
            && self.scroll_y == 0
    }

    pub fn to_json(self) -> Map<String, Value> {
        let mut data = Map::new();
        data.insert("presses".into(), self.presses.into());
        data.insert("clicks".into(), self.clicks.into());
        insert_distance(
            &mut data,
            "deltaX",
            self.delta_x,
            self.mouse_deltas_are_floats,
        );
        insert_distance(
            &mut data,
            "deltaY",
            self.delta_y,
            self.mouse_deltas_are_floats,
        );
        data.insert("scrollX".into(), self.scroll_x.into());
        data.insert("scrollY".into(), self.scroll_y.into());
        data
    }
}

#[derive(Default)]
struct InputState {
    data: InputData,
    mouse_position: Option<(f64, f64)>,
}

/// Thread-safe aggregation equivalent to aw-watcher-afk's KeyboardListener and
/// MouseListener at the revision pinned by upstream aw-watcher-input's
/// poetry.lock (9f9a4fd3c51635ba362a51ac8e7bc47abd56fa05).
///
/// Counting is intentionally coarse. Every key press callback counts, including
/// OS auto-repeat; releases do not count. Mouse movement contributes absolute
/// per-axis distance rather than positions; scroll contributes absolute wheel
/// distance.
pub struct InputAggregator {
    state: Mutex<InputState>,
}

impl Default for InputAggregator {
    fn default() -> Self {
        Self::new()
    }
}

impl InputAggregator {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(InputState::default()),
        }
    }

    pub fn record(&self, event: InputEvent) {
        let mut state = self.state.lock().unwrap();
        match event {
            InputEvent::KeyPress => {
                state.data.presses += 1;
            }
            // The pinned upstream listener explicitly ignores releases.
            InputEvent::KeyRelease => {}
            InputEvent::MouseMove {
                x,
                y,
                floating_coordinates,
            } => {
                if floating_coordinates {
                    state.data.mouse_deltas_are_floats = true;
                }
                if let Some((old_x, old_y)) = state.mouse_position {
                    state.data.delta_x += (old_x - x).abs();
                    state.data.delta_y += (old_y - y).abs();
                }
                state.mouse_position = Some((x, y));
            }
            InputEvent::ButtonPress => {
                state.data.clicks += 1;
            }
            InputEvent::Wheel { delta_x, delta_y } => {
                state.data.scroll_x += delta_x.unsigned_abs();
                state.data.scroll_y += delta_y.unsigned_abs();
            }
        }
    }

    /// Take the current window of input and reset the counters for the next
    /// polling period, matching `EventFactory.next_event()` upstream. Mouse
    /// position intentionally survives the reset so distance remains continuous.
    pub fn next_event(&self) -> InputData {
        let mut state = self.state.lock().unwrap();
        std::mem::take(&mut state.data)
    }
}

/// Upstream uses no pulsetime for periods containing input, and `poll_time +
/// 0.1` for contiguous all-zero periods so the server merges them.
pub fn heartbeat_pulsetime(data: &InputData, poll_time: f64) -> f64 {
    if data.is_all_zero() {
        poll_time + 0.1
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_counts_every_press_callback_but_not_release() {
        let input = InputAggregator::new();
        input.record(InputEvent::KeyPress);
        input.record(InputEvent::KeyPress);
        input.record(InputEvent::KeyRelease);
        input.record(InputEvent::KeyPress);

        let data = input.next_event();
        assert_eq!(data.presses, 3);
    }

    #[test]
    fn repeated_presses_count_again_after_window_reset() {
        let input = InputAggregator::new();
        input.record(InputEvent::KeyPress);
        assert_eq!(input.next_event().presses, 1);
        input.record(InputEvent::KeyPress);
        assert_eq!(input.next_event().presses, 1);
    }

    #[test]
    fn mouse_movement_accumulates_absolute_axis_distance_not_positions() {
        let input = InputAggregator::new();
        input.record(InputEvent::MouseMove {
            x: 100.0,
            y: 100.0,
            floating_coordinates: true,
        });
        input.record(InputEvent::MouseMove {
            x: 90.0,
            y: 115.0,
            floating_coordinates: true,
        });
        input.record(InputEvent::MouseMove {
            x: 110.0,
            y: 105.0,
            floating_coordinates: true,
        });

        let data = input.next_event();
        assert_eq!(data.delta_x, 30.0);
        assert_eq!(data.delta_y, 25.0);
        let json = data.to_json();
        assert!(!json.contains_key("x"));
        assert!(!json.contains_key("y"));
    }

    #[test]
    fn mouse_position_survives_window_reset() {
        let input = InputAggregator::new();
        input.record(InputEvent::MouseMove {
            x: 10.0,
            y: 10.0,
            floating_coordinates: true,
        });
        assert_eq!(input.next_event().delta_x, 0.0);
        input.record(InputEvent::MouseMove {
            x: 15.0,
            y: 7.0,
            floating_coordinates: true,
        });
        let data = input.next_event();
        assert_eq!(data.delta_x, 5.0);
        assert_eq!(data.delta_y, 3.0);
    }

    #[test]
    fn clicks_and_scrolls_use_presses_and_absolute_distance() {
        let input = InputAggregator::new();
        input.record(InputEvent::ButtonPress);
        input.record(InputEvent::Wheel {
            delta_x: -2,
            delta_y: 3,
        });
        input.record(InputEvent::Wheel {
            delta_x: 1,
            delta_y: -4,
        });

        let data = input.next_event();
        assert_eq!(data.clicks, 1);
        assert_eq!(data.scroll_x, 3);
        assert_eq!(data.scroll_y, 7);
    }

    #[test]
    fn json_shape_matches_upstream_bucket_data() {
        let data = InputData {
            presses: 2,
            clicks: 1,
            delta_x: 30.0,
            delta_y: 25.0,
            scroll_x: 3,
            scroll_y: 7,
            mouse_deltas_are_floats: true,
        }
        .to_json();
        assert_eq!(data["presses"], Value::from(2));
        assert_eq!(data["clicks"], Value::from(1));
        assert_eq!(data["deltaX"], Value::from(30.0));
        assert_eq!(data["deltaY"], Value::from(25.0));
        assert_eq!(data["scrollX"], Value::from(3));
        assert_eq!(data["scrollY"], Value::from(7));
        assert_eq!(data.len(), 6);
    }

    #[test]
    fn zero_mouse_distance_still_counts_as_no_input_like_python() {
        let input = InputAggregator::new();
        input.record(InputEvent::MouseMove {
            x: 10.0,
            y: 10.0,
            floating_coordinates: true,
        });
        let data = input.next_event();
        assert!(data.mouse_deltas_are_floats);
        assert!(data.is_all_zero());
        assert_eq!(heartbeat_pulsetime(&data, 5.0), 5.1);
    }

    #[test]
    fn integer_coordinate_platforms_keep_integral_distance_json() {
        let input = InputAggregator::new();
        input.record(InputEvent::MouseMove {
            x: 10.0,
            y: 10.0,
            floating_coordinates: false,
        });
        input.record(InputEvent::MouseMove {
            x: 15.0,
            y: 7.0,
            floating_coordinates: false,
        });
        let json = input.next_event().to_json();
        assert_eq!(json["deltaX"], Value::from(5));
        assert_eq!(json["deltaY"], Value::from(3));
    }

    #[test]
    fn heartbeat_decision_matches_input_presence() {
        assert_eq!(heartbeat_pulsetime(&InputData::default(), 5.0), 5.1);
        let active = InputData {
            presses: 1,
            ..InputData::default()
        };
        assert_eq!(heartbeat_pulsetime(&active, 5.0), 0.0);
    }
}
