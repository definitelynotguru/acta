//! Platform artifact installation for verified updater downloads.
//!
//! This module is deliberately separate from update policy and transport: it
//! only runs after signature verification and still never restarts the app.
//! Restart remains an explicit central-shell action, matching aw-tauri.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::updater::{ArtifactKind, InstallMethod, VerifiedDownload};

#[derive(Debug)]
pub enum InstallError {
    Io {
        action: &'static str,
        path: PathBuf,
        message: String,
    },
    CommandFailed {
        action: &'static str,
        message: String,
    },
    InvalidArtifact(&'static str),
    NotPackaged(&'static str),
    Unsupported(&'static str),
}

impl fmt::Display for InstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io {
                action,
                path,
                message,
            } => write!(f, "failed to {action} {}: {message}", path.display()),
            Self::CommandFailed { action, message } => write!(f, "failed to {action}: {message}"),
            Self::InvalidArtifact(message) => write!(f, "invalid update artifact: {message}"),
            Self::NotPackaged(message) => write!(f, "not a self-updatable installation: {message}"),
            Self::Unsupported(message) => write!(f, "unsupported update installer: {message}"),
        }
    }
}

impl std::error::Error for InstallError {}

fn io<T>(action: &'static str, path: &Path, result: std::io::Result<T>) -> Result<T, InstallError> {
    result.map_err(|err| InstallError::Io {
        action,
        path: path.to_path_buf(),
        message: err.to_string(),
    })
}

fn command_output(action: &'static str, output: std::process::Output) -> Result<(), InstallError> {
    if output.status.success() {
        return Ok(());
    }
    Err(InstallError::CommandFailed {
        action,
        message: String::from_utf8_lossy(&output.stderr).trim().to_string(),
    })
}

pub fn is_deb_package(bytes: &[u8]) -> bool {
    bytes.starts_with(b"!<arch>\n")
}

pub fn is_rpm_package(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\xed\xab\xee\xdb")
}

/// Install a verified deb/rpm using tauri-plugin-updater's privilege chain:
/// graphical `pkexec`, then zenity/kdialog password plus `sudo -S`, then a
/// terminal `sudo` fallback. The package is first written to the first usable
/// temporary location.
pub fn install_linux_package(
    bytes: &[u8],
    artifact_kind: ArtifactKind,
    current_executable: &Path,
) -> Result<(), InstallError> {
    let (command, argument, extension) = match artifact_kind {
        ArtifactKind::LinuxDeb if is_deb_package(bytes) => ("dpkg", "-i", "deb"),
        ArtifactKind::LinuxRpm if is_rpm_package(bytes) => ("rpm", "-U", "rpm"),
        ArtifactKind::LinuxDeb | ArtifactKind::LinuxRpm => {
            return Err(InstallError::InvalidArtifact(
                "package bytes do not match the manifest artifact type",
            ));
        }
        _ => return Err(InstallError::InvalidArtifact("not a Linux system package")),
    };

    let mut locations = vec![std::env::temp_dir()];
    if let Some(cache) = dirs::cache_dir() {
        locations.push(cache);
    }
    if let Some(parent) = current_executable.parent() {
        locations.push(parent.to_path_buf());
    }

    for location in locations {
        let Ok(tempdir) = tempfile::Builder::new()
            .prefix(&format!("acta_{extension}_update"))
            .tempdir_in(&location)
        else {
            continue;
        };
        let package_path = tempdir.path().join(format!("package.{extension}"));
        if io("write", &package_path, fs::write(&package_path, bytes)).is_err() {
            continue;
        }
        return install_package_with_privileges(&package_path, command, argument);
    }

    Err(InstallError::CommandFailed {
        action: "find writable update package directory",
        message: "all temporary locations failed".into(),
    })
}

