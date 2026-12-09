use eframe::egui::{
    self, pos2, vec2, Align, Align2, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui,
};

use super::editor::geometry_from_rect;
use super::widgets::{
    accent_button_widget, card, check_row, glyph_button_widget, glyph_label, single_line,
};
use super::{Action, Editor};
use crate::config::Config;
use crate::display::{self, Monitor};
use crate::theme::{self, glyph, Theme};
use crate::{hotkeys, i18n::tr, preview};

const RESOLUTION_WIDTH: f32 = 128.;
const REFRESH_WIDTH: f32 = 96.;
const HDR_WIDTH: f32 = 104.;
const PRIMARY_WIDTH: f32 = 152.;

pub(super) fn view_editor(
    ui: &mut Ui,
    editor: &mut Editor,
    monitors: &[Monitor],
    config: &Config,
    theme: &Theme,
    actions: &mut Vec<Action>,
) {
    let profile = editor.index.and_then(|i| config.profiles.get(i));
    let mut screens = editor.screens(monitors);
    if !screens
        .iter()
        .any(|s| s.enabled && editor.selected.as_ref() == Some(&s.monitor.id))
    {
        editor.selected = screens
            .iter()
            .find(|s| s.enabled)
            .map(|s| s.monitor.id.clone());
    }
    let primary_id = editor.primary_id(monitors).map(str::to_owned);
    let mut primary = primary_id.as_deref().and_then(|id| {
        let origin = screens
            .iter()
            .find(|s| s.monitor.id == id)
            .map(|s| s.desktop.min)
            .or_else(|| {
                let geometry = profile?.monitor(id)?.geometry()?;
                Some(pos2(geometry.x as f32, geometry.y as f32))
            })?;
        Some((id, origin))
    });
    card(theme, 16).show(ui, |ui| {
        ui.label(glyph_label(
            glyph::DISPLAY,
            tr("Display arrangement", "Расположение экранов"),
            theme.accent,
            theme.text,
        ));
        let (selected, moved) = preview::arrangement(
            ui,
            &screens,
            editor.selected.as_deref(),
            primary,
            &mut editor.arrangement_drag,
            theme,
        );
        if let Some(i) = selected {
            editor.selected = Some(screens[i].monitor.id.clone());
            ui.ctx().request_repaint();
        }
        if let Some((i, rect)) = moved {
            let id = screens[i].monitor.id.as_str();
            editor.position_display(id, rect);
            if let Some((_, origin)) = primary.as_mut().filter(|(main, _)| *main == id) {
                *origin = rect.min;
            }
            screens = editor.screens(monitors);
            ui.ctx().request_repaint();
        }
    });
    ui.add_space(8.);
    for index in 0..screens.len() {
        ui.push_id(&screens[index].monitor.id, |ui| {
            card(theme, 14)
                .inner_margin(egui::Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    monitor_row(ui, editor, &screens, index, primary, theme);
                });
        });
    }
    card(theme, 16).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.columns(2, |columns| {
            profile_name(&mut columns[0], &mut editor.name);
            profile_shortcut(&mut columns[1], editor, theme, actions);
        });
    });

    for (id, label) in editor.orphans.clone() {
        let mut on = editor.is_on(&id);
        let label = format!("{label}  ({})", tr("not connected", "не подключён"));
        if check_row(ui, &mut on, &label, theme) {
            editor.set_on(&id, on);
        }
    }
}

pub(super) fn editor_toolbar(
    ui: &mut Ui,
    theme: &Theme,
    index: Option<usize>,
    actions: &mut Vec<Action>,
) {
    let count = if index.is_some() { 4. } else { 2. };
    let width = ((ui.available_width() - (count - 1.) * ui.spacing().item_spacing.x) / count)
        .clamp(0., 120.);
    let size = vec2(width, ui.spacing().interact_size.y);
    ui.horizontal(|ui| {
        if ui
            .add_sized(
                size,
                accent_button_widget(glyph::SAVE, tr("Save", "Сохранить"), theme).truncate(),
            )
            .clicked()
        {
            actions.push(Action::Save);
        }
        if ui
            .add_sized(
                size,
                glyph_button_widget(glyph::CANCEL, tr("Cancel", "Отмена"), theme).truncate(),
            )
            .clicked()
        {
            actions.push(Action::Cancel);
        }
        if let Some(i) = index {
            if ui
                .add_sized(
                    size,
                    glyph_button_widget(glyph::PLAY, tr("Apply", "Применить"), theme).truncate(),
                )
                .on_hover_text(tr("Apply saved profile", "Применить сохранённый профиль"))
                .clicked()
            {
                actions.push(Action::Apply(i));
            }
            if ui
                .add_sized(
                    size,
                    glyph_button_widget(glyph::DELETE, tr("Delete", "Удалить"), theme).truncate(),
                )
                .clicked()
            {
                actions.push(Action::Delete);
            }
        }
    });
}

