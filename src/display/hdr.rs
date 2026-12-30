use std::time::{Duration, Instant};

use anyhow::{bail, Result};

use super::apply::describe;
use super::ccd::luid_key;
use super::{enumerate, resolve, Desired, Monitor};

use windows::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, DisplayConfigSetDeviceInfo,
    DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO, DISPLAYCONFIG_DEVICE_INFO_HEADER,
    DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE, DISPLAYCONFIG_DEVICE_INFO_TYPE,
    DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO, DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE,
};
use windows::Win32::Foundation::{
    ERROR_CALL_NOT_IMPLEMENTED, ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER,
    ERROR_NOT_SUPPORTED, LUID,
};

// Windows SDK wingdi.h. windows-rs 0.62 does not expose these packets yet.
const GET_ADVANCED_COLOR_INFO_2: DISPLAYCONFIG_DEVICE_INFO_TYPE =
    DISPLAYCONFIG_DEVICE_INFO_TYPE(15);
const SET_HDR_STATE: DISPLAYCONFIG_DEVICE_INFO_TYPE = DISPLAYCONFIG_DEVICE_INFO_TYPE(16);
const HDR_SUPPORTED: u32 = 1 << 4;
const COLOR_MODE_HDR: u32 = 2;

#[repr(C)]
#[derive(Default)]
struct AdvancedColorInfo2 {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    flags: u32,
    color_encoding: u32,
    bits_per_color_channel: u32,
    active_color_mode: u32,
}

impl AdvancedColorInfo2 {
    fn hdr(&self) -> Hdr {
        Hdr {
            supported: self.flags & HDR_SUPPORTED != 0,
            enabled: self.active_color_mode == COLOR_MODE_HDR,
            set_request: SET_HDR_STATE,
        }
    }
}