fn install_package_with_privileges(
    package_path: &Path,
    command: &str,
    argument: &str,
) -> Result<(), InstallError> {
    if let Ok(status) = Command::new("pkexec")
        .arg(command)
        .arg(argument)
        .arg(package_path)
        .status()
    {
        if status.success() {
            return Ok(());
        }
    }

    if let Ok(password) = graphical_sudo_password() {
        if install_with_sudo_password(package_path, &password, command, argument)? {
            return Ok(());
        }
    }

    let status = Command::new("sudo")
        .arg(command)
        .arg(argument)
        .arg(package_path)
        .status()
        .map_err(|err| InstallError::CommandFailed {
            action: "run sudo package installer",
            message: err.to_string(),
        })?;
    if status.success() {
        Ok(())
    } else {
        Err(InstallError::CommandFailed {
            action: "install system package",
            message: format!("package installer exited with {status}"),
        })
    }
}

fn graphical_sudo_password() -> Result<String, InstallError> {
    for (program, args) in [
        (
            "zenity",
            vec![
                "--password",
                "--title=Authentication Required",
                "--text=Enter your password to install the update:",
            ],
        ),
        (
            "kdialog",
            vec!["--password", "Enter your password to install the update:"],
        ),
    ] {
        if let Ok(output) = Command::new(program).args(args).output() {
            if output.status.success() {
                return Ok(String::from_utf8_lossy(&output.stdout).trim().to_string());
            }
        }
    }
    Err(InstallError::CommandFailed {
        action: "request graphical sudo password",
        message: "no graphical password prompt succeeded".into(),
    })
}

