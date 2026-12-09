use eframe::egui;

use super::events::{push, Wake};
use super::toast::ToastKind;
use super::{Action, App, Editor, View};
use crate::config::Config;
use crate::{display, hotkeys, i18n::tr, logline, winutil};

impl App {
    pub(super) fn apply_profile(&mut self, ctx: &egui::Context, index: usize) {
        self.refresh_monitors();
        let Some(profile) = self.config.profiles.get(index) else {
            return;
        };
        let (name, desired) = (profile.name.clone(), profile.desired());
        logline!("applying {name} on request");
        match self.apply_display_config(&desired) {
            Ok(applied) => {
                if applied.layout_exact {
                    self.notify(
                        format!("{} {name}", tr("Applied", "Применён профиль")),
                        ToastKind::Success,
                    );
                    if self.visible && self.config.settings.hide_after_apply {
                        self.hide(ctx);
                    }
                } else {
                    // Saying "applied" here would be a lie: the right monitors are on, but the
                    // desktop is arranged the way Windows felt like arranging it.
                    if !self.visible && !self.main_open {
                        self.show(ctx);
                    }
                    self.notify(
                        format!(
                            "{name}: {}",
                            tr(
                                "Windows switched displays but refused their saved positions",
                                "Windows переключила экраны, но отклонила сохранённое расположение"
                            )
                        ),
                        ToastKind::Error,
                    );
                }
            }
            Err(e) => {
                // A hotkey may have failed while the popup was closed - surface it.
                if !self.visible && !self.main_open {
                    self.show(ctx);
                }
                self.notify(
                    format!(
                        "{}: {e}",
                        tr("Operation failed", "Не удалось выполнить действие")
                    ),
                    ToastKind::Error,
                );
            }
        }
    }

    pub(super) fn handle(&mut self, ctx: &egui::Context, action: Action) {
        match action {
            Action::Apply(index) => self.apply_profile(ctx, index),
            Action::MoveProfile { from, to } => self.move_profile(from, to),
            Action::OpenMain => self.open_main(ctx),
            Action::Edit(index) => {
                if self.visible {
                    self.open_main(ctx);
                }
                self.snapshot = false;
                self.editor = Editor::for_profile(&self.config, index, &self.monitors);
                self.view = View::Editor;
            }
            Action::New => {
                self.snapshot = false;
                self.editor = Editor::new_profile(&self.config, &self.monitors);
                self.view = View::Editor;
            }
            Action::Snapshot => match display::enumerate() {
                Ok(monitors) => {
                    self.monitors = monitors;
                    self.editor = Editor::new_profile(&self.config, &self.monitors);
                    self.snapshot = true;
                    self.view = View::Editor;
                }
                Err(e) => self.notify(
                    format!(
                        "{}: {e}",
                        tr("Could not read displays", "Не удалось прочитать экраны")
                    ),
                    ToastKind::Error,
                ),
            },
            Action::ChooseFolder => {
                if self.choosing_folder {
                    return;
                }
                let owner = self.hwnd;
                let (queue, ctx) = (self.queue.clone(), ctx.clone());
                // The modal dialog sends messages to its owner while it opens and closes.
                // Keep the main window's event loop running until the picker finishes.
                match std::thread::Builder::new().spawn(move || {
                    push(&queue, Wake::FolderChosen(winutil::choose_folder(owner)));
                    ctx.request_repaint();
                }) {
                    Ok(_) => self.choosing_folder = true,
                    Err(err) => self.notify(err.to_string(), ToastKind::Error),
                }
            }
            Action::UseFolder(path, existing) => {
                match crate::config::select_folder(&path, &self.config, existing) {
                    Ok(config) => {
                        self.load_config(config);
                        self.notify(
                            tr(
                                "Configuration folder updated",
                                "Папка конфигурации изменена",
                            ),
                            ToastKind::Success,
                        );
                    }
                    Err(err) => self.notify(
                        format!(
                            "{}: {err}",
                            tr("Cannot switch folder", "Не удалось сменить папку")
                        ),
                        ToastKind::Error,
                    ),
                }
            }
            Action::Save => self.save_editor(),
            Action::Delete => {
                if let Some(index) = self.editor.index {
                    let mut next = self.config.clone();
                    let name = next.profiles.remove(index).name;
                    if let Err(e) = next.save() {
                        self.notify(e.to_string(), ToastKind::Error);
                        return;
                    }
                    self.config = next;
                    self.sync_profiles();
                    self.notify(
                        format!("{} {name}", tr("Deleted", "Удалён профиль")),
                        ToastKind::Success,
                    );
                }
                self.view = View::Profiles;
            }
            Action::Cancel => {
                self.view = View::Profiles;
            }
            Action::CheckShortcut => {
                let result = hotkeys::assignment(
                    &self.editor.hotkey,
                    self.editor.index,
                    &self.config.profiles,
                )
                .and_then(|shortcut| match shortcut {
                    Some(shortcut) => self.hotkeys.probe(shortcut),
                    None => Ok(()),
                });
                self.editor.hotkey_check = Some(result.map_err(|err| err.to_string()));
            }
            Action::OpenSettings => {
                self.view = View::Settings;
            }
            Action::SaveConfig => {
                self.update_language();
                self.persist();
            }
            Action::SetStartup(enable) => {
                if let Err(e) = winutil::set_run_at_startup(enable) {
                    self.config.settings.start_with_windows = !enable;
                    self.notify(e.to_string(), ToastKind::Error);
                }
                self.persist();
            }
            Action::ReloadConfig => match Config::load() {
                Ok(config) => {
                    self.load_config(config);
                    self.notify(
                        tr("Configuration reloaded", "Конфигурация перечитана"),
                        ToastKind::Success,
                    );
                }
                Err(err) => self.notify(
                    format!(
                        "{}: {err}",
                        tr("Reload failed", "Не удалось прочитать конфигурацию")
                    ),
                    ToastKind::Error,
                ),
            },
            Action::RevealConfig => self.open_config(ctx),
            Action::CheckUpdates => self.check_updates(ctx),
            Action::InstallUpdate => self.install_update(ctx),
            Action::DeferUpdate => self.defer_update(),
            Action::DismissUpdateStatus => self.dismiss_update_status(),
        }
    }

