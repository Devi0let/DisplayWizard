use windows::Win32::Devices::Display::QDC_ALL_PATHS;

use super::ccd::{query, target_name, PATH_ACTIVE};
use super::enumerate;
use super::modes::{gdi_current, modes_of, refresh_rates_at, registry_mode};
use crate::logline;

/// Raw dump of the display paths Windows reports, one line each. Diagnostics only: when
/// SetDisplayConfig rejects a topology, these flags are what decides it.
pub fn paths_probe() -> Vec<String> {
    let Ok(cfg) = query(QDC_ALL_PATHS) else {
        return vec!["QueryDisplayConfig failed".into()];
    };
    cfg.paths
        .iter()
        .map(|p| {
            let name = target_name(p.targetInfo.adapterId, p.targetInfo.id)
                .map(|(_, name)| name)
                .unwrap_or_else(|_| "?".into());
            format!(
                "{:<18} active={} flags=0x{:08x} src(id={} status=0x{:08x}) tgt(id={} status=0x{:08x} available={} rate={}/{} scanline={})",
                name,
                p.flags & PATH_ACTIVE != 0,
                p.flags,
                p.sourceInfo.id,
                p.sourceInfo.statusFlags,
                p.targetInfo.id,
                p.targetInfo.statusFlags,
                p.targetInfo.targetAvailable.as_bool(),
                p.targetInfo.refreshRate.Numerator,
                p.targetInfo.refreshRate.Denominator,
                p.targetInfo.scanLineOrdering.0,
            )
        })
        .collect()
}

/// Raw dump of what `ENUM_REGISTRY_SETTINGS` says about a display device. Diagnostics only -
/// `DisplayWizard-cli probe` prints it so a bug report can show what Windows actually reported.
pub fn registry_probe(gdi_name: &str) -> String {
    let Some(devmode) = registry_mode(gdi_name) else {
        return "EnumDisplaySettingsEx(ENUM_REGISTRY_SETTINGS) failed".into();
    };
    let position = unsafe { devmode.Anonymous1.Anonymous2.dmPosition };
    format!(
        "fields=0x{:08x} {}x{} at {:+},{:+} {} Hz {} bpp",
        devmode.dmFields.0,
        devmode.dmPelsWidth,
        devmode.dmPelsHeight,
        position.x,
        position.y,
        devmode.dmDisplayFrequency,
        devmode.dmBitsPerPel
    )
}

/// One line per active monitor, for the log: this is the evidence that says whether a layout
/// was ours, Windows', or something else's.
pub fn log_state(reason: &str) {
    match enumerate() {
        Ok(monitors) => {
            let summary: Vec<String> = monitors
                .iter()
                .map(|m| {
                    let geometry = match m.geometry {
                        Some(g) => format!("{}x{}@{:+},{:+}", g.width, g.height, g.x, g.y),
                        None => "off".into(),
                    };
                    let refresh = m
                        .refresh_hz
                        .map(|hz| format!("{hz}Hz"))
                        .unwrap_or_else(|| "-".into());
                    let gdi = m
                        .gdi_name
                        .as_deref()
                        .and_then(gdi_current)
                        .map(|(w, h, hz)| format!(" gdi={w}x{h}@{hz}"))
                        .unwrap_or_default();
                    let offered = if m.active {
                        let modes = modes_of(m);
                        m.geometry
                            .map(|g| refresh_rates_at(&modes, g.width, g.height))
                            .filter(|rates| !rates.is_empty())
                            .map(|rates| {
                                format!(
                                    " offered={}",
                                    rates
                                        .iter()
                                        .map(u32::to_string)
                                        .collect::<Vec<_>>()
                                        .join("/")
                                )
                            })
                            .unwrap_or_default()
                    } else {
                        String::new()
                    };
                    format!(
                        "{}[{} {}{}{} src{} hdr={}{}]",
                        m.name,
                        geometry,
                        refresh,
                        gdi,
                        offered,
                        m.gdi_name
                            .as_deref()
                            .unwrap_or("?")
                            .trim_start_matches(r"\\.\DISPLAY"),
                        match m.hdr {
                            Ok(hdr) if hdr.enabled => "on",
                            Ok(_) => "off",
                            Err(_) => "unknown",
                        },
                        if m.is_primary() { " primary" } else { "" },
                    )
                })
                .collect();
            logline!("state ({reason}): {}", summary.join(" | "));
        }
        Err(e) => logline!("state ({reason}): cannot read the display config: {e}"),
    }
}