fn install_with_sudo_password(
    package_path: &Path,
    password: &str,
    command: &str,
    argument: &str,
) -> Result<bool, InstallError> {
    use std::io::Write;
    use std::process::Stdio;

    let mut child = Command::new("sudo")
        .arg("-S")
        .arg(command)
        .arg(argument)
        .arg(package_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| InstallError::CommandFailed {
            action: "spawn sudo package installer",
            message: err.to_string(),
        })?;
    if let Some(mut stdin) = child.stdin.take() {
        writeln!(stdin, "{password}").map_err(|err| InstallError::CommandFailed {
            action: "pass sudo password",
            message: err.to_string(),
        })?;
    }
    let status = child.wait().map_err(|err| InstallError::CommandFailed {
        action: "wait for sudo package installer",
        message: err.to_string(),
    })?;
    Ok(status.success())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowsArtifactBytes {
    Zip,
    NsisExe,
    Msi,
    Invalid,
}

pub fn windows_artifact_bytes(bytes: &[u8]) -> WindowsArtifactBytes {
    if bytes.starts_with(b"PK\x03\x04") {
        WindowsArtifactBytes::Zip
    } else if bytes.starts_with(b"MZ") {
        WindowsArtifactBytes::NsisExe
    } else if bytes.starts_with(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1") {
        WindowsArtifactBytes::Msi
    } else {
        WindowsArtifactBytes::Invalid
    }
}

#[cfg(target_os = "windows")]
mod windows_install {
    use super::{InstallError, WindowsArtifactBytes, windows_artifact_bytes};
    use std::ffi::{OsStr, OsString};
    use std::fs;
    use std::io::{Cursor, Write};
    use std::path::PathBuf;
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOW};
    use windows_sys::w;

    enum WindowsUpdaterType {
        Nsis { path: PathBuf },
        Msi { path: PathBuf },
    }

    trait PathExt {
        fn wrap_in_quotes(&self) -> Self;
    }

    impl PathExt for PathBuf {
        fn wrap_in_quotes(&self) -> Self {
            let mut path = OsString::from("\"");
            path.push(self.as_os_str());
            path.push("\"");
            PathBuf::from(path)
        }
    }

    fn encode_wide(string: impl AsRef<OsStr>) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        string
            .as_ref()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    // Adapted from tauri-plugin-updater, itself adapted from Rust's Windows
    // argument escaping. `/` additionally forces quoting because NSIS treats
    // it as the start of an installer flag.
    fn escape_nsis_current_exe_arg(arg: impl AsRef<OsStr>) -> OsString {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        let arg = arg.as_ref();
        let mut cmd: Vec<u16> = Vec::new();
        let quote = arg
            .as_encoded_bytes()
            .iter()
            .any(|c| *c == b' ' || *c == b'\t' || *c == b'/')
            || arg.is_empty();
        if quote {
            cmd.push('"' as u16);
        }
        let mut backslashes = 0usize;
        for x in arg.encode_wide() {
            if x == '\\' as u16 {
                backslashes += 1;
            } else {
                if x == '"' as u16 {
                    cmd.extend((0..=backslashes).map(|_| '\\' as u16));
                }
                backslashes = 0;
            }
            cmd.push(x);
        }
        if quote {
            cmd.extend((0..backslashes).map(|_| '\\' as u16));
            cmd.push('"' as u16);
        }
        OsString::from_wide(&cmd)
    }

    fn escape_msi_property_arg(arg: impl AsRef<OsStr>) -> String {
        let mut arg = arg.as_ref().to_string_lossy().to_string();
        if arg.is_empty() {
            return "\"\"\"\"".to_string();
        }
        if !arg.contains(' ') && !arg.contains('"') {
            return arg;
        }
        if arg.contains('"') {
            arg = arg.replace('"', r#""""""#);
        }
        if arg.starts_with('-') {
            if let Some((a1, a2)) = arg.split_once('=') {
                format!("{a1}=\"\"{a2}\"\"")
            } else {
                format!("\"\"{arg}\"\"")
            }
        } else {
            format!("\"\"{arg}\"\"")
        }
    }

    fn io_error(action: &'static str, err: impl std::fmt::Display) -> InstallError {
        InstallError::CommandFailed {
            action,
            message: err.to_string(),
        }
    }

    fn make_temp_dir() -> Result<PathBuf, InstallError> {
        Ok(tempfile::Builder::new()
            .prefix("acta-updater-")
            .tempdir()
            .map_err(|err| io_error("create Windows updater directory", err))?
            .keep())
    }

    fn write_to_temp(bytes: &[u8], extension: &str) -> Result<PathBuf, InstallError> {
        let temp_dir = make_temp_dir()?;
        let path = temp_dir.join(format!("acta-installer{extension}"));
        let mut file = fs::File::create(&path)
            .map_err(|err| io_error("create Windows installer file", err))?;
        file.write_all(bytes)
            .map_err(|err| io_error("write Windows installer file", err))?;
        Ok(path)
    }

    fn extract_zip(bytes: &[u8]) -> Result<WindowsUpdaterType, InstallError> {
        let temp_dir = make_temp_dir()?;
        let mut extractor = zip::ZipArchive::new(Cursor::new(bytes))
            .map_err(|err| io_error("read Windows installer zip", err))?;
        extractor
            .extract(&temp_dir)
            .map_err(|err| io_error("extract Windows installer zip", err))?;
        for entry in fs::read_dir(&temp_dir)
            .map_err(|err| io_error("read extracted Windows installer directory", err))?
        {
            let path = entry
                .map_err(|err| io_error("read extracted Windows installer entry", err))?
                .path();
            match path.extension().and_then(OsStr::to_str) {
                Some("exe") => return Ok(WindowsUpdaterType::Nsis { path }),
                Some("msi") => {
                    return Ok(WindowsUpdaterType::Msi {
                        path: path.wrap_in_quotes(),
                    });
                }
                _ => {}
            }
        }
        Err(InstallError::InvalidArtifact(
            "Windows zip contains no .exe or .msi installer",
        ))
    }

    fn extract(bytes: &[u8]) -> Result<WindowsUpdaterType, InstallError> {
        match windows_artifact_bytes(bytes) {
            WindowsArtifactBytes::Zip => extract_zip(bytes),
            WindowsArtifactBytes::NsisExe => Ok(WindowsUpdaterType::Nsis {
                path: write_to_temp(bytes, ".exe")?,
            }),
            WindowsArtifactBytes::Msi => Ok(WindowsUpdaterType::Msi {
                path: write_to_temp(bytes, ".msi")?.wrap_in_quotes(),
            }),
            WindowsArtifactBytes::Invalid => Err(InstallError::InvalidArtifact(
                "Windows artifact is not a zip, exe, or msi",
            )),
        }
    }

    fn updater_parameters(updater_type: &WindowsUpdaterType) -> OsString {
        let current_args = std::env::args_os().skip(1).collect::<Vec<_>>();
        match updater_type {
            WindowsUpdaterType::Nsis { .. } => {
                let mut installer_args: Vec<&OsStr> = vec![OsStr::new("/P"), OsStr::new("/UPDATE")];
                let escaped_args = current_args
                    .iter()
                    .map(escape_nsis_current_exe_arg)
                    .collect::<Vec<_>>();
                installer_args.push(OsStr::new("/R"));
                installer_args.push(OsStr::new("/ARGS"));
                installer_args.extend(escaped_args.iter().map(OsString::as_os_str));
                installer_args.join(OsStr::new(" "))
            }
            WindowsUpdaterType::Msi { path, .. } => {
                let launch_args = format!(
                    "LAUNCHAPPARGS=\"{}\"",
                    current_args
                        .iter()
                        .map(escape_msi_property_arg)
                        .collect::<Vec<_>>()
                        .join(" ")
                );
                let installer_args: Vec<&OsStr> = vec![
                    OsStr::new("/i"),
                    path.as_os_str(),
                    OsStr::new("/passive"),
                    OsStr::new("/promptrestart"),
                    OsStr::new("AUTOLAUNCHAPP=True"),
                    OsStr::new(&launch_args),
                ];
                installer_args.join(OsStr::new(" "))
            }
        }
    }

    #[allow(unsafe_code)]
    pub fn install(bytes: &[u8]) -> Result<(), InstallError> {
        let updater_type = extract(bytes)?;
        let file = match &updater_type {
            WindowsUpdaterType::Nsis { path } => path.as_os_str().to_os_string(),
            WindowsUpdaterType::Msi { .. } => std::env::var("SYSTEMROOT").as_ref().map_or_else(
                |_| OsString::from("msiexec.exe"),
                |p| OsString::from(format!("{p}\\System32\\msiexec.exe")),
            ),
        };
        let parameters = updater_parameters(&updater_type);
        let file_wide = encode_wide(file);
        let parameters_wide = encode_wide(parameters);
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                w!("open"),
                file_wide.as_ptr(),
                parameters_wide.as_ptr(),
                std::ptr::null(),
                SW_SHOW,
            )
        };
        if result as isize <= 32 {
            return Err(io_error(
                "launch Windows installer",
                std::io::Error::last_os_error(),
            ));
        }
        // Tauri exits after successfully handing ownership to the installer:
        // the running executable must not keep the installation target open.
        std::process::exit(0);
    }
}

