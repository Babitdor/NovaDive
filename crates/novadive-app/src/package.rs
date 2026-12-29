//! Where the app is installed and how a downloaded update replaces it.

#[cfg(windows)]
#[path = "package/windows.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "package/macos.rs"]
mod platform;

pub use platform::*;

/// Removes downloaded updates that were never installed, then the folder if it is empty.
pub fn remove_downloads(dir: &std::path::Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if entry.path().extension().is_some_and(|e| e == "download") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    let _ = std::fs::remove_dir(dir);
}

#[test]
fn remove_downloads_keeps_everything_else() -> std::io::Result<()> {
    let dir = std::env::temp_dir().join(format!("nova-downloads-{}", std::process::id()));
    std::fs::create_dir(&dir)?;
    std::fs::write(dir.join("7.download"), "stale")?;
    std::fs::write(dir.join("keep.txt"), "mine")?;
    remove_downloads(&dir);
    assert!(!dir.join("7.download").exists() && dir.join("keep.txt").exists());
    std::fs::remove_dir_all(dir)
}
