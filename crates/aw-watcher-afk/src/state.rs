use chrono::{DateTime, Duration, Utc};

pub const ONE_MILLISECOND: Duration = Duration::milliseconds(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ping {
    pub afk: bool,
    pub timestamp: DateTime<Utc>,
    pub duration: Duration,
}

impl Ping {
    fn new(afk: bool, timestamp: DateTime<Utc>, duration: Duration) -> Self {
        Self {
            afk,
            timestamp,
            duration,
        }
    }
}

/// The AFK transition machine from aw-watcher-afk's `heartbeat_loop`.
///
/// It is deliberately independent of input devices and the network queue so the
/// timestamp behavior can be tested exactly. In particular, transition events
/// are emitted as a pair whose second heartbeat starts one millisecond later;
/// this keeps the server's heartbeat merge from creating out-of-order duplicate
/// events (upstream aw-watcher-afk#61).
#[derive(Debug, Clone)]
pub struct AfkStateMachine {
    timeout_seconds: f64,
    afk: bool,
    afk_start: Option<DateTime<Utc>>,
    not_afk_start: Option<DateTime<Utc>>,
}

impl AfkStateMachine {
    pub fn new(timeout_seconds: f64) -> Self {
        Self {
            timeout_seconds,
            afk: false,
            afk_start: None,
            not_afk_start: None,
        }
    }

    pub fn is_afk(&self) -> bool {
        self.afk
    }

    /// Observe one input sample at `now` and return the heartbeat pings the
    /// upstream watcher emits for that sample.
    pub fn observe(
        &mut self,
        now: DateTime<Utc>,
        seconds_since_input: f64,
        locked: bool,
    ) -> Vec<Ping> {
        let idle = duration_from_seconds(seconds_since_input);
        let mut last_input = now - idle;

        // An event starting before the not-afk event it follows cannot merge
        // into it and is stored separately. After an unlock without HID input,
        // last_input still predates the lock, so anchor on that period's start.
        if let Some(not_afk_start) = self.not_afk_start {
            if last_input < not_afk_start {
                last_input = not_afk_start;
            }
        }

        let mut pings = Vec::new();

        // Screen lock means the user is away even if HID idle time is low.
        // While locked synthetic input must not transition back to not-afk.
        if self.afk && !locked && seconds_since_input < self.timeout_seconds {
            // If the last input predates the AFK period (for example face or
            // fingerprint unlock), end the AFK period when unlock was detected.
            let afk_end = if self
                .afk_start
                .is_some_and(|afk_start| last_input <= afk_start)
            {
                now
            } else {
                last_input
            };
            self.afk_start = None;
            self.not_afk_start = Some(afk_end);
            pings.push(Ping::new(true, afk_end, Duration::zero()));
            self.afk = false;
            pings.push(Ping::new(
                false,
                afk_end + ONE_MILLISECOND,
                Duration::zero(),
            ));
        } else if !self.afk && (seconds_since_input >= self.timeout_seconds || locked) {
            // When locking triggers AFK while HID idle is below the timeout,
            // AFK starts at lock detection rather than at last_input. Pre-lock
            // unlocked idle time must not be counted as AFK.
            let lock_triggered = locked && seconds_since_input < self.timeout_seconds;
            let afk_start = if lock_triggered { now } else { last_input };
            self.afk_start = Some(afk_start);
            self.not_afk_start = None;
            let afk_duration = if lock_triggered {
                Duration::zero()
            } else {
                now.signed_duration_since(afk_start)
            };
            pings.push(Ping::new(false, afk_start, Duration::zero()));
            self.afk = true;
            pings.push(Ping::new(true, afk_start + ONE_MILLISECOND, afk_duration));
        } else if self.afk {
            // Anchor on the AFK start, not last_input: after a lock-triggered
            // transition last_input predates the lock. The +1ms is needed here
            // as well so the heartbeat extends the transition event.
            let start = self.afk_start.unwrap_or(last_input);
            pings.push(Ping::new(
                true,
                start + ONE_MILLISECOND,
                now.signed_duration_since(start),
            ));
        } else {
            // Steady-state not-afk heartbeats must not predate the not-afk
            // event emitted at not_afk_start + 1ms.
            let mut timestamp = last_input;
            if let Some(not_afk_start) = self.not_afk_start {
                let not_afk_event_timestamp = not_afk_start + ONE_MILLISECOND;
                if timestamp < not_afk_event_timestamp {
                    timestamp = not_afk_event_timestamp;
                }
            }
            pings.push(Ping::new(false, timestamp, Duration::zero()));
        }

        pings
    }
}

/// Convert the floating-point seconds used by the upstream Python watcher into
/// a chrono duration. Python's `timedelta(seconds=float)` rounds to whole
/// microseconds, and matching that precision keeps serialized timestamps 1:1
/// with the upstream watcher.
pub fn duration_from_seconds(seconds: f64) -> Duration {
    if seconds.is_nan() {
        return Duration::zero();
    }
    if seconds >= f64::INFINITY {
        return Duration::microseconds(i64::MAX);
    }
    if seconds <= f64::NEG_INFINITY {
        return Duration::microseconds(i64::MIN);
    }
    let microseconds = seconds * 1_000_000.0;
    if microseconds >= i64::MAX as f64 {
        Duration::microseconds(i64::MAX)
    } else if microseconds <= i64::MIN as f64 {
        Duration::microseconds(i64::MIN)
    } else {
        Duration::microseconds(round_half_even(microseconds) as i64)
    }
}

fn round_half_even(value: f64) -> f64 {
    let floor = value.floor();
    let fraction = value - floor;
    if fraction < 0.5 {
        floor
    } else if fraction > 0.5 {
        floor + 1.0
    } else if (floor as i64) % 2 == 0 {
        floor
    } else {
        floor + 1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    const POLL_SECONDS: i64 = 5;

    fn now_at(index: usize) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 1, 1, 12, 0, 0).unwrap()
            + Duration::seconds(POLL_SECONDS * index as i64)
    }

    fn run_samples(samples: &[(f64, bool)]) -> Vec<Ping> {
        let mut machine = AfkStateMachine::new(180.0);
        let mut calls = Vec::new();
        for (index, (idle, locked)) in samples.iter().enumerate() {
            calls.extend(machine.observe(now_at(index), *idle, *locked));
        }
        calls
    }

    fn states(calls: &[Ping]) -> Vec<bool> {
        calls.iter().map(|call| call.afk).collect()
    }

    #[test]
    fn floating_seconds_round_half_even_to_python_timedelta_microseconds() {
        assert_eq!(duration_from_seconds(0.0000005), Duration::zero());
        assert_eq!(duration_from_seconds(0.0000015), Duration::microseconds(2));
        assert_eq!(duration_from_seconds(0.0000025), Duration::microseconds(2));
        assert_eq!(
            duration_from_seconds(6.9995),
            Duration::microseconds(6_999_500)
        );
    }

    #[test]
    fn lock_below_timeout_becomes_afk_at_lock_detection() {
        let now = now_at(0);
        let calls = run_samples(&[(90.0, true)]);

        assert_eq!(states(&calls), [false, true]);
        assert_eq!(calls[0].timestamp, now);
        assert_eq!(calls[1].timestamp, now + Duration::milliseconds(1));
        assert_eq!(calls[1].duration, Duration::zero());
    }

    #[test]
    fn heartbeats_while_locked_stay_anchored_at_lock_detection() {
        let now = now_at(0);
        let calls = run_samples(&[(90.0, true), (95.0, true), (100.0, true), (0.1, true)]);

        let afk_pings: Vec<_> = calls.iter().filter(|call| call.afk).collect();
        assert_eq!(afk_pings.len(), 4);
        for call in afk_pings {
            assert_eq!(call.timestamp, now + Duration::milliseconds(1));
        }
        let durations: Vec<_> = calls
            .iter()
            .filter(|call| call.afk)
            .map(|call| call.duration)
            .collect();
        assert_eq!(
            durations,
            [
                Duration::zero(),
                Duration::seconds(5),
                Duration::seconds(10),
                Duration::seconds(15)
            ]
        );
    }

    #[test]
    fn input_while_locked_does_not_leave_afk() {
        let calls = run_samples(&[(0.5, true), (0.1, true), (0.1, true)]);
        assert_eq!(states(&calls), [false, true, true, true]);
    }

    #[test]
    fn unlock_with_input_leaves_afk() {
        let calls = run_samples(&[(0.5, true), (0.1, false)]);
        assert_eq!(states(&calls), [false, true, true, false]);
    }

    #[test]
    fn unlock_without_new_input_ends_afk_at_unlock() {
        let calls = run_samples(&[(90.0, true), (100.0, false)]);
        let unlock = now_at(1);

        assert_eq!(states(&calls), [false, true, true, false]);
        assert_eq!(calls[2].timestamp, unlock);
        assert_eq!(calls[3].timestamp, unlock + Duration::milliseconds(1));
        assert!(calls[2].timestamp > now_at(0) + Duration::milliseconds(1));
        assert!(calls[3].timestamp > now_at(0) + Duration::milliseconds(1));
    }

    #[test]
    fn steady_heartbeat_after_unlock_without_input_stays_ordered() {
        let calls = run_samples(&[(90.0, true), (100.0, false), (105.0, false)]);
        let unlock = now_at(1);

        assert_eq!(states(&calls), [false, true, true, false, false]);
        assert!(calls[4].timestamp >= unlock);
    }

    #[test]
    fn idle_timeout_after_unlock_without_input_starts_afk_at_unlock() {
        let calls = run_samples(&[(90.0, true), (100.0, false), (185.0, false)]);
        let unlock = now_at(1);

        assert_eq!(states(&calls), [false, true, true, false, false, true]);
        assert_eq!(calls[4].timestamp, unlock);
        assert_eq!(calls[5].timestamp, unlock + Duration::milliseconds(1));
        assert_eq!(calls[5].duration, Duration::seconds(5));
    }

    #[test]
    fn idle_timeout_still_starts_afk_at_last_input() {
        let calls = run_samples(&[(200.0, false)]);
        let last_input = now_at(0) - Duration::seconds(200);

        assert_eq!(states(&calls), [false, true]);
        assert_eq!(calls[0].timestamp, last_input);
        assert_eq!(calls[1].timestamp, last_input + Duration::milliseconds(1));
        assert_eq!(calls[1].duration, Duration::seconds(200));
    }

    #[test]
    fn steady_heartbeat_after_afk_timeout_return_stays_ordered() {
        let calls = run_samples(&[(200.0, false), (2.0, false), (7.0, false)]);

        assert_eq!(states(&calls), [false, true, true, false, false]);
        let not_afk_event_timestamp = calls[3].timestamp;
        assert!(calls[4].timestamp >= not_afk_event_timestamp);
    }

    #[test]
    fn steady_heartbeat_sub_millisecond_after_return_stays_ordered() {
        let calls = run_samples(&[(200.0, false), (2.0, false), (6.9995, false)]);
        let expected = now_at(0) + Duration::seconds(3) + Duration::milliseconds(1);

        assert_eq!(states(&calls), [false, true, true, false, false]);
        let not_afk_event_timestamp = calls[3].timestamp;
        assert_eq!(not_afk_event_timestamp, expected);
        assert!(calls[4].timestamp >= not_afk_event_timestamp);
    }
}
