use serde_json::{Map, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowErrorKind {
    /// Upstream `FatalError`: polling cannot usefully continue.
    Fatal,
    /// X11 display-connection or authorisation failure, which upstream backs
    /// off separately from ordinary per-window errors.
    XConnection,
    /// Ordinary recoverable polling failure.
    Transient,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowProbeError {
    pub kind: WindowErrorKind,
    pub message: String,
}

impl WindowProbeError {
    pub fn new(kind: WindowErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    pub fn transient(message: impl Into<String>) -> Self {
        Self::new(WindowErrorKind::Transient, message)
    }

    pub fn fatal(message: impl Into<String>) -> Self {
        Self::new(WindowErrorKind::Fatal, message)
    }
}

impl std::fmt::Display for WindowProbeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for WindowProbeError {}

pub type WindowProbeResult = Result<Option<Map<String, Value>>, WindowProbeError>;

#[cfg(target_os = "macos")]
mod macos {
    use super::{Map, Value};
    use std::process::Command;

    const JXA_SOURCE: &str = include_str!("printAppStatus.jxa");

    const APPLESCRIPT_SOURCE: &str = r#"global frontApp, frontAppName, windowTitle

set windowTitle to ""
tell application "System Events"
    set frontApp to first application process whose frontmost is true
    set frontAppName to name of frontApp
    tell process frontAppName
        try
            tell (1st window whose value of attribute "AXMain" is true)
                set windowTitle to value of attribute "AXTitle"
            end tell
        end try
    end tell
end tell

return frontAppName & "
" & windowTitle
"#;

    fn run_osascript(language_args: &[&str], source: &str) -> Result<String, String> {
        let output = Command::new("osascript")
            .args(language_args)
            .arg("-e")
            .arg(source)
            .output()
            .map_err(|err| format!("failed to execute osascript: {err}"))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!(
                "osascript exited with {}: {}",
                output.status,
                stderr.trim()
            ));
        }
        String::from_utf8(output.stdout)
            .map_err(|err| format!("osascript output was not UTF-8: {err}"))
    }

    /// Execute the exact upstream JXA control flow through osascript. Python
    /// caches a compiled OSAKit script; spawning osascript is slower but emits
    /// the same JSON shape, including browser `url` and `incognito` fields.
    pub fn get_info_jxa() -> Result<Map<String, Value>, String> {
        let source = JXA_SOURCE
            .strip_prefix("#!/usr/bin/osascript -l JavaScript\n")
            .unwrap_or(JXA_SOURCE);
        let stdout = run_osascript(&["-l", "JavaScript"], source)?;
        let value: Value = serde_json::from_str(stdout.trim())
            .map_err(|err| format!("jxa did not return valid JSON: {err}: {stdout:?}"))?;
        value
            .as_object()
            .cloned()
            .ok_or_else(|| "jxa returned non-object JSON".to_string())
    }

    /// Execute the upstream AppleScript strategy and split its exact
    /// `app\ntitle` output contract.
    pub fn get_info_applescript() -> Result<Map<String, Value>, String> {
        let stdout = run_osascript(&[], APPLESCRIPT_SOURCE)?;
        let output = stdout.strip_suffix('\n').unwrap_or(&stdout);
        let mut lines = output.split('\n');
        let app = lines.next().unwrap_or_default();
        let title = lines.next().unwrap_or_default();
        if lines.next().is_some() {
            return Err("applescript returned extra lines".into());
        }
        let mut result = Map::new();
        result.insert("app".into(), Value::String(app.to_string()));
        result.insert("title".into(), Value::String(title.to_string()));
        Ok(result)
    }
}

#[cfg(target_os = "macos")]
pub fn get_current_window(strategy: &str) -> WindowProbeResult {
    match strategy {
        "jxa" => macos::get_info_jxa()
            .map(Some)
            .map_err(WindowProbeError::transient),
        "applescript" => macos::get_info_applescript()
            .map(Some)
            .map_err(WindowProbeError::transient),
        other => Err(WindowProbeError::fatal(format!(
            "invalid strategy '{other}'"
        ))),
    }
}

#[cfg(target_os = "linux")]
mod linux_x11 {
    use super::{Map, Value, WindowProbeError, WindowProbeResult};
    use std::sync::{Mutex, OnceLock};
    use xcb::{Xid, x};

    struct X11State {
        conn: xcb::Connection,
        root: x::Window,
        atoms: Atoms,
    }

    #[derive(Clone, Copy)]
    struct Atoms {
        active_window: x::Atom,
        net_wm_name: x::Atom,
        utf8_string: x::Atom,
    }

    fn post_connect_error(err: xcb::Error) -> WindowProbeError {
        match err {
            // Once Xlib's Display object exists, a closed connection is the
            // upstream FatalError path. Initial connection/authorisation errors
            // are classified separately when the connection is created.
            xcb::Error::Connection(_) => {
                WindowProbeError::fatal("X server closed connection, exiting")
            }
            xcb::Error::Protocol(err) => {
                WindowProbeError::transient(format!("X11 protocol error: {err:?}"))
            }
        }
    }

    fn intern(conn: &xcb::Connection, name: &[u8]) -> Result<x::Atom, WindowProbeError> {
        let cookie = conn.send_request(&x::InternAtom {
            only_if_exists: false,
            name,
        });
        conn.wait_for_reply(cookie)
            .map(|reply| reply.atom())
            .map_err(post_connect_error)
    }

    fn latin1(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| char::from(*byte)).collect()
    }

    /// Python's `bytes.decode('utf8', 'ignore')`, not Rust lossy decoding:
    /// invalid byte sequences are omitted rather than replaced with U+FFFD.
    fn utf8_ignore(bytes: &[u8]) -> String {
        let mut output = String::new();
        let mut remaining = bytes;
        while !remaining.is_empty() {
            match std::str::from_utf8(remaining) {
                Ok(valid) => {
                    output.push_str(valid);
                    break;
                }
                Err(err) => {
                    let valid_up_to = err.valid_up_to();
                    output.push_str(unsafe {
                        std::str::from_utf8_unchecked(&remaining[..valid_up_to])
                    });
                    let error_len = err.error_len().unwrap_or(1);
                    remaining = &remaining[valid_up_to + error_len..];
                }
            }
        }
        output
    }

    fn text_property(
        conn: &xcb::Connection,
        window: x::Window,
        property: x::Atom,
        property_type: x::Atom,
        utf8_string: x::Atom,
    ) -> Result<Option<String>, WindowProbeError> {
        let cookie = conn.send_request(&x::GetProperty {
            delete: false,
            window,
            property,
            r#type: property_type,
            long_offset: 0,
            long_length: 1024,
        });
        let reply = conn.wait_for_reply(cookie).map_err(post_connect_error)?;
        if reply.format() != 8 {
            return Ok(None);
        }
        let actual_type = reply.r#type();
        let bytes: &[u8] = reply.value();
        if actual_type == x::ATOM_STRING {
            Ok(Some(latin1(bytes)))
        } else if actual_type == utf8_string {
            Ok(Some(utf8_ignore(bytes)))
        } else {
            Ok(None)
        }
    }

    fn window_title(
        conn: &xcb::Connection,
        window: x::Window,
        atoms: &Atoms,
    ) -> Result<String, WindowProbeError> {
        // First exactly mirror xlib.get_window_name's UTF-8 _NET_WM_NAME path.
        match text_property(
            conn,
            window,
            atoms.net_wm_name,
            atoms.utf8_string,
            atoms.utf8_string,
        ) {
            Ok(Some(title)) => return Ok(title),
            Ok(None) => {}
            Err(err) if err.kind == super::WindowErrorKind::Fatal => return Err(err),
            Err(_) => {
                eprintln!(
                    "Unable to get window property NET_WM_NAME, got an XError exception from Xlib"
                );
            }
        }

        // Then mirror the WM_NAME/STRING fallback. A missing property or a
        // BadWindow error is upstream's "unknown", while an existing empty
        // title remains the empty string.
        match text_property(
            conn,
            window,
            x::ATOM_WM_NAME,
            x::ATOM_STRING,
            atoms.utf8_string,
        ) {
            Ok(Some(title)) => Ok(title),
            Ok(None) => Ok("unknown".to_string()),
            Err(err) if err.kind == super::WindowErrorKind::Fatal => Err(err),
            Err(_) => Ok("unknown".to_string()),
        }
    }

    fn class_from_property(value: &str) -> Option<String> {
        let mut parts = value.split('\0');
        let _instance = parts.next()?;
        let class = parts.next().unwrap_or_default();
        if class.is_empty() {
            None
        } else {
            Some(class.to_string())
        }
    }

    fn parent_window(
        conn: &xcb::Connection,
        window: x::Window,
    ) -> Result<Option<x::Window>, WindowProbeError> {
        let cookie = conn.send_request(&x::QueryTree { window });
        let reply = conn.wait_for_reply(cookie).map_err(post_connect_error)?;
        let parent = reply.parent();
        if parent.resource_id() == 0 {
            Ok(None)
        } else {
            Ok(Some(parent))
        }
    }

    fn window_class(
        conn: &xcb::Connection,
        window: x::Window,
        atoms: &Atoms,
    ) -> Result<String, WindowProbeError> {
        // Upstream recurses to the parent when WM_CLASS is absent or its class
        // half is empty. A loop guard only prevents a pathological X server
        // from hanging the watcher; normal trees terminate at the root.
        let mut current = window;
        for _ in 0..64 {
            match text_property(
                conn,
                current,
                x::ATOM_WM_CLASS,
                x::ATOM_STRING,
                atoms.utf8_string,
            ) {
                Ok(Some(value)) => {
                    if let Some(class) = class_from_property(&value) {
                        return Ok(class);
                    }
                }
                Ok(None) => {}
                Err(err) if err.kind == super::WindowErrorKind::Fatal => return Err(err),
                Err(_) => {}
            }

            match parent_window(conn, current) {
                Ok(Some(parent)) if parent != current => current = parent,
                Ok(_) => return Ok("unknown".to_string()),
                Err(err) if err.kind == super::WindowErrorKind::Fatal => return Err(err),
                Err(_) => return Ok("unknown".to_string()),
            }
        }
        Ok("unknown".to_string())
    }

    fn active_window(
        conn: &xcb::Connection,
        root: x::Window,
        active_window_atom: x::Atom,
    ) -> Result<Option<x::Window>, WindowProbeError> {
        let cookie = conn.send_request(&x::GetProperty {
            delete: false,
            window: root,
            property: active_window_atom,
            r#type: x::ATOM_ANY,
            long_offset: 0,
            long_length: 1,
        });
        let reply = conn.wait_for_reply(cookie).map_err(post_connect_error)?;
        let Some(window) = reply.value::<x::Window>().first() else {
            return Ok(None);
        };
        if window.resource_id() == 0 {
            Ok(None)
        } else {
            Ok(Some(*window))
        }
    }

    pub fn current_window() -> WindowProbeResult {
        static X11: OnceLock<Mutex<Option<X11State>>> = OnceLock::new();
        let state = X11.get_or_init(|| Mutex::new(None));
        let mut guard = state.lock().unwrap();
        if guard.is_none() {
            let (conn, screen_num) = xcb::Connection::connect(None).map_err(|err| {
                WindowProbeError::new(
                    super::WindowErrorKind::XConnection,
                    format!("cannot connect to X display: {err}"),
                )
            })?;
            let root = conn
                .get_setup()
                .roots()
                .nth(screen_num as usize)
                .map(|screen| screen.root())
                .ok_or_else(|| WindowProbeError::fatal("X connection has no default screen"))?;
            let atoms = Atoms {
                active_window: intern(&conn, b"_NET_ACTIVE_WINDOW")?,
                net_wm_name: intern(&conn, b"_NET_WM_NAME")?,
                utf8_string: intern(&conn, b"UTF8_STRING")?,
            };
            *guard = Some(X11State { conn, root, atoms });
        }
        let x11 = guard.as_mut().unwrap();
        if let Err(err) = x11.conn.has_error() {
            return Err(WindowProbeError::fatal(format!(
                "X server closed connection, exiting: {err}"
            )));
        }

        let atoms = x11.atoms;
        let current = active_window(&x11.conn, x11.root, atoms.active_window)?;
        let (app, title) = if let Some(window) = current {
            (
                window_class(&x11.conn, window, &atoms)?,
                window_title(&x11.conn, window, &atoms)?,
            )
        } else {
            ("unknown".to_string(), "unknown".to_string())
        };

        let mut result = Map::new();
        result.insert("app".into(), Value::String(app));
        result.insert("title".into(), Value::String(title));
        Ok(Some(result))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn wm_class_uses_second_nul_separated_part() {
            assert_eq!(
                class_from_property("firefox\0Firefox\0"),
                Some("Firefox".to_string())
            );
            assert_eq!(class_from_property("firefox\0\0"), None);
            assert_eq!(class_from_property("firefox"), None);
        }

        #[test]
        fn invalid_utf8_is_ignored_like_python() {
            assert_eq!(utf8_ignore(b"a\xff\xf0\x28b"), "a(b");
        }
    }
}

