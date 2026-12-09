use eframe::egui::{
    self, pos2, vec2, Align2, FontId, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui, Vec2,
};

use super::widgets::{card, single_line};
use super::{Action, ROW_H};
use crate::config::{Config, Profile};
use crate::display::{self, Monitor};
use crate::hotkeys::Hotkeys;
use crate::i18n::tr;
use crate::preview;
use crate::theme::{self, glyph, Theme};

struct ProfileDrag {
    list: egui::Id,
    widget: egui::Id,
    index: usize,
    grab_offset: Vec2,
}

pub(super) fn profile_list_height(count: usize, row_height: f32, gap: f32) -> f32 {
    count as f32 * row_height + count.saturating_sub(1) as f32 * gap
}

pub(super) fn view_profiles(
    ui: &mut Ui,
    config: &Config,
    hotkeys: &Hotkeys,
    monitors: &[Monitor],
    theme: &Theme,
    row_height: f32,
    actions: &mut Vec<Action>,
) {
    if config.profiles.is_empty() {
        card(theme, 16).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(glyph::DISPLAY)
                        .font(theme::icon_font(23.))
                        .color(theme.accent),
                );
                ui.label(
                    RichText::new(tr("No saved profiles", "Нет сохранённых профилей"))
                        .color(theme.text_secondary),
                );
            });
        });
        return;
    }

    let ctx = ui.ctx().clone();
    let count = config.profiles.len();
    let gap = ui.spacing().item_spacing.y;
    let stride = row_height + gap;
    let (list_id, list_rect) = ui.allocate_space(vec2(
        ui.available_width(),
        profile_list_height(count, row_height, gap),
    ));
    let list_id = list_id.with((ctx.viewport_id(), row_height.to_bits()));
    let row_id = |index| list_id.with(index);
    let slot_top = |index| list_rect.min + vec2(0., index as f32 * stride);
    let (pointer, press_origin, primary_down, released, focused, dt) = ui.input(|input| {
        (
            input.pointer.interact_pos(),
            input.pointer.press_origin(),
            input.pointer.primary_down(),
            input.pointer.primary_released(),
            input.focused,
            input.stable_dt,
        )
    });
    let clip = ui.clip_rect();

    if let Some(origin) = press_origin.filter(|&origin| {
        focused
            && primary_down
            && count > 1
            && ctx.drag_started_id().is_some()
            && list_rect.intersect(clip).contains(origin)
    }) {
        // A press and a move can arrive in the same pass. The press position identifies the row.
        let index = ((origin.y - list_rect.top()) / stride) as usize;
        let rect = Rect::from_min_size(slot_top(index), vec2(list_rect.width(), row_height));
        let (apply, grip, _) = profile_row_controls(rect, true);
        let widget = if apply.contains(origin) {
            Some(row_id(index).with("apply"))
        } else {
            grip.filter(|grip| grip.contains(origin))
                .map(|_| row_id(index).with("reorder"))
        };
        if let Some(widget) = widget {
            ctx.set_dragged_id(widget);
            egui::DragAndDrop::set_payload(
                &ctx,
                ProfileDrag {
                    list: list_id,
                    widget,
                    index,
                    grab_offset: origin - slot_top(index),
                },
            );
        }
    }

    let drag = egui::DragAndDrop::payload::<ProfileDrag>(&ctx)
        .filter(|drag| drag.list == list_id)
        .filter(|drag| {
            let active = primary_down && ctx.dragged_id() == Some(drag.widget);
            let stopping = released && ctx.drag_stopped_id() == Some(drag.widget);
            let valid = focused && drag.index < count && (active || stopping);
            if !valid {
                egui::DragAndDrop::clear_payload(&ctx);
            }
            valid
        });
    let drop_area = clip.intersect(list_rect.expand2(vec2(0., gap / 2.)));
    let target = drag
        .as_ref()
        .zip(pointer)
        .filter(|(_, pointer)| drop_area.contains(*pointer))
        .map(|(drag, pointer)| {
            // Use the card's position, so grabbing its top or bottom doesn't change the preview.
            let top = pointer.y - drag.grab_offset.y;
            (((top - list_rect.top()) / stride).round() as usize).min(count - 1)
        });

    if let (Some(drag), true) = (&drag, released) {
        egui::DragAndDrop::clear_payload(&ctx);
        if let Some(to) = target.filter(|&to| to != drag.index) {
            actions.push(Action::MoveProfile {
                from: drag.index,
                to,
            });
            ctx.request_repaint();
        }
    }

    for (index, profile) in config.profiles.iter().enumerate() {
        let id = row_id(index);
        let slot = drag.as_ref().map_or(index, |drag| {
            let from = drag.index;
            let to = target.unwrap_or(from);
            if index == from {
                to
            } else if from < index && index <= to {
                index - 1
            } else if to <= index && index < from {
                index + 1
            } else {
                index
            }
        });
        let floating = drag
            .as_ref()
            .filter(|drag| !released && drag.index == index)
            .zip(pointer)
            .map(|(drag, pointer)| pointer - drag.grab_offset);
        let offset = (slot_top(slot) - slot_top(index)).y;
        let offset = if drag.is_some() && !released {
            ctx.animate_value_with_time(id.with("offset"), offset, 0.12)
        } else {
            ctx.animate_value_with_time(id.with("offset"), 0., 0.);
            offset
        };
        let top_left = floating.unwrap_or_else(|| slot_top(index) + vec2(0., offset));
        let rect = Rect::from_min_size(top_left, vec2(list_rect.width(), row_height));
        let mut builder = egui::UiBuilder::new().id(id).max_rect(rect);
        if floating.is_some() {
            builder = builder.layer_id(egui::LayerId::new(egui::Order::Tooltip, id));
        }
        let mut row_ui = ui.new_child(builder);
        if floating.is_some() {
            row_ui.set_clip_rect(ctx.content_rect());
        }
        let (apply, edit) = profile_row(
            &mut row_ui,
            profile,
            monitors,
            config,
            theme,
            ProfileRowState {
                height: row_height,
                floating: floating.is_some(),
                shortcut_registered: hotkeys.profile_is_registered(index),
            },
        );
        if drag.is_none() {
            if apply.clicked() {
                actions.push(Action::Apply(index));
            }
            if apply.secondary_clicked() || edit.clicked() {
                actions.push(Action::Edit(index));
            }
        }
    }

    if drag.is_some() && !released {
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    if let Some(pointer) = pointer.filter(|_| !released && target.is_some()) {
        const EDGE: f32 = 24.;
        let top = (1. - (pointer.y - clip.top()) / EDGE).max(0.);
        let bottom = (1. - (clip.bottom() - pointer.y) / EDGE).max(0.);
        let scroll = top * f32::from(list_rect.top() < clip.top())
            - bottom * f32::from(list_rect.bottom() > clip.bottom());
        if scroll != 0. {
            ui.scroll_with_delta_animation(
                vec2(0., scroll * 480. * dt.min(0.05)),
                egui::style::ScrollAnimation::none(),
            );
        }
    }
}

