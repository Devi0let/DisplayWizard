//! Thin, safe-ish wrapper over the Windows CCD API (Connecting and Configuring Displays).
//!
//! * [`enumerate`] - every display path Windows knows about (attached, active or not).
//! * [`apply`] - make exactly the requested set of monitors active, optionally at a given
//!   position, resolution and refresh rate, with HDR on or off.
//! * [`modes_of`] - the video modes a monitor reports, so the UI can offer only real choices.
//!
//! Monitors are identified by `monitorDevicePath` (e.g.
//! `\\?\DISPLAY#SAM0D49#5&114883ec&0&UID4352#{e6f07b5f-...}`). It encodes the EDID id plus
//! the physical connector. Windows can assign a different instance after a driver reinstall.

use windows::Win32::Foundation::LUID;

mod apply;
mod ccd;
mod diagnostics;
mod discovery;
mod edid;
mod hdr;
mod modes;
mod topology;

pub use apply::{apply, matches, validate, Applied};
pub use diagnostics::{log_state, paths_probe, registry_probe};
pub use discovery::enumerate;
pub(crate) use discovery::enumerate_for_restore;
pub use hdr::Hdr;
pub use modes::{gdi_current, modes_of, refresh_rates_at};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Geometry {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// A video mode the monitor reports as supported.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Mode {
    pub width: u32,
    pub height: u32,
    pub refresh_hz: u32,
}

#[derive(Clone, Debug)]
pub struct Monitor {
    /// Stable identity, used as the key inside profiles.
    pub id: String,
    /// Friendly EDID name, e.g. `OMEN 27q`. Falls back to the connector when the EDID has none.
    pub name: String,
    pub active: bool,
    /// Desktop rectangle. `Some` for active monitors, `None` for attached-but-disabled ones.
    pub geometry: Option<Geometry>,
    pub refresh_hz: Option<u32>,
    pub hdr: Result<Hdr, i32>,
    hdr_edid: Option<bool>,
    /// Where Windows itself would place this monitor, straight from its persistence database.
    /// That is how a display which is currently off can still be drawn where it belongs.
    pub db_geometry: Option<Geometry>,
    /// GDI device name (`\\.\DISPLAY1`), needed to enumerate video modes.
    pub gdi_name: Option<String>,
    adapter: LUID,
    target_id: u32,
}

/// The pieces of a `monitorDevicePath` that identify a display: the EDID id and the adapter
/// instance, whose tail is the connector token (`...&UID4355`).
///
/// `\\?\DISPLAY#SAM79AB#5&114883ec&0&UID4355#{e6f07b5f-...}`
/// -> (`SAM79AB`, `5&114883ec&0&UID4355`)
fn id_parts(id: &str) -> Option<(&str, &str)> {
    let mut parts = id.split('#').skip(1);
    Some((parts.next()?, parts.next()?))
}

/// Are these two device paths the same physical screen?
///
/// Normally the paths match exactly. Some monitors, though, report a different EDID product
/// code depending on the mode they are in - a Samsung Odyssey shows up as `SAM79AC` one minute
/// and `SAM79AB` the next - which would silently break every saved profile. So a same-vendor
/// display on the same connector of the same adapter counts as the same monitor.
pub fn same_display(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    match (id_parts(a), id_parts(b)) {
        (Some((edid_a, port_a)), Some((edid_b, port_b))) => {
            port_a.eq_ignore_ascii_case(port_b)
                && edid_a.len() >= 3
                && edid_b.len() >= 3
                && edid_a[..3].eq_ignore_ascii_case(&edid_b[..3])
        }
        _ => false,
    }
}

/// Find the monitor a stored profile entry refers to.
pub fn resolve<'a>(monitors: &'a [Monitor], stored_id: &str) -> Option<&'a Monitor> {
    monitors
        .iter()
        .find(|m| m.id == stored_id)
        .or_else(|| monitors.iter().find(|m| same_display(&m.id, stored_id)))
}

/// Recognize a reinstalled adapter when only the numeric instance before `UID` changed.
/// Require the full EDID model code here, since the device paths no longer share an instance.
pub(crate) fn same_reinstalled_display(a: &str, b: &str) -> bool {
    fn parts(id: &str) -> Option<(&str, &str, u32)> {
        let (model, instance) = id_parts(id)?;
        let (prefix, target) = instance.rsplit_once('&')?;
        let (adapter, ordinal) = prefix.rsplit_once('&')?;
        let uid = target.get(3..)?.parse().ok()?;
        if !target.get(..3)?.eq_ignore_ascii_case("UID")
            || uid == 0
            || ordinal.parse::<u32>().is_err()
        {
            return None;
        }
        Some((model, adapter, uid))
    }

    match (parts(a), parts(b)) {
        (Some((model_a, adapter_a, uid_a)), Some((model_b, adapter_b, uid_b))) => {
            model_a.eq_ignore_ascii_case(model_b)
                && adapter_a.eq_ignore_ascii_case(adapter_b)
                && uid_a == uid_b
        }
        _ => false,
    }
}

impl Monitor {
    pub(crate) fn matches_mode(&self, geometry: Option<Geometry>, refresh_hz: Option<u32>) -> bool {
        geometry.is_none_or(|geometry| self.geometry == Some(geometry))
            && refresh_hz.is_none_or(|refresh_hz| self.refresh_hz == Some(refresh_hz))
    }

    #[cfg(test)]
    pub(crate) fn for_test(id: &str, geometry: Geometry, active: bool) -> Self {
        Self {
            id: id.into(),
            name: id.into(),
            active,
            geometry: active.then_some(geometry),
            refresh_hz: Some(60),
            hdr: Err(0),
            hdr_edid: None,
            db_geometry: Some(geometry),
            gdi_name: None,
            adapter: LUID::default(),
            target_id: 0,
        }
    }

    pub fn hdr_setting(&self) -> Option<bool> {
        self.hdr
            .ok()
            .filter(|hdr| hdr.supported)
            .map(|hdr| hdr.enabled)
    }

    pub fn hdr_supported(&self) -> Option<bool> {
        match self.hdr {
            Ok(hdr) if self.active || hdr.supported => Some(hdr.supported),
            _ => self
                .hdr_edid
                .or_else(|| self.hdr.ok().map(|hdr| hdr.supported)),
        }
    }

    /// On Windows the primary display is by definition the one whose source sits at (0, 0).
    pub fn is_primary(&self) -> bool {
        matches!(self.geometry, Some(g) if g.x == 0 && g.y == 0)
    }
}

/// What a profile asks for: this monitor on, and how.
#[derive(Clone, Debug, Default)]
pub struct Desired {
    pub id: String,
    pub geometry: Option<Geometry>,
    pub refresh_hz: Option<u32>,
    /// `None` leaves HDR alone, `Some` forces it on or off.
    pub hdr: Option<bool>,
}
