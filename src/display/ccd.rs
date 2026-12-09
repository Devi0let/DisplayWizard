use anyhow::{bail, Result};
use windows::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig,
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
    DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE, DISPLAYCONFIG_PATH_INFO,
    DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_SOURCE_MODE, DISPLAYCONFIG_TARGET_DEVICE_NAME,
    QUERY_DISPLAY_CONFIG_FLAGS,
};
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, LUID};

/// `DISPLAYCONFIG_PATH_ACTIVE` - not exposed by windows-rs metadata (it is a plain `#define`).
pub(super) const PATH_ACTIVE: u32 = 0x0000_0001;
/// `DISPLAYCONFIG_PATH_MODE_IDX_INVALID` - "no mode supplied, pick one from the database".
pub(super) const MODE_IDX_INVALID: u32 = 0xffff_ffff;

pub(super) struct RawConfig {
    pub(super) paths: Vec<DISPLAYCONFIG_PATH_INFO>,
    pub(super) modes: Vec<DISPLAYCONFIG_MODE_INFO>,
}

pub(super) fn luid_key(luid: LUID) -> u64 {
    ((luid.HighPart as u32 as u64) << 32) | luid.LowPart as u64
}

pub(super) fn query(flags: QUERY_DISPLAY_CONFIG_FLAGS) -> Result<RawConfig> {
    // The display set can change between sizing and querying, hence the retry loop.
    for _ in 0..8 {
        let mut n_paths: u32 = 0;
        let mut n_modes: u32 = 0;
        let err = unsafe { GetDisplayConfigBufferSizes(flags, &mut n_paths, &mut n_modes) };
        if err != ERROR_SUCCESS {
            bail!("GetDisplayConfigBufferSizes failed (win32 error {})", err.0);
        }

        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); n_paths as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); n_modes as usize];
        let err = unsafe {
            QueryDisplayConfig(
                flags,
                &mut n_paths,
                paths.as_mut_ptr(),
                &mut n_modes,
                modes.as_mut_ptr(),
                None,
            )
        };
        if err == ERROR_INSUFFICIENT_BUFFER {
            continue;
        }
        if err != ERROR_SUCCESS {
            bail!("QueryDisplayConfig failed (win32 error {})", err.0);
        }
        paths.truncate(n_paths as usize);
        modes.truncate(n_modes as usize);
        return Ok(RawConfig { paths, modes });
    }
    bail!("display configuration kept changing while reading it");
}

/// Resolve the stable device path plus friendly name of a display path target.
pub(super) fn target_name(adapter: LUID, target_id: u32) -> Result<(String, String)> {
    let mut req = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
    req.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
    req.header.size = std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32;
    req.header.adapterId = adapter;
    req.header.id = target_id;

    let code = unsafe { DisplayConfigGetDeviceInfo(&mut req.header) };
    if code != ERROR_SUCCESS.0 as i32 {
        bail!("DisplayConfigGetDeviceInfo failed (code {code})");
    }

    let path = wide_to_string(&req.monitorDevicePath);
    let mut name = wide_to_string(&req.monitorFriendlyDeviceName);
    if name.is_empty() {
        name = format!("Display {target_id}");
    }
    Ok((path, name))
}

/// GDI device name of a source, e.g. `\\.\DISPLAY2`.
pub(super) fn source_name(adapter: LUID, source_id: u32) -> Option<String> {
    let mut req = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
    req.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
    req.header.size = std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
    req.header.adapterId = adapter;
    req.header.id = source_id;

    let code = unsafe { DisplayConfigGetDeviceInfo(&mut req.header) };
    if code != ERROR_SUCCESS.0 as i32 {
        return None;
    }
    let name = wide_to_string(&req.viewGdiDeviceName);
    (!name.is_empty()).then_some(name)
}

fn wide_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_string()
}

pub(super) fn source_mode_of(
    cfg: &RawConfig,
    path: &DISPLAYCONFIG_PATH_INFO,
) -> Option<DISPLAYCONFIG_SOURCE_MODE> {
    let idx = unsafe { path.sourceInfo.Anonymous.modeInfoIdx };
    let mode = cfg.modes.get(idx as usize)?;
    if mode.infoType != DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE {
        return None;
    }
    Some(unsafe { mode.Anonymous.sourceMode })
}
