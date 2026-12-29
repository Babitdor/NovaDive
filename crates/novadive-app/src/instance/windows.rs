//! Named events tell the running copy to show its window, or to quit for setup.
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
};
use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0},
        System::Threading::{
            CreateEventW, EVENT_MODIFY_STATE, OpenEventW, SetEvent, WaitForSingleObject,
        },
        UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow},
    },
    core::HSTRING,
};

/// Held by the running copy. Windows drops the event with the process, so a crash never blocks
/// the next launch.
pub struct Instance(Mutex<Option<Events>>);

struct Events {
    open: OwnedHandle,
    /// Versions up to 4.0.1 never created this one.
    quit: Option<OwnedHandle>,
}

fn quit_name(config: &Path) -> HSTRING {
    HSTRING::from(format!("{}-quit", event_name(config)))
}

fn open_event(name: &HSTRING) -> Option<OwnedHandle> {
    unsafe {
        let event = OpenEventW(EVENT_MODIFY_STATE, false, name).ok()?;
        Some(OwnedHandle::from_raw_handle(event.0))
    }
}

pub fn is_running(config: &Path) -> bool {
    open_event(&event_name(config)).is_some()
}

/// False when nothing listens, which includes running versions up to 4.0.1.
pub fn request_quit(config: &Path) -> bool {
    open_event(&quit_name(config))
        .is_some_and(|event| unsafe { SetEvent(HANDLE(event.as_raw_handle())) }.is_ok())
}

fn signalled(event: &OwnedHandle) -> bool {
    unsafe { WaitForSingleObject(HANDLE(event.as_raw_handle()), 0) == WAIT_OBJECT_0 }
}

/// Copies that share a config file count as the same app. Separate profiles stay independent.
fn event_name(config: &Path) -> HSTRING {
    let hash = Sha256::digest(config.to_string_lossy().to_lowercase());
    HSTRING::from(format!("Local\\NovaDive-{hash:x}"))
}

/// Returns `None` after asking the copy that already runs to show its window.
pub fn claim(config: &Path) -> Option<Instance> {
    let name = event_name(config);
    unsafe {
        let event = match CreateEventW(None, false, false, &name) {
            Ok(event) => event,
            Err(e) => {
                // Starting twice is better than not starting.
                tracing::warn!("Could not check for a running copy: {e}");
                return Some(Instance(Mutex::new(None)));
            }
        };
        let running = GetLastError() == ERROR_ALREADY_EXISTS;
        let handle = OwnedHandle::from_raw_handle(event.0);
        if !running {
            let quit = CreateEventW(None, false, false, &quit_name(config))
                .map(|event| OwnedHandle::from_raw_handle(event.0))
                .inspect_err(|e| tracing::warn!("Setup cannot ask this copy to quit: {e}"))
                .ok();
            return Some(Instance(Mutex::new(Some(Events { open: handle, quit }))));
        }
        // The user launched this process, so only it may pass on the right to come to the front.
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        if let Err(e) = SetEvent(event) {
            tracing::warn!("Could not reach the running copy: {e}");
        }
        None
    }
}

impl Instance {
    /// Whether another launch asked for the window since the last call.
    pub fn open_requested(&self) -> bool {
        self.0.lock().as_ref().is_some_and(|events| signalled(&events.open))
    }

    /// Whether setup or uninstall asked this copy to exit.
    pub fn quit_requested(&self) -> bool {
        self.0.lock().as_ref().is_some_and(|events| events.quit.as_ref().is_some_and(signalled))
    }

    /// Lets the next launch start normally. Call before restarting for an update.
    pub fn release(&self) {
        self.0.lock().take();
    }
}
