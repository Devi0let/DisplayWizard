//! On-disk state for installed and portable builds.
//!
//! The file is meant to be hand-editable, so every field is optional and unknown keys are
//! tolerated. A profile stores monitor ids plus - optionally - the geometry, refresh rate and
//! HDR state captured when it was created.

use serde::{Deserialize, Serialize};

use crate::display::{self, Desired, Geometry, Monitor};

mod storage;
#[cfg(test)]
mod tests;

pub use storage::{config_dir, config_path, select_folder};

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Config {
    pub settings: Settings,
    pub profiles: Vec<Profile>,
    /// Every monitor seen at least once, with the last place it sat on the desktop. Lets the
    /// UI name and position a display that is currently switched off.
    pub known_monitors: Vec<KnownMonitor>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    pub language: crate::i18n::Language,
    /// Close the popup right after a profile is applied.
    pub hide_after_apply: bool,
    /// Show the keyboard shortcut in each profile card.
    pub show_hotkey_hints: bool,
    pub check_updates_automatically: bool,
    /// Mirrored into `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
    pub start_with_windows: bool,
    /// Re-apply the matching profile when the displays come back from standby or a monitor
    /// reappears. Never changes *which* monitors are on - it only restores the arrangement of
    /// a profile that already matches what is lit.
    pub restore_after_wake: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: Default::default(),
            hide_after_apply: true,
            show_hotkey_hints: true,
            check_updates_automatically: true,
            start_with_windows: false,
            restore_after_wake: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    /// Accelerator string parsed by `global-hotkey`, e.g. `Ctrl+Alt+1`.
    pub hotkey: Option<String>,
    pub monitors: Vec<ProfileMonitor>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct ProfileMonitor {
    pub id: String,
    /// Purely cosmetic, kept so the config file stays readable.
    pub label: Option<String>,
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub refresh_hz: Option<u32>,
    /// `None` leaves HDR untouched when the profile is applied.
    pub hdr: Option<bool>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct KnownMonitor {
    pub id: String,
    pub label: String,
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

impl KnownMonitor {
    pub fn geometry(&self) -> Option<Geometry> {
        Some(Geometry {
            x: self.x?,
            y: self.y?,
            width: self.width?,
            height: self.height?,
        })
    }
}

impl ProfileMonitor {
    pub fn geometry(&self) -> Option<Geometry> {
        Some(Geometry {
            x: self.x?,
            y: self.y?,
            width: self.width?,
            height: self.height?,
        })
    }

    pub fn from_monitor(m: &Monitor) -> Self {
        let g = m.geometry;
        Self {
            id: m.id.clone(),
            label: Some(m.name.clone()),
            x: g.map(|g| g.x),
            y: g.map(|g| g.y),
            width: g.map(|g| g.width),
            height: g.map(|g| g.height),
            refresh_hz: m.refresh_hz,
            hdr: m.hdr_setting(),
        }
    }
}

impl Profile {
    pub fn matches_displays(&self, monitors: &[Monitor]) -> bool {
        let mut active = monitors.iter().filter(|m| m.active);
        !self.monitors.is_empty()
            && self.monitors.len() == active.clone().count()
            && active.all(|m| self.monitor(&m.id).is_some())
    }

    pub fn matches_current(&self, monitors: &[Monitor]) -> bool {
        self.matches_displays(monitors)
            && self.monitors.iter().all(|stored| {
                display::resolve(monitors, &stored.id).is_some_and(|live| {
                    live.active
                        && live.matches_mode(stored.geometry(), stored.refresh_hz)
                        && stored
                            .hdr
                            .is_none_or(|want| live.hdr.is_ok_and(|hdr| hdr.enabled == want))
                })
            })
    }

    pub fn desired(&self) -> Vec<Desired> {
        self.monitors
            .iter()
            .map(|m| Desired {
                id: m.id.clone(),
                geometry: m.geometry(),
                refresh_hz: m.refresh_hz,
                hdr: m.hdr,
            })
            .collect()
    }

    pub fn monitor(&self, id: &str) -> Option<&ProfileMonitor> {
        self.monitors
            .iter()
            .find(|m| crate::display::same_display(&m.id, id))
    }

    /// Refresh saved references after monitor mode changes and display driver reinstalls.
    pub fn heal_ids(&mut self, monitors: &[Monitor]) -> bool {
        let matches: Vec<_> = self
            .monitors
            .iter()
            .map(|stored| {
                if let Some(live) = display::resolve(monitors, &stored.id) {
                    return Some(live);
                }
                let mut candidates = monitors
                    .iter()
                    .filter(|live| display::same_reinstalled_display(&stored.id, &live.id));
                let live = candidates.next()?;
                if candidates.next().is_some()
                    || self.monitors.iter().any(|other| {
                        !std::ptr::eq(stored, other)
                            && (display::same_display(&other.id, &live.id)
                                || display::same_reinstalled_display(&other.id, &live.id))
                    })
                {
                    return None;
                }
                Some(live)
            })
            .collect();
        let mut changed = false;
        for (stored, live) in self.monitors.iter_mut().zip(matches) {
            let Some(live) = live else {
                continue;
            };
            if stored.id != live.id {
                stored.id = live.id.clone();
                changed = true;
            }
            if stored.label.as_deref() != Some(live.name.as_str()) {
                stored.label = Some(live.name.clone());
                changed = true;
            }
        }
        changed
    }
}

/// A restore candidate is never presented as the current profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProfileMatch {
    Current(usize),
    Multiple,
    Restore(usize),
    None,
}

impl Config {
    pub(crate) fn profile_match(&self, monitors: &[Monitor]) -> ProfileMatch {
        let profiles = self.profiles.iter().enumerate();
        let mut exact = profiles
            .clone()
            .filter(|(_, p)| p.matches_current(monitors));
        if let Some((index, _)) = exact.next() {
            return if exact.next().is_some() {
                ProfileMatch::Multiple
            } else {
                ProfileMatch::Current(index)
            };
        }

        // After wake, position or refresh may have drifted. HDR can distinguish variants
        // with the same screens, but missing data must never break a tie.
        let same_set = profiles.filter(|(_, p)| p.matches_displays(monitors));
        let only_one = same_set.clone().nth(1).is_none();
        let mut candidate = None;
        for (index, profile) in same_set {
            let mut same_hdr = true;
            for stored in &profile.monitors {
                let Some(live) = display::resolve(monitors, &stored.id).filter(|m| m.active) else {
                    return ProfileMatch::None;
                };
                if (stored.geometry().is_some() && live.geometry.is_none())
                    || (stored.refresh_hz.is_some() && live.refresh_hz.is_none())
                {
                    return ProfileMatch::None;
                }
                if let Some(want) = stored.hdr {
                    let Ok(hdr) = live.hdr else {
                        return ProfileMatch::None;
                    };
                    if want && !hdr.supported {
                        return ProfileMatch::None;
                    }
                    same_hdr &= want == hdr.enabled;
                }
            }
            if only_one || same_hdr {
                if candidate.is_some() {
                    return ProfileMatch::None;
                }
                candidate = Some(index);
            }
        }
        candidate.map_or(ProfileMatch::None, ProfileMatch::Restore)
    }

    pub fn heal_profile_ids(&mut self, monitors: &[Monitor]) -> bool {
        let mut changed = false;
        for profile in &mut self.profiles {
            changed |= profile.heal_ids(monitors);
        }
        changed
    }

    pub fn label_for(&self, id: &str) -> String {
        self.known_monitors
            .iter()
            .find(|k| crate::display::same_display(&k.id, id))
            .map(|k| k.label.clone())
            .unwrap_or_else(|| short_id(id))
    }

    /// Where this monitor sat the last time it was on. Used to draw a display that is
    /// currently off in the right spot.
    pub fn last_geometry(&self, id: &str) -> Option<Geometry> {
        self.known_monitors
            .iter()
            .find(|k| crate::display::same_display(&k.id, id))
            .and_then(KnownMonitor::geometry)
    }

    /// Remember names, and the layout of whatever is on right now.
    pub fn remember(&mut self, monitors: &[Monitor]) {
        for m in monitors {
            let slot = match self
                .known_monitors
                .iter_mut()
                .find(|k| crate::display::same_display(&k.id, &m.id))
            {
                Some(existing) => existing,
                None => {
                    self.known_monitors.push(KnownMonitor {
                        id: m.id.clone(),
                        label: m.name.clone(),
                        ..Default::default()
                    });
                    self.known_monitors.last_mut().expect("just pushed")
                }
            };
            slot.id = m.id.clone();
            slot.label = m.name.clone();
            if let Some(g) = m.geometry {
                slot.x = Some(g.x);
                slot.y = Some(g.y);
                slot.width = Some(g.width);
                slot.height = Some(g.height);
            }
        }
    }

    pub fn find(&self, name: &str) -> Option<&Profile> {
        self.profiles
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
    }
}

/// Readable name for a monitor id, for logs and errors.
pub fn short_label(id: &str) -> String {
    short_id(id)
}

/// Last two `#`-separated chunks of a device path, enough to tell monitors apart in the UI.
fn short_id(id: &str) -> String {
    let cleaned = id.trim_start_matches("\\\\?\\");
    cleaned
        .split('#')
        .take(2)
        .collect::<Vec<_>>()
        .join(" ")
        .replace("DISPLAY", "")
        .trim()
        .to_string()
}
