use eframe::egui::{
    self, vec2, Align, Align2, FontId, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui,
};

use super::ICON_BUTTON_HEIGHT;
use crate::theme::{self, glyph, Theme};

/// A button whose leading glyph comes from Segoe Fluent Icons and whose label comes from
/// Segoe UI. Mixing families needs an explicit layout job - a plain `RichText` would look the
/// glyph up in the proportional font and draw tofu.
pub(super) fn glyph_button(ui: &mut Ui, glyph: &str, label: &str, theme: &Theme) -> Response {
    ui.add(glyph_button_widget(glyph, label, theme))
}

pub(super) fn glyph_button_widget(icon: &str, label: &str, theme: &Theme) -> egui::Button<'static> {
    egui::Button::new(glyph_label(icon, label, theme.accent, theme.text))
}

pub(super) fn toolbar_button(button: egui::Button<'_>) -> egui::Button<'_> {
    button.min_size(vec2(120., 30.)).truncate()
}

pub(super) fn glyph_label(
    glyph: &str,
    label: &str,
    icon_color: egui::Color32,
    text_color: egui::Color32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.append(
        glyph,
        0.0,
        egui::TextFormat {
            font_id: theme::icon_font(15.0),
            color: icon_color,
            valign: Align::Center,
            ..Default::default()
        },
    );
    job.append(
        &format!("  {label}"),
        0.0,
        egui::TextFormat {
            font_id: FontId::proportional(13.0),
            color: text_color,
            valign: Align::Center,
            ..Default::default()
        },
    );
    job
}

pub(super) fn icon_button(ui: &mut Ui, icon: &str, label: &str, theme: &Theme) -> Response {
    ui.add(
        egui::Button::new(
            RichText::new(icon)
                .font(theme::icon_font(16.))
                .color(theme.text_secondary),
        )
        .min_size(vec2(34., ICON_BUTTON_HEIGHT)),
    )
    .on_hover_text(label)
}

/// Windows 11 style checkbox: accent square with a Fluent tick.
fn check_box(ui: &mut Ui, on: bool, theme: &Theme) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
    let box_rect = Rect::from_center_size(rect.center(), vec2(18.0, 18.0));
    let painter = ui.painter();
    if on {
        let fill = if response.hovered() {
            theme.accent_hover
        } else {
            theme.accent
        };
        painter.rect_filled(box_rect, 4.0, fill);
        painter.text(
            box_rect.center(),
            Align2::CENTER_CENTER,
            glyph::CHECK,
            theme::icon_font(11.0),
            theme.on_accent,
        );
    } else {
        painter.rect_filled(
            box_rect,
            4.0,
            if response.hovered() {
                theme.control_hover
            } else {
                theme.control
            },
        );
        painter.rect_stroke(
            box_rect,
            4.0,
            Stroke::new(1.0, theme.text_tertiary),
            StrokeKind::Inside,
        );
    }
    response
}

pub(super) fn check_row(ui: &mut Ui, on: &mut bool, label: &str, theme: &Theme) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        let clicked = check_box(ui, *on, theme).clicked();
        let text = ui.add(
            egui::Label::new(RichText::new(label).size(14.0).color(theme.text))
                .sense(Sense::click())
                .selectable(false),
        );
        if clicked || text.clicked() {
            *on = !*on;
            changed = true;
        }
    });
    changed
}

pub(super) fn card(theme: &Theme, margin: i8) -> egui::Frame {
    egui::Frame::NONE
        .fill(theme.card)
        .stroke(Stroke::new(1., theme.card_stroke))
        .corner_radius(8)
        .inner_margin(margin)
}

pub(super) fn accent_button(ui: &mut Ui, icon: &str, label: &str, theme: &Theme) -> Response {
    ui.add(accent_button_widget(icon, label, theme))
}

pub(super) fn accent_button_widget(
    icon: &str,
    label: &str,
    theme: &Theme,
) -> egui::Button<'static> {
    egui::Button::new(glyph_label(icon, label, theme.on_accent, theme.on_accent))
        .fill(theme.accent)
        .stroke(Stroke::NONE)
}

/// Lay out one line, cut with a real ellipsis at `max_width`. Counting characters cannot work
/// here: the room available depends on the font, the DPI, and the width of adjacent content.
pub(super) fn single_line(
    painter: &egui::Painter,
    text: &str,
    font: FontId,
    color: egui::Color32,
    max_width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::single_section(
        text.to_owned(),
        egui::TextFormat {
            font_id: font,
            color,
            ..Default::default()
        },
    );
    job.wrap.max_width = max_width.max(24.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = false;
    job.wrap.overflow_character = Some('…');
    painter.layout_job(job)
}
