//! Platform artifact installation for verified updater downloads.
//!
//! This module is deliberately separate from update policy and transport: it
//! only runs after signature verification and still never restarts the app.
//! Restart remains an explicit central-shell action, matching aw-tauri.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::updater::{InstallMethod, VerifiedDownload};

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
        InstallMethod::RunNsisInstaller => Err(InstallError::Unsupported(
            "Windows NSIS installer execution is not implemented",
        )),
        InstallMethod::RunMsiInstaller => Err(InstallError::Unsupported(
            "Windows MSI installer execution is not implemented",
        )),
        InstallMethod::SystemPackageManager => Err(InstallError::Unsupported(
            "Linux system package installation is not implemented",
        )),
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
        io(
            "mark executable",
            &temporary,
            fs::set_permissions(&temporary, fs::Permissions::from_mode(0o755)),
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