#[cfg(target_os = "windows")]
fn install_windows_update(bytes: &[u8]) -> Result<(), InstallError> {
    windows_install::install(bytes)
}

#[cfg(not(target_os = "windows"))]
fn install_windows_update(_bytes: &[u8]) -> Result<(), InstallError> {
    Err(InstallError::Unsupported(
        "Windows installer execution is only available on Windows",
    ))
}

pub fn install_verified_download(
    download: &VerifiedDownload,
    current_executable: &Path,
    appimage_env: Option<&Path>,
) -> Result<(), InstallError> {
    match download.install_plan.method {
        InstallMethod::ReplaceMacosAppBundle => {
            replace_macos_app_bundle(&download.bytes, current_executable)
        }
        InstallMethod::ReplaceAppImage => {
            let target = appimage_env.unwrap_or(current_executable);
            let payload = appimage_payload(&download.bytes)?;
            replace_appimage(&payload, target)
        }
        InstallMethod::RunNsisInstaller | InstallMethod::RunMsiInstaller => {
            install_windows_update(&download.bytes)
        }
        InstallMethod::SystemPackageManager => install_linux_package(
            &download.bytes,
            download.install_plan.artifact_kind,
            current_executable,
        ),
        InstallMethod::ManualOnly => Err(InstallError::Unsupported(
            "this artifact requires manual installation",
        )),
    }
}

pub fn packaged_macos_app_bundle(executable: &Path) -> Option<PathBuf> {
    let mut path = executable;
    while let Some(parent) = path.parent() {
        if parent
            .file_name()
            .is_some_and(|name| name.to_string_lossy().ends_with(".app"))
        {
            return Some(parent.to_path_buf());
        }
        path = parent;
    }
    None
}