    fn move_profile(&mut self, from: usize, to: usize) {
        if from == to || from.max(to) >= self.config.profiles.len() {
            return;
        }
        let mut next = self.config.clone();
        let profile = next.profiles.remove(from);
        next.profiles.insert(to, profile);
        if let Err(err) = next.save() {
            self.notify(
                format!("{}: {err}", tr("Save failed", "Не удалось сохранить")),
                ToastKind::Error,
            );
            return;
        }
        self.config = next;
        self.sync_profiles();
        // The quick list can be reordered while the main window is editing a profile.
        self.editor.index = self.editor.index.map(|index| {
            if index == from {
                to
            } else {
                let index = index - usize::from(index > from);
                index + usize::from(index >= to)
            }
        });
    }

    /// Open config.toml in the user's editor, creating it first if it was never saved.
    fn open_config(&mut self, ctx: &egui::Context) {
        let path = match crate::config::config_path() {
            Ok(path) => path,
            Err(e) => {
                self.notify(e.to_string(), ToastKind::Error);
                return;
            }
        };
        if !path.exists() {
            if let Err(e) = self.config.save() {
                self.notify(e.to_string(), ToastKind::Error);
                return;
            }
        }
        if let Err(e) = winutil::open_in_editor(&path) {
            if !self.visible {
                self.open_main(ctx);
            }
            self.notify(e.to_string(), ToastKind::Error);
        }
    }

    fn update_language(&self) {
        self.config.settings.language.activate();
        self.tray
            .open
            .set_text(tr("Open DisplayWizard", "Открыть DisplayWizard"));
        self.tray.quit.set_text(tr("Quit", "Выход"));
    }
    fn load_config(&mut self, mut config: Config) {
        config.settings.start_with_windows = winutil::is_run_at_startup();
        self.config = config;
        self.editor = Editor::empty();
        self.update_language();
        self.hotkeys.sync(&self.config.profiles);
        self.refresh_monitors();
    }

    fn persist(&mut self) {
        if let Err(e) = self.config.save() {
            self.notify(e.to_string(), ToastKind::Error);
        }
        self.sync_profiles();
    }

    fn sync_profiles(&mut self) {
        self.hotkeys.sync(&self.config.profiles);
        self.update_tooltip();
    }

    fn save_editor(&mut self) {
        let previous = self.editor.index.and_then(|i| self.config.profiles.get(i));

        let profile = match self
            .editor
            .build_profile(&self.config, &self.monitors, previous)
        {
            Ok(profile) => profile,
            Err(message) => {
                self.notify(message, ToastKind::Error);
                return;
            }
        };
        if self.config.profiles.iter().enumerate().any(|(i, p)| {
            Some(i) != self.editor.index && p.name.eq_ignore_ascii_case(&profile.name)
        }) {
            self.notify(
                tr("This name is already used", "Это имя уже занято"),
                ToastKind::Error,
            );
            return;
        }
        let mut next = self.config.clone();
        match self.editor.index {
            Some(index) => next.profiles[index] = profile,
            None => next.profiles.push(profile),
        }

        let draft = self.editor.hotkey.trim();
        let saved = previous.as_ref().and_then(|p| p.hotkey.as_deref());
        let reserved = if draft != saved.unwrap_or_default().trim() {
            let registration = hotkeys::assignment(draft, self.editor.index, &self.config.profiles)
                .and_then(|shortcut| match shortcut {
                    Some(shortcut) => self
                        .hotkeys
                        .reserve(shortcut)
                        .map(|new| new.then_some(shortcut)),
                    None => Ok(None),
                });
            match registration {
                Ok(reserved) => reserved,
                Err(err) => {
                    let message = err.to_string();
                    self.editor.hotkey_check = Some(Err(message.clone()));
                    self.notify(message, ToastKind::Error);
                    return;
                }
            }
        } else {
            None
        };

        if let Err(err) = next.save() {
            if let Some(shortcut) = reserved {
                if let Err(release_err) = self.hotkeys.release(shortcut) {
                    logline!("could not release shortcut after save failure: {release_err}");
                }
            }
            self.notify(
                format!("{}: {err}", tr("Save failed", "Не удалось сохранить")),
                ToastKind::Error,
            );
            return;
        }
        self.config = next;
        self.sync_profiles();
        if let Some(index) = self.editor.index {
            self.editor = Editor::for_profile(&self.config, index, &self.monitors);
        } else {
            self.editor = Editor::empty();
            self.view = View::Profiles;
        }
        self.snapshot = false;
        self.notify(tr("Profile saved", "Профиль сохранён"), ToastKind::Success);
    }
}
