//! Operating-system global input backends and process interruption handling.
//!
//! macOS uses the same kind of session-level CoreGraphics event tap as pynput.
//! Linux and Windows use `rdev`: Linux X11 XRecord and Windows low-level
//! keyboard/mouse hooks. The Linux backend does not support Wayland, the same
//! broad X11 limitation as pynput's Linux listener backend.

use crate::input::{InputAggregator, InputEvent};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

static INTERRUPTED: AtomicBool = AtomicBool::new(false);

pub fn interrupted() -> bool {
    INTERRUPTED.load(Ordering::SeqCst)
}

#[cfg(not(target_os = "macos"))]
fn convert_event(event_type: rdev::EventType) -> Option<InputEvent> {
    match event_type {
        // Key identity is discarded at the privacy boundary. The pinned
        // upstream listener counts every press callback and ignores releases.
        rdev::EventType::KeyPress(_) => Some(InputEvent::KeyPress),
        rdev::EventType::KeyRelease(_) => Some(InputEvent::KeyRelease),
        rdev::EventType::ButtonPress(_) => Some(InputEvent::ButtonPress),
        // Releases intentionally do not count, matching upstream.
        rdev::EventType::ButtonRelease(_) => None,
        rdev::EventType::MouseMove { x, y } => Some(InputEvent::MouseMove {
            x,
            y,
            floating_coordinates: false,
        }),
        rdev::EventType::Wheel { delta_x, delta_y } => Some(InputEvent::Wheel { delta_x, delta_y }),
    }
}

#[cfg(not(target_os = "macos"))]
fn listen_backend(aggregator: Arc<InputAggregator>) -> Result<(), String> {
    rdev::listen(move |event| {
        if let Some(input_event) = convert_event(event.event_type) {
            aggregator.record(input_event);
        }
    })
    .map_err(|err| format!("{err:?}"))
}

#[cfg(target_os = "macos")]
mod macos_backend {
    use super::InputEvent;
    use crate::input::InputAggregator;
    use core_foundation::base::TCFType;
    use core_foundation::mach_port::{CFMachPort, CFMachPortRef};
    use core_foundation::runloop::{CFRunLoop, kCFRunLoopCommonModes};
    use core_graphics::event::{CGEvent, CGEventFlags, CGEventType, EventField};
    use foreign_types::ForeignType;
    use objc::{class, msg_send, sel, sel_impl};
    use std::ffi::c_void;
    use std::mem::ManuallyDrop;
    use std::sync::Arc;

    // CoreGraphics has no public kCGEventSystemDefined constant because this
    // event type comes from the old NeXT/AppKit numbering. It is the value
    // behind NSEventTypeSystemDefined / NSSystemDefined.
    const SYSTEM_DEFINED_EVENT: u32 = 14;
    const SYSTEM_DEFINED_EVENT_MEDIA_KEYS_SUBTYPE: i64 = 8;

    // From hidsystem/ev_keymap.h and pynput.keyboard._darwin.Key.
    const KNOWN_MEDIA_KEYS: [i64; 7] = [0, 1, 7, 14, 16, 17, 18];

    fn media_key_event(subtype: i64, data1: i64) -> Option<InputEvent> {
        if subtype != SYSTEM_DEFINED_EVENT_MEDIA_KEYS_SUBTYPE {
            return None;
        }
        // Same bit extraction as pynput: key id in bits 16..31, press state
        // 0x0A in bits 8..15. Unknown system-defined keys do not reach the
        // upstream on_press callback because they are absent from Key.
        let key = (data1 & 0xFFFF_0000) >> 16;
        let flags = data1 & 0x0000_FFFF;
        if KNOWN_MEDIA_KEYS.contains(&key) && ((flags & 0xFF00) >> 8) == 0x0A {
            Some(InputEvent::KeyPress)
        } else {
            None
        }
    }

