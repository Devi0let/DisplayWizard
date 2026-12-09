use std::collections::HashMap;

use eframe::egui::{pos2, vec2, Pos2, Rect};

use crate::config::{Config, Profile, ProfileMonitor};
use crate::display::{self, Mode, Monitor};
use crate::{i18n::tr, preview};

/// Per-monitor choices while editing a profile.
pub(super) struct EditEntry {
    pub(super) on: bool,
    pub(super) geometry: Option<display::Geometry>,
    pub(super) refresh_hz: Option<u32>,
    pub(super) hdr: Option<bool>,
    pub(super) modes: Vec<Mode>,
}

pub(super) struct Editor {
    /// `None` while creating a new profile.
    pub(super) index: Option<usize>,
    pub(super) name: String,
    pub(super) selected: Option<String>,
    pub(super) primary: Option<String>,
    pub(super) arrangement_drag: Option<preview::ArrangementDrag>,
    pub(super) hotkey: String,
    pub(super) manual_hotkey: Option<String>,
    pub(super) hotkey_check: Option<Result<(), String>>,
    pub(super) entries: HashMap<String, EditEntry>,
    pub(super) capturing_hotkey: bool,
    /// Monitors the profile refers to that are not attached right now: id + label.
    pub(super) orphans: Vec<(String, String)>,
}