fn profile_row_controls(rect: Rect, reorderable: bool) -> (Rect, Option<Rect>, Rect) {
    let edit = Rect::from_center_size(pos2(rect.right() - 28., rect.center().y), vec2(36., 34.));
    let grip = reorderable
        .then(|| Rect::from_center_size(pos2(edit.left() - 13., rect.center().y), vec2(20., 34.)));
    let apply = rect.with_max_x(grip.map_or(edit.left(), |rect| rect.left()) - 2.);
    (apply, grip, edit)
}

pub(super) struct ProfileRowState {
    pub(super) height: f32,
    pub(super) floating: bool,
    pub(super) shortcut_registered: bool,
}

pub(super) fn profile_row(
    ui: &mut Ui,
    profile: &Profile,
    monitors: &[Monitor],
    config: &Config,
    theme: &Theme,
    state: ProfileRowState,
) -> (Response, Response) {
    let ProfileRowState {
        height,
        floating,
        shortcut_registered,
    } = state;
    let id = ui.id();
    let rect = ui.max_rect();
    let (apply_rect, grip, edit_rect) = profile_row_controls(rect, config.profiles.len() > 1);
    let sense = if grip.is_some() {
        Sense::click_and_drag()
    } else {
        Sense::click()
    };
    let apply = ui
        .interact(apply_rect, id.with("apply"), sense)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    apply.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &profile.name));
    let apply = if let Some(grip) = grip {
        let drag = ui
            .interact(grip, id.with("reorder"), Sense::drag())
            .on_hover_cursor(egui::CursorIcon::Grab)
            .on_hover_text(tr("Drag to reorder", "Перетащите, чтобы изменить порядок"));
        apply.union(drag)
    } else {
        apply
    };
    let fill = if floating {
        theme.card_hover
    } else if apply.is_pointer_button_down_on() {
        theme.card_press
    } else if apply.hovered() || apply.has_focus() {
        theme.card_hover
    } else {
        theme.card
    };
    let painter = ui.painter();
    if floating {
        let shadow = egui::epaint::Shadow {
            offset: [0, 6],
            blur: 18,
            spread: 1,
            color: egui::Color32::from_black_alpha(96),
        };
        painter.add(shadow.as_shape(rect, 8));
        painter.rect_filled(rect, 8., theme.bg.to_opaque());
    }
    painter.rect(
        rect,
        8.,
        fill,
        Stroke::new(1., theme.card_stroke),
        StrokeKind::Inside,
    );
    if let Some(grip) = grip {
        for y in [-5., 0., 5.] {
            for x in [-2.5, 2.5] {
                painter.circle_filled(grip.center() + vec2(x, y), 1.25, theme.text_secondary);
            }
        }
    }

    let is_current = profile.matches_current(monitors)
        && profile.monitors.iter().all(|m| {
            display::resolve(monitors, &m.id).is_some_and(|live| {
                m.geometry().is_none_or(|g| live.geometry == Some(g))
                    && m.refresh_hz.is_none_or(|hz| live.refresh_hz == Some(hz))
            })
        });
    if is_current {
        let pill = Rect::from_center_size(pos2(rect.left() + 3., rect.center().y), vec2(3., 26.));
        painter.rect_filled(pill, 2., theme.accent);
    }

    let thumb_width = if height == ROW_H { 78. } else { 102. };
    let thumb = Rect::from_min_size(rect.min + vec2(17., 12.), vec2(thumb_width, height - 24.));
    preview::thumbnail(painter, thumb, monitors, config, theme, profile);

    let text_x = thumb.right() + 14.;
    let text_end = grip.map_or(edit_rect.left() - 12., |rect| rect.left() - 4.);
    let shortcut = profile
        .hotkey
        .as_deref()
        .filter(|_| config.settings.show_hotkey_hints);
    let mut text_width = text_end - text_x;
    let mut tooltip = None;
    let mut tray_hint = None;
    if let Some(hotkey) = shortcut {
        let warning = tr("Shortcut not registered", "Сочетание не зарегистрировано");
        if height == ROW_H {
            let (icon, color) = if shortcut_registered {
                (glyph::KEYBOARD, theme.text_secondary)
            } else {
                (glyph::WARNING, theme.danger)
            };
            let label = hotkey
                .split('+')
                .map(str::trim)
                .collect::<Vec<_>>()
                .join(" + ");
            let hint = single_line(
                painter,
                &label,
                FontId::proportional(11.5),
                color,
                text_width - 17.,
            );
            if !shortcut_registered {
                tooltip = Some(format!("{warning}\n{label}"));
            } else if hint.elided {
                tooltip = Some(label);
            }
            tray_hint = Some((hint, icon, color));
        } else {
            let (label, color) = if shortcut_registered {
                (hotkey.to_owned(), theme.text_secondary)
            } else {
                tooltip = Some(warning.to_owned());
                (format!("! {hotkey}"), theme.danger)
            };
            let key = single_line(
                painter,
                &label,
                FontId::proportional(11.5),
                color,
                (text_width * 0.42).min(180.),
            );
            let chip = Rect::from_min_size(
                pos2(text_end - key.size().x - 16., rect.center().y - 12.),
                vec2(key.size().x + 16., 24.),
            );
            painter.rect(
                chip,
                5.,
                theme.control,
                Stroke::new(1., theme.control_stroke),
                StrokeKind::Inside,
            );
            painter.galley(chip.center() - key.size() / 2., key, color);
            text_width = chip.left() - 10. - text_x;
        }
    }

    let name = single_line(
        painter,
        &profile.name,
        theme::strong_font(15.),
        theme.text,
        text_width,
    );
    let missing = profile
        .monitors
        .iter()
        .any(|m| display::resolve(monitors, &m.id).is_none());
    let (details, color) = if missing {
        (
            tr("A display is disconnected", "Есть отключённый монитор").into(),
            theme.danger,
        )
    } else {
        let list = profile
            .monitors
            .iter()
            .map(|m| {
                let name = display::resolve(monitors, &m.id)
                    .map(|live| live.name.clone())
                    .unwrap_or_else(|| config.label_for(&m.id));
                match m.refresh_hz {
                    Some(rate) => format!("{name} · {rate} Hz"),
                    None => name,
                }
            })
            .collect::<Vec<_>>()
            .join(" + ");
        (list, theme.text_secondary)
    };
    let details = single_line(
        painter,
        &details,
        FontId::proportional(12.),
        color,
        text_width,
    );
    let (title_y, details_y) = if let Some((hint, icon, hint_color)) = tray_hint {
        let gap = 1.;
        let name_height = name.size().y;
        let detail_height = details.size().y;
        let hint_height = hint.size().y;
        let title_y = rect.center().y - (name_height + detail_height + hint_height + 2. * gap) / 2.;
        let details_y = title_y + name_height + gap;
        let hint_y = details_y + detail_height + gap;
        painter.text(
            pos2(text_x, hint_y + hint_height / 2.),
            Align2::LEFT_CENTER,
            icon,
            theme::icon_font(11.),
            hint_color,
        );
        painter.galley(pos2(text_x + 17., hint_y), hint, hint_color);
        (title_y, details_y)
    } else {
        (rect.center().y - 20., rect.center().y + 3.)
    };
    painter.galley(pos2(text_x, title_y), name, theme.text);
    painter.galley(pos2(text_x, details_y), details, color);

    let edit = ui
        .put(
            edit_rect,
            egui::Button::new(
                RichText::new(glyph::EDIT)
                    .font(theme::icon_font(15.))
                    .color(theme.text_secondary),
            ),
        )
        .on_hover_text(tr("Edit profile", "Редактировать профиль"));
    let apply = if let Some(tooltip) = tooltip {
        apply.on_hover_text(tooltip)
    } else {
        apply
    };
    (apply, edit)
}