fn find_extracted_app_bundle(root: &Path) -> Result<PathBuf, InstallError> {
    fn walk(dir: &Path, depth: usize, found: &mut Vec<PathBuf>) -> Result<(), InstallError> {
        if depth > 3 {
            return Ok(());
        }
        for entry in io("read", dir, fs::read_dir(dir))? {
            let entry = io("read", dir, entry)?;
            let path = entry.path();
            if path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().ends_with(".app"))
                && path.is_dir()
            {
                found.push(path);
                continue;
            }
            if path.is_dir() {
                walk(&path, depth + 1, found)?;
            }
        }
        Ok(())
    }
    let mut found = Vec::new();
    walk(root, 0, &mut found)?;
    match found.as_slice() {
        [bundle] => Ok(bundle.clone()),
        [] => Err(InstallError::InvalidArtifact(
            "app tarball contains no .app bundle",
        )),
        _ => Err(InstallError::InvalidArtifact(
            "app tarball contains multiple .app bundles",
        )),
    }
}

fn copy_tree(source: &Path, target: &Path) -> Result<(), InstallError> {
    let metadata = io("inspect", source, fs::symlink_metadata(source))?;
    if metadata.file_type().is_symlink() {
        #[cfg(unix)]
        {
            let destination = io("read", source, fs::read_link(source))?;
            if let Some(parent) = target.parent() {
                io("create", parent, fs::create_dir_all(parent))?;
            }
            return io(
                "create",
                target,
                std::os::unix::fs::symlink(destination, target),
            );
        }
        #[cfg(not(unix))]
        return Err(InstallError::Unsupported(
            "symlinked app bundle content is unsupported on this platform",
        ));
    }
    if metadata.is_dir() {
        io("create", target, fs::create_dir_all(target))?;
        for entry in io("read", source, fs::read_dir(source))? {
            let entry = io("read", source, entry)?;
            copy_tree(&entry.path(), &target.join(entry.file_name()))?;
        }
        return io(
            "preserve permissions on",
            target,
            fs::set_permissions(target, metadata.permissions()),
        );
    }
    if let Some(parent) = target.parent() {
        io("create", parent, fs::create_dir_all(parent))?;
    }
    io("copy", target, fs::copy(source, target))?;
    io(
        "preserve permissions on",
        target,
        fs::set_permissions(target, metadata.permissions()),
    )
}

/// Replace the currently running macOS `.app` with the bundle contained in a
/// verified `.app.tar.gz` artifact. The old bundle is restored if copying the
/// new one fails; no restart or relaunch is performed here.
pub fn replace_macos_app_bundle(bytes: &[u8], executable: &Path) -> Result<(), InstallError> {
    let target_bundle = packaged_macos_app_bundle(executable).ok_or(InstallError::NotPackaged(
        "executable is not inside a macOS .app bundle",
    ))?;
    let tempdir = tempfile::tempdir().map_err(|err| InstallError::CommandFailed {
        action: "create update extraction directory",
        message: err.to_string(),
    })?;
    let archive = tempdir.path().join("update.app.tar.gz");
    io("write", &archive, fs::write(&archive, bytes))?;
    let extracted = tempdir.path().join("extracted");
    io("create", &extracted, fs::create_dir_all(&extracted))?;
    let output = Command::new("tar")
        .arg("-xzf")
        .arg(&archive)
        .arg("-C")
        .arg(&extracted)
        .output()
        .map_err(|err| InstallError::CommandFailed {
            action: "extract update app tarball",
            message: err.to_string(),
        })?;
    command_output("extract update app tarball", output)?;
    let new_bundle = find_extracted_app_bundle(&extracted)?;

    let bundle_name = target_bundle
        .file_name()
        .ok_or(InstallError::InvalidArtifact(
            "target bundle has no filename",
        ))?;
    let parent = target_bundle
        .parent()
        .ok_or(InstallError::InvalidArtifact("target bundle has no parent"))?;
    let backup = parent.join(format!(
        ".{}.update-backup-{}",
        bundle_name.to_string_lossy(),
        std::process::id()
    ));
    if backup.exists() {
        io("remove", &backup, fs::remove_dir_all(&backup))?;
    }
    io("move", &target_bundle, fs::rename(&target_bundle, &backup))?;
    if let Err(error) = copy_tree(&new_bundle, &target_bundle) {
        if target_bundle.exists() {
            let _ = fs::remove_dir_all(&target_bundle);
        }
        let _ = fs::rename(&backup, &target_bundle);
        return Err(error);
    }
    io("remove", &backup, fs::remove_dir_all(&backup))?;
    Ok(())
}