impl Editor {
    pub(super) fn build_profile(
        &self,
        config: &Config,
        live_monitors: &[Monitor],
        previous: Option<&Profile>,
    ) -> Result<Profile, &'static str> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(tr("Give the profile a name", "Введите имя профиля"));
        }
        let hotkey = self.hotkey.trim();
        let screens = self.screens(live_monitors);
        let mut monitors: Vec<ProfileMonitor> = Vec::new();
        for (id, entry) in self.entries.iter().filter(|(_, e)| e.on) {
            // Attached monitors get fresh data; the others keep whatever the profile had, so
            // unplugging a monitor does not silently drop its geometry.
            let mut stored = match live_monitors.iter().find(|m| &m.id == id) {
                Some(m) => ProfileMonitor::from_monitor(m),
                None => previous
                    .and_then(|p| p.monitor(id).cloned())
                    .unwrap_or_else(|| ProfileMonitor {
                        id: id.clone(),
                        label: Some(config.label_for(id)),
                        ..Default::default()
                    }),
            };
            let screen = screens.iter().find(|s| s.monitor.id == *id);
            if let Some(screen) = screen {
                let geometry = geometry_from_rect(screen.desktop);
                stored.x = Some(geometry.x);
                stored.y = Some(geometry.y);
                stored.width = Some(geometry.width);
                stored.height = Some(geometry.height);
                stored.refresh_hz = entry.refresh_hz;
                stored.hdr = entry.hdr;
            }
            monitors.push(stored);
        }
        if monitors.is_empty() {
            return Err(tr(
                "Enable at least one monitor",
                "Включите хотя бы один монитор",
            ));
        }
        // Windows identifies the main display by its position at (0, 0).
        let origin = self
            .primary_id(live_monitors)
            .and_then(|id| monitors.iter().find(|m| m.id == id))
            .and_then(ProfileMonitor::geometry)
            .or_else(|| {
                monitors
                    .iter()
                    .filter_map(ProfileMonitor::geometry)
                    .min_by_key(|g| (g.x, g.y))
            });
        if let Some(origin) = origin {
            for m in &mut monitors {
                m.x = m.x.map(|v| v.saturating_sub(origin.x));
                m.y = m.y.map(|v| v.saturating_sub(origin.y));
            }
        }
        monitors.sort_by_key(|m| (m.x.unwrap_or(i32::MAX), m.id.clone()));
        Ok(Profile {
            name: name.to_owned(),
            hotkey: (!hotkey.is_empty()).then(|| hotkey.to_owned()),
            monitors,
        })
    }

    pub(super) fn empty() -> Self {
        Self {
            index: None,
            name: String::new(),
            selected: None,
            primary: None,
            arrangement_drag: None,
            hotkey: String::new(),
            manual_hotkey: None,
            hotkey_check: None,
            entries: HashMap::new(),
            capturing_hotkey: false,
            orphans: Vec::new(),
        }
    }

    pub(super) fn is_on(&self, id: &str) -> bool {
        self.entries.get(id).is_some_and(|e| e.on)
    }

    pub(super) fn position_display(&mut self, id: &str, rect: Rect) {
        if let Some(entry) = self.entries.get_mut(id) {
            entry.geometry = Some(geometry_from_rect(rect));
        }
    }

    pub(super) fn set_on(&mut self, id: &str, on: bool) {
        if let Some(entry) = self.entries.get_mut(id) {
            entry.on = on;
        } else {
            self.entries.insert(
                id.to_owned(),
                EditEntry {
                    on,
                    geometry: None,
                    refresh_hz: None,
                    hdr: None,
                    modes: Vec::new(),
                },
            );
        }
        if !on && self.primary.as_deref() == Some(id) {
            self.primary = None;
        }
    }

    pub(super) fn primary_id<'a>(&'a self, monitors: &'a [Monitor]) -> Option<&'a str> {
        self.primary
            .as_deref()
            .filter(|id| self.is_on(id))
            .or_else(|| {
                monitors
                    .iter()
                    .filter(|m| self.is_on(&m.id))
                    .min_by_key(|m| !m.is_primary())
                    .map(|m| m.id.as_str())
            })
            .or_else(|| {
                self.orphans
                    .iter()
                    .map(|(id, _)| id.as_str())
                    .find(|id| self.is_on(id))
            })
    }

    pub(super) fn screens<'a>(
        &self,
        monitors: &'a [Monitor],
    ) -> Vec<preview::ArrangementScreen<'a>> {
        let mut screens: Vec<_> = monitors
            .iter()
            .map(|monitor| {
                let entry = self.entries.get(&monitor.id);
                let desktop = entry
                    .and_then(|e| e.geometry)
                    .filter(|g| g.width > 0 && g.height > 0)
                    .map_or(Rect::NOTHING, |g| {
                        Rect::from_min_size(
                            pos2(g.x as f32, g.y as f32),
                            vec2(g.width as f32, g.height as f32),
                        )
                    });
                preview::ArrangementScreen {
                    monitor,
                    desktop,
                    enabled: entry.is_some_and(|e| e.on),
                    refresh_hz: entry.and_then(|e| e.refresh_hz),
                    hdr: entry.and_then(|e| e.hdr),
                }
            })
            .collect();
        let mut placed: Vec<Rect> = screens
            .iter()
            .filter(|s| s.enabled && s.desktop.is_positive())
            .map(|s| s.desktop)
            .collect();
        // A screen without a usable position joins the enabled layout when switched on.
        for enabled in [true, false] {
            for screen in screens.iter_mut().filter(|s| s.enabled == enabled) {
                let positioned = screen.desktop.is_positive();
                if enabled && positioned {
                    continue;
                }
                if !positioned
                    || placed
                        .iter()
                        .any(|r| r.intersect(screen.desktop).is_positive())
                {
                    let position = placed
                        .iter()
                        .max_by(|a, b| a.max.x.total_cmp(&b.max.x))
                        .map_or(Pos2::ZERO, |r| pos2(r.max.x, r.min.y));
                    let size = if positioned {
                        screen.desktop.size()
                    } else {
                        self.entries
                            .get(&screen.monitor.id)
                            .and_then(|e| e.modes.iter().max())
                            .map_or(vec2(1920., 1080.), |m| {
                                vec2(m.width as f32, m.height as f32)
                            })
                    };
                    screen.desktop = Rect::from_min_size(position, size);
                }
                if enabled {
                    placed.push(screen.desktop);
                }
            }
        }
        screens
    }

    /// A new profile starts from what is on screen right now.
    pub(super) fn new_profile(config: &Config, monitors: &[Monitor]) -> Self {
        let entries = monitors
            .iter()
            .map(|m| {
                (
                    m.id.clone(),
                    EditEntry {
                        on: m.active,
                        geometry: m
                            .geometry
                            .or(m.db_geometry)
                            .or_else(|| config.last_geometry(&m.id)),
                        refresh_hz: m.refresh_hz,
                        hdr: m.hdr_setting(),
                        modes: display::modes_of(m),
                    },
                )
            })
            .collect();
        Self {
            entries,
            name: suggest_name(config),
            ..Self::empty()
        }
    }

    pub(super) fn for_profile(config: &Config, index: usize, monitors: &[Monitor]) -> Self {
        let profile = &config.profiles[index];
        let entries = monitors
            .iter()
            .map(|m| {
                let stored = profile.monitor(&m.id);
                (
                    m.id.clone(),
                    EditEntry {
                        on: stored.is_some(),
                        geometry: stored
                            .and_then(|s| s.geometry())
                            .or(m.geometry)
                            .or(m.db_geometry)
                            .or_else(|| config.last_geometry(&m.id)),
                        refresh_hz: stored.and_then(|s| s.refresh_hz),
                        hdr: stored.map(|s| s.hdr).unwrap_or_else(|| m.hdr_setting()),
                        modes: display::modes_of(m),
                    },
                )
            })
            .collect();
        let orphans = profile
            .monitors
            .iter()
            .filter(|m| display::resolve(monitors, &m.id).is_none())
            .map(|m| {
                (
                    m.id.clone(),
                    m.label.clone().unwrap_or_else(|| config.label_for(&m.id)),
                )
            })
            .collect();

        let mut editor = Self {
            index: Some(index),
            name: profile.name.clone(),
            primary: profile
                .monitors
                .iter()
                .find(|m| m.geometry().is_some_and(|g| g.x == 0 && g.y == 0))
                .map(|m| {
                    display::resolve(monitors, &m.id)
                        .map_or_else(|| m.id.clone(), |live| live.id.clone())
                }),
            hotkey: profile.hotkey.clone().unwrap_or_default(),
            entries,
            orphans,
            ..Self::empty()
        };
        // Keep disconnected monitors selected, otherwise saving would drop them.
        for (id, _) in editor.orphans.clone() {
            editor.set_on(&id, true);
        }
        editor
    }
}

pub(super) fn geometry_from_rect(rect: Rect) -> display::Geometry {
    display::Geometry {
        x: rect.min.x.round() as i32,
        y: rect.min.y.round() as i32,
        width: rect.width().round() as u32,
        height: rect.height().round() as u32,
    }
}

fn suggest_name(config: &Config) -> String {
    (1..)
        .map(|n| format!("{} {n}", tr("Profile", "Профиль")))
        .find(|name| config.find(name).is_none())
        .unwrap_or_else(|| tr("Profile", "Профиль").into())
}
