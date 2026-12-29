//! Per-user Windows setup. The release asset is the application itself.
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        System::{Com::*, Registry::*},
        UI::Shell::{IShellLinkW, ShellLink},
    },
    core::{HSTRING, Interface, PCWSTR},
};
pub const ASSET: &str = "NovaDive-Setup.exe";
/// Listed under Windows Apps & Features.
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\NovaDive";
const QUIT_WAIT: Duration = Duration::from_secs(30);

pub fn installed_path() -> Result<PathBuf> {
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").context("Missing LocalAppData")?);
    // Uninstall deletes from here, so it must never be relative to the current folder.
    ensure!(local.is_absolute(), "Invalid LocalAppData folder");
    Ok(local.join("Programs").join("NovaDive").join("novadive.exe"))
}

/// Whether this process is the installed application.
pub fn installed_copy() -> bool {
    match (std::env::current_exe(), installed_path()) {
        (Ok(exe), Ok(installed)) => exe.as_os_str().eq_ignore_ascii_case(installed.as_os_str()),
        _ => false,
    }
}

fn start_menu() -> Result<PathBuf> {
    Ok(PathBuf::from(std::env::var_os("APPDATA").context("Missing AppData")?)
        .join(r"Microsoft\Windows\Start Menu\Programs"))
}

fn register(subkey: &str, target: &Path) -> Result<()> {
    let folder = target.parent().context("Missing installation folder")?;
    let mut key = HKEY::default();
    unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &HSTRING::from(subkey),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut key,
            None,
        )
        .ok()
        .context("Could not register NovaDive with Windows")?;
    }
    let set = |name: &str, kind: REG_VALUE_TYPE, data: &[u8]| unsafe {
        RegSetValueExW(key, &HSTRING::from(name), 0, kind, Some(data)).ok()
    };
    let text = |name: &str, value: String| {
        let data: Vec<u8> = value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        set(name, REG_SZ, &data)
    };
    let result = (|| -> windows::core::Result<()> {
        text("DisplayName", "NovaDive".into())?;
        text("DisplayVersion", env!("CARGO_PKG_VERSION").into())?;
        text("Publisher", "Babitdor".into())?;
        text("DisplayIcon", target.display().to_string())?;
        text("InstallLocation", folder.display().to_string())?;
        text("UninstallString", format!("\"{}\" uninstall", target.display()))?;
        set("NoModify", REG_DWORD, &1u32.to_le_bytes())?;
        set("NoRepair", REG_DWORD, &1u32.to_le_bytes())
    })();
    unsafe {
        let _ = RegCloseKey(key);
    }
    result.context("Could not register NovaDive with Windows")
}

fn unregister(subkey: &str) {
    unsafe {
        let _ = RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(subkey));
    }
}

/// Keeps the listed version current after an automatic update, which does not run setup.
pub fn register_installed() {
    if installed_copy()
        && let Err(e) = installed_path().and_then(|target| register(UNINSTALL_KEY, &target))
    {
        tracing::warn!("{e:#}");
    }
}


pub fn updates_dir() -> Result<PathBuf> {
    Ok(installed_path()?.parent().context("Missing installation folder")?.join("Updates"))
}

/// `wait` is how long a copy that was asked to quit may keep the old file locked.
fn copy_app(source: &Path, target: &Path, shortcut: &Path, wait: Duration) -> Result<()> {
    let folder = target.parent().context("Missing installation folder")?;
    fs::create_dir_all(folder).context("Could not create the installation directory")?;
    fs::create_dir_all(shortcut.parent().context("Missing Start menu")?).context("Could not create the Start menu directory")?;
    let temp = target.with_extension(format!("{}.tmp", std::process::id()));
    fs::copy(source, &temp).context("Could not copy the application into the installation directory")?;
    let deadline = Instant::now() + wait;
    while let Err(err) = fs::rename(&temp, target) {
        if Instant::now() >= deadline {
            let _ = fs::remove_file(&temp);
            return Err(err).context("Close NovaDive and try setup again");
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().context("Could not initialize Windows shortcuts")?;
        let result = (|| -> Result<()> {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&HSTRING::from(target))?;
            link.SetWorkingDirectory(&HSTRING::from(folder))?;
            link.cast::<IPersistFile>()?
                .Save(&HSTRING::from(shortcut), true)?;
            Ok(())
        })();
        CoUninitialize();
        result.context("Could not save the Start menu shortcut")
    }
}