/// Return the executable AppImage payload. Tauri artifacts may either be the
/// raw AppImage or a `.tar.gz` containing exactly one AppImage.
pub fn appimage_payload(bytes: &[u8]) -> Result<Vec<u8>, InstallError> {
    if !bytes.starts_with(&[0x1f, 0x8b]) {
        return Ok(bytes.to_vec());
    }
    let tempdir = tempfile::tempdir().map_err(|err| InstallError::CommandFailed {
        action: "create AppImage extraction directory",
        message: err.to_string(),
    })?;
    let archive = tempdir.path().join("update.AppImage.tar.gz");
    io("write", &archive, fs::write(&archive, bytes))?;
    let extracted = tempdir.path().join("extracted");
    io("create", &extracted, fs::create_dir_all(&extracted))?;
    let output = Command::new("tar")
        .arg("-xzf")
        .arg(&archive)
        .arg("-C")
        .arg(&extracted)
        .output()
        .map_err(|err| InstallError::CommandFailed {
            action: "extract AppImage tarball",
            message: err.to_string(),
        })?;
    command_output("extract AppImage tarball", output)?;
    let mut found = Vec::new();
    for entry in io("read", &extracted, fs::read_dir(&extracted))? {
        let entry = io("read", &extracted, entry)?;
        let path = entry.path();
        if path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().ends_with(".AppImage"))
            && path.is_file()
        {
            found.push(path);
        }
    }
    match found.as_slice() {
        [path] => io("read", path, fs::read(path)),
        [] => Err(InstallError::InvalidArtifact(
            "AppImage tarball contains no .AppImage payload",
        )),
        _ => Err(InstallError::InvalidArtifact(
            "AppImage tarball contains multiple .AppImage payloads",
        )),
    }
}