fn header<T>(
    kind: DISPLAYCONFIG_DEVICE_INFO_TYPE,
    adapter: LUID,
    id: u32,
) -> DISPLAYCONFIG_DEVICE_INFO_HEADER {
    DISPLAYCONFIG_DEVICE_INFO_HEADER {
        r#type: kind,
        size: std::mem::size_of::<T>() as u32,
        adapterId: adapter,
        id,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hdr {
    pub supported: bool,
    pub enabled: bool,
    set_request: DISPLAYCONFIG_DEVICE_INFO_TYPE,
}

impl Hdr {
    pub(super) fn read(adapter: LUID, id: u32) -> Result<Self, i32> {
        let mut info = AdvancedColorInfo2 {
            header: header::<AdvancedColorInfo2>(GET_ADVANCED_COLOR_INFO_2, adapter, id),
            ..Default::default()
        };
        let code = unsafe { DisplayConfigGetDeviceInfo(std::ptr::from_mut(&mut info).cast()) };
        if code == 0 {
            return Ok(info.hdr());
        }
        if ![
            ERROR_INVALID_PARAMETER,
            ERROR_NOT_SUPPORTED,
            ERROR_INVALID_FUNCTION,
            ERROR_CALL_NOT_IMPLEMENTED,
        ]
        .iter()
        .any(|e| e.0 == code as u32)
        {
            return Err(code);
        }

        let mut legacy = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO {
            header: header::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>(
                DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
                adapter,
                id,
            ),
            ..Default::default()
        };
        let code = unsafe { DisplayConfigGetDeviceInfo(std::ptr::from_mut(&mut legacy).cast()) };
        if code != 0 {
            return Err(code);
        }
        let flags = unsafe { legacy.Anonymous.value };
        let supported = flags & 1 != 0 && flags & (1 << 2) == 0;
        Ok(Self {
            supported,
            enabled: supported && flags & 2 != 0,
            set_request: DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE,
        })
    }

    pub(super) fn set(self, adapter: LUID, id: u32, enable: bool) -> Result<(), i32> {
        // SET_HDR_STATE and SET_ADVANCED_COLOR_STATE have the same header + UINT32 layout.
        let mut request = DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE {
            header: header::<DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE>(self.set_request, adapter, id),
            ..Default::default()
        };
        request.Anonymous.value = u32::from(enable);
        let code = unsafe { DisplayConfigSetDeviceInfo(std::ptr::from_ref(&request).cast()) };
        if code == 0 {
            Ok(())
        } else {
            Err(code)
        }
    }
}

/// Return a reason to poll again until the requested mode is observed.
fn pending_hdr(
    monitor: &Monitor,
    want_on: bool,
    sent: &mut Option<(u64, u32)>,
) -> Result<Option<String>> {
    let name = &monitor.name;
    let hdr = match monitor.hdr {
        Ok(hdr) => hdr,
        Err(code) => {
            return Ok(Some(format!(
                "{name}: could not read HDR ({})",
                describe(code)
            )))
        }
    };
    if hdr.enabled == want_on {
        return Ok(None);
    }
    if !hdr.supported {
        return Ok(Some(format!("{name} does not support HDR")));
    }
    let target = (luid_key(monitor.adapter), monitor.target_id);
    if *sent != Some(target) {
        if let Err(code) = hdr.set(monitor.adapter, monitor.target_id, want_on) {
            bail!("{name}: could not set HDR ({})", describe(code));
        }
        *sent = Some(target);
    }
    let state = if want_on { "on" } else { "off" };
    Ok(Some(format!(
        "{name}: Windows accepted HDR {state}, but the active mode has not changed"
    )))
}

/// HDR is a per-target property, set separately and only once the monitor is live - so this
/// runs after the topology change and re-resolves the ids.
pub(super) fn apply_hdr(desired: &[Desired]) -> Result<()> {
    let mut wants: Vec<_> = desired
        .iter()
        .filter_map(|d| d.hdr.map(|on| (d.id.as_str(), on, None)))
        .collect();
    if wants.is_empty() {
        return Ok(());
    }

    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        let mut pending = Vec::new();
        match enumerate() {
            Ok(mut monitors) => {
                monitors.retain(|m| m.active);
                let mut errors = Vec::new();
                for (id, want_on, sent) in &mut wants {
                    let Some(monitor) = resolve(&monitors, id) else {
                        pending.push(format!("{} is not active", crate::config::short_label(id)));
                        continue;
                    };
                    match pending_hdr(monitor, *want_on, sent) {
                        Ok(None) => {}
                        Ok(Some(reason)) => pending.push(reason),
                        Err(e) => errors.push(e.to_string()),
                    }
                }
                if !errors.is_empty() {
                    bail!("{}", errors.join("; "));
                }
            }
            Err(e) => pending.push(format!("could not read active displays: {e}")),
        }
        if pending.is_empty() {
            return Ok(());
        }
        if Instant::now() >= deadline {
            bail!("HDR verification timed out: {}", pending.join("; "));
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, Profile, ProfileMatch, ProfileMonitor};
    use crate::display::Monitor;

    #[test]
    fn sdr_and_hdr_profiles_follow_the_active_color_mode() {
        let mut info = AdvancedColorInfo2 {
            // HDR-capable with HDR requested, currently running in WCG.
            flags: HDR_SUPPORTED | (1 << 5),
            active_color_mode: 1,
            ..Default::default()
        };
        let mut monitor = Monitor {
            id: "OLED".into(),
            name: "OLED".into(),
            active: true,
            geometry: None,
            refresh_hz: None,
            hdr: Ok(info.hdr()),
            hdr_edid: None,
            db_geometry: None,
            gdi_name: None,
            adapter: LUID::default(),
            target_id: 1,
        };
        let profile = |hdr| Profile {
            monitors: vec![ProfileMonitor {
                id: "OLED".into(),
                hdr,
                ..Default::default()
            }],
            ..Default::default()
        };
        let sdr = profile(Some(false));
        let hdr = profile(Some(true));
        let mut config = Config {
            profiles: vec![sdr.clone(), hdr.clone()],
            ..Default::default()
        };
        assert_eq!(
            config.profile_match(std::slice::from_ref(&monitor)),
            ProfileMatch::Current(0)
        );
        assert!(sdr.matches_current(std::slice::from_ref(&monitor)));
        assert!(!hdr.matches_current(std::slice::from_ref(&monitor)));
        info.active_color_mode = COLOR_MODE_HDR;
        monitor.hdr = Ok(info.hdr());
        assert_eq!(
            config.profile_match(std::slice::from_ref(&monitor)),
            ProfileMatch::Current(1)
        );
        monitor.refresh_hz = Some(120);
        for p in &mut config.profiles {
            p.monitors[0].refresh_hz = Some(280);
        }
        assert_eq!(
            config.profile_match(std::slice::from_ref(&monitor)),
            ProfileMatch::Restore(1)
        );
        assert!(hdr.matches_current(std::slice::from_ref(&monitor)));
        assert!(!sdr.matches_current(std::slice::from_ref(&monitor)));
        monitor.hdr = Err(5);
        assert_eq!(
            config.profile_match(std::slice::from_ref(&monitor)),
            ProfileMatch::None
        );
        assert!(!sdr.matches_current(std::slice::from_ref(&monitor)));
        assert!(profile(None).matches_current(std::slice::from_ref(&monitor)));
        monitor.active = false;
        assert!(!profile(None).matches_current(&[monitor]));
    }
}
