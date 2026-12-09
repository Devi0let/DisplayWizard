use std::time::Duration;

use anyhow::Result;
use windows::Win32::Devices::Display::{SDC_APPLY, SDC_VALIDATE};
use windows::Win32::Foundation::ERROR_SUCCESS;

use super::hdr::apply_hdr;
use super::topology::set_topology;
use super::{enumerate, log_state, resolve, same_display, Desired};
use crate::logline;

/// What actually happened when a profile was applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Applied {
    /// False when Windows took the monitors but refused the saved positions, resolutions or
    /// refresh rates and arranged the desktop itself.
    pub layout_exact: bool,
}

/// Is the live layout what `desired` asked for?
pub fn matches(desired: &[Desired]) -> bool {
    let Ok(mut monitors) = enumerate() else {
        return false;
    };
    monitors.retain(|m| m.active);
    if desired.is_empty() || monitors.len() != desired.len() {
        return false;
    }
    monitors
        .iter()
        .all(|m| desired.iter().any(|want| same_display(&m.id, &want.id)))
        && desired.iter().all(|want| {
            resolve(&monitors, &want.id)
                .is_some_and(|live| live.matches_mode(want.geometry, want.refresh_hz))
        })
}

/// Win32 error code as something readable in a log line.
pub(super) fn describe(code: i32) -> String {
    if code == ERROR_SUCCESS.0 as i32 {
        "ok".into()
    } else {
        format!("error {code} ({})", std::io::Error::from_raw_os_error(code))
    }
}

pub fn apply(desired: &[Desired]) -> Result<Applied> {
    for want in desired {
        logline!(
            "apply wants {} at {:?} {:?}Hz hdr={:?}",
            crate::config::short_label(&want.id),
            want.geometry
                .map(|g| format!("{}x{}@{:+},{:+}", g.width, g.height, g.x, g.y)),
            want.refresh_hz,
            want.hdr
        );
    }
    // A profile can change just HDR. Reapplying the topology can blank unrelated screens.
    if desired.iter().any(|want| want.hdr.is_some()) && matches(desired) {
        apply_hdr(desired)?;
        log_state("after HDR-only apply");
        return Ok(Applied { layout_exact: true });
    }
    let mut applied = set_topology(desired, SDC_APPLY)?;

    // Windows reporting success is not proof that it did as it was told, so read the result
    // back rather than trusting the return code.
    if applied.layout_exact && !matches(desired) {
        logline!("applied, but reading it back shows a different layout");
        applied.layout_exact = false;
    }

    if !applied.layout_exact {
        // The monitors are lit now, which is usually why the first attempt failed: a display
        // coming back from standby has not finished enumerating its modes, so the saved
        // layout is momentarily impossible. Once the topology is up, the same request tends
        // to be accepted - and this second pass re-reads the paths, because turning displays
        // on and off can reshuffle which source drives which monitor.
        std::thread::sleep(Duration::from_millis(700));
        if let Ok(second) = set_topology(desired, SDC_APPLY) {
            applied = second;
        }
        if applied.layout_exact && !matches(desired) {
            applied.layout_exact = false;
        }
    }

    apply_hdr(desired)?;
    log_state(if applied.layout_exact {
        "after apply"
    } else {
        "after apply, layout not exact"
    });
    Ok(applied)
}

/// Ask Windows whether it would accept this profile, without changing anything. Used by
/// `DisplayWizard-cli validate` and handy when a profile stops working.
pub fn validate(desired: &[Desired]) -> Result<()> {
    set_topology(desired, SDC_VALIDATE).map(|_| ())
}
