use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use anyhow::Result;
use eframe::egui;

use super::toast::ToastKind;
use super::{Action, App, View};
use crate::{display, logline, winutil};

/// Something happened outside the egui loop and we need to look at it next frame.
pub(super) enum Wake {
    TrayClick(tray_icon::Rect),
    Menu(String),
    Hotkey(u32),
    /// Another launch of DisplayWizard asked us to show the popup.
    ShowRequest,
    /// A monitor came or went, the machine woke up, or the mode changed. The string says which.
    DisplaysChanged(&'static str),
    FolderChosen(Result<Option<PathBuf>>),
    UpdateChecked(Result<Option<crate::update::Release>>),
    UpdateFinished(Result<()>),
}

pub(super) type Queue = Arc<Mutex<Vec<Wake>>>;

/// Queue an event from one of the OS callbacks. These run on other threads, and the binary is
/// built with `panic = "abort"`, so a poisoned lock must not be an `unwrap`.
pub(super) fn push(queue: &Queue, event: Wake) {
    if let Ok(mut queue) = queue.lock() {
        queue.push(event);
    }
}

impl App {
    pub(super) fn pump(&mut self, ctx: &egui::Context) {
        let Ok(mut queue) = self.queue.lock() else {
            return;
        };
        let events: Vec<Wake> = std::mem::take(&mut *queue);
        drop(queue);
        for event in events {
            match event {
                Wake::TrayClick(rect) => {
                    self.tray_rect = Some(rect);
                    if self.visible {
                        self.hide(ctx);
                    } else {
                        // Reopen wherever the user was, so an interrupted edit survives.
                        self.show(ctx);
                    }
                }
                Wake::ShowRequest => {
                    self.open_main(ctx);
                }
                Wake::DisplaysChanged(reason) => {
                    logline!("display event: {reason}");
                    display::log_state(reason);
                    // Monitors announce themselves several times while they settle, so note
                    // the moment and act once the noise stops.
                    self.displays_changed_at = Some(Instant::now());
                }
                Wake::Menu(id) => self.on_menu(ctx, &id),
                Wake::Hotkey(id) => {
                    if let Some(index) = self.hotkeys.profile_index(id) {
                        if self.view == View::Editor
                            && self.editor.capturing_hotkey
                            && (self.main_open || self.visible)
                            && winutil::foreground_on_current_thread()
                        {
                            self.editor.hotkey = self.config.profiles[index]
                                .hotkey
                                .clone()
                                .unwrap_or_default();
                            self.editor.capturing_hotkey = false;
                            self.handle(ctx, Action::CheckShortcut);
                        } else {
                            self.apply_profile(ctx, index);
                        }
                    }
                }
                Wake::FolderChosen(result) => {
                    self.choosing_folder = false;
                    match result {
                        Ok(Some(path)) if path.join("config.toml").exists() => {
                            self.pending_folder = Some(path);
                        }
                        Ok(Some(path)) => self.handle(ctx, Action::UseFolder(path, false)),
                        Ok(None) => (),
                        Err(err) => self.notify(err.to_string(), ToastKind::Error),
                    }
                }
                Wake::UpdateChecked(result) => self.update_checked(result),
                Wake::UpdateFinished(result) => self.update_finished(result),
            }
        }
    }

    fn on_menu(&mut self, ctx: &egui::Context, id: &str) {
        if id == self.tray.quit.id().0 {
            self.quit = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if id == self.tray.open.id().0 {
            self.open_main(ctx);
        }
    }
}
