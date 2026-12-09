use std::collections::HashSet;
use std::time::{Duration, Instant};

use super::editor::EditEntry;
use super::toast::ToastKind;
use super::{App, View, APP_NAME};
use crate::config::Profile;
use crate::display::{self, Monitor};
use crate::{i18n::tr, logline};

impl App {
    pub(super) fn apply_display_config(
        &mut self,
        desired: &[display::Desired],
    ) -> anyhow::Result<display::Applied> {
        self.applied_at = Some(Instant::now());
        let applied = display::apply(desired)?;
        self.refresh_monitors();
        self.applied_at = Some(Instant::now());
        Ok(applied)
    }

    pub(super) fn refresh_monitors(&mut self) {
        if let Ok(monitors) = display::enumerate() {
            self.config.remember(&monitors);
            let healed = self.config.heal_profile_ids(&monitors);
            self.active_ids = active_ids(&monitors);
            if self.view == View::Editor && !self.snapshot {
                for m in &monitors {
                    self.editor
                        .entries
                        .entry(m.id.clone())
                        .or_insert_with(|| EditEntry {
                            on: false,
                            geometry: m.geometry.or(m.db_geometry),
                            refresh_hz: m.refresh_hz,
                            hdr: m.hdr_setting(),
                            modes: display::modes_of(m),
                        });
                }
            }
            self.monitors = monitors;
            if healed {
                if let Err(err) = self.config.save() {
                    logline!("could not save updated monitor ids: {err:#}");
                }
            }
        }
        self.update_tooltip();
    }

    pub(super) fn update_tooltip(&self) {
        let current = self
            .config
            .profiles
            .iter()
            .find(|p| p.matches_current(&self.monitors))
            .map(|p| p.name.clone());
        let tooltip = match current {
            Some(name) => format!("{APP_NAME} · {name}"),
            None => format!(
                "{APP_NAME} · {} {}",
                tr("Active displays", "Активные экраны"),
                self.active_ids.len()
            ),
        };
        let _ = self.tray.icon.set_tooltip(Some(tooltip));
    }

    /// Does the live layout already look like this profile says it should?
    fn layout_matches(&self, profile: &Profile) -> bool {
        profile.monitors.iter().all(|stored| {
            display::resolve(&self.monitors, &stored.id)
                .is_some_and(|live| live.matches_mode(stored.geometry(), stored.refresh_hz))
        })
    }

    /// After a monitor comes back or the machine wakes, Windows rebuilds the desktop its own
    /// way: sources get reshuffled, positions swap, refresh rates jump to whatever the panel
    /// reports as its maximum. If what is lit matches a saved profile, put that profile's
    /// arrangement back.
    ///
    /// Deliberately conservative: it never turns a monitor on or off, it only restores the
    /// layout of a profile that already matches the displays that are on.
    pub(super) fn restore_layout(&mut self) {
        if !self.config.settings.restore_after_wake {
            logline!("restore: disabled in settings");
            return;
        }
        // Ignore only the events our own call is still producing.
        if self
            .applied_at
            .is_some_and(|at| at.elapsed() < Duration::from_millis(1200))
        {
            logline!("restore: skipped, our own apply is still settling");
            return;
        }
        self.refresh_monitors();

        // A different set of displays is a different situation: start counting again.
        let mut active: Vec<String> = self.active_ids.iter().cloned().collect();
        active.sort();
        if self.restore_target.as_ref() != Some(&active) {
            self.restore_target = Some(active);
            self.restore_attempts = 0;
        }

        let Some(index) = self
            .config
            .profiles
            .iter()
            .position(|p| p.matches_current(&self.monitors))
            .or_else(|| {
                // HDR can change during wake. Only fall back to topology when it identifies
                // a single profile, so two SDR/HDR variants cannot restore over one another.
                let mut candidates = self
                    .config
                    .profiles
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.matches_displays(&self.monitors));
                let (index, _) = candidates.next()?;
                candidates.next().is_none().then_some(index)
            })
        else {
            logline!("restore: no profile matches the displays that are on");
            return;
        };
        if self.layout_matches(&self.config.profiles[index]) {
            logline!(
                "restore: {} already matches, nothing to do",
                self.config.profiles[index].name
            );
            self.restore_attempts = 0;
            return;
        }
        logline!(
            "restore: {} does not match the live layout (attempt {})",
            self.config.profiles[index].name,
            self.restore_attempts + 1
        );
        if self.restore_attempts >= 3 {
            // Something keeps overruling us - say so once instead of flickering the screens
            // back and forth for the rest of the session.
            if self.restore_attempts == 3 {
                self.restore_attempts += 1;
                self.notify(
                    tr(
                        "Something else keeps changing the display layout back - giving up until the displays change again",
                        "Раскладка меняется другой программой. Восстановление приостановлено до изменения состава экранов.",
                    ),
                    ToastKind::Error,
                );
            }
            return;
        }
        self.restore_attempts += 1;

        let profile = &self.config.profiles[index];
        let (name, desired) = (profile.name.clone(), profile.desired());
        match self.apply_display_config(&desired) {
            Ok(applied) => {
                if applied.layout_exact {
                    self.notify(
                        format!("{} {name}", tr("Restored", "Восстановлен профиль")),
                        ToastKind::Success,
                    );
                } else {
                    self.notify(
                        format!(
                            "{name}: {}",
                            tr(
                                "Windows refused the saved layout",
                                "Windows отклонила сохранённую раскладку"
                            )
                        ),
                        ToastKind::Error,
                    );
                }
            }
            Err(e) => self.notify(e.to_string(), ToastKind::Error),
        }
    }
}

pub(super) fn active_ids(monitors: &[Monitor]) -> HashSet<String> {
    monitors
        .iter()
        .filter(|m| m.active)
        .map(|m| m.id.clone())
        .collect()
}
