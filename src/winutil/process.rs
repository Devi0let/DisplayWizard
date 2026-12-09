use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_EXISTING,
};
use windows::Win32::System::Console::{
    AttachConsole, SetStdHandle, ATTACH_PARENT_PROCESS, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, SetEvent, WaitForSingleObject, INFINITE,
};

/// Keeps the single-instance mutex alive for the lifetime of the process.
pub struct InstanceGuard(HANDLE);

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// Named auto-reset event a second launch uses to say "the user wants the popup".
const SHOW_EVENT: PCWSTR = if cfg!(feature = "portable") {
    w!(r"Local\DisplayWizard-Portable-ShowPopup")
} else {
    w!(r"Local\DisplayWizard-ShowPopup")
};
const INSTANCE_MUTEX: PCWSTR = if cfg!(feature = "portable") {
    w!(r"Local\DisplayWizard-Portable-SingleInstance")
} else {
    w!(r"Local\DisplayWizard-SingleInstance")
};

/// Tell the instance that is already running to open its popup.
///
/// Without this a second launch - clicking the Start menu shortcut while DisplayWizard sits in the
/// tray - would just exit silently and look broken.
pub fn signal_existing_instance() {
    unsafe {
        if let Ok(event) = CreateEventW(None, false, false, SHOW_EVENT) {
            let _ = SetEvent(event);
            let _ = CloseHandle(event);
        }
    }
}

/// Run `on_signal` whenever another launch asks for the popup.
///
/// The event is created inside the thread so no raw handle has to cross thread boundaries.
pub fn listen_for_show_requests(on_signal: impl Fn() + Send + 'static) {
    std::thread::spawn(move || unsafe {
        let Ok(event) = CreateEventW(None, false, false, SHOW_EVENT) else {
            return;
        };
        loop {
            if WaitForSingleObject(event, INFINITE) != WAIT_OBJECT_0 {
                break;
            }
            on_signal();
        }
        let _ = CloseHandle(event);
    });
}

/// `None` when another DisplayWizard is already running.
pub fn single_instance() -> Option<InstanceGuard> {
    unsafe {
        let handle = CreateMutexW(None, true, INSTANCE_MUTEX).ok()?;
        if windows::Win32::Foundation::GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(handle);
            return None;
        }
        Some(InstanceGuard(handle))
    }
}

/// Reattach stdout/stderr to the console that launched us.
///
/// The binary is built for the `windows` subsystem so the GUI does not flash a console, which
/// means the CLI subcommands would otherwise print into the void.
pub fn attach_parent_console() {
    unsafe {
        if AttachConsole(ATTACH_PARENT_PROCESS).is_err() {
            return;
        }
        let Ok(conout) = CreateFileW(
            w!("CONOUT$"),
            (FILE_GENERIC_READ | FILE_GENERIC_WRITE).0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            Default::default(),
            None,
        ) else {
            return;
        };
        let _ = SetStdHandle(STD_OUTPUT_HANDLE, conout);
        let _ = SetStdHandle(STD_ERROR_HANDLE, conout);
    }
}
