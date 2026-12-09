use eframe::egui::{self, RichText, Ui};

use super::widgets::{card, check_row, glyph_button_widget, toolbar_button};
use super::{Action, App};
use crate::config::Settings;
use crate::i18n::{tr, Language};
use crate::theme::{self, glyph, Theme};

impl App {
    pub(super) fn settings_ui(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let theme = self.theme;
        card(&theme, 16).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Interface language", "Язык интерфейса"));
                let language = &mut self.config.settings.language;
                let old = *language;
                let choices = [
                    (Language::System, tr("Windows default", "Как в Windows")),
                    (Language::Russian, "Русский"),
                    (Language::English, "English"),
                ];
                egui::ComboBox::from_id_salt("language")
                    .selected_text(
                        choices
                            .iter()
                            .find(|(value, _)| value == language)
                            .unwrap()
                            .1,
                    )
                    .show_ui(ui, |ui| {
                        for (value, name) in choices {
                            ui.selectable_value(language, value, name);
                        }
                    });
                if *language != old {
                    actions.push(Action::SaveConfig);
                }
            });
            ui.separator();
            view_settings(
                ui,
                &mut self.config.settings,
                &self.hotkeys.problems,
                &theme,
                actions,
            );
            if self.updates.is_some()
                && check_row(
                    ui,
                    &mut self.config.settings.check_updates_automatically,
                    tr(
                        "Check for updates automatically",
                        "Проверять обновления автоматически",
                    ),
                    &theme,
                )
            {
                actions.push(Action::SaveConfig);
            }
        });

        self.updates_ui(ui, actions, true);

        card(&theme, 16).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                RichText::new(tr("Configuration", "Конфигурация")).font(theme::strong_font(16.)),
            );
            if let Ok(path) = crate::config::config_path() {
                ui.label(RichText::new(path.display().to_string()).color(theme.text_secondary));
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(toolbar_button(glyph_button_widget(
                        glyph::OPEN,
                        tr("Open", "Открыть"),
                        &theme,
                    )))
                    .on_hover_text(tr("Open configuration file", "Открыть файл конфигурации"))
                    .clicked()
                {
                    actions.push(Action::RevealConfig);
                }
                if ui
                    .add(toolbar_button(glyph_button_widget(
                        glyph::REFRESH,
                        tr("Reload", "Обновить"),
                        &theme,
                    )))
                    .on_hover_text(tr(
                        "Reload configuration from file",
                        "Перечитать конфигурацию из файла",
                    ))
                    .clicked()
                {
                    actions.push(Action::ReloadConfig);
                }
                if ui
                    .add_enabled(
                        !self.choosing_folder,
                        toolbar_button(glyph_button_widget(
                            glyph::FOLDER,
                            tr("Folder…", "Папка…"),
                            &theme,
                        )),
                    )
                    .on_hover_text(tr(
                        "Change configuration folder",
                        "Изменить папку конфигурации",
                    ))
                    .clicked()
                {
                    actions.push(Action::ChooseFolder);
                }
            });
            if let Some(folder) = self.pending_folder.clone() {
                ui.separator();
                ui.label(tr(
                    "Use the configuration in this folder?",
                    "Использовать конфигурацию из этой папки?",
                ));
                ui.label(folder.display().to_string());
                ui.horizontal(|ui| {
                    if ui.button(tr("Use config", "Подключить")).clicked() {
                        actions.push(Action::UseFolder(folder, true));
                        self.pending_folder = None;
                    }
                    if ui.button(tr("Cancel", "Отмена")).clicked() {
                        self.pending_folder = None;
                    }
                });
            }
        });
    }
}

fn view_settings(
    ui: &mut Ui,
    settings: &mut Settings,
    problems: &[String],
    theme: &Theme,
    actions: &mut Vec<Action>,
) {
    let mut changed = false;
    changed |= check_row(
        ui,
        &mut settings.show_hotkey_hints,
        tr(
            "Show shortcuts in the profile list",
            "Показывать горячие клавиши в списке профилей",
        ),
        theme,
    );
    changed |= check_row(
        ui,
        &mut settings.hide_after_apply,
        tr(
            "Close the tray popup after switching",
            "Закрывать меню трея после переключения",
        ),
        theme,
    );
    changed |= check_row(
        ui,
        &mut settings.restore_after_wake,
        tr(
            "Restore the layout after standby",
            "Восстанавливать расположение после сна",
        ),
        theme,
    );

    let mut startup = settings.start_with_windows;
    if check_row(
        ui,
        &mut startup,
        tr("Start with Windows", "Запускать вместе с Windows"),
        theme,
    ) {
        settings.start_with_windows = startup;
        actions.push(Action::SetStartup(startup));
    } else if changed {
        actions.push(Action::SaveConfig);
    }

    if !problems.is_empty() {
        ui.add_space(4.0);
        ui.label(
            RichText::new(tr("Hotkey problems", "Ошибки горячих клавиш"))
                .size(11.5)
                .color(theme.danger),
        );
        for problem in problems {
            ui.label(RichText::new(problem).size(11.0).color(theme.text_tertiary));
        }
    }
}
