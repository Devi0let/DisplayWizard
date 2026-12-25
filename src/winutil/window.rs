use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};

use super::wide;

pub(crate) fn monitor_work_area(hwnd: isize) -> Option<RECT> {
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };

    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        let monitor = MonitorFromWindow(HWND(hwnd as _), MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, &mut info)
            .as_bool()
            .then_some(info.rcWork)
    }
}

/// Size the shell wants for tray icons at the current DPI (16 at 100%, 32 at 200%).
pub fn small_icon_size() -> u32 {
    let size = unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
            windows::Win32::UI::WindowsAndMessaging::SM_CXSMICON,
        )
    };
    size.clamp(16, 64) as u32
}

/// Find our immediate egui viewport, which does not expose its native handle.
pub fn window_on_current_thread(title: &str) -> Option<isize> {
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId};

    let title = wide(title);
    unsafe {
        let hwnd = FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr())).ok()?;
        (GetWindowThreadProcessId(hwnd, None) == GetCurrentThreadId()).then_some(hwnd.0 as isize)
    }
}

pub fn activate_window(hwnd: isize) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};

    let hwnd = HWND(hwnd as _);
    unsafe { GetForegroundWindow() == hwnd || SetForegroundWindow(hwnd).as_bool() }
}

pub fn foreground_on_current_thread() -> bool {
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), None) == GetCurrentThreadId() }
}

pub fn is_window_visible(hwnd: isize) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;

    unsafe { IsWindowVisible(HWND(hwnd as _)).as_bool() }
}

pub fn set_flyout_visible(hwnd: isize, visible: bool) {
    use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE, SW_SHOWNOACTIVATE};

    // Winit's visibility command reapplies window styles and refreshes the DWM frame.
    // Keep the prepared Acrylic frame when toggling the flyout.
    unsafe {
        let _ = ShowWindow(
            HWND(hwnd as _),
            if visible { SW_SHOWNOACTIVATE } else { SW_HIDE },
        );
    }
}

/// Clear the GDI surface underneath the DirectComposition swap chain. A new
/// surface can contain opaque white pixels that cover the Acrylic backdrop.
pub fn clear_acrylic_underlay(hwnd: isize) {
    use windows::Win32::Graphics::Gdi::{
        FillRect, GetDC, GetStockObject, ReleaseDC, BLACK_BRUSH, HBRUSH,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetClientRect;

    let hwnd = HWND(hwnd as _);
    unsafe {
        let mut client = RECT::default();
        if GetClientRect(hwnd, &mut client).is_err() {
            return;
        }
        let dc = GetDC(Some(hwnd));
        if !dc.is_invalid() {
            // GDI writes zero alpha with this brush. DWM can show Acrylic through it.
            FillRect(dc, &client, HBRUSH(GetStockObject(BLACK_BRUSH).0));
            ReleaseDC(Some(hwnd), dc);
        }
    }
}

pub fn client_area_animations_enabled() -> bool {
    use windows::core::BOOL;
    use windows::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION,
    };

    let mut enabled = BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&mut enabled as *mut BOOL).cast()),
            Default::default(),
        );
    }
    enabled.as_bool()
}

const POPUP_CAPTION_STYLES: u32 = {
    use windows::Win32::UI::WindowsAndMessaging::{
        WS_CAPTION, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_SYSMENU,
    };
    WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0
};

pub fn set_popup_frame(hwnd: isize, popup: bool) -> bool {
    set_frame_style(hwnd, popup, 0)
}

fn set_frame_style(hwnd: isize, popup: bool, required_style: u32) -> bool {
    use windows::Win32::UI::Shell::{RemoveWindowSubclass, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongW, SetWindowLongW, SetWindowPos, GWL_STYLE, SWP_FRAMECHANGED, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    };

    let hwnd = HWND(hwnd as _);
    unsafe {
        if !popup {
            // Winit will restore the regular styles as it switches to the decorated window.
            let _ = RemoveWindowSubclass(hwnd, Some(popup_window_proc), 0);
            return true;
        }
        if !SetWindowSubclass(hwnd, Some(popup_window_proc), 0, required_style as usize).as_bool() {
            return false;
        }
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let frameless = (style & !POPUP_CAPTION_STYLES) | required_style;
        if style != frameless {
            SetWindowLongW(hwnd, GWL_STYLE, frameless as i32);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
            );
        }
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        style & (POPUP_CAPTION_STYLES | required_style) == required_style
    }
}

