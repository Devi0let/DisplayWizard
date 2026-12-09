use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::{
    EnumDisplaySettingsExW, DEVMODEW, ENUM_CURRENT_SETTINGS, ENUM_DISPLAY_SETTINGS_MODE,
    ENUM_REGISTRY_SETTINGS,
};

use super::{Geometry, Mode, Monitor};

/// Position and resolution Windows keeps in the registry for a display device, including
/// devices that are currently switched off. This is how the preview can place a disabled
/// monitor where it actually belongs instead of parking it at the end of the row.
pub(super) fn registry_geometry(gdi_name: &str) -> Option<Geometry> {
    let devmode = registry_mode(gdi_name)?;
    if devmode.dmPelsWidth == 0 || devmode.dmPelsHeight == 0 {
        return None;
    }

    let position = unsafe { devmode.Anonymous1.Anonymous2.dmPosition };
    Some(Geometry {
        x: position.x,
        y: position.y,
        width: devmode.dmPelsWidth,
        height: devmode.dmPelsHeight,
    })
}

/// Video modes a monitor reports. Empty when Windows cannot tell us - typically a monitor that
/// is currently disabled, since the mode list comes from the GDI display device.
pub fn modes_of(monitor: &Monitor) -> Vec<Mode> {
    let Some(name) = &monitor.gdi_name else {
        return Vec::new();
    };
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();

    let mut modes = Vec::new();
    for index in 0.. {
        let mut devmode = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        let ok = unsafe {
            EnumDisplaySettingsExW(
                PCWSTR(wide.as_ptr()),
                ENUM_DISPLAY_SETTINGS_MODE(index),
                &mut devmode,
                Default::default(),
            )
        };
        if !ok.as_bool() {
            break;
        }
        if devmode.dmBitsPerPel < 32 || devmode.dmDisplayFrequency <= 1 {
            continue;
        }
        modes.push(Mode {
            width: devmode.dmPelsWidth,
            height: devmode.dmPelsHeight,
            refresh_hz: devmode.dmDisplayFrequency,
        });
    }

    modes.sort_unstable();
    modes.dedup();
    modes
}

/// What GDI thinks a display is doing right now. The CCD view and this one can disagree, and
/// when a monitor complains that the signal is out of range, the disagreement is the clue.
pub fn gdi_current(gdi_name: &str) -> Option<(u32, u32, u32)> {
    let wide: Vec<u16> = gdi_name.encode_utf16().chain(std::iter::once(0)).collect();
    let mut devmode = DEVMODEW {
        dmSize: std::mem::size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    let ok = unsafe {
        EnumDisplaySettingsExW(
            PCWSTR(wide.as_ptr()),
            ENUM_CURRENT_SETTINGS,
            &mut devmode,
            Default::default(),
        )
    };
    (ok.as_bool() && devmode.dmPelsWidth > 0).then_some((
        devmode.dmPelsWidth,
        devmode.dmPelsHeight,
        devmode.dmDisplayFrequency,
    ))
}

/// Refresh rates available at a given resolution, highest first.
pub fn refresh_rates_at(modes: &[Mode], width: u32, height: u32) -> Vec<u32> {
    let mut rates: Vec<u32> = modes
        .iter()
        .filter(|m| m.width == width && m.height == height)
        .map(|m| m.refresh_hz)
        .collect();
    rates.sort_unstable_by(|a, b| b.cmp(a));
    rates.dedup();
    rates
}

pub(super) fn registry_mode(gdi_name: &str) -> Option<DEVMODEW> {
    let wide: Vec<u16> = gdi_name.encode_utf16().chain(std::iter::once(0)).collect();
    let mut devmode = DEVMODEW {
        dmSize: std::mem::size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    let ok = unsafe {
        EnumDisplaySettingsExW(
            PCWSTR(wide.as_ptr()),
            ENUM_REGISTRY_SETTINGS,
            &mut devmode,
            Default::default(),
        )
    };
    ok.as_bool().then_some(devmode)
}