/// Explorer may give setup a private console that has already been detached.
/// Do not duplicate invalid console handles into the installed GUI process.
pub fn launch_app(target: &Path) -> Result<()> {
    Command::new(target)
        .current_dir(target.parent().context("Missing application directory")?)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .spawn()
        .with_context(|| format!("Could not launch {}", target.display()))?;
    Ok(())
}

pub fn setup(source: &Path, launch: bool) -> Result<()> {
    let target = installed_path()?;
    let programs = start_menu()?;
    let shortcut = programs.join("NovaDive.lnk");
    let quitting = crate::instance::request_quit(&novadive_core::AppConfig::config_path());
    let wait = if quitting { QUIT_WAIT } else { Duration::ZERO };
    if let Err(err) = copy_app(source, &target, &shortcut, wait) {
        // Bring back the copy that was asked to quit.
        if quitting && target.is_file() {
            let _ = launch_app(&target);
        }
        return Err(err);
    }
    if let Err(e) = register(UNINSTALL_KEY, &target) {
        tracing::warn!("{e:#}");
    }
    // Remove the pre-4.0 shortcut so the Start menu does not keep a dead duplicate.
    let _ = fs::remove_file(programs.join("BUA Dive.lnk"));
    // Point a pre-4.0 login entry at this install, or the old app keeps starting.
    if crate::startup::is_launch_at_startup_enabled() {
        crate::startup::set_launch_at_startup(true)?;
    }
    if launch {
        launch_app(&target)?;
    }
    Ok(())
}

/// Removes the program, its shortcut, startup entry and Apps & Features listing.
/// Settings, accounts and downloaded models stay.
pub fn uninstall() -> Result<()> {
    let target = installed_path()?;
    let config = novadive_core::AppConfig::config_path();
    if crate::instance::is_running(&config) {
        let deadline = Instant::now() + QUIT_WAIT;
        let quitting = crate::instance::request_quit(&config);
        while crate::instance::is_running(&config) {
            ensure!(quitting && Instant::now() < deadline, "Close NovaDive and try uninstalling again");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    crate::startup::set_launch_at_startup(false)?;
    let programs = start_menu()?;
    for shortcut in ["NovaDive.lnk", "BUA Dive.lnk"] {
        let _ = fs::remove_file(programs.join(shortcut));
    }
    remove_program_files(target.parent().context("Missing installation folder")?)?;
    unregister(UNINSTALL_KEY);
    Ok(())
}

/// Deletes only files NovaDive creates, never a whole tree. The application cannot delete its
/// own image, so a hidden shell removes it and the empty folder after this process exits.
fn remove_program_files(folder: &Path) -> Result<()> {
    ensure!(folder.file_name().is_some_and(|n| n == "NovaDive"), "Unexpected installation folder");
    let parent = folder.parent().context("Missing installation folder")?;
    if !folder.is_dir() {
        return Ok(());
    }
    crate::package::remove_downloads(&folder.join("Updates"));
    for entry in fs::read_dir(folder)?.flatten() {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if name == "novadive.previous.exe" || (name.starts_with("novadive.") && name.ends_with(".tmp")) {
            let _ = fs::remove_file(entry.path());
        }
    }
    let system = PathBuf::from(std::env::var_os("SystemRoot").context("Missing Windows directory")?);
    // Relative to `parent`, so no user path is ever parsed by the shell. Retries for 30 seconds.
    Command::new(system.join(r"System32\cmd.exe"))
        .raw_arg(r#"/d /c "(for /l %i in (1,1,30) do @if exist NovaDive\novadive.exe (ping -n 2 127.0.0.1 >nul & del /f /q NovaDive\novadive.exe)) & rmdir NovaDive""#)
        .current_dir(parent)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .spawn()
        .context("Could not remove the application")?;
    Ok(())
}

/// Browsers rename repeated downloads, for example `NovaDive-Setup (1).exe`.
pub fn is_setup(path: &Path) -> bool {
    path.file_name().and_then(|f| f.to_str()).is_some_and(|s| {
        let s = s.to_ascii_lowercase();
        s.starts_with("novadive-setup") && s.ends_with(".exe")
    })
}

pub fn report_error(error: &anyhow::Error) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(format!("{error:#}")),
            windows::core::w!("NovaDive setup"),
            MB_ICONERROR,
        );
    }
}