    #[allow(unexpected_cfgs)] // objc 0.2's msg_send/class macros use legacy cargo-clippy cfgs.
    fn ns_event_media_key(event: &CGEvent) -> Option<InputEvent> {
        // CGEvent does not expose NSEvent's subtype/data1 fields. Follow
        // pynput exactly by reifying the same event as an autoreleased NSEvent
        // and reading those two properties through the Objective-C runtime.
        let sys_event: *mut objc::runtime::Object =
            unsafe { msg_send![class!(NSEvent), eventWithCGEvent: event.as_ptr()] };
        if sys_event.is_null() {
            return None;
        }
        let subtype: i64 = unsafe { msg_send![sys_event, subtype] };
        let data1: i64 = unsafe { msg_send![sys_event, data1] };
        media_key_event(subtype, data1)
    }

    fn modifier_mask_for_keycode(keycode: i64) -> Option<CGEventFlags> {
        match keycode {
            // macOS virtual keycodes, matching pynput's modifier mapping.
            0x37 | 0x36 => Some(CGEventFlags::CGEventFlagCommand),
            0x38 | 0x3C => Some(CGEventFlags::CGEventFlagShift),
            0x3A | 0x3D => Some(CGEventFlags::CGEventFlagAlternate),
            0x3B | 0x3E => Some(CGEventFlags::CGEventFlagControl),
            _ => None,
        }
    }

    fn convert_flags_changed(keycode: i64, flags: CGEventFlags) -> Option<InputEvent> {
        // Caps lock only produces FlagsChanged; pynput synthesizes a press and
        // release for each toggle. Since releases are not counted, one press is
        // the observable upstream behavior here.
        if keycode == 0x39 {
            return Some(InputEvent::KeyPress);
        }
        let mask = modifier_mask_for_keycode(keycode)?;
        if flags.contains(mask) {
            Some(InputEvent::KeyPress)
        } else {
            Some(InputEvent::KeyRelease)
        }
    }