pub(super) fn profile_name(ui: &mut Ui, name: &mut String) {
    ui.label(tr("Profile name", "Имя профиля"));
    ui.add_sized(
        vec2(ui.available_width(), ui.spacing().interact_size.y),
        egui::TextEdit::singleline(name)
            .desired_width(f32::INFINITY)
            .vertical_align(Align::Center),
    );
}

pub(super) fn profile_shortcut(
    ui: &mut Ui,
    editor: &mut Editor,
    theme: &Theme,
    actions: &mut Vec<Action>,
) {
    ui.label(tr("Keyboard shortcut", "Горячая клавиша"));
    let size = vec2(ui.available_width(), ui.spacing().interact_size.y);
    let manual_id = ui.next_auto_id().with("manual_shortcut");
    if let Some(draft) = &mut editor.manual_hotkey {
        let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let response = ui.add_sized(
            size,
            egui::TextEdit::singleline(draft)
                .id(manual_id)
                .desired_width(f32::INFINITY)
                .vertical_align(Align::Center)
                .hint_text("Ctrl+Alt+1"),
        );
        if escape {
            editor.manual_hotkey = None;
            response.surrender_focus();
        } else if response.lost_focus() || response.clicked_elsewhere() {
            editor.hotkey = editor.manual_hotkey.take().unwrap();
            editor.hotkey_check = None;
            if !editor.hotkey.trim().is_empty() {
                actions.push(Action::CheckShortcut);
            }
        }
        return;
    }

    let (id, rect) = ui.allocate_space(size);
    let response = ui.interact(rect, id, Sense::click());
    let was_capturing = editor.capturing_hotkey;
    if response.clicked() {
        response.request_focus();
        editor.capturing_hotkey = true;
    } else if !response.has_focus() || response.clicked_elsewhere() {
        editor.capturing_hotkey = false;
    }

    if was_capturing && editor.capturing_hotkey {
        let pressed = ui.input(|i| {
            use egui::Key::*;
            let win = i.key_down(SuperLeft) || i.key_down(SuperRight);
            i.events.iter().find_map(|event| match event {
                egui::Event::Key {
                    key,
                    physical_key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                } => {
                    let key = physical_key.unwrap_or(*key);
                    (!matches!(
                        key,
                        ShiftLeft
                            | ShiftRight
                            | ControlLeft
                            | ControlRight
                            | AltLeft
                            | AltRight
                            | SuperLeft
                            | SuperRight
                    ))
                    .then_some((key, *modifiers, win))
                }
                _ => None,
            })
        });
        if let Some((key, modifiers, win)) = pressed {
            if key == egui::Key::Escape && !modifiers.any() && !win {
                editor.capturing_hotkey = false;
            } else if matches!(key, egui::Key::Backspace | egui::Key::Delete)
                && !modifiers.any()
                && !win
            {
                editor.hotkey.clear();
                editor.hotkey_check = None;
                editor.capturing_hotkey = false;
            } else if let Some(spec) = hotkeys::from_key_press(&modifiers, win, key) {
                editor.hotkey = spec;
                editor.hotkey_check = None;
                editor.capturing_hotkey = false;
                actions.push(Action::CheckShortcut);
            }
        }
    }

    let error_label;
    let (label, color) = if editor.capturing_hotkey {
        (
            tr(
                "Ctrl/Alt/Shift/Win + key · Esc",
                "Ctrl/Alt/Shift/Win + клавиша · Esc",
            ),
            theme.accent,
        )
    } else if let Some(Err(message)) = &editor.hotkey_check {
        error_label = format!("{} · {message}", editor.hotkey);
        (error_label.as_str(), theme.danger)
    } else if editor.hotkey.trim().is_empty() {
        (
            tr("Click to record", "Нажмите, чтобы записать"),
            theme.text_secondary,
        )
    } else {
        (editor.hotkey.as_str(), theme.text)
    };
    let fill = if response.hovered() {
        theme.control_hover
    } else {
        theme.control
    };
    let border = if response.has_focus() {
        theme.accent
    } else {
        theme.control_stroke
    };
    let painter = ui.painter();
    painter.rect(rect, 6., fill, Stroke::new(1., border), StrokeKind::Inside);
    let verified = !editor.capturing_hotkey && matches!(editor.hotkey_check, Some(Ok(())));
    let text_right_padding = if verified { 30. } else { 8. };
    let text = single_line(
        painter,
        label,
        egui::TextStyle::Body.resolve(ui.style()),
        color,
        rect.width() - 8. - text_right_padding,
    );
    painter.galley(
        pos2(rect.left() + 8., rect.center().y - text.size().y / 2.),
        text,
        color,
    );
    if verified {
        painter.text(
            pos2(rect.right() - 15., rect.center().y),
            Align2::CENTER_CENTER,
            glyph::CHECK,
            theme::icon_font(13.),
            theme.accent,
        );
    }
    response.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label);
        if verified {
            info.label = Some(format!(
                "{label} ({})",
                tr("Available", "Сочетание доступно")
            ));
        }
        info
    });

    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let response = if editor.capturing_hotkey {
        response.on_hover_text(tr("Esc to cancel", "Esc для отмены"))
    } else if matches!(editor.hotkey_check, Some(Err(_))) {
        response.on_hover_text(label)
    } else {
        response
    };
    response.context_menu(|ui| {
        if ui.button(tr("Enter manually", "Ввести вручную")).clicked() {
            editor.capturing_hotkey = false;
            editor.manual_hotkey = Some(editor.hotkey.clone());
            ui.memory_mut(|memory| memory.request_focus(manual_id));
            ui.close();
        }
        if !editor.hotkey.trim().is_empty() {
            if ui
                .button(tr("Check availability", "Проверить доступность"))
                .clicked()
            {
                editor.capturing_hotkey = false;
                actions.push(Action::CheckShortcut);
                ui.close();
            }
            if ui
                .button(tr("Clear shortcut", "Очистить сочетание"))
                .clicked()
            {
                editor.capturing_hotkey = false;
                editor.hotkey.clear();
                editor.hotkey_check = None;
                ui.close();
            }
        }
    });
}

