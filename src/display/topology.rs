use std::collections::HashSet;
use std::time::Duration;

use anyhow::{bail, Result};
use windows::Win32::Devices::Display::{
    SetDisplayConfig, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE,
    DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_PIXELFORMAT_32BPP, DISPLAYCONFIG_RATIONAL,
    DISPLAYCONFIG_SCANLINE_ORDERING_PROGRESSIVE, DISPLAYCONFIG_SCANLINE_ORDERING_UNSPECIFIED,
    DISPLAYCONFIG_SOURCE_MODE, QDC_ALL_PATHS, SDC_ALLOW_CHANGES, SDC_APPLY,
    SDC_FORCE_MODE_ENUMERATION, SDC_SAVE_TO_DATABASE, SDC_USE_SUPPLIED_DISPLAY_CONFIG,
    SDC_VALIDATE, SET_DISPLAY_CONFIG_FLAGS,
};
use windows::Win32::Foundation::{ERROR_SUCCESS, POINTL};

use super::apply::{describe, Applied};
use super::ccd::{luid_key, query, target_name, MODE_IDX_INVALID, PATH_ACTIVE};
use super::{same_display, Desired, Geometry};
use crate::logline;

/// `DISPLAYCONFIG_SOURCE_IN_USE` marks a source currently driving another display.
const SOURCE_IN_USE: u32 = 0x0000_0001;

pub(super) fn set_topology(
    desired: &[Desired],
    mode_flag: SET_DISPLAY_CONFIG_FLAGS,
) -> Result<Applied> {
    if desired.is_empty() {
        bail!("a profile must keep at least one monitor enabled");
    }
    let cfg = query(QDC_ALL_PATHS)?;
    let chosen = select_paths(&cfg.paths, desired)?;
    let (mut paths, modes) = build_configuration(chosen);
    submit_configuration(&mut paths, &modes, mode_flag)
}

fn select_paths<'a>(
    paths: &[DISPLAYCONFIG_PATH_INFO],
    desired: &'a [Desired],
) -> Result<Vec<(DISPLAYCONFIG_PATH_INFO, &'a Desired)>> {
    let mut chosen: Vec<(DISPLAYCONFIG_PATH_INFO, &Desired)> = Vec::new();
    let mut taken_sources: HashSet<(u64, u32)> = HashSet::new();
    let mut taken_ids: HashSet<String> = HashSet::new();

    // Three passes, best candidate first: the path a monitor is already lit through, then an
    // idle path on a free source, and only then one whose source another display is still
    // using. Grabbing a busy source when a free one exists makes Windows shuffle sources
    // around for nothing - and that shuffling is where ERROR_INVALID_PARAMETER comes from.
    for pass in 0..3 {
        for path in paths {
            let is_active = path.flags & PATH_ACTIVE != 0;
            let source_busy = path.sourceInfo.statusFlags & SOURCE_IN_USE != 0;
            let wanted_pass = match (is_active, source_busy) {
                (true, _) => 0,
                (false, false) => 1,
                (false, true) => 2,
            };
            if wanted_pass != pass || !path.targetInfo.targetAvailable.as_bool() {
                continue;
            }
            let Ok((id, _)) = target_name(path.targetInfo.adapterId, path.targetInfo.id) else {
                continue;
            };
            // Tolerant match: a monitor may report a different EDID id than the one stored.
            let Some(d) = desired.iter().find(|d| same_display(&d.id, &id)) else {
                continue;
            };
            if taken_ids.contains(&id) {
                continue;
            }
            let source = (luid_key(path.sourceInfo.adapterId), path.sourceInfo.id);
            if !taken_sources.insert(source) {
                continue;
            }
            taken_ids.insert(id);
            chosen.push((*path, d));
        }
    }

    if chosen.len() != desired.len() {
        let missing: Vec<&str> = desired
            .iter()
            .filter(|d| !taken_ids.iter().any(|id| same_display(id, &d.id)))
            .map(|d| d.id.as_str())
            .collect();
        bail!(
            "{} monitor(s) of this profile are not connected right now: {}",
            missing.len(),
            missing.join(", ")
        );
    }
    Ok(chosen)
}

