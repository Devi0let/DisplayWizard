use windows::core::w;
use windows::Win32::Devices::Display::GUID_DEVINTERFACE_MONITOR;
use windows::Win32::Foundation::{HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::RegisterSuspendResumeNotification;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW,
    RegisterDeviceNotificationW, TranslateMessage, DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE,
    DBT_DEVTYP_DEVICEINTERFACE, DEVICE_NOTIFY_WINDOW_HANDLE, DEV_BROADCAST_DEVICEINTERFACE_W,
    DEV_BROADCAST_HDR, MSG, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, WINDOW_STYLE,
    WM_DEVICECHANGE, WM_DISPLAYCHANGE, WM_POWERBROADCAST, WNDCLASSW, WS_EX_TOOLWINDOW,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayChange {
    ModeChanged,
    Attached,
    Removed,
    Resume,
}

impl DisplayChange {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::ModeChanged => "WM_DISPLAYCHANGE",
            Self::Attached => "monitor attached",
            Self::Removed => "monitor removed",
            Self::Resume => "resume",
        }
    }
}

static ON_DISPLAY_CHANGE: std::sync::OnceLock<Box<dyn Fn(DisplayChange) + Send + Sync>> =
    std::sync::OnceLock::new();

/// Call `on_change` whenever the display configuration changes, a monitor appears or
/// disappears, or the machine resumes.
///
/// An invisible top-level window on its own thread, rather than polling: waking up every
/// couple of seconds to compare display lists would burn battery for nothing. It has to be
/// top-level rather than message-only, because `WM_DISPLAYCHANGE` is a broadcast and
/// broadcasts never reach message-only windows - and that is the one message a topology
/// change always produces, including when the change came from software rather than from a
/// cable being pulled.
pub fn listen_for_display_changes(on_change: impl Fn(DisplayChange) + Send + Sync + 'static) {
    if ON_DISPLAY_CHANGE.set(Box::new(on_change)).is_err() {
        return; // already listening
    }
    std::thread::spawn(|| unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None).map(Into::into).unwrap_or_default();
        let class = w!("DisplayWizardDisplayWatch");
        let wnd_class = WNDCLASSW {
            lpfnWndProc: Some(watch_proc),
            hInstance: instance,
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&wnd_class);

        // No WS_VISIBLE and WS_EX_TOOLWINDOW: never drawn, never in the taskbar or Alt+Tab,
        // but still a top-level window, so broadcasts reach it.
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class,
            w!("DisplayWizard display watch"),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        ) else {
            return;
        };

        // Monitors arriving and leaving - a DisplayPort screen that powers off drops off the
        // bus entirely, which is exactly the case this exists for.
        let mut filter = DEV_BROADCAST_DEVICEINTERFACE_W {
            dbcc_size: std::mem::size_of::<DEV_BROADCAST_DEVICEINTERFACE_W>() as u32,
            dbcc_devicetype: DBT_DEVTYP_DEVICEINTERFACE.0,
            dbcc_classguid: GUID_DEVINTERFACE_MONITOR,
            ..Default::default()
        };
        let _ = RegisterDeviceNotificationW(
            HANDLE(hwnd.0),
            &mut filter as *mut _ as *mut std::ffi::c_void,
            DEVICE_NOTIFY_WINDOW_HANDLE,
        );
        // ... and waking from sleep, where the whole topology can come back rearranged.
        let _ = RegisterSuspendResumeNotification(HANDLE(hwnd.0), DEVICE_NOTIFY_WINDOW_HANDLE);

        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    });
}

/// WM_DEVICECHANGE also broadcasts unrelated changes such as inserting a volume.
/// The caller must pass the event data for a device arrival or removal, valid for
/// the duration of this call. No pointer is retained by the event queue.
unsafe fn is_monitor(lparam: LPARAM) -> bool {
    let data = lparam.0 as *const DEV_BROADCAST_HDR;
    if data.is_null() {
        return false;
    }
    let header = unsafe { data.read_unaligned() };
    if header.dbch_devicetype != DBT_DEVTYP_DEVICEINTERFACE
        || (header.dbch_size as usize) < std::mem::size_of::<DEV_BROADCAST_DEVICEINTERFACE_W>()
    {
        return false;
    }
    let interface = data.cast::<DEV_BROADCAST_DEVICEINTERFACE_W>();
    let guid = unsafe { (&raw const (*interface).dbcc_classguid).read_unaligned() };
    guid == GUID_DEVINTERFACE_MONITOR
}

unsafe extern "system" fn watch_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let reason = match (message, wparam.0 as u32) {
        (WM_DISPLAYCHANGE, _) => Some(DisplayChange::ModeChanged),
        (WM_DEVICECHANGE, DBT_DEVICEARRIVAL) if unsafe { is_monitor(lparam) } => {
            Some(DisplayChange::Attached)
        }
        (WM_DEVICECHANGE, DBT_DEVICEREMOVECOMPLETE) if unsafe { is_monitor(lparam) } => {
            Some(DisplayChange::Removed)
        }
        (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND) => {
            Some(DisplayChange::Resume)
        }
        _ => None,
    };
    if let Some(reason) = reason {
        if let Some(callback) = ON_DISPLAY_CHANGE.get() {
            callback(reason);
        }
    }
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_monitor_interface_notifications_are_display_changes() {
        let mut event = DEV_BROADCAST_DEVICEINTERFACE_W {
            dbcc_size: std::mem::size_of::<DEV_BROADCAST_DEVICEINTERFACE_W>() as u32,
            dbcc_devicetype: DBT_DEVTYP_DEVICEINTERFACE.0,
            dbcc_classguid: GUID_DEVINTERFACE_MONITOR,
            ..Default::default()
        };
        let matches = |e: &DEV_BROADCAST_DEVICEINTERFACE_W| unsafe {
            is_monitor(LPARAM(std::ptr::from_ref(e) as isize))
        };
        assert!(matches(&event));
        event.dbcc_classguid = Default::default();
        assert!(!matches(&event));
        event.dbcc_classguid = GUID_DEVINTERFACE_MONITOR;
        event.dbcc_devicetype = windows::Win32::UI::WindowsAndMessaging::DBT_DEVTYP_VOLUME.0;
        assert!(!matches(&event));
        event.dbcc_devicetype = DBT_DEVTYP_DEVICEINTERFACE.0;
        event.dbcc_size = std::mem::size_of::<DEV_BROADCAST_HDR>() as u32;
        assert!(!matches(&event));
        assert!(!unsafe { is_monitor(LPARAM(0)) });
    }
}