#[test]
fn install_and_replace_in_isolated_profile() -> Result<()> {
    let folder = std::env::temp_dir().join(format!("nova-package-{}", std::process::id()));
    fs::create_dir(&folder)?;
    let source = folder.join(ASSET);
    let target = folder.join("app").join("novadive.exe");
    let link = folder.join("Start Menu").join("NovaDive.lnk");
    for data in [b"old", b"new"] {
        fs::write(&source, data)?;
        copy_app(&source, &target, &link, Duration::ZERO)?;
        assert_eq!(fs::read(&target)?, data);
        assert!(link.metadata()?.len() > 0);
    }
    fs::remove_dir_all(folder)?;
    Ok(())
}

#[test]
fn setup_detection_uses_the_novadive_installer_name() {
    assert!(is_setup(Path::new("NovaDive-Setup.exe")));
    assert!(is_setup(Path::new("NovaDive-Setup (1).exe")));
    assert!(is_setup(Path::new("novadive-setup-4.1.0.EXE")));
    assert!(!is_setup(Path::new("novadive.exe")));
    assert!(!is_setup(Path::new("buadive.exe")));
}

#[test]
fn setup_waits_for_the_quitting_app_to_release_its_file() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let folder = std::env::temp_dir().join(format!("nova-locked-{}", std::process::id()));
    fs::create_dir(&folder)?;
    let (source, target) = (folder.join(ASSET), folder.join("novadive.exe"));
    let link = folder.join("NovaDive.lnk");
    fs::write(&source, b"new")?;
    fs::write(&target, b"old")?;
    let lock = fs::OpenOptions::new().read(true).share_mode(0).open(&target)?;
    assert!(copy_app(&source, &target, &link, Duration::ZERO).is_err());
    let exit = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        drop(lock);
    });
    copy_app(&source, &target, &link, QUIT_WAIT)?;
    exit.join().unwrap();
    assert_eq!(fs::read(&target)?, b"new");
    fs::remove_dir_all(folder)?;
    Ok(())
}

#[test]
fn uninstall_removes_only_its_own_files() -> Result<()> {
    let root = std::env::temp_dir().join(format!("nova-uninstall-{}", std::process::id()));
    let folder = root.join("NovaDive");
    fs::create_dir_all(folder.join("Updates"))?;
    let ours = ["novadive.exe", "novadive.previous.exe", "novadive.12.tmp", r"Updates\12.download"];
    for name in ours {
        fs::write(folder.join(name), b"x")?;
    }
    fs::write(folder.join("notes.txt"), b"mine")?;
    assert!(remove_program_files(&root).is_err());
    remove_program_files(&folder)?;
    let deadline = Instant::now() + QUIT_WAIT;
    while folder.join("novadive.exe").exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(ours.iter().all(|name| !folder.join(name).exists()));
    assert!(folder.join("notes.txt").exists(), "unknown files and their folder stay");

    // With nothing else inside, the folder itself goes too.
    fs::remove_file(folder.join("notes.txt"))?;
    fs::write(folder.join("novadive.exe"), b"x")?;
    remove_program_files(&folder)?;
    let deadline = Instant::now() + QUIT_WAIT;
    while folder.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(!folder.exists());
    // The helper shell may still have `root` as its working directory for a moment.
    let _ = fs::remove_dir_all(root);
    Ok(())
}

#[test]
fn apps_and_features_entry_round_trip() -> Result<()> {
    let key = format!(r"Software\NovaDive-test-{}", std::process::id());
    register(&key, Path::new(r"C:\x\NovaDive\novadive.exe"))?;
    let mut data = [0u16; 128];
    let mut len = std::mem::size_of_val(&data) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(key.as_str()),
            windows::core::w!("UninstallString"),
            RRF_RT_REG_SZ,
            None,
            Some(data.as_mut_ptr().cast()),
            Some(&mut len),
        )
    };
    unregister(&key);
    status.ok()?;
    let value = String::from_utf16_lossy(&data[..len as usize / 2 - 1]);
    assert_eq!(value, r#""C:\x\NovaDive\novadive.exe" uninstall"#);
    Ok(())
}