fn monitor_row(
    ui: &mut Ui,
    editor: &mut Editor,
    screens: &[preview::ArrangementScreen<'_>],
    index: usize,
    primary: Option<(&str, Pos2)>,
    theme: &Theme,
) {
    let screen = &screens[index];
    let monitor = screen.monitor;
    let id = monitor.id.as_str();
    let mut geometry = geometry_from_rect(screen.desktop);
    let is_primary = primary.is_some_and(|(main, _)| main == id);
    let mut on = screen.enabled;
    ui.horizontal_wrapped(|ui| {
        let gap = 12.;
        ui.spacing_mut().item_spacing.x = gap;
        let width = ui.available_width();
        let mode_width = RESOLUTION_WIDTH + REFRESH_WIDTH + HDR_WIDTH + 2. * gap;
        let position_width = PRIMARY_WIDTH + preview::coordinate_fields_width(ui) + gap;
        let settings_width = mode_width + position_width + gap;
        let name_width = width - settings_width - gap;
        let stacked = name_width < 108.;

        let label = preview::editor_label(monitor, index, on);
        let name = RichText::new(&label)
            .font(theme::strong_font(14.))
            .color(if on { theme.text } else { theme.text_secondary });
        if ui
            .scope(|ui| {
                ui.set_width(if stacked { width } else { name_width });
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                ui.checkbox(&mut on, name)
            })
            .inner
            .on_hover_text(format!(
                "{label}\n{}",
                tr(
                    "Enable this display in the profile",
                    "Включить экран в профиле"
                )
            ))
            .changed()
        {
            editor.set_on(id, on);
            if on {
                editor.selected = Some(id.to_owned());
                if let Some(entry) = editor.entries.get_mut(id) {
                    entry.geometry = Some(geometry);
                }
            }
            ui.ctx().request_repaint();
        }

        let Some(entry) = editor.entries.get_mut(id) else {
            return;
        };
        if !entry.on {
            ui.disable();
        }
        if stacked {
            ui.end_row();
            ui.add_space((width - mode_width).max(0.));
        }
        let mut resolution = (geometry.width, geometry.height);
        ui.add_enabled_ui(!entry.modes.is_empty(), |ui| {
            ui.set_width(RESOLUTION_WIDTH);
            egui::ComboBox::from_id_salt(("resolution", id))
                .width(RESOLUTION_WIDTH)
                .truncate()
                .selected_text(format!("{} × {}", resolution.0, resolution.1))
                .show_ui(ui, |ui| {
                    let sizes: std::collections::BTreeSet<_> =
                        entry.modes.iter().map(|m| (m.width, m.height)).collect();
                    for (w, h) in sizes {
                        if ui
                            .selectable_value(&mut resolution, (w, h), format!("{w} × {h}"))
                            .changed()
                        {
                            geometry.width = w;
                            geometry.height = h;
                            entry.geometry = Some(geometry);
                            ui.ctx().request_repaint();
                            if !display::refresh_rates_at(&entry.modes, w, h)
                                .contains(&entry.refresh_hz.unwrap_or(0))
                            {
                                entry.refresh_hz = None;
                            }
                        }
                    }
                });
        });

        let rates = display::refresh_rates_at(&entry.modes, resolution.0, resolution.1);
        let previous = entry.refresh_hz;
        let current = match entry.refresh_hz {
            Some(hz) => format!("{hz} Hz"),
            None => match monitor.refresh_hz {
                Some(hz) => format!("{} ({hz})", tr("auto", "авто")),
                None => tr("auto", "авто").into(),
            },
        };
        ui.add_enabled_ui(!rates.is_empty(), |ui| {
            ui.set_width(REFRESH_WIDTH);
            egui::ComboBox::from_id_salt(("refresh", id))
                .selected_text(current)
                .width(REFRESH_WIDTH)
                .truncate()
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut entry.refresh_hz, None, tr("auto", "авто"));
                    for hz in rates {
                        ui.selectable_value(&mut entry.refresh_hz, Some(hz), format!("{hz} Hz"));
                    }
                });
        });
        if entry.refresh_hz != previous {
            ui.ctx().request_repaint();
        }

        let hdr_supported = monitor.hdr_supported();
        let hdr_on = entry.hdr == Some(true);
        let label = match (hdr_supported, entry.hdr) {
            (Some(false), _) => tr("HDR · N/A", "HDR · Н/Д"),
            (_, Some(true)) => tr("HDR · On", "HDR · Вкл."),
            (_, Some(false)) => tr("HDR · Off", "HDR · Выкл."),
            (_, None) => tr("HDR · Auto", "HDR · Авто"),
        };
        let hint = match (hdr_supported, entry.hdr) {
            (Some(false), _) => tr(
                "HDR is unavailable for this display",
                "HDR недоступен для этого экрана",
            ),
            (None, _) => tr(
                "HDR support is unknown. It will be checked when applying the profile.",
                "Поддержка HDR неизвестна. Она будет проверена при применении профиля.",
            ),
            (_, Some(true)) => tr(
                "HDR will be turned on by this profile",
                "Профиль включает HDR",
            ),
            (_, Some(false)) => tr(
                "HDR will be turned off by this profile",
                "Профиль выключает HDR",
            ),
            (_, None) => tr(
                "Keep the current HDR setting",
                "Сохранить текущий режим HDR",
            ),
        };
        if ui
            .scope(|ui| {
                ui.set_width(HDR_WIDTH);
                ui.add_enabled(
                    hdr_supported != Some(false),
                    egui::Button::new(label)
                        .selected(hdr_on && hdr_supported != Some(false))
                        .min_size(vec2(HDR_WIDTH, 0.))
                        .truncate(),
                )
            })
            .inner
            .on_hover_text(hint)
            .on_disabled_hover_text(hint)
            .clicked()
        {
            entry.hdr = Some(!hdr_on);
            ui.ctx().request_repaint();
        }
        if stacked {
            ui.end_row();
            ui.add_space((width - position_width).max(0.));
        }
        let mut make_primary = is_primary;
        let mut label = RichText::new(tr("Main display", "Основной экран"));
        if is_primary {
            label = label.font(theme::strong_font(14.)).color(theme.accent);
        }
        if ui
            .scope(|ui| {
                ui.set_width(PRIMARY_WIDTH);
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                ui.checkbox(&mut make_primary, label)
            })
            .inner
            .on_hover_text(tr(
                "Set the main display for this profile at X 0, Y 0",
                "Назначить основной экран профиля с координатами X 0, Y 0",
            ))
            .changed()
        {
            if make_primary {
                editor.primary = Some(id.to_owned());
            }
            ui.ctx().request_repaint();
        }

        let hint = if is_primary {
            tr(
                "The main display is at (0, 0)",
                "Основной экран расположен в точке (0, 0)",
            )
        } else {
            tr(
                "Pixels from the upper-left corner of the main display",
                "Пиксели от левого верхнего угла основного экрана",
            )
        };
        let origin = primary.map_or(Pos2::ZERO, |(_, origin)| origin);
        let desktop = Rect::from_min_size(
            screen.desktop.min,
            vec2(geometry.width as f32, geometry.height as f32),
        );
        let neighbors = screens
            .iter()
            .enumerate()
            .filter(|(other, screen)| *other != index && screen.enabled)
            .map(|(_, screen)| screen.desktop);
        if let Some(rect) = preview::coordinate_fields(
            ui,
            preview::CoordinateFields {
                id: ui.id().with("display_coordinates"),
                desktop,
                origin,
                editable: entry.on && !is_primary && editor.arrangement_drag.is_none(),
                hint,
                error_color: theme.danger,
            },
            neighbors,
        ) {
            editor.position_display(id, rect);
            ui.ctx().request_repaint();
        }
    });
}
