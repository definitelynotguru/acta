//! Operating-system input and session probes.
//!
//! The macOS implementation calls the same CoreGraphics APIs as upstream's
//! `macos.py`. The small amount of unsafe FFI is isolated here; no objects are
//! retained beyond the documented CoreFoundation ownership rules.

use std::sync::atomic::{AtomicBool, Ordering};

static INTERRUPTED: AtomicBool = AtomicBool::new(false);

pub fn interrupted() -> bool {
    INTERRUPTED.load(Ordering::SeqCst)
}

#[cfg(target_os = "macos")]
mod imp {
    use std::ffi::{CString, c_char, c_void};

    type CFAllocatorRef = *const c_void;
    type CFTypeRef = *const c_void;
    type CFDictionaryRef = *const c_void;
    type CFStringRef = *const c_void;
    type CFBooleanRef = *const c_void;
    type CFStringEncoding = u32;

    const K_CF_STRING_ENCODING_UTF8: CFStringEncoding = 0x0800_0100;
    const K_CG_EVENT_SOURCE_STATE_HID_SYSTEM_STATE: i32 = 1;
    // `#define kCGAnyInputEventType ((CGEventType)(~0))`; CGEventType is u32.
    const K_CG_ANY_INPUT_EVENT_TYPE: u32 = u32::MAX;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFAllocatorDefault: CFAllocatorRef;
        fn CFStringCreateWithCString(
            alloc: CFAllocatorRef,
            c_str: *const c_char,
            encoding: CFStringEncoding,
        ) -> CFStringRef;
        fn CFDictionaryGetValue(the_dict: CFDictionaryRef, key: *const c_void) -> *const c_void;
        fn CFBooleanGetValue(boolean: CFBooleanRef) -> bool;
        fn CFRelease(cf: CFTypeRef);
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGSessionCopyCurrentDictionary() -> CFDictionaryRef;
        fn CGEventSourceSecondsSinceLastEventType(state_id: i32, event_type: u32) -> f64;
    }

    pub fn seconds_since_last_input() -> Result<f64, String> {
        // Same call as upstream macos.py:
        // CGEventSourceSecondsSinceLastEventType(
        //     kCGEventSourceStateHIDSystemState, kCGAnyInputEventType)
        Ok(unsafe {
            CGEventSourceSecondsSinceLastEventType(
                K_CG_EVENT_SOURCE_STATE_HID_SYSTEM_STATE,
                K_CG_ANY_INPUT_EVENT_TYPE,
            )
        })
    }

    pub fn is_screen_locked() -> bool {
        // Same data source as upstream macos.py: the CGSSessionScreenIsLocked
        // key in CGSessionCopyCurrentDictionary(). The key is present only
        // while the screen is locked.
        unsafe {
            let session = CGSessionCopyCurrentDictionary();
            if session.is_null() {
                return false;
            }

            let key_cstring = CString::new("CGSSessionScreenIsLocked")
                .expect("screen-lock key contains no interior NUL");
            let key = CFStringCreateWithCString(
                kCFAllocatorDefault,
                key_cstring.as_ptr(),
                K_CF_STRING_ENCODING_UTF8,
            );
            let locked = if key.is_null() {
                false
            } else {
                let value = CFDictionaryGetValue(session, key.cast());
                let locked = !value.is_null() && CFBooleanGetValue(value.cast());
                CFRelease(key.cast());
                locked
            };
            CFRelease(session.cast());
            locked
        }
    }
}

#[cfg(target_os = "windows")]
mod imp {
    #[repr(C)]
    struct LastInputInfo {
        cb_size: u32,
        dw_time: u32,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetLastInputInfo(last_input_info: *mut LastInputInfo) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetTickCount64() -> u64;
    }

    pub fn seconds_since_last_input() -> Result<f64, String> {
        let tick_count = unsafe { GetTickCount64() };
        let mut last_input = LastInputInfo {
            cb_size: std::mem::size_of::<LastInputInfo>() as u32,
            dw_time: 0,
        };
        if unsafe { GetLastInputInfo(&mut last_input) } == 0 {
            return Err("GetLastInputInfo failed".to_string());
        }

        // GetLastInputInfo returns a wrapping 32-bit millisecond tick while
        // GetTickCount64 is monotonically 64-bit. Compare the lower 32 bits
        // exactly as upstream windows.py does.
        let tick_lower32 = tick_count & 0xffff_ffff;
        let last_input_tick = u64::from(last_input.dw_time);
        let diff_ms = if tick_lower32 >= last_input_tick {
            tick_lower32 - last_input_tick
        } else {
            (0x1_0000_0000 - last_input_tick) + tick_lower32
        };
        Ok(diff_ms as f64 / 1000.0)
    }

    pub fn is_screen_locked() -> bool {
        // Upstream has no Windows lock implementation yet.
        false
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    pub fn seconds_since_last_input() -> Result<f64, String> {
        // Upstream does not use XScreenSaver idle time here. It owns pynput
        // keyboard/mouse listeners plus optional evdev gamepad readers, treats
        // a physically held key as activity, and restarts dead listeners on
        // each poll. The monitor implements that observable contract; listener
        // startup failures are retried internally rather than terminating the
        // watcher, matching LastInputUnix.
        Ok(crate::unix_input::seconds_since_last_input())
    }

    pub fn is_screen_locked() -> bool {
        // Upstream has no Linux lock implementation yet.
        false
    }
}

#[cfg(not(any(unix, target_os = "windows")))]
mod imp {
    pub fn seconds_since_last_input() -> Result<f64, String> {
        Err(format!("unsupported platform: {}", std::env::consts::OS))
    }

    pub fn is_screen_locked() -> bool {
        false
    }
}

pub use imp::{is_screen_locked, seconds_since_last_input};

#[cfg(unix)]
pub fn parent_pid() -> u32 {
    unsafe extern "C" {
        fn getppid() -> i32;
    }
    unsafe { getppid() as u32 }
}

#[cfg(not(unix))]
pub fn parent_pid() -> u32 {
    0
}

#[cfg(unix)]
pub fn install_interrupt_handler() {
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
pub fn install_interrupt_handler() {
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

#[cfg(not(any(unix, target_os = "windows")))]
pub fn install_interrupt_handler() {}

#[cfg(test)]
mod tests {
    #[test]
    fn input_probe_is_callable_or_reports_error() {
        let result = super::seconds_since_last_input();
        if let Ok(seconds) = result {
            assert!(seconds.is_finite());
            assert!(seconds >= 0.0);
        }
    }

    #[test]
    fn screen_lock_probe_is_callable() {
        let _ = super::is_screen_locked();
    }
}