    fn convert_event(event_type: u32, event: &CGEvent) -> Option<InputEvent> {
        if event_type == SYSTEM_DEFINED_EVENT {
            return ns_event_media_key(event);
        }
        if event_type == CGEventType::KeyDown as u32 {
            Some(InputEvent::KeyPress)
        } else if event_type == CGEventType::KeyUp as u32 {
            Some(InputEvent::KeyRelease)
        } else if event_type == CGEventType::FlagsChanged as u32 {
            convert_flags_changed(
                event.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE),
                event.get_flags(),
            )
        } else if event_type == CGEventType::LeftMouseDown as u32
            || event_type == CGEventType::RightMouseDown as u32
            || event_type == CGEventType::OtherMouseDown as u32
        {
            Some(InputEvent::ButtonPress)
        } else if event_type == CGEventType::LeftMouseUp as u32
            || event_type == CGEventType::RightMouseUp as u32
            || event_type == CGEventType::OtherMouseUp as u32
        {
            None
        } else if event_type == CGEventType::MouseMoved as u32
            || event_type == CGEventType::LeftMouseDragged as u32
            || event_type == CGEventType::RightMouseDragged as u32
            || event_type == CGEventType::OtherMouseDragged as u32
        {
            let point = event.location();
            Some(InputEvent::MouseMove {
                x: point.x,
                y: point.y,
                floating_coordinates: true,
            })
        } else if event_type == CGEventType::ScrollWheel as u32 {
            Some(InputEvent::Wheel {
                delta_x: event.get_integer_value_field(EventField::SCROLL_WHEEL_EVENT_DELTA_AXIS_2),
                delta_y: event.get_integer_value_field(EventField::SCROLL_WHEEL_EVENT_DELTA_AXIS_1),
            })
        } else {
            None
        }
    }

    type EventTapCallback = dyn Fn(InputEvent) + Send + 'static;
    type EventTapCallbackInternal = unsafe extern "C" fn(
        proxy: *const c_void,
        event_type: u32,
        event: *mut c_void,
        user_info: *const c_void,
    ) -> *mut c_void;

    unsafe extern "C" fn event_tap_callback(
        _proxy: *const c_void,
        event_type: u32,
        event_ref: *mut c_void,
        user_info: *const c_void,
    ) -> *mut c_void {
        let callback = user_info as *const Box<EventTapCallback>;
        // Match core-graphics' callback ownership contract: wrap the event for
        // field access, then prevent the wrapper from releasing the tap-owned
        // object before returning the original event unchanged.
        let event = unsafe { CGEvent::from_ptr(event_ref as _) };
        if let Some(input_event) = convert_event(event_type, &event) {
            unsafe { (*callback)(input_event) };
        }
        ManuallyDrop::new(event).as_ptr() as *mut c_void
    }

    // NSEvent is looked up through the Objective-C runtime. Link AppKit so a
    // otherwise UI-less watcher binary still has the class available.
    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {}

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventTapCreate(
            tap: u32,
            place: u32,
            options: u32,
            events_of_interest: u64,
            callback: Option<EventTapCallbackInternal>,
            user_info: *const c_void,
        ) -> CFMachPortRef;
        fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
    }

    pub fn listen(aggregator: Arc<InputAggregator>) -> Result<(), String> {
        #[link(name = "ApplicationServices", kind = "framework")]
        unsafe extern "C" {
            fn AXIsProcessTrusted() -> bool;
        }
        // pynput emits this warning before creating its tap. The tap is still
        // attempted afterwards because TCC state can change while the process
        // is alive and because older macOS versions report imperfectly.
        if !unsafe { AXIsProcessTrusted() } {
            eprintln!(
                "WARNING:pynput._util.darwin:This process is not trusted! Input event monitoring will not be possible until it is added to accessibility clients."
            );
        }

        // pynput listens at the session event tap, not the lower-level HID tap.
        // The mask covers keyboard press/release/modifier transitions,
        // NSSystemDefined media keys, mouse buttons, drags as movement, and
        // scroll-wheel line deltas. core-graphics' safe wrapper cannot express
        // NSSystemDefined (14): its callback ABI declares CGEventType, whose
        // enum omits that value. Use the same C tap directly with a raw u32
        // event type rather than dropping media-key parity.
        let event_types = [
            CGEventType::KeyDown as u32,
            CGEventType::KeyUp as u32,
            CGEventType::FlagsChanged as u32,
            SYSTEM_DEFINED_EVENT,
            CGEventType::LeftMouseDown as u32,
            CGEventType::LeftMouseUp as u32,
            CGEventType::RightMouseDown as u32,
            CGEventType::RightMouseUp as u32,
            CGEventType::OtherMouseDown as u32,
            CGEventType::OtherMouseUp as u32,
            CGEventType::MouseMoved as u32,
            CGEventType::LeftMouseDragged as u32,
            CGEventType::RightMouseDragged as u32,
            CGEventType::OtherMouseDragged as u32,
            CGEventType::ScrollWheel as u32,
        ];
        let mask = event_types
            .iter()
            .fold(0u64, |mask, event_type| mask | (1u64 << event_type));
        let callback: Box<EventTapCallback> = Box::new(move |input_event| {
            aggregator.record(input_event);
        });
        // The C API provides no destruction hook for user_info. This one
        // allocation intentionally lives for the lifetime of the listener
        // thread/process, as the tap itself does.
        let callback_ref = Box::into_raw(Box::new(callback));
        const SESSION_EVENT_TAP: u32 = 1;
        const HEAD_INSERT_EVENT_TAP: u32 = 0;
        const LISTEN_ONLY: u32 = 1;
        let tap_ref = unsafe {
            CGEventTapCreate(
                SESSION_EVENT_TAP,
                HEAD_INSERT_EVENT_TAP,
                LISTEN_ONLY,
                mask,
                Some(event_tap_callback),
                callback_ref as *const c_void,
            )
        };
        if tap_ref.is_null() {
            unsafe {
                drop(Box::from_raw(callback_ref));
            }
            return Err("EventTapError".to_string());
        }
        let mach_port = unsafe { CFMachPort::wrap_under_create_rule(tap_ref) };

        let run_loop = CFRunLoop::get_current();
        let source = mach_port
            .create_runloop_source(0)
            .map_err(|()| "LoopSourceError".to_string())?;
        run_loop.add_source(&source, unsafe { kCFRunLoopCommonModes });
        unsafe { CGEventTapEnable(tap_ref, true) };
        CFRunLoop::run_current();
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn modifier_presses_and_releases_follow_pynput_flags() {
            assert_eq!(
                convert_flags_changed(0x38, CGEventFlags::CGEventFlagShift),
                Some(InputEvent::KeyPress)
            );
            assert_eq!(
                convert_flags_changed(0x38, CGEventFlags::empty()),
                Some(InputEvent::KeyRelease)
            );
            assert_eq!(
                convert_flags_changed(0x39, CGEventFlags::empty()),
                Some(InputEvent::KeyPress)
            );
        }

        #[test]
        fn media_key_bits_match_pynput_system_defined_events() {
            let play_press = (16 << 16) | 0x0A00;
            let play_release = (16 << 16) | 0x0B00;
            assert_eq!(
                media_key_event(SYSTEM_DEFINED_EVENT_MEDIA_KEYS_SUBTYPE, play_press),
                Some(InputEvent::KeyPress)
            );
            assert_eq!(
                media_key_event(SYSTEM_DEFINED_EVENT_MEDIA_KEYS_SUBTYPE, play_release),
                None
            );
            assert_eq!(
                media_key_event(SYSTEM_DEFINED_EVENT_MEDIA_KEYS_SUBTYPE, (99 << 16) | 0x0A00),
                None
            );
            assert_eq!(media_key_event(7, play_press), None);
        }
    }
}

