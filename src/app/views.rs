use eframe::egui::{self, vec2, Align, Layout, RichText, Stroke, Ui};

use super::editor_view::{editor_toolbar, profile_name, view_editor};
use super::profile_list::{profile_list_height, view_profiles};
use super::widgets::{accent_button, card, glyph_button, icon_button};
use super::{
    Action, App, View, MAIN_ROW_H, PAD, POPUP_BORDER, POPUP_HEADER_GAP, POPUP_MAX_PROFILES, ROW_H,
};
use crate::i18n::tr;
use crate::theme::{self, glyph};

impl App {
    pub(super) fn quick_ui(&mut self, ui: &mut Ui, progress: Option<f32>, acrylic: bool) {
        let ctx = ui.ctx().clone();
        let theme = self.theme;
        let frame = egui::Frame::NONE
            .fill(theme.window_background(acrylic))
            .corner_radius(8)
            .stroke(Stroke::new(POPUP_BORDER, theme.bg_stroke))
            .inner_margin(PAD);
        let mut actions = Vec::new();
        let profile_count = self.config.profiles.len();
        let content = egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            if let Some(progress) = progress {
                ui.multiply_opacity(0.30 + 0.70 * (1.0 - (1.0 - progress).powi(2)));
            }
            let content_top = ui.next_widget_position().y;
            ui.horizontal(|ui| {
                ui.image((self.brand.id(), vec2(24., 24.)));
                ui.label(
                    RichText::new(tr("Profiles", "Профили"))
                        .font(theme::strong_font(18.))
                        .color(theme.text),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icon_button(
                        ui,
                        glyph::OPEN,
                        tr("Open DisplayWizard", "Открыть DisplayWizard"),
                        &theme,
                    )
                    .clicked()
                    {
                        actions.push(Action::OpenMain);
                    }
                });
            });
            ui.add_space(POPUP_HEADER_GAP);
            let list_top = ui.next_widget_position().y;
            let draw_list = |ui: &mut Ui| {
                view_profiles(
                    ui,
                    &self.config,
                    &self.hotkeys,
                    &self.monitors,
                    &theme,
                    ROW_H,
                    &mut actions,
                );
            };
            let list_height = if profile_count > POPUP_MAX_PROFILES {
                let gap = ui.spacing().item_spacing.y;
                let height = profile_list_height(POPUP_MAX_PROFILES, ROW_H, gap);
                egui::ScrollArea::vertical()
                    .max_height(height)
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, draw_list);
                height
            } else {
                ui.scope(draw_list).response.rect.height()
            };
            list_top - content_top + list_height
        });
        let previous_size = self.window_size(&ctx);
        self.measured = Some((
            profile_count.min(POPUP_MAX_PROFILES),
            frame.total_margin().sum().y + content.inner,
        ));
        let size = self.window_size(&ctx);
        if self.main_open {
            if size != previous_size {
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }
        } else {
            let resized =
                (size.y - ctx.content_rect().height()).abs() > 0.5 / ctx.pixels_per_point();
            if resized {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
            }
            if resized || progress.is_some() {
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(
                    self.popup_position(&ctx, size, progress),
                ));
            }
        }
        for action in actions {
            self.handle(&ctx, action);
        }
        if self.visible {
            self.show_toast(&ctx);
        }
    }

    pub(super) fn main_ui(&mut self, ui: &mut Ui, acrylic: bool) {
        let ctx = ui.ctx().clone();
        let theme = self.theme;
        let mut actions = Vec::new();
        let frame = egui::Frame::NONE
            .fill(theme.window_background(acrylic))
            .inner_margin(egui::Margin::symmetric(24, 20));
        let body = egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            let save_current_layout = tr("Save current layout", "Сохранить текущую раскладку");
            let title = match self.view {
                View::Profiles => tr("Profiles", "Профили"),
                View::Editor if self.snapshot => save_current_layout,
                View::Editor if self.editor.index.is_some() => {
                    tr("Edit profile", "Редактирование профиля")
                }
                View::Editor => tr("New profile", "Новый профиль"),
                View::Settings => tr("Settings", "Настройки"),
            };
            ui.horizontal(|ui| {
                if self.view == View::Profiles {
                    ui.image((self.brand.id(), vec2(36., 36.)));
                } else if icon_button(
                    ui,
                    glyph::BACK,
                    tr("Back to profiles", "Назад к профилям"),
                    &theme,
                )
                .clicked()
                {
                    actions.push(Action::Cancel);
                }
                ui.label(
                    RichText::new(title)
                        .font(theme::strong_font(27.))
                        .color(theme.text),
                );
                if self.view == View::Profiles {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if glyph_button(ui, glyph::SETTINGS, tr("Settings", "Настройки"), &theme)
                            .clicked()
                        {
                            actions.push(Action::OpenSettings);
                        }
                    });
                }
            });
            ui.add_space(8.);
            ui.separator();
            ui.add_space(10.);

            if self.view == View::Profiles {
                ui.horizontal_wrapped(|ui| {
                    if accent_button(ui, glyph::ADD, tr("New profile", "Новый профиль"), &theme)
                        .clicked()
                    {
                        actions.push(Action::New);
                    }
                    if glyph_button(ui, glyph::DISPLAY, save_current_layout, &theme).clicked() {
                        actions.push(Action::Snapshot);
                    }
                });
                ui.add_space(10.);
            }
            if self.view == View::Editor {
                editor_footer(ui, self.editor.index, &theme, &mut actions);
            }
            egui::ScrollArea::vertical()
                .id_salt(self.view)
                .show(ui, |ui| match self.view {
                    View::Profiles => {
                        self.updates_ui(ui, &mut actions, false);
                        view_profiles(
                            ui,
                            &self.config,
                            &self.hotkeys,
                            &self.monitors,
                            &theme,
                            MAIN_ROW_H,
                            &mut actions,
                        );
                    }
                    View::Settings => self.settings_ui(ui, &mut actions),
                    View::Editor if self.snapshot => {
                        card(&theme, 16).show(ui, |ui| {
                            profile_name(ui, &mut self.editor.name);
                        });
                    }
                    View::Editor => view_editor(
                        ui,
                        &mut self.editor,
                        &self.monitors,
                        &self.config,
                        &theme,
                        &mut actions,
                    ),
                })
        });
        if self.view == View::Editor {
            self.grow_editor_window(
                &ctx,
                body.inner.content_size.y - body.inner.inner_rect.height(),
            );
        }
        for action in actions {
            self.handle(&ctx, action);
        }
    }
}

pub(super) fn editor_footer(
    ui: &mut Ui,
    index: Option<usize>,
    theme: &theme::Theme,
    actions: &mut Vec<Action>,
) {
    let frame = card(theme, 10)
        .fill(theme.control)
        .outer_margin(egui::Margin {
            top: 8,
            ..Default::default()
        })
        .shadow(egui::epaint::Shadow {
            offset: [0, -2],
            blur: 10,
            spread: 0,
            color: egui::Color32::from_black_alpha(35),
        });
    egui::Panel::bottom("editor actions")
        .exact_size(ui.spacing().interact_size.y + frame.total_margin().sum().y)
        .show_separator_line(false)
        .frame(frame)
        .show(ui, |ui| editor_toolbar(ui, theme, index, actions));
}