#[cfg(target_os = "linux")]
pub fn get_current_window(_strategy: &str) -> WindowProbeResult {
    linux_x11::current_window()
}

fn windows_executable_basename(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

fn is_windows_frame_host(app: &str) -> bool {
    app.eq_ignore_ascii_case("applicationframehost.exe")
}

#[cfg(target_os = "windows")]
mod windows_backend {
    use super::{
        Map, Value, WindowProbeResult, is_windows_frame_host, windows_executable_basename,
    };
    use windows_sys::Win32::Foundation::{CloseHandle, HWND, INVALID_HANDLE_VALUE, LPARAM};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::ProcessStatus::K32GetModuleFileNameExW;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_INFORMATION};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumChildWindows, GetForegroundWindow, GetWindowTextLengthW, GetWindowTextW,
        GetWindowThreadProcessId,
    };

    fn wide_string(units: &[u16]) -> String {
        let end = units
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(units.len());
        String::from_utf16_lossy(&units[..end])
    }

    fn process_id(hwnd: HWND) -> u32 {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        pid
    }

    fn process_path(hwnd: HWND) -> Option<String> {
        let pid = process_id(hwnd);
        if pid == 0 {
            return None;
        }
        // Upstream uses PROCESS_QUERY_INFORMATION (0x0400), not the newer
        // limited-information right, so elevated-process failure behavior is the
        // same before the executable-name fallback is consulted.
        let process = unsafe { OpenProcess(PROCESS_QUERY_INFORMATION, 0, pid) };
        if process.is_null() {
            return None;
        }
        let mut buffer = vec![0u16; 32_768];
        let len = unsafe {
            K32GetModuleFileNameExW(
                process,
                std::ptr::null_mut(),
                buffer.as_mut_ptr(),
                buffer.len() as u32,
            )
        };
        unsafe { CloseHandle(process) };
        if len == 0 {
            None
        } else {
            Some(wide_string(&buffer[..len as usize]))
        }
    }

    fn app_name_direct(hwnd: HWND) -> Option<String> {
        process_path(hwnd).map(|path| windows_executable_basename(&path).to_string())
    }

    /// Behavior-level replacement for upstream's WMI executable-name fallback.
    /// The process snapshot exposes the same image basename for elevated
    /// processes without requiring COM/WMI initialization in the polling loop.
    fn app_name_fallback(hwnd: HWND) -> Option<String> {
        let pid = process_id(hwnd);
        if pid == 0 {
            return None;
        }
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
            return None;
        }
        let mut entry = PROCESSENTRY32W::default();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut found = None;
        if unsafe { Process32FirstW(snapshot, &mut entry) } != 0 {
            loop {
                if entry.th32ProcessID == pid {
                    found = Some(wide_string(&entry.szExeFile));
                    break;
                }
                if unsafe { Process32NextW(snapshot, &mut entry) } == 0 {
                    break;
                }
            }
        }
        unsafe { CloseHandle(snapshot) };
        found
    }

    struct UwpEnumState {
        host_pid: u32,
        child: HWND,
    }

    unsafe extern "system" fn collect_uwp_child(hwnd: HWND, lparam: LPARAM) -> i32 {
        let state = unsafe { &mut *(lparam as *mut UwpEnumState) };
        if process_id(hwnd) != state.host_pid {
            state.child = hwnd;
            0
        } else {
            1
        }
    }

    fn uwp_app_window(hwnd: HWND) -> Option<HWND> {
        let mut state = UwpEnumState {
            host_pid: process_id(hwnd),
            child: std::ptr::null_mut(),
        };
        unsafe {
            EnumChildWindows(
                hwnd,
                Some(collect_uwp_child),
                &mut state as *mut UwpEnumState as LPARAM,
            )
        };
        (!state.child.is_null()).then_some(state.child)
    }

    fn window_title(hwnd: HWND) -> String {
        let len = unsafe { GetWindowTextLengthW(hwnd) };
        if len <= 0 {
            return String::new();
        }
        // GetWindowTextW copies at most len+1 UTF-16 units. This avoids the
        // active-win-pos-rs fixed 255-unit cap while preserving an actually
        // empty title as empty rather than upstream's missing-title unknown.
        let mut buffer = vec![0u16; len as usize + 1];
        let copied = unsafe { GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32) };
        if copied <= 0 {
            String::new()
        } else {
            wide_string(&buffer[..copied as usize])
        }
    }

    pub fn current_window() -> WindowProbeResult {
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.is_null() {
            return Ok(None);
        }
        let mut app = app_name_direct(hwnd).or_else(|| app_name_fallback(hwnd));
        if app.as_deref().is_some_and(is_windows_frame_host) {
            if let Some(child) = uwp_app_window(hwnd) {
                if let Some(child_app) = app_name_direct(child) {
                    app = Some(child_app);
                }
            }
        }
        let title = window_title(hwnd);
        let mut result = Map::new();
        result.insert(
            "app".into(),
            Value::String(app.unwrap_or_else(|| "unknown".into())),
        );
        result.insert("title".into(), Value::String(title));
        Ok(Some(result))
    }
}

#[cfg(target_os = "windows")]
pub fn get_current_window(_strategy: &str) -> WindowProbeResult {
    windows_backend::current_window()
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
pub fn get_current_window(_strategy: &str) -> WindowProbeResult {
    Err(WindowProbeError::fatal(format!(
        "Unknown platform: {}",
        std::env::consts::OS
    )))
}

#[cfg(test)]
mod tests {
    #[test]
    fn windows_executable_basename_uses_native_separators() {
        assert_eq!(
            super::windows_executable_basename(r"C:\Apps\Sub Dir\Example.EXE"),
            "Example.EXE"
        );
        assert_eq!(
            super::windows_executable_basename(r"\\server\share\Tool.exe"),
            "Tool.exe"
        );
        assert_eq!(super::windows_executable_basename("plain.exe"), "plain.exe");
    }

    #[test]
    fn frame_host_match_is_ascii_case_insensitive() {
        assert!(super::is_windows_frame_host("ApplicationFrameHost.exe"));
        assert!(super::is_windows_frame_host("applicationframehost.exe"));
        assert!(!super::is_windows_frame_host("explorer.exe"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn invalid_macos_strategy_is_an_error() {
        assert!(super::get_current_window("swift").is_err());
    }
}