unsafe extern "system" fn popup_window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    required_style: usize,
) -> LRESULT {
    use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, STYLESTRUCT, WM_NCACTIVATE, WM_NCDESTROY, WM_STYLECHANGING, WS_POPUP,
    };

    if message == WM_NCDESTROY {
        let _ = unsafe { RemoveWindowSubclass(hwnd, Some(popup_window_proc), id) };
    }
    let lparam = if message == WM_NCACTIVATE && required_style == WS_POPUP.0 as usize {
        // Let winit track activation without asking DefWindowProc to repaint the frame.
        LPARAM(-1)
    } else {
        lparam
    };
    let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
    if message == WM_STYLECHANGING && wparam.0 as i32 == GWL_STYLE.0 {
        // Winit can rewrite the style when showing the window or changing its taskbar state.
        // Keep the caption out of the extended Acrylic frame on every such update.
        let change = unsafe { &mut *(lparam.0 as *mut STYLESTRUCT) };
        change.styleNew = (change.styleNew & !POPUP_CAPTION_STYLES) | required_style as u32;
    }
    result
}

pub enum WindowChrome {
    Main,
    Tray,
    Flyout,
}

/// Dress the window and report whether its client area can use the Acrylic backdrop.
pub fn apply_window_chrome(
    hwnd: isize,
    dark: bool,
    transparency: bool,
    chrome: WindowChrome,
) -> bool {
    use windows::Win32::Graphics::Dwm::{
        DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMNCRP_ENABLED,
        DWMNCRP_USEWINDOWSTYLE, DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW, DWMWA_NCRENDERING_POLICY,
        DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_USE_IMMERSIVE_DARK_MODE,
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    };
    use windows::Win32::UI::Controls::MARGINS;
    use windows::Win32::UI::WindowsAndMessaging::WS_POPUP;

    let decorated = matches!(chrome, WindowChrome::Main);
    // A separate flyout never needs overlapped-window chrome. Keep its popup style even
    // when winit rewrites the window flags on a later show or hide.
    let frame_ready = match chrome {
        WindowChrome::Main => true,
        WindowChrome::Tray => set_popup_frame(hwnd, true),
        WindowChrome::Flyout => set_frame_style(hwnd, true, WS_POPUP.0),
    };
    let transparency = transparency && frame_ready;
    let hwnd = windows::Win32::Foundation::HWND(hwnd as *mut std::ffi::c_void);
    unsafe {
        let dark_mode: u32 = dark.into();
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_mode as *const u32 as *const _,
            std::mem::size_of::<u32>() as u32,
        );
        let disable_transitions = u32::from(!decorated);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_TRANSITIONS_FORCEDISABLED,
            (&disable_transitions as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        // Without caption styles DWM can disable its non-client rendering, even when it
        // accepts the Acrylic backdrop and the frame extension. Enable it for the flyout.
        let rendering_policy = if transparency && !decorated {
            DWMNCRP_ENABLED
        } else {
            DWMNCRP_USEWINDOWSTYLE
        };
        let rendering = DwmSetWindowAttribute(
            hwnd,
            DWMWA_NCRENDERING_POLICY,
            (&rendering_policy.0 as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        );
        let backdrop = if transparency {
            DWMSBT_TRANSIENTWINDOW
        } else {
            DWMSBT_NONE
        };
        let material = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&backdrop.0 as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        );
        let acrylic = transparency && material.is_ok() && (decorated || rendering.is_ok());
        let frame = DwmExtendFrameIntoClientArea(
            hwnd,
            &MARGINS {
                cxLeftWidth: if acrylic { -1 } else { 0 },
                ..Default::default()
            },
        );
        let corners = DWMWCP_ROUND.0;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corners as *const i32 as *const _,
            std::mem::size_of::<i32>() as u32,
        );
        acrylic && frame.is_ok()
    }
}
