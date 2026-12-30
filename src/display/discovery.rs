use std::collections::HashMap;

use anyhow::Result;
use windows::Win32::Devices::Display::{QDC_ALL_PATHS, QDC_DATABASE_CURRENT};

use super::ccd::{luid_key, query, source_mode_of, source_name, target_name, PATH_ACTIVE};
use super::modes::registry_geometry;
use super::{edid, Geometry, Hdr, Monitor};

/// Positions Windows has persisted for the currently connected set of monitors, keyed by
/// adapter + target. `QDC_DATABASE_CURRENT` answers "where would this display go if it were
/// switched on", which is exactly what the preview needs for a disabled monitor.
fn database_geometry() -> HashMap<(u64, u32), Geometry> {
    let mut map = HashMap::new();
    let Ok(cfg) = query(QDC_DATABASE_CURRENT) else {
        return map;
    };
    for path in &cfg.paths {
        if let Some(mode) = source_mode_of(&cfg, path) {
            map.insert(
                (luid_key(path.targetInfo.adapterId), path.targetInfo.id),
                Geometry {
                    x: mode.position.x,
                    y: mode.position.y,
                    width: mode.width,
                    height: mode.height,
                },
            );
        }
    }
    map
}

/// Every monitor Windows currently sees: active ones first, ordered left to right.
pub fn enumerate() -> Result<Vec<Monitor>> {
    discover(false)
}

/// An incomplete active set could look like a different, smaller saved profile.
/// Only automatic restoration needs to reject the whole snapshot in this case.
pub(crate) fn enumerate_for_restore() -> Result<Vec<Monitor>> {
    discover(true)
}

fn discover(require_all_active: bool) -> Result<Vec<Monitor>> {
    let cfg = query(QDC_ALL_PATHS)?;
    let database = database_geometry();
    let mut by_id: HashMap<String, Monitor> = HashMap::new();

    for path in &cfg.paths {
        let Ok((id, name)) = target_name(path.targetInfo.adapterId, path.targetInfo.id) else {
            continue; // target vanished mid-enumeration; skip it
        };
        if id.is_empty() {
            // Phantom targets: connectors with nothing plugged in report no device path.
            continue;
        }
        // One monitor can show up on several paths (one per source); the active one wins.
        if by_id.get(&id).is_some_and(|existing| existing.active) {
            continue;
        }
        let active = path.flags & PATH_ACTIVE != 0;
        let geometry = if active {
            source_mode_of(&cfg, path).map(|m| Geometry {
                x: m.position.x,
                y: m.position.y,
                width: m.width,
                height: m.height,
            })
        } else {
            None
        };
        let refresh_hz = {
            let r = path.targetInfo.refreshRate;
            (active && r.Denominator != 0)
                .then(|| (r.Numerator as f32 / r.Denominator as f32).round() as u32)
        };

        let gdi_name = source_name(path.sourceInfo.adapterId, path.sourceInfo.id);
        let hdr = Hdr::read(path.targetInfo.adapterId, path.targetInfo.id);
        let hdr_edid = if !active || hdr.is_err() {
            edid::hdr_support(&id)
        } else {
            None
        };
        let entry = Monitor {
            id: id.clone(),
            name,
            active,
            geometry,
            refresh_hz,
            hdr,
            hdr_edid,
            db_geometry: database
                .get(&(luid_key(path.targetInfo.adapterId), path.targetInfo.id))
                .copied()
                .or_else(|| gdi_name.as_deref().and_then(registry_geometry)),
            gdi_name,
            adapter: path.targetInfo.adapterId,
            target_id: path.targetInfo.id,
        };
        by_id.insert(id, entry);
    }

    let mut monitors: Vec<Monitor> = by_id.into_values().collect();
    if require_all_active {
        let paths = cfg
            .paths
            .iter()
            .filter(|p| p.flags & PATH_ACTIVE != 0)
            .count();
        anyhow::ensure!(
            monitors.iter().filter(|m| m.active).count() == paths,
            "could not identify every active display"
        );
    }
    monitors.sort_by_key(|m| {
        let (x, y) = m
            .geometry
            .map(|g| (g.x, g.y))
            .unwrap_or((i32::MAX, i32::MAX));
        (!m.active, x, y, m.name.clone())
    });
    Ok(monitors)
}
