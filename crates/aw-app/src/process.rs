use std::process::Command;

/// Hide the console window Windows otherwise creates when a GUI application
/// spawns a console subsystem helper. This mirrors upstream aw-tauri's
/// `CREATE_NO_WINDOW` module process creation; it is a no-op elsewhere.
pub(crate) fn hide_console_window(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = command;
}