/// Atomically replace an AppImage path with verified bytes. The replacement is
/// first written as a sibling temporary file so a partial download/install
/// never leaves a truncated executable at the target path.
pub fn replace_appimage(bytes: &[u8], target: &Path) -> Result<(), InstallError> {
    if target.as_os_str().is_empty() {
        return Err(InstallError::NotPackaged("empty AppImage path"));
    }
    let parent = target
        .parent()
        .ok_or(InstallError::InvalidArtifact("AppImage has no parent"))?;
    let temporary = parent.join(format!(
        ".{}.update-part-{}",
        target
            .file_name()
            .map(|name| name.to_string_lossy())
            .unwrap_or_else(|| "appimage".into()),
        std::process::id()
    ));
    io("write", &temporary, fs::write(&temporary, bytes))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(target)
            .map(|metadata| metadata.permissions().mode() & 0o777)
            .unwrap_or(0o755);
        let mode = if mode & 0o111 == 0 { 0o755 } else { mode };
        io(
            "mark executable",
            &temporary,
            fs::set_permissions(&temporary, fs::Permissions::from_mode(mode)),
        )?;
    }
    if let Err(error) = io("replace", target, fs::rename(&temporary, target)) {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detects_packaged_macos_executable() {
        assert_eq!(
            packaged_macos_app_bundle(Path::new("/Applications/Acta.app/Contents/MacOS/aw-app")),
            Some(PathBuf::from("/Applications/Acta.app"))
        );
        assert_eq!(packaged_macos_app_bundle(Path::new("/tmp/aw-app")), None);
    }

    #[test]
    fn appimage_replacement_is_exact_and_executable() {
        let tempdir = tempfile::tempdir().unwrap();
        let target = tempdir.path().join("Acta.AppImage");
        fs::write(&target, b"old").unwrap();
        replace_appimage(b"new-appimage", &target).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new-appimage");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&target).unwrap().permissions().mode() & 0o111,
                0o111
            );
        }
    }

    #[test]
    #[cfg(unix)]
    fn appimage_replacement_preserves_executable_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let tempdir = tempfile::tempdir().unwrap();
        let target = tempdir.path().join("Acta.AppImage");
        fs::write(&target, b"old").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o751)).unwrap();
        replace_appimage(b"new-appimage", &target).unwrap();
        assert_eq!(
            fs::metadata(&target).unwrap().permissions().mode() & 0o777,
            0o751
        );
    }

    #[test]
    fn macos_replacement_swaps_verified_bundle_contents() {
        let tempdir = tempfile::tempdir().unwrap();
        let install_root = tempdir.path().join("install");
        let target_bundle = install_root.join("Acta.app");
        let target_exe = target_bundle.join("Contents/MacOS/aw-app");
        fs::create_dir_all(target_exe.parent().unwrap()).unwrap();
        fs::write(&target_exe, b"old").unwrap();

        let fixture_root = tempdir.path().join("fixture");
        let fixture_exe = fixture_root.join("Acta.app/Contents/MacOS/aw-app");
        fs::create_dir_all(fixture_exe.parent().unwrap()).unwrap();
        fs::write(&fixture_exe, b"new").unwrap();
        let archive = tempdir.path().join("update.tar.gz");
        let status = Command::new("tar")
            .arg("-czf")
            .arg(&archive)
            .arg("-C")
            .arg(&fixture_root)
            .arg("Acta.app")
            .status()
            .unwrap();
        assert!(status.success());

        replace_macos_app_bundle(&fs::read(&archive).unwrap(), &target_exe).unwrap();
        assert_eq!(fs::read(&target_exe).unwrap(), b"new");
        assert_eq!(
            fs::read_dir(&install_root)
                .unwrap()
                .filter_map(Result::ok)
                .filter(|entry| entry
                    .file_name()
                    .to_string_lossy()
                    .contains("update-backup"))
                .count(),
            0
        );
    }

    #[test]
    fn linux_package_magic_matches_tauri_validation() {
        assert!(is_deb_package(b"!<arch>\ndebian-binary"));
        assert!(!is_deb_package(b"not-a-deb"));
        assert!(is_rpm_package(b"\xed\xab\xee\xdbrest"));
        assert!(!is_rpm_package(b"not-an-rpm"));
    }

    #[test]
    fn windows_artifact_magic_distinguishes_zip_nsis_and_msi() {
        assert_eq!(
            windows_artifact_bytes(b"PK\x03\x04rest"),
            WindowsArtifactBytes::Zip
        );
        assert_eq!(
            windows_artifact_bytes(b"MZrest"),
            WindowsArtifactBytes::NsisExe
        );
        assert_eq!(
            windows_artifact_bytes(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1rest"),
            WindowsArtifactBytes::Msi
        );
        assert_eq!(
            windows_artifact_bytes(b"unknown"),
            WindowsArtifactBytes::Invalid
        );
    }

    #[test]
    fn linux_package_rejects_mismatched_bytes_before_installing() {
        let error = install_linux_package(
            b"not-a-deb",
            ArtifactKind::LinuxDeb,
            Path::new("/tmp/aw-app"),
        )
        .unwrap_err();
        assert!(matches!(error, InstallError::InvalidArtifact(_)));
    }

    #[test]
    fn appimage_tarball_extracts_single_payload() {
        let tempdir = tempfile::tempdir().unwrap();
        let fixture_root = tempdir.path().join("fixture");
        fs::create_dir_all(&fixture_root).unwrap();
        fs::write(fixture_root.join("Acta.AppImage"), b"packaged-appimage").unwrap();
        let archive = tempdir.path().join("update-appimage.tar.gz");
        let status = Command::new("tar")
            .arg("-czf")
            .arg(&archive)
            .arg("-C")
            .arg(&fixture_root)
            .arg("Acta.AppImage")
            .status()
            .unwrap();
        assert!(status.success());
        assert_eq!(
            appimage_payload(&fs::read(&archive).unwrap()).unwrap(),
            b"packaged-appimage"
        );
    }
}
