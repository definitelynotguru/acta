//! User configuration for the native shell.
//!
//! This follows aw-tauri's `config.toml` contract: profile-aware platform
//! directories, watcher autostart entries, module arguments, atomic first-run
//! creation, and comment-preserving module-toggle edits where possible.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum ModuleEntry {
    Simple(String),
    Full { name: String, args: String },
}

impl ModuleEntry {
    pub fn name(&self) -> &str {
        match self {
            Self::Simple(name) => name,
            Self::Full { name, .. } => name,
        }
    }

    pub fn args(&self) -> &str {
        match self {
            Self::Simple(_) => "",
            Self::Full { args, .. } => args,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AutostartConfig {
    pub enabled: bool,
    pub minimized: bool,
    #[serde(default)]
    pub modules: Vec<ModuleEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct UpdatesConfig {
    /// When true, download updates as soon as they are found; when false, prompt first.
    #[serde(default = "default_auto_download")]
    pub auto_download: bool,
}

fn default_auto_download() -> bool {
    true
}

impl Default for UpdatesConfig {
    fn default() -> Self {
        Self {
            auto_download: default_auto_download(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct UserConfig {
    pub port: u16,
    #[serde(default)]
    pub discovery_paths: Vec<PathBuf>,
    pub autostart: AutostartConfig,
    #[serde(default)]
    pub module_args: BTreeMap<String, String>,
    #[serde(default)]
    pub updates: UpdatesConfig,
}

#[cfg(any(target_os = "linux", test))]
fn default_linux_modules(awatcher_available: bool, is_wayland: bool) -> Vec<&'static str> {
    if awatcher_available || is_wayland {
        vec!["aw-awatcher"]
    } else {
        vec!["aw-watcher-afk", "aw-watcher-window"]
    }
}

#[cfg(target_os = "linux")]
fn module_available(name: &str, discovery_paths: &[PathBuf]) -> bool {
    let path_var = std::env::var_os("PATH").unwrap_or_default();
    let roots = discovery_paths
        .iter()
        .cloned()
        .chain(std::env::split_paths(&path_var))
        .collect::<Vec<_>>();
    crate::lifecycle::discover_in(&roots).contains_key(name)
}

fn default_discovery_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    #[cfg(target_os = "linux")]
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        paths.push(home.join("bin"));
        paths.push(home.join(".local").join("bin"));
        let data = std::env::var("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| home.join(".local").join("share"));
        paths.push(data.join("activitywatch").join("aw-tauri").join("modules"));
        paths.push(home.join("aw-modules"));
    }
    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::var_os("HOME") {
        paths.push(PathBuf::from(home).join("aw-modules"));
    }
    #[cfg(target_os = "windows")]
    if let Ok(username) = std::env::var("USERNAME") {
        paths.push(PathBuf::from(format!(r"C:/Users/{username}/aw-modules")));
        paths.push(PathBuf::from(format!(
            r"C:/Users/{username}/AppData/Local/Programs/ActivityWatch-Tauri"
        )));
        paths.push(PathBuf::from(format!(
            r"C:/Users/{username}/AppData/Local/Programs/ActivityWatch"
        )));
    }
    paths
}

impl Default for UserConfig {
    fn default() -> Self {
        #[cfg(target_os = "linux")]
        let modules = {
            let is_wayland = std::env::var("XDG_SESSION_TYPE")
                .map(|s| s == "wayland")
                .unwrap_or(false)
                || std::env::var("WAYLAND_DISPLAY").is_ok();
            default_linux_modules(module_available("aw-awatcher", &[]), is_wayland)
        };
        #[cfg(not(target_os = "linux"))]
        let modules = vec!["aw-watcher-afk", "aw-watcher-window"];
        Self {
            port: 5600,
            discovery_paths: default_discovery_paths(),
            autostart: AutostartConfig {
                enabled: true,
                minimized: true,
                modules: modules
                    .into_iter()
                    .map(|name| ModuleEntry::Simple(name.to_string()))
                    .collect(),
            },
            module_args: BTreeMap::new(),
            updates: UpdatesConfig::default(),
        }
    }
}

fn appname() -> String {
    crate::app_profile::appname_for(&crate::app_profile::current_profile())
}

/// aw-tauri-compatible user config path (`aw-tauri/config.toml` beneath the
/// shared per-user ActivityWatch config root). The upstream server dir helper
/// owns the platform-specific root and migration rules.
pub fn config_path() -> PathBuf {
    let root =
        aw_server_upstream::dirs::user_config_root().unwrap_or_else(|| PathBuf::from(".config"));
    aw_server_upstream::dirs::module_dir(root, &appname(), "aw-tauri").join("config.toml")
}

pub fn load_or_create() -> UserConfig {
    load_or_create_at(&config_path())
}

pub fn load_or_create_at(path: &Path) -> UserConfig {
    match fs::read_to_string(path) {
        Ok(source) => match toml::from_str(&source) {
            Ok(config) => config,
            Err(err) => {
                log::warn!(
                    "failed to parse config file {}: {err}; using defaults",
                    path.display()
                );
                UserConfig::default()
            }
        },
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let config = UserConfig::default();
            if let Some(parent) = path.parent() {
                if let Err(err) = fs::create_dir_all(parent) {
                    log::warn!("failed to create config dir {}: {err}", parent.display());
                    return config;
                }
            }
            match toml::to_string_pretty(&config) {
                Ok(rendered) => {
                    if let Err(err) = write_atomic(path, rendered.as_bytes()) {
                        log::warn!("failed to write config file {}: {err}", path.display());
                    }
                }
                Err(err) => log::warn!("failed to render default config: {err}"),
            }
            config
        }
        Err(err) => {
            log::warn!(
                "failed to read config file {}: {err}; using defaults",
                path.display()
            );
            UserConfig::default()
        }
    }
}

/// Split one configured module argument string with shell-like quoting.
pub fn split_module_args(module_name: &str, args: &str) -> Vec<String> {
    shell_words::split(args).unwrap_or_else(|err| {
        log::warn!("failed to parse args for module {module_name} ({args:?}): {err}");
        Vec::new()
    })
}

/// Baseline arguments for every configured module. Inline args on an
/// autostart entry override the broader `[module_args]` entry, as upstream.
pub fn configured_module_args(config: &UserConfig) -> BTreeMap<String, Vec<String>> {
    let mut out = BTreeMap::new();
    for (name, args) in &config.module_args {
        if !args.is_empty() {
            out.insert(name.clone(), split_module_args(name, args));
        }
    }
    for entry in &config.autostart.modules {
        if !entry.args().is_empty() {
            out.insert(
                entry.name().to_string(),
                split_module_args(entry.name(), entry.args()),
            );
        }
    }
    out
}

/// Write bytes atomically beside `path`, preserving existing permissions.
pub(crate) fn write_atomic(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("config.toml");
    let tmp = dir.join(format!(".{file_name}.tmp-{}", std::process::id()));
    let result = (|| {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(contents)?;
        file.sync_all()?;
        drop(file);
        if let Ok(meta) = fs::metadata(path) {
            fs::set_permissions(&tmp, meta.permissions())?;
        }
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Persist whether a module is in `[autostart] modules`, preserving unrelated
/// TOML content through `toml_edit`. Existing entry args are retained when a
/// module remains enabled; re-enabled entries use the simple upstream form.
pub fn persist_module_autostart_at(path: &Path, name: &str, enabled: bool) -> Result<(), String> {
    let source = fs::read_to_string(path)
        .map_err(|err| format!("failed to read config file {}: {err}", path.display()))?;
    let mut doc = source
        .parse::<toml_edit::DocumentMut>()
        .map_err(|err| format!("failed to parse config file {}: {err}", path.display()))?;

    let Some(autostart) = doc
        .get_mut("autostart")
        .and_then(toml_edit::Item::as_table_like_mut)
    else {
        return Err("config file has no [autostart] table".into());
    };

    // Normalize the common inline-list representation in place. Full
    // [[autostart.modules]] tables are left structurally intact by editing the
    // document root below.
    let mut changed = false;
    if let Some(item) = autostart.get_mut("modules") {
        if let Some(array) = item.as_array_mut() {
            let mut remove_indices = Vec::new();
            for (index, value) in array.iter().enumerate() {
                let entry_name = if let Some(name) = value.as_str() {
                    Some(name.to_string())
                } else {
                    value
                        .as_inline_table()
                        .and_then(|table| table.get("name"))
                        .and_then(toml_edit::Value::as_str)
                        .map(str::to_string)
                };
                if entry_name.as_deref() == Some(name) {
                    remove_indices.push(index);
                }
            }
            if enabled {
                if remove_indices.is_empty() {
                    array.push(name);
                    changed = true;
                }
            } else {
                for index in remove_indices.into_iter().rev() {
                    array.remove(index);
                    changed = true;
                }
            }
        }
    } else if enabled {
        autostart.insert("modules", toml_edit::value(toml_edit::Array::new()));
        if let Some(array) = autostart
            .get_mut("modules")
            .and_then(toml_edit::Item::as_array_mut)
        {
            array.push(name);
        }
        changed = true;
    }

    // Handle table-of-tables representation too. Removing an array element is
    // enough for disable; enabling appends a simple table only when no inline
    // representation handled the request above.
    if !changed {
        if let Some(tables) = autostart
            .get_mut("modules")
            .and_then(toml_edit::Item::as_array_of_tables_mut)
        {
            let positions = tables
                .iter()
                .enumerate()
                .filter_map(|(index, table)| {
                    (table.get("name").and_then(toml_edit::Item::as_str) == Some(name))
                        .then_some(index)
                })
                .collect::<Vec<_>>();
            if enabled {
                if positions.is_empty() {
                    let mut table = toml_edit::Table::new();
                    table["name"] = toml_edit::value(name);
                    tables.push(table);
                    changed = true;
                }
            } else {
                for index in positions.into_iter().rev() {
                    tables.remove(index);
                    changed = true;
                }
            }
        }
    }

    if !changed {
        return Ok(());
    }
    write_atomic(path, doc.to_string().as_bytes())
        .map_err(|err| format!("failed to write config file {}: {err}", path.display()))
}

pub fn persist_autostart_enabled_at(path: &Path, enabled: bool) -> Result<(), String> {
    let source = fs::read_to_string(path)
        .map_err(|err| format!("failed to read config file {}: {err}", path.display()))?;
    let mut doc = source
        .parse::<toml_edit::DocumentMut>()
        .map_err(|err| format!("failed to parse config file {}: {err}", path.display()))?;
    let Some(autostart) = doc
        .get_mut("autostart")
        .and_then(toml_edit::Item::as_table_like_mut)
    else {
        return Err("config file has no [autostart] table".into());
    };
    if autostart.get("enabled").and_then(toml_edit::Item::as_bool) == Some(enabled) {
        return Ok(());
    }
    autostart.insert("enabled", toml_edit::value(enabled));
    write_atomic(path, doc.to_string().as_bytes())
        .map_err(|err| format!("failed to write config file {}: {err}", path.display()))
}

pub fn persist_autostart_enabled(enabled: bool) -> Result<(), String> {
    persist_autostart_enabled_at(&config_path(), enabled)
}

pub fn persist_module_autostart(name: &str, enabled: bool) -> Result<(), String> {
    persist_module_autostart_at(&config_path(), name, enabled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_autostarts_window_and_afk_watchers() {
        let config = UserConfig::default();
        assert_eq!(config.port, 5600);
        assert!(config.autostart.enabled);
        assert!(config.updates.auto_download);
        assert_eq!(
            config
                .autostart
                .modules
                .iter()
                .map(ModuleEntry::name)
                .collect::<Vec<_>>(),
            vec!["aw-watcher-afk", "aw-watcher-window"]
        );
    }

    #[test]
    fn updates_auto_download_defaults_true_and_preserves_explicit_false() {
        let without_updates: UserConfig = toml::from_str(
            "port = 5600\n\n[autostart]\nenabled = true\nminimized = true\nmodules = []\n",
        )
        .unwrap();
        assert!(without_updates.updates.auto_download);
        let disabled: UserConfig = toml::from_str(
            "port = 5600\n\n[autostart]\nenabled = true\nminimized = true\nmodules = []\n\n[updates]\nauto_download = false\n",
        )
        .unwrap();
        assert!(!disabled.updates.auto_download);
    }

    #[test]
    fn inline_module_args_are_overridden_by_autostart_entry_args() {
        let mut config = UserConfig::default();
        config.module_args.insert("aw-sync".into(), "--one".into());
        config.autostart.modules.push(ModuleEntry::Full {
            name: "aw-sync".into(),
            args: "--two 'quoted value'".into(),
        });
        let args = configured_module_args(&config);
        assert_eq!(args["aw-sync"], vec!["--two", "quoted value"]);
    }

    #[test]
    fn persist_module_toggle_edits_inline_list_without_touching_other_keys() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(
            &path,
            "port = 5600\n\n[autostart]\nenabled = true\nminimized = true\nmodules = [\"aw-watcher-afk\"]\n\n[updates]\nauto_download = true\n",
        )
        .unwrap();
        persist_module_autostart_at(&path, "aw-watcher-window", true).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("aw-watcher-afk"));
        assert!(text.contains("aw-watcher-window"));
        assert!(text.contains("[updates]"));
        persist_module_autostart_at(&path, "aw-watcher-afk", false).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("aw-watcher-afk"));
        assert!(text.contains("aw-watcher-window"));
        let loaded: UserConfig = toml::from_str(&text).unwrap();
        assert_eq!(
            loaded
                .autostart
                .modules
                .iter()
                .map(ModuleEntry::name)
                .collect::<Vec<_>>(),
            vec!["aw-watcher-window"]
        );
    }

    #[test]
    fn persist_module_toggle_handles_table_entries_and_preserves_args() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(
            &path,
            r#"port = 5600

[autostart]
enabled = true
minimized = true

[[autostart.modules]]
name = "aw-sync"
args = "--mode both"
"#,
        )
        .unwrap();
        persist_module_autostart_at(&path, "aw-sync", true).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("--mode both"));
        persist_module_autostart_at(&path, "aw-sync", false).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("aw-sync"));
    }

    #[test]
    fn missing_config_is_created_with_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/config.toml");
        let config = load_or_create_at(&path);
        assert_eq!(config, UserConfig::default());
        let loaded: UserConfig = toml::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(loaded, config);
    }

    #[test]
    fn persist_autostart_enabled_edits_only_that_key() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(
            &path,
            "port = 5600

[autostart]
enabled = false
minimized = true
modules = []
",
        )
        .unwrap();
        persist_autostart_enabled_at(&path, true).unwrap();
        let loaded: UserConfig = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert!(loaded.autostart.enabled);
        assert!(loaded.autostart.minimized);
    }

    #[test]
    fn linux_default_modules_prefer_awatcher_but_keep_x11_fallback() {
        assert_eq!(default_linux_modules(true, false), vec!["aw-awatcher"]);
        assert_eq!(default_linux_modules(true, true), vec!["aw-awatcher"]);
        assert_eq!(
            default_linux_modules(false, false),
            vec!["aw-watcher-afk", "aw-watcher-window"]
        );
        assert_eq!(default_linux_modules(false, true), vec!["aw-awatcher"]);
    }
}
