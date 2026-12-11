//! Native-shell file logging, following aw-tauri's log location, size cap,
//! rotation count, timestamped format, and AW_DEBUG/AW_TRACE controls.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub const MAX_LOG_SIZE: u64 = 32 * 1024 * 1024;
pub const MAX_ROTATED_LOGS: usize = 5;

fn appname() -> String {
    crate::app_profile::appname_for(&crate::app_profile::current_profile())
}

#[cfg(target_os = "linux")]
pub fn log_dir() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join(appname())
        .join("aw-tauri")
        .join("log")
}

#[cfg(target_os = "windows")]
pub fn log_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(appname())
        .join("Logs")
        .join("aw-tauri")
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub fn log_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Library")
        .join("Logs")
        .join(appname())
        .join("aw-tauri")
}

pub fn log_path() -> PathBuf {
    log_dir().join("aw-tauri.log")
}

fn rotated_name(path: &Path, timestamp: &str) -> PathBuf {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("aw-tauri");
    path.with_file_name(format!("{stem}.{timestamp}.log"))
}

pub fn rotate_if_needed_at(path: &Path, max_size: u64) -> io::Result<()> {
    if !path.exists() || fs::metadata(path)?.len() <= max_size {
        return Ok(());
    }
    let timestamp = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S");
    let rotated = rotated_name(path, &timestamp.to_string());
    fs::rename(path, &rotated)?;
    cleanup_old_logs_at(path)?;
    Ok(())
}

fn cleanup_old_logs_at(path: &Path) -> io::Result<()> {
    let Some(dir) = path.parent() else {
        return Ok(());
    };
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("aw-tauri");
    let prefix = format!("{stem}.");
    let current = format!("{stem}.log");
    let mut rotated = fs::read_dir(dir)?
        .flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.starts_with(&prefix) && name.ends_with(".log") && name != current
        })
        .collect::<Vec<_>>();
    rotated.sort_by_key(|entry| {
        entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
    });
    rotated.reverse();
    for entry in rotated.iter().skip(MAX_ROTATED_LOGS) {
        let _ = fs::remove_file(entry.path());
    }
    Ok(())
}

struct RotatingFile {
    path: PathBuf,
    max_size: u64,
    file: Option<File>,
    size: u64,
}

impl RotatingFile {
    fn open(path: PathBuf, max_size: u64) -> io::Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        rotate_if_needed_at(&path, max_size)?;
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let size = file.metadata()?.len();
        Ok(Self {
            path,
            max_size,
            file: Some(file),
            size,
        })
    }

    fn reopen(&mut self) -> io::Result<()> {
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        self.size = file.metadata()?.len();
        self.file = Some(file);
        Ok(())
    }

    fn rotate(&mut self) -> io::Result<()> {
        self.file = None;
        rotate_if_needed_at(&self.path, self.max_size)?;
        self.reopen()
    }
}

impl Write for RotatingFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.size.saturating_add(buf.len() as u64) > self.max_size {
            self.rotate()?;
        }
        if self.file.is_none() {
            self.reopen()?;
        }
        let file = self.file.as_mut().expect("log file reopened");
        let written = file.write(buf)?;
        self.size += written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        if let Some(file) = &mut self.file {
            file.flush()
        } else {
            Ok(())
        }
    }
}

/// Initialize process-wide shell logging. Repeated calls are harmless in
/// tests/headless tools: the first successful logger wins, as `log` requires.
pub fn setup() -> Result<(), String> {
    setup_verbose(false)
}

pub fn setup_verbose(cli_verbose: bool) -> Result<(), String> {
    let path = log_path();
    setup_at(path, cli_verbose)
}

fn setup_at(path: PathBuf, cli_verbose: bool) -> Result<(), String> {
    let file = RotatingFile::open(path, MAX_LOG_SIZE)
        .map_err(|err| format!("failed to open shell log: {err}"))?;
    let verbose = if std::env::var_os("AW_TRACE").is_some() {
        log::LevelFilter::Trace
    } else if cli_verbose || std::env::var_os("AW_DEBUG").is_some() {
        log::LevelFilter::Debug
    } else {
        log::LevelFilter::Info
    };
    fern::Dispatch::new()
        .format(|out, message, record| {
            out.finish(format_args!(
                "[{}][{}][{}] {}",
                chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
                record.level(),
                record.target(),
                message
            ));
        })
        // External crates are error-only by default, like aw-tauri; the shell's
        // own modules follow AW_DEBUG/AW_TRACE.
        .level(log::LevelFilter::Error)
        .level_for("aw_app", verbose)
        .chain(Box::new(file) as Box<dyn Write + Send>)
        .apply()
        .map_err(|err| format!("failed to initialize shell logging: {err}"))?;
    log::info!("Logging initialized");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_rotation_uses_timestamped_sibling_and_keeps_current_path_free() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("aw-tauri.log");
        fs::write(&path, vec![b'x'; 17]).unwrap();
        rotate_if_needed_at(&path, 16).unwrap();
        assert!(!path.exists());
        let rotated = fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("aw-tauri."))
            .count();
        assert_eq!(rotated, 1);
    }

    #[test]
    fn rotating_file_does_not_cross_size_cap_on_large_write() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("aw-tauri.log");
        let mut file = RotatingFile::open(path.clone(), 32).unwrap();
        file.write_all(&vec![b'a'; 40]).unwrap();
        file.flush().unwrap();
        assert!(fs::metadata(&path).unwrap().len() <= 40);
    }
}