#[cfg(target_os = "macos")]
fn listen_backend(aggregator: Arc<InputAggregator>) -> Result<(), String> {
    macos_backend::listen(aggregator)
}

pub struct InputListener {
    _thread: Option<JoinHandle<()>>,
    error: Arc<Mutex<Option<String>>>,
}

impl InputListener {
    pub fn start(aggregator: Arc<InputAggregator>) -> Self {
        let error = Arc::new(Mutex::new(None));
        let thread_error = Arc::clone(&error);
        let thread = thread::Builder::new()
            .name("aw-watcher-input-listener".into())
            .spawn(move || {
                if let Err(err) = listen_backend(aggregator) {
                    *thread_error.lock().unwrap() = Some(err);
                }
            })
            .ok();
        Self {
            _thread: thread,
            error,
        }
    }

    pub fn take_error(&self) -> Option<String> {
        self.error.lock().unwrap().take()
    }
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

#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    use super::*;
    use rdev::{Button, EventType};

    #[test]
    fn backend_events_convert_without_text_or_button_identity() {
        assert_eq!(
            convert_event(EventType::KeyPress(rdev::Key::KeyA)),
            Some(InputEvent::KeyPress)
        );
        assert_eq!(
            convert_event(EventType::ButtonPress(Button::Left)),
            Some(InputEvent::ButtonPress)
        );
        assert_eq!(convert_event(EventType::ButtonRelease(Button::Left)), None);
        assert_eq!(
            convert_event(EventType::MouseMove { x: 1.4, y: 2.6 }),
            Some(InputEvent::MouseMove {
                x: 1.4,
                y: 2.6,
                floating_coordinates: false,
            })
        );
        assert_eq!(
            convert_event(EventType::Wheel {
                delta_x: -1,
                delta_y: 2
            }),
            Some(InputEvent::Wheel {
                delta_x: -1,
                delta_y: 2
            })
        );
    }
}
