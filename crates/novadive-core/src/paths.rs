//! Per-user folders. Windows uses its environment variables, macOS uses `~/Library`.
use std::path::PathBuf;

/// Named in the instructions sent to models.
pub const OS: &str = if cfg!(windows) { "Windows" } else { "macOS" };
pub const TRANSCRIBE_LIB: &str = if cfg!(windows) { "transcribe.dll" } else { "libtranscribe.dylib" };
pub const ONNX_LIB: &str = if cfg!(windows) { "onnxruntime.dll" } else { "libonnxruntime.dylib" };

pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

#[cfg(not(windows))]
fn app_support() -> Option<PathBuf> {
    home_dir().map(|h| h.join("Library").join("Application Support"))
}

/// Parent of the settings folder. Settings can hold API keys, so temp is only a last resort.
pub fn config_root() -> PathBuf {
    #[cfg(windows)]
    let root = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let root = app_support();
    root.unwrap_or_else(std::env::temp_dir)
}

/// Parent of large local files such as speech models.
pub fn local_data_root() -> Option<PathBuf> {
    #[cfg(windows)]
    return std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    return app_support();
}

/// Per-user folder for settings, memory, and models.
pub const APP_FOLDER: &str = "NovaDive-Computer";
const LEGACY_APP_FOLDER: &str = "BUADive-Computer";

/// Settings folder (holds config.json, memory, logs).
pub fn app_config_dir() -> PathBuf {
    config_root().join(APP_FOLDER)
}

/// Large local data folder (voice models, DLLs) when the platform has one.
pub fn app_local_dir() -> Option<PathBuf> {
    local_data_root().map(|r| r.join(APP_FOLDER))
}

fn migrate_root(root: &std::path::Path) {
    let old = root.join(LEGACY_APP_FOLDER);
    let new = root.join(APP_FOLDER);
    if !new.exists() && old.is_dir() {
        let _ = std::fs::rename(&old, &new);
    }
}

/// Renames pre-4.0 `BUADive-Computer` folders to `NovaDive-Computer` when the new
/// folder is absent. Idempotent; a failed rename falls back to fresh defaults.
pub fn migrate_legacy_dirs(config_root: &std::path::Path, local_root: Option<&std::path::Path>) {
    migrate_root(config_root);
    if let Some(root) = local_root {
        migrate_root(root);
    }
}

/// Migrates the real per-user folders; safe to call on every startup.
pub fn migrate_legacy_identity() {
    migrate_legacy_dirs(&config_root(), local_data_root().as_deref());
}

#[cfg(test)]
#[test]
fn migrates_legacy_folder_and_keeps_existing_dirs() {
    let base = std::env::temp_dir().join(format!("nova-paths-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);

    let cfg_a = base.join("a").join("config");
    let local_a = base.join("a").join("local");
    std::fs::create_dir_all(cfg_a.join(LEGACY_APP_FOLDER)).unwrap();
    std::fs::write(cfg_a.join(LEGACY_APP_FOLDER).join("config.json"), "{}").unwrap();
    std::fs::create_dir_all(local_a.join(LEGACY_APP_FOLDER)).unwrap();
    migrate_legacy_dirs(&cfg_a, Some(&local_a));
    assert!(cfg_a.join(APP_FOLDER).join("config.json").is_file());
    assert!(!cfg_a.join(LEGACY_APP_FOLDER).exists());
    assert!(local_a.join(APP_FOLDER).is_dir());
    assert!(!local_a.join(LEGACY_APP_FOLDER).exists());

    let cfg_b = base.join("b");
    std::fs::create_dir_all(cfg_b.join(LEGACY_APP_FOLDER)).unwrap();
    std::fs::write(cfg_b.join(LEGACY_APP_FOLDER).join("old.txt"), "old").unwrap();
    std::fs::create_dir_all(cfg_b.join(APP_FOLDER)).unwrap();
    std::fs::write(cfg_b.join(APP_FOLDER).join("new.txt"), "new").unwrap();
    migrate_legacy_dirs(&cfg_b, None);
    assert!(cfg_b.join(LEGACY_APP_FOLDER).join("old.txt").is_file());
    assert!(cfg_b.join(APP_FOLDER).join("new.txt").is_file());

    let cfg_c = base.join("c");
    std::fs::create_dir_all(&cfg_c).unwrap();
    migrate_legacy_dirs(&cfg_c, None);
    assert!(!cfg_c.join(APP_FOLDER).exists());

    std::fs::remove_dir_all(base).unwrap();
}

#[cfg(all(test, not(windows)))]
#[test]
fn settings_live_in_application_support_not_temp() {
    let home = home_dir().expect("HOME");
    let path = crate::AppConfig::config_path();
    assert!(path.starts_with(home.join("Library/Application Support").join(APP_FOLDER)));
    assert!(!path.starts_with(std::env::temp_dir()));
    assert_eq!(local_data_root(), Some(home.join("Library/Application Support")));
}