fn build_configuration(
    chosen: Vec<(DISPLAYCONFIG_PATH_INFO, &Desired)>,
) -> (Vec<DISPLAYCONFIG_PATH_INFO>, Vec<DISPLAYCONFIG_MODE_INFO>) {
    let mut paths = Vec::with_capacity(chosen.len());
    let mut modes: Vec<DISPLAYCONFIG_MODE_INFO> = Vec::new();

    // Windows anchors the desktop at (0, 0): the supplied layout must put one source there, or
    // SetDisplayConfig answers ERROR_INVALID_PARAMETER. Shift the whole arrangement by the
    // monitor that was primary when the profile was saved - or, if that one is not part of this
    // profile, by its top-left corner, which then becomes the primary.
    let origin = {
        let geometries: Vec<Geometry> = chosen
            .iter()
            .filter_map(|(_, want)| want.geometry)
            .collect();
        let was_primary = geometries.iter().find(|g| g.x == 0 && g.y == 0).copied();
        match was_primary {
            Some(_) => (0, 0),
            None => (
                geometries.iter().map(|g| g.x).min().unwrap_or(0),
                geometries.iter().map(|g| g.y).min().unwrap_or(0),
            ),
        }
    };

    for (mut path, want) in chosen {
        // Only the active bit survives. QueryDisplayConfig also reports flags such as
        // DISPLAYCONFIG_PATH_SUPPORT_VIRTUAL_MODE and read-only status flags; handing those
        // back without asking for virtual-mode awareness is another way to earn error 87.
        path.flags = PATH_ACTIVE;
        path.sourceInfo.statusFlags = 0;
        path.targetInfo.statusFlags = 0;
        path.sourceInfo.Anonymous.modeInfoIdx = MODE_IDX_INVALID;
        // The refresh rate below is only honoured while no target mode is supplied.
        path.targetInfo.Anonymous.modeInfoIdx = MODE_IDX_INVALID;

        if let Some(hz) = want.refresh_hz {
            path.targetInfo.refreshRate = DISPLAYCONFIG_RATIONAL {
                Numerator: hz,
                Denominator: 1,
            };
            path.targetInfo.scanLineOrdering = DISPLAYCONFIG_SCANLINE_ORDERING_PROGRESSIVE;
        }

        if let Some(g) = want.geometry {
            // Supply only the source mode (position + resolution) and let Windows pick a
            // matching target mode - hand-building a full VIDEO_SIGNAL_INFO is fragile and
            // buys nothing here.
            let mut mode = DISPLAYCONFIG_MODE_INFO {
                infoType: DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE,
                id: path.sourceInfo.id,
                adapterId: path.sourceInfo.adapterId,
                ..Default::default()
            };
            mode.Anonymous.sourceMode = DISPLAYCONFIG_SOURCE_MODE {
                width: g.width,
                height: g.height,
                pixelFormat: DISPLAYCONFIG_PIXELFORMAT_32BPP,
                position: POINTL {
                    x: g.x - origin.0,
                    y: g.y - origin.1,
                },
            };
            path.sourceInfo.Anonymous.modeInfoIdx = modes.len() as u32;
            modes.push(mode);
        }
        paths.push(path);
    }
    (paths, modes)
}

fn submit_configuration(
    paths: &mut [DISPLAYCONFIG_PATH_INFO],
    modes: &[DISPLAYCONFIG_MODE_INFO],
    mode_flag: SET_DISPLAY_CONFIG_FLAGS,
) -> Result<Applied> {
    // Applying stays forgiving (SDC_ALLOW_CHANGES lets Windows adjust what it cannot honour
    // exactly), while validating is strict on purpose - otherwise it would approve anything.
    let mut flags = mode_flag | SDC_USE_SUPPLIED_DISPLAY_CONFIG;
    if mode_flag == SDC_APPLY {
        flags |= SDC_ALLOW_CHANGES | SDC_SAVE_TO_DATABASE;
    }

    let first = unsafe {
        SetDisplayConfig(
            Some(paths),
            if modes.is_empty() { None } else { Some(modes) },
            flags,
        )
    };
    if first == ERROR_SUCCESS.0 as i32 {
        return Ok(Applied { layout_exact: true });
    }
    if mode_flag == SDC_VALIDATE {
        bail!("Windows would not accept this profile exactly as saved (code {first}); applying it would fall back to a layout of its own choosing");
    }

    // Retry without stored geometry or refresh rates if Windows rejected them.
    for path in paths.iter_mut() {
        path.sourceInfo.Anonymous.modeInfoIdx = MODE_IDX_INVALID;
        path.targetInfo.Anonymous.modeInfoIdx = MODE_IDX_INVALID;
        path.targetInfo.refreshRate = DISPLAYCONFIG_RATIONAL::default();
        path.targetInfo.scanLineOrdering = DISPLAYCONFIG_SCANLINE_ORDERING_UNSPECIFIED;
    }
    let second = unsafe { SetDisplayConfig(Some(paths), None, flags | SDC_ALLOW_CHANGES) };
    logline!("SetDisplayConfig topology only -> {}", describe(second));
    if second != ERROR_SUCCESS.0 as i32 {
        // Windows may still be settling. Give it time before forcing a fresh mode enumeration.
        std::thread::sleep(Duration::from_millis(400));
        let third =
            unsafe { SetDisplayConfig(Some(paths), None, flags | SDC_FORCE_MODE_ENUMERATION) };
        logline!(
            "SetDisplayConfig topology only, forced mode enumeration -> {}",
            describe(third)
        );
        if third != ERROR_SUCCESS.0 as i32 {
            bail!(
                "Windows refused this profile: {} (codes {first}/{second}/{third}) - run `DisplayWizard-cli probe` for the raw display paths",
                std::io::Error::from_raw_os_error(third)
            );
        }
    }
    Ok(Applied {
        layout_exact: false,
    })
}
