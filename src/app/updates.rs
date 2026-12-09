use std::fs;
use std::path::PathBuf;
use std::thread;

use anyhow::Result;
use eframe::egui::{self, RichText, Ui};

use super::events::{push, Wake};
use super::widgets::card;
use super::{Action, App, View};
use crate::i18n::tr;
use crate::update::{self, Portable, Release};

pub(super) struct Updates {
    portable: Portable,
    state: State,
}

enum State {
    Idle,
    Checking,
    Current,
    Available(Release),
    Deferred(Release),
    Preparing(PathBuf),
    CheckFailed(String),
    InstallFailed(String),
    RolledBack,
}

impl Updates {
    pub fn new() -> Option<Self> {
        let portable = Portable::detect()?;
        let state = match std::env::var("DWU_ROLLBACK") {
            Ok(reason) => {
                crate::logline!("portable update rolled back: {reason}");
                State::RolledBack
            }
            Err(_) => State::Idle,
        };
        Some(Self { portable, state })
    }

    fn busy(&self) -> bool {
        matches!(self.state, State::Checking | State::Preparing(_))
    }
}

impl App {
    pub(super) fn poll_updates(&mut self, ctx: &egui::Context) {
        if self.update_startup {
            self.update_startup = false;
            update::acknowledge_start();
            if self.config.settings.check_updates_automatically
                && self
                    .updates
                    .as_ref()
                    .is_some_and(|updates| matches!(updates.state, State::Idle))
            {
                self.check_updates(ctx);
            }
        }
        if self.quit
            || self.view == View::Editor
            || self.choosing_folder
            || self.pending_folder.is_some()
        {
            return;
        }
        let Some(Updates {
            state: State::Preparing(workspace),
            ..
        }) = &self.updates
        else {
            return;
        };
        if workspace.join("prepared").is_file() {
            match fs::write(workspace.join("go"), []) {
                Ok(()) => {
                    self.quit = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                Err(error) => self.update_finished(Err(error.into())),
            }
        }
    }

    pub(super) fn check_updates(&mut self, ctx: &egui::Context) {
        let Some(updates) = self
            .updates
            .as_mut()
            .filter(|updates| updates.portable.configured && !updates.busy())
        else {
            return;
        };
        let portable = updates.portable.clone();
        let queue = self.queue.clone();
        let ctx = ctx.clone();
        updates.state = State::Checking;
        if let Err(error) = thread::Builder::new().spawn(move || {
            push(&queue, Wake::UpdateChecked(portable.check()));
            ctx.request_repaint();
        }) {
            updates.state = State::CheckFailed(error.to_string());
        }
    }

    pub(super) fn update_checked(&mut self, result: Result<Option<Release>>) {
        if let Some(updates) = &mut self.updates {
            updates.state = match result {
                Ok(Some(release)) => State::Available(release),
                Ok(None) => State::Current,
                Err(error) => {
                    crate::logline!("portable update check failed: {error:#}");
                    State::CheckFailed(error.to_string())
                }
            };
        }
    }

    pub(super) fn defer_update(&mut self) {
        if let Some(updates) = &mut self.updates {
            updates.state = match std::mem::replace(&mut updates.state, State::Idle) {
                State::Available(release) => State::Deferred(release),
                state => state,
            };
        }
    }

    pub(super) fn install_update(&mut self, ctx: &egui::Context) {
        let Some(updates) = &mut self.updates else {
            return;
        };
        let (State::Available(release) | State::Deferred(release)) = &updates.state else {
            return;
        };
        let workspace = match update::workspace() {
            Ok(workspace) => workspace,
            Err(error) => {
                self.update_finished(Err(error));
                return;
            }
        };
        let portable = updates.portable.clone();
        let version = release.version.clone();
        let work = workspace.clone();
        let queue = self.queue.clone();
        let ctx = ctx.clone();
        updates.state = State::Preparing(workspace.clone());
        if let Err(error) = thread::Builder::new().spawn(move || {
            let result = portable.install(&version, &work);
            let _ = fs::remove_dir_all(&work);
            push(&queue, Wake::UpdateFinished(result));
            ctx.request_repaint();
        }) {
            let _ = fs::remove_dir_all(workspace);
            self.update_finished(Err(error.into()));
        }
    }

    pub(super) fn update_finished(&mut self, result: Result<()>) {
        if let Some(updates) = &mut self.updates {
            updates.state = match result {
                Ok(()) => State::Idle,
                Err(error) => {
                    crate::logline!("portable update failed: {error:#}");
                    State::InstallFailed(error.to_string())
                }
            };
        }
    }

    pub(super) fn updates_ui(&self, ui: &mut Ui, actions: &mut Vec<Action>, settings: bool) {
        let Some(updates) = &self.updates else {
            return;
        };
        if !settings
            && !matches!(
                updates.state,
                State::Available(_)
                    | State::Preparing(_)
                    | State::InstallFailed(_)
                    | State::RolledBack
            )
        {
            return;
        }
        card(&self.theme, 16).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            if settings {
                ui.label(format!("{} {}", tr("Version", "Версия"), update::VERSION));
            }
            if !updates.portable.configured {
                ui.label(tr(
                    "Update source is not configured",
                    "Источник обновлений не настроен",
                ));
                return;
            }
            match &updates.state {
                State::Idle => {}
                State::Checking => {
                    ui.label(tr("Checking for updates…", "Проверяем обновления…"));
                }
                State::Current => {
                    ui.label(tr(
                        "DisplayWizard is up to date",
                        "Установлена последняя версия",
                    ));
                }
                State::Available(release) | State::Deferred(release) => {
                    ui.label(
                        RichText::new(format!(
                            "{} {}",
                            tr("Update available", "Доступно обновление"),
                            release.version
                        ))
                        .strong(),
                    );
                    if !release.notes.is_empty() {
                        egui::ScrollArea::vertical()
                            .id_salt("release_notes")
                            .max_height(90.0)
                            .show(ui, |ui| {
                                ui.label(&release.notes);
                            });
                    }
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(tr("Yes, update", "Да, обновляемся")).clicked() {
                            actions.push(Action::InstallUpdate);
                        }
                        if !settings && ui.button(tr("Later", "Позже")).clicked() {
                            actions.push(Action::DeferUpdate);
                        }
                    });
                }
                State::Preparing(workspace) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(if workspace.join("prepared").is_file() {
                            tr("Ready to restart…", "Всё готово к перезапуску…")
                        } else {
                            tr(
                                "Downloading and verifying the update…",
                                "Скачиваем и проверяем обновление…",
                            )
                        });
                    });
                }
                State::CheckFailed(error) => {
                    ui.label(tr(
                        "Couldn't check for updates",
                        "Не удалось проверить обновления",
                    ))
                    .on_hover_text(error);
                }
                State::InstallFailed(error) => {
                    ui.label(tr(
                        "Couldn't install the update",
                        "Не удалось установить обновление",
                    ))
                    .on_hover_text(error);
                }
                State::RolledBack => {
                    ui.label(tr(
                        "The update failed. The previous version was restored.",
                        "Обновление не удалось. Восстановлена предыдущая версия.",
                    ));
                }
            }
            if matches!(updates.state, State::InstallFailed(_) | State::RolledBack)
                && ui.button(tr("Dismiss", "Закрыть")).clicked()
            {
                actions.push(Action::DismissUpdateStatus);
            }
            if settings
                && !updates.busy()
                && ui
                    .button(tr("Check for updates", "Проверить обновления"))
                    .clicked()
            {
                actions.push(Action::CheckUpdates);
            }
        });
    }

    pub(super) fn dismiss_update_status(&mut self) {
        if let Some(updates) = &mut self.updates {
            updates.state = State::Idle;
        }
    }
}
