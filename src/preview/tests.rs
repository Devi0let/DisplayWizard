use super::*;

fn screen(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(width, height))
}

#[test]
fn keeps_coordinate_fields_centered_in_a_display_row() {
    for (scale, width) in [(1., 896.), (1.25, 508.)] {
        let ctx = egui::Context::default();
        let theme = Theme::system();
        let field_height = theme.style().spacing.interact_size.y;
        theme.install(&ctx);
        ctx.set_fonts(crate::theme::fonts());
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 100.))),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&input.viewport_id)
            .unwrap()
            .native_pixels_per_point = Some(scale);
        let mut row_center_y = 0.;
        let mut output = ctx.run_ui(input, |ui| {
            row_center_y = ui.next_widget_position().y + field_height / 2.;
            ui.horizontal_wrapped(|ui| {
                let _ = ui.button("HDR · Auto");
                coordinate_fields(
                    ui,
                    CoordinateFields {
                        id: egui::Id::new("coordinates"),
                        desktop: screen(2560., 0., 1920., 1080.),
                        origin: Pos2::ZERO,
                        editable: true,
                        hint: "",
                        error_color: theme.danger,
                    },
                    std::iter::empty(),
                );
            });
        });
        output.textures_delta.clear();
        let text_rect = |text| {
            output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(shape) if shape.galley.text() == text => {
                        Some(shape.galley.rect.translate(shape.pos.to_vec2()))
                    }
                    _ => None,
                })
                .expect("coordinate text should be painted")
        };
        for (axis, value) in [("X", "2560"), ("Y", "0")] {
            let value_rect = text_rect(value);
            let field = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Rect(shape)
                        if (shape.rect.height() - field_height).abs() <= 1.
                            && shape.rect.contains_rect(value_rect) =>
                    {
                        Some(shape.rect)
                    }
                    _ => None,
                })
                .expect("the value should be inside a coordinate field");
            assert!((field.center().y - row_center_y).abs() * scale <= 1.);
            assert!(field.right() <= width);
            let offset = (value_rect.center() - field.center()) * scale;
            assert!(
                offset.x.abs() <= 1. && offset.y.abs() <= 1.,
                "{value} at {scale}x: {offset:?}",
            );
            let label_offset = (text_rect(axis).center().y - value_rect.center().y) * scale;
            assert!(
                label_offset.abs() <= 1.,
                "{axis} at {scale}x: {label_offset}"
            );
        }
    }
}

#[test]
fn coordinate_fields_commit_both_axes_relative_to_the_main_display() {
    let ctx = egui::Context::default();
    let id = egui::Id::new("coordinates");
    let origin = pos2(100., 200.);
    let main = screen(100., 200., 2560., 1440.);
    let secondary = screen(2660., 200., 1920., 1080.);
    let frame = |events| {
        let mut moved = None;
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            moved = coordinate_fields(
                ui,
                CoordinateFields {
                    id,
                    desktop: secondary,
                    origin,
                    editable: true,
                    hint: "",
                    error_color: egui::Color32::RED,
                },
                [main].into_iter(),
            );
        });
        output.textures_delta.clear();
        moved
    };
    let key = |key, modifiers| egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    let replace = |value: &str| {
        vec![
            key(egui::Key::A, egui::Modifiers::COMMAND),
            egui::Event::Text(value.into()),
        ]
    };

    frame(vec![]);
    ctx.memory_mut(|mem| mem.request_focus(id.with("X")));
    assert_eq!(frame(replace("0")), None);
    ctx.memory_mut(|mem| mem.request_focus(id.with("Y")));
    assert_eq!(frame(replace("-1080")), None);
    assert_eq!(
        frame(vec![key(egui::Key::Enter, egui::Modifiers::NONE)]),
        Some(screen(100., -880., 1920., 1080.)),
    );

    ctx.memory_mut(|mem| mem.request_focus(id.with("X")));
    assert_eq!(frame(replace("2700")), None);
    let pointer = |pressed| egui::Event::PointerButton {
        pos: pos2(350., 100.),
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    assert_eq!(
        frame(vec![pointer(true), pointer(false)]),
        Some(screen(2800., 200., 1920., 1080.)),
    );
}

#[test]
fn snaps_to_a_side_and_aligns_the_top() {
    let main = screen(0., 0., 2560., 1440.);
    let secondary = screen(2600., 60., 1920., 1080.);

    let (snapped, seam) = snap(secondary, &[main], 80.);

    assert_eq!(snapped.min, pos2(2560., 0.));
    assert_eq!(seam, Some((pos2(2560., 0.), pos2(2560., 1080.))));
}

#[test]
fn snaps_above_with_a_negative_y_and_keeps_the_horizontal_offset() {
    let main = screen(0., 0., 2560., 1440.);
    let secondary = screen(350., -1100., 1920., 1080.);

    let (snapped, seam) = snap(secondary, &[main], 80.);

    assert_eq!(snapped.min, pos2(350., -1080.));
    assert_eq!(seam, Some((pos2(350., 0.), pos2(2270., 0.))));
}

#[test]
fn skips_optional_alignment_when_it_would_overlap_another_display() {
    let main = screen(0., 0., 2560., 1440.);
    let above = screen(2560., -1080., 1920., 1120.);
    let secondary = screen(2570., 65., 1920., 1080.);

    let (snapped, seam) = snap(secondary, &[main, above], 80.);

    assert_eq!(snapped.min, pos2(2560., 65.));
    assert_eq!(seam, Some((pos2(2560., 65.), pos2(2560., 1145.))));
}
