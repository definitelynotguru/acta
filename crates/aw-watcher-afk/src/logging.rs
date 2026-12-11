use chrono::Local;
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

const MAX_LOG_BYTES: u64 = 10 * 1024 * 1024;
const LOG_BACKUPS: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Level {
    Error = 1,
    Warning = 2,
    Info = 3,
    Debug = 4,
}

impl Level {
    fn label(self) -> &'static str {
        match self {
            Level::Error => "ERROR",
            Level::Warning => "WARNING",
            Level::Info => "INFO",
            Level::Debug => "DEBUG",
        }
    }
}

struct FileState {
    file: Option<File>,
    path: PathBuf,
    len: u64,
}

pub struct Logger {
    threshold: Level,
    file: Mutex<Option<FileState>>,
}

impl Logger {
    pub fn new(verbose: bool, testing: bool) -> Self {
        let mut threshold = if verbose { Level::Debug } else { Level::Info };
        let mut invalid_level = None;
        if let Ok(level) = env::var("LOG_LEVEL") {
            threshold = match level.to_ascii_uppercase().as_str() {
                "CRITICAL" | "ERROR" => Level::Error,
                "WARNING" | "WARN" => Level::Warning,
                "INFO" => Level::Info,
                "DEBUG" => Level::Debug,
                _ => {
                    invalid_level = Some(level);
                    threshold
                }
            };
        }

        let file = create_log_file(testing).and_then(|path| {
            let file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
                .ok()?;
            let len = file.metadata().ok()?.len();
            Some(Mutex::new(Some(FileState {
                file: Some(file),
                path,
                len,
            })))
        });
        let logger = Self {
            threshold,
            file: file.unwrap_or_else(|| Mutex::new(None)),
        };
        if let Some(level) = invalid_level {
            logger.warning(&format!(
                "No logging level called {level} (as specified in env var)"
            ));
        }
        logger
    }

    pub fn error_at_line(&self, message: &str, line_number: u32) {
        self.log(Level::Error, message, line_number);
    }

    pub fn warning(&self, message: &str) {
        self.log(Level::Warning, message, 0);
    }

    pub fn info_at_line(&self, message: &str, line_number: u32) {
        self.log(Level::Info, message, line_number);
    }

    pub fn debug_at_line(&self, message: &str, line_number: u32) {
        self.log(Level::Debug, message, line_number);
    }

    fn log(&self, level: Level, message: &str, line_number: u32) {
        if level > self.threshold {
            return;
        }
        // Match aw-core's human formatter closely:
        // %(asctime)s [%(levelname)-5s]: %(message)s  (%(name)s:%(lineno)s)
        let line = format!(
            "{} [{:<5}]: {}  (aw_watcher_afk.afk:{line_number})",
            Local::now().format("%Y-%m-%d %H:%M:%S"),
            level.label(),
            message
        );
        eprintln!("{line}");
        if let Ok(mut guard) = self.file.lock() {
            if let Some(state) = guard.as_mut() {
                let bytes = line.as_bytes();
                if state.len + bytes.len() as u64 + 1 > MAX_LOG_BYTES {
                    if let Some(mut file) = state.file.take() {
                        let _ = file.flush();
                    }
                    rotate_log(&state.path);
                    state.file = OpenOptions::new()
                        .create(true)
                        .write(true)
                        .truncate(true)
                        .open(&state.path)
                        .ok();
                    state.len = 0;
                }
                if let Some(file) = state.file.as_mut() {
                    if writeln!(file, "{line}").is_ok() {
                        state.len += bytes.len() as u64 + 1;
                    }
                }
            }
        }
    }
}

fn rotate_log(path: &std::path::Path) {
    for index in (1..=LOG_BACKUPS).rev() {
        let source = if index == 1 {
            path.to_path_buf()
        } else {
            backup_path(path, index - 1)
        };
        let destination = backup_path(path, index);
        if index == LOG_BACKUPS && destination.exists() {
            let _ = fs::remove_file(&destination);
        }
        if source.exists() {
            let _ = fs::rename(source, destination);
        }
    }
}

fn backup_path(path: &std::path::Path, index: u32) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(format!(".{index}"));
    PathBuf::from(os)
}

fn activitywatch_appname() -> String {
    match env::var("AW_PROFILE") {
        Ok(profile) if !profile.is_empty() => format!("activitywatch-{profile}"),
        _ => "activitywatch".to_string(),
    }
}

fn log_root() -> Option<PathBuf> {
    let appname = activitywatch_appname();
    #[cfg(target_os = "windows")]
    {
        env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .map(|path| path.join(&appname).join(&appname).join("Logs"))
    }
    #[cfg(target_os = "macos")]
    {
        env::var_os("HOME")
            .map(PathBuf::from)
            .map(|path| path.join("Library").join("Logs").join(&appname))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        // aw-core deliberately keeps Linux logs under the cache directory for
        // backwards compatibility instead of platformdirs' newer state dir.
        if let Some(xdg_cache) = env::var_os("XDG_CACHE_HOME") {
            if !xdg_cache.is_empty() {
                return Some(PathBuf::from(xdg_cache).join(&appname).join("log"));
            }
        }
        env::var_os("HOME")
            .map(PathBuf::from)
            .map(|path| path.join(".cache").join(&appname).join("log"))
    }
    #[cfg(not(any(unix, target_os = "windows")))]
    {
        None
    }
}

fn create_log_file(testing: bool) -> Option<PathBuf> {
    let directory = log_root()?.join("aw-watcher-afk");
    fs::create_dir_all(&directory).ok()?;
    let timestamp = Local::now().format("%Y-%m-%dT%H-%M-%S").to_string();
    let testing_prefix = if testing { "testing_" } else { "" };
    Some(directory.join(format!("aw-watcher-afk_{testing_prefix}{timestamp}.log")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_names_follow_python_rotating_file_handler() {
        let path = PathBuf::from("/tmp/aw-watcher-afk.log");
        assert_eq!(
            backup_path(&path, 1),
            PathBuf::from("/tmp/aw-watcher-afk.log.1")
        );
    }

    #[test]
    fn logger_emits_without_a_file() {
        let logger = Logger {
            threshold: Level::Debug,
            file: Mutex::new(None),
        };
        logger.info_at_line("test message", 66);
        logger.debug_at_line("debug message", 114);
    }
}
