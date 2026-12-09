use egui::{vec2, Align, Pos2, Rect, Ui};

use super::overlaps;
use crate::i18n::tr;

const COORDINATE_FIELD_WIDTH: f32 = 88.;

pub(crate) fn coordinate_fields_width(ui: &mut Ui) -> f32 {
    let font = egui::TextStyle::Monospace.resolve(ui.style());
    let axes_width = ui.fonts_mut(|fonts| {
        fonts.glyph_width(&font, 'X').ceil() + fonts.glyph_width(&font, 'Y').ceil()
    });
    2. * COORDINATE_FIELD_WIDTH + axes_width + 3. * ui.spacing().item_spacing.x
}

pub(super) fn pixel_coordinates(point: Pos2, origin: Pos2) -> [i32; 2] {
    let offset = point - origin;
    [offset.x.round() as i32, offset.y.round() as i32]
}

pub struct CoordinateFields<'a> {
    pub id: egui::Id,
    pub desktop: Rect,
    pub origin: Pos2,
    pub editable: bool,
    pub hint: &'a str,
    pub error_color: egui::Color32,
}

pub fn coordinate_fields(
    ui: &mut Ui,
    fields: CoordinateFields<'_>,
    mut neighbors: impl Iterator<Item = Rect>,
) -> Option<Rect> {
    let CoordinateFields {
        id,
        desktop,
        origin,
        editable,
        hint,
        error_color,
    } = fields;
    let current = pixel_coordinates(desktop.min, origin).map(|value| value.to_string());
    let draft = ui.data_mut(|data| data.remove_temp::<[String; 2]>(id));
    let mut text = draft
        .filter(|_| editable)
        .unwrap_or_else(|| current.clone());
    let field_size = vec2(COORDINATE_FIELD_WIDTH, ui.spacing().interact_size.y);
    let fields_width = coordinate_fields_width(ui);
    let responses: [_; 2] = ui
        .allocate_ui_with_layout(
            vec2(fields_width, field_size.y),
            egui::Layout::left_to_right(Align::Center),
            |ui| {
                std::array::from_fn(|index| {
                    let axis = ["X", "Y"][index];
                    let label = ui.label(egui::RichText::new(axis).monospace());
                    ui.add_enabled_ui(editable, |ui| {
                        ui.add_sized(
                            field_size,
                            egui::TextEdit::singleline(&mut text[index])
                                .id(id.with(axis))
                                .font(egui::TextStyle::Monospace)
                                .desired_width(field_size.x)
                                .horizontal_align(Align::Center)
                                .vertical_align(Align::Center),
                        )
                    })
                    .inner
                    .labelled_by(label.id)
                    .on_hover_text(hint)
                    .on_disabled_hover_text(hint)
                })
            },
        )
        .inner;
    if !editable || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        return None;
    }
    let editing = responses.iter().any(egui::Response::has_focus);
    let finished = responses.iter().any(egui::Response::lost_focus);
    let result = if (editing || finished) && text != current {
        let position = text[0]
            .trim()
            .parse::<i32>()
            .ok()
            .zip(text[1].trim().parse::<i32>().ok())
            .map(|(x, y)| origin + vec2(x as f32, y as f32));
        match position.map(|position| Rect::from_min_size(position, desktop.size())) {
            Some(rect) if neighbors.any(|other| overlaps(rect, &[other])) => {
                ui.colored_label(error_color, tr("Displays overlap", "Экраны перекрываются"));
                None
            }
            Some(rect) => (!editing && rect != desktop).then_some(rect),
            None => {
                ui.colored_label(
                    error_color,
                    tr("Enter whole pixels", "Введите целые значения"),
                );
                None
            }
        }
    } else {
        None
    };
    if editing {
        ui.data_mut(|data| data.insert_temp(id, text));
    }
    result
}
