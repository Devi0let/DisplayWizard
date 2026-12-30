use std::collections::HashSet;
use std::time::{Duration, Instant};

use super::editor::EditEntry;
use super::toast::ToastKind;
use super::{App, View, APP_NAME};
use crate::config::ProfileMatch;
use crate::display::{self, Monitor};
use crate::winutil::DisplayChange;
use crate::{i18n::tr, logline};

const SETTLE: Duration = Duration::from_millis(1500);
const APPLY_ECHO: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DisplayAction {
    Refresh,
    Restore,
}

#[derive(Default)]
pub(super) struct DisplayChanges {
    pending: Option<(Instant, DisplayAction)>,
    applied_at: Option<Instant>,
}

impl DisplayChanges {
    pub(super) fn record(&mut self, reason: DisplayChange, at: Instant) {
        // The UI can receive queued events from before the end of a manual switch.
        if self.applied_at.is_some_and(|done| at <= done) {
            return;
        }
        // Compare event time, not the later time at which the monitors have settled.
        let echo = self
            .applied_at
            .is_some_and(|done| at.saturating_duration_since(done) < APPLY_ECHO);
        let action = match reason {
            DisplayChange::Resume => DisplayAction::Restore,
            DisplayChange::Attached if !echo => DisplayAction::Restore,
            DisplayChange::Removed => DisplayAction::Refresh,
            // A plain mode change may be a manual edit in Windows. It also often follows
            // an arrival or resume, so keep any pending restore across the same burst.
            _ => self
                .pending
                .map_or(DisplayAction::Refresh, |(_, action)| action),
        };
        self.pending = Some((at, action));
    }

    fn applied(&mut self, at: Instant) {
        self.applied_at = Some(at);
        // An explicit choice supersedes a pending automatic restore, even on partial failure.
        self.pending = Some((at, DisplayAction::Refresh));
    }

    fn take_ready(&mut self, now: Instant, restore_enabled: bool) -> Option<DisplayAction> {
        let (at, action) = self.pending?;
        if now.saturating_duration_since(at) < SETTLE {
            return None;
        }
        self.pending = None;
        Some(if restore_enabled {
            action
        } else {
            DisplayAction::Refresh
        })
    }
}

impl App {
    pub(super) fn apply_display_config(
        &mut self,
        desired: &[display::Desired],
    ) -> anyhow::Result<display::Applied> {
        let result = display::apply(desired);
        self.display_changes.applied(Instant::now());
        self.refresh_monitors();
        result
    }

    pub(super) fn refresh_monitors(&mut self) {
        self.update_monitors(display::enumerate());
    }

    fn update_monitors(&mut self, snapshot: anyhow::Result<Vec<Monitor>>) -> bool {
        let monitors = match snapshot {
            Ok(monitors) => monitors,
            Err(err) => {
                logline!("could not refresh displays: {err:#}");
                return false;
            }
        };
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
        self.update_tooltip();
        true
    }

    pub(super) fn update_tooltip(&self) {
        let label = match self.config.profile_match(&self.monitors) {
            ProfileMatch::Current(index) => self.config.profiles[index].name.clone(),
            ProfileMatch::Multiple => {
                tr("Multiple matching profiles", "Совпадают несколько профилей").to_owned()
            }
            _ if self.config.profiles.is_empty() || self.active_ids.is_empty() => {
                format!(
                    "{} {}",
                    tr("Active displays", "Активные экраны"),
                    self.active_ids.len()
                )
            }
            _ => tr("Custom layout", "Своя раскладка").to_owned(),
        };
        let _ = self
            .tray
            .icon
            .set_tooltip(Some(format!("{APP_NAME} · {label}")));
    }

    pub(super) fn poll_display_changes(&mut self, ctx: &eframe::egui::Context) {
        let Some(action) = self
            .display_changes
            .take_ready(Instant::now(), self.config.settings.restore_after_wake)
        else {
            if let Some((at, _)) = self.display_changes.pending {
                ctx.request_repaint_after(SETTLE.saturating_sub(at.elapsed()));
            }
            return;
        };
        // Refresh even with automatic restores disabled. Never act on the cached layout
        // if the new query failed while devices were coming back.
        let snapshot = match action {
            DisplayAction::Refresh => display::enumerate(),
            DisplayAction::Restore => display::enumerate_for_restore(),
        };
        if !self.update_monitors(snapshot) {
            return;
        }
        self.checked_at = Instant::now();

        let mut active: Vec<String> = self.active_ids.iter().cloned().collect();
        active.sort();
        if self.restore_target.as_ref() != Some(&active) {
            self.restore_target = Some(active);
            self.restore_attempts = 0;
        }

        let index = match self.config.profile_match(&self.monitors) {
            ProfileMatch::Current(_) | ProfileMatch::Multiple => {
                self.restore_attempts = 0;
                return;
            }
            ProfileMatch::Restore(index) if action == DisplayAction::Restore => index,
            _ => return,
        };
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

#[cfg(test)]
mod tests {
    use super::*;
    use DisplayAction::{Refresh, Restore};
    use DisplayChange::{Attached, ModeChanged, Removed, Resume};

    #[test]
    fn only_a_reconnect_or_resume_can_request_restore() {
        let now = Instant::now();
        let mut changes = DisplayChanges::default();
        assert_eq!(changes.take_ready(now + SETTLE, true), None);
        for (reason, action) in [
            (ModeChanged, Refresh),
            (Removed, Refresh),
            (Attached, Restore),
            (Resume, Restore),
        ] {
            changes.record(reason, now);
            assert_eq!(changes.take_ready(now + SETTLE, true), Some(action));
            assert_eq!(changes.take_ready(now + SETTLE, true), None);
            changes.record(reason, now);
            assert_eq!(changes.take_ready(now + SETTLE, false), Some(Refresh));
        }
    }

    #[test]
    fn coalesces_a_wake_burst_until_the_last_mode_change_settles() {
        let now = Instant::now();
        let last = now + Duration::from_secs(1);
        let mut changes = DisplayChanges::default();
        changes.record(Resume, now);
        changes.record(Attached, now);
        changes.record(ModeChanged, last);
        assert_eq!(changes.take_ready(now + SETTLE, true), None);
        assert_eq!(changes.take_ready(last + SETTLE, true), Some(Restore));
        assert_eq!(changes.take_ready(last + SETTLE, true), None);
    }

    #[test]
    fn unplugging_cancels_pending_restoration() {
        let now = Instant::now();
        let mut changes = DisplayChanges::default();
        changes.record(Attached, now);
        changes.record(Removed, now);
        changes.record(ModeChanged, now);
        assert_eq!(changes.take_ready(now + SETTLE, true), Some(Refresh));
    }

    #[test]
    fn a_manual_switch_supersedes_pending_and_queued_events() {
        let now = Instant::now();
        let done = now + Duration::from_secs(4);
        let mut changes = DisplayChanges::default();
        changes.record(Resume, now);
        changes.applied(done);
        changes.record(Resume, now + Duration::from_millis(100));
        changes.record(Attached, done - Duration::from_millis(100));
        assert_eq!(changes.take_ready(done + SETTLE, true), Some(Refresh));

        // The driver can report an arrival after the old 1200 ms guard expired.
        let echo = done + Duration::from_millis(1600);
        changes.record(Attached, echo);
        changes.record(ModeChanged, echo);
        assert_eq!(changes.take_ready(echo + SETTLE, true), Some(Refresh));
        let later = echo + Duration::from_secs(5);
        changes.record(Attached, later);
        assert_eq!(changes.take_ready(later + SETTLE, true), Some(Restore));
    }
}
