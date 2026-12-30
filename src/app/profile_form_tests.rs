use eframe::egui::{self, pos2, vec2, Pos2, Rect};

use super::editor::Editor;
use super::editor_view::{profile_name, profile_shortcut, view_editor};
use super::profile_list::{profile_row, ProfileRowState};
use super::{Action, MAIN_ROW_H, ROW_H};
use crate::config::{Config, Profile, ProfileMonitor};
use crate::display::{self, Monitor};
use crate::preview;
use crate::theme::{self, glyph, Theme};

#[test]
fn tray_shortcut_has_its_own_line_and_main_shortcut_keeps_its_badge() {
    let monitor = Monitor::for_test(
        "Test display",
        display::Geometry {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        },
        true,
    );
    let config = Config {
        profiles: vec![
            Profile {
                name: "Profile 2".into(),
                hotkey: Some("Alt+Shift+1".into()),
                monitors: vec![ProfileMonitor::from_monitor(&monitor)],
            },
            Profile::default(),
        ],
        ..Default::default()
    };
    let theme = Theme::system();
    for (height, width) in [(ROW_H, 380.), (MAIN_ROW_H, 530.)] {
        let ctx = egui::Context::default();
        theme.install(&ctx);
        ctx.set_fonts(theme::fonts());
        let row = Rect::from_min_size(pos2(10., 10.), vec2(width, height));
        let mut input = egui::RawInput {
            screen_rect: Some(row.expand(10.)),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&input.viewport_id)
            .unwrap()
            .native_pixels_per_point = Some(1.25);
        let mut output = ctx.run_ui(input, |ui| {
            let mut row_ui = ui.new_child(egui::UiBuilder::new().max_rect(row));
            profile_row(
                &mut row_ui,
                &config.profiles[0],
                std::slice::from_ref(&monitor),
                &config,
                &theme,
                ProfileRowState {
                    height,
                    is_current: true,
                    floating: false,
                    shortcut_registered: true,
                },
            );
        });
        output.textures_delta.clear();
        let text_rect = |label| {
            output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.text().starts_with(label) => {
                        Some(text.galley.rect.translate(text.pos.to_vec2()))
                    }
                    _ => None,
                })
                .expect("profile text should be painted")
        };

        let name = text_rect("Profile 2");
        let details = text_rect("Test display");
        if height == ROW_H {
            let keyboard = text_rect(glyph::KEYBOARD);
            let hint = text_rect("Alt + Shift + 1");
            assert!(name.bottom() <= details.top());
            assert!(details.bottom() <= hint.top());
            assert!(keyboard.right() < hint.left());
            assert!(row.contains_rect(hint));
        } else {
            let hint = text_rect("Alt+Shift+1");
            assert!(name.right() < hint.left());
            assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Rect(rect) if rect.rect.height() == 24.
                    && rect.rect.contains_rect(hint)
            )));
        }
    }
}

#[test]
fn profile_previews_hide_off_displays_and_editor_keeps_their_controls() {
    let geometry = display::Geometry {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };
    let included = Monitor::for_test("Included display", geometry, false);
    let excluded = Monitor::for_test(
        "Excluded display",
        display::Geometry {
            x: 3840,
            ..geometry
        },
        true,
    );
    let monitors = [excluded, included];
    let config = Config {
        profiles: vec![Profile {
            name: "Test profile".into(),
            monitors: vec![ProfileMonitor {
                id: monitors[1].id.clone(),
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut editor = Editor::for_profile(&config, 0, &monitors);
    let ctx = egui::Context::default();
    let theme = Theme::system();
    theme.install(&ctx);
    ctx.set_fonts(theme::fonts());

    let frame = |editor: &mut Editor, events, width, scale| {
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 700.))),
            events,
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&input.viewport_id)
            .unwrap()
            .native_pixels_per_point = Some(scale);
        let mut output = ctx.run_ui(input, |ui| {
            view_editor(ui, editor, &monitors, &config, &theme, &mut Vec::new());
        });
        output.textures_delta.clear();
        output
    };
    let labels = |output: &egui::FullOutput, name: &str| -> Vec<Pos2> {
        output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(shape) if shape.galley.text().ends_with(name) => {
                    Some(shape.pos + shape.galley.rect.center().to_vec2())
                }
                _ => None,
            })
            .collect()
    };
    let first = frame(&mut editor, vec![], 960., 1.);
    assert_eq!(labels(&first, "Included display").len(), 2);
    assert_eq!(labels(&first, "X").len(), monitors.len());
    assert_eq!(labels(&first, "Y").len(), monitors.len());
    assert_eq!(labels(&first, "HDR · Auto").len(), monitors.len());
    let assert_aligned = |width: f32, output: &egui::FullOutput| {
        for caption in [
            "1920 × 1080",
            "auto (60)",
            "HDR · Auto",
            "Main display",
            "X",
            "Y",
        ] {
            let positions: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.text() == caption => Some(text.pos.x),
                    _ => None,
                })
                .collect();
            assert_eq!(positions.len(), monitors.len(), "{caption}");
            assert!(
                (positions[0] - positions[1]).abs() <= 1.,
                "{caption} at width {width}: {positions:?}",
            );
        }
        let y_value = labels(output, "Y")[0];
        let row_rects: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Rect(shape) if shape.rect.y_range().contains(y_value.y) => {
                    Some(shape.rect)
                }
                _ => None,
            })
            .collect();
        assert!(
            row_rects.iter().any(|rect| (rect.width() - 88.).abs() <= 1.
                && (rect.center().y - y_value.y).abs() <= 1.
                && (rect.right() - (width - 15.)).abs() <= 2.),
            "Y field at width {width}: {row_rects:?}"
        );
    };
    assert_aligned(960., &first);
    let excluded_labels = labels(&first, "Excluded display");
    assert_eq!(excluded_labels.len(), 1);
    let pos = excluded_labels[0];
    let pointer = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(
        &mut editor,
        vec![egui::Event::PointerMoved(pos), pointer(true)],
        960.,
        1.,
    );
    frame(&mut editor, vec![pointer(false)], 960., 1.);
    assert!(editor.is_on(&monitors[0].id));
    let enabled = frame(&mut editor, vec![], 960., 1.);
    assert_eq!(labels(&enabled, "Excluded display").len(), 2);
    assert_aligned(960., &frame(&mut editor, vec![], 960., 1.25));
    assert_aligned(484., &frame(&mut editor, vec![], 484., 1.25));
    crate::i18n::Language::Russian.activate();
    let russian = frame(&mut editor, vec![], 960., 1.25);
    crate::i18n::Language::English.activate();
    assert_eq!(labels(&russian, "Основной экран").len(), monitors.len());

    let area = Rect::from_min_size(Pos2::ZERO, vec2(80., 45.));
    let thumb = |monitors: &[Monitor]| {
        let mut output = ctx.run_ui(Default::default(), |ui| {
            preview::thumbnail(
                ui.painter(),
                area,
                monitors,
                &config,
                &theme,
                &config.profiles[0],
            );
        });
        output.textures_delta.clear();
        output
            .shapes
            .into_iter()
            .filter_map(|shape| match shape.shape {
                egui::Shape::Rect(shape) => Some(shape.rect),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(thumb(&monitors), vec![area.shrink(0.75)]);
    assert_eq!(thumb(&monitors[1..]), thumb(&monitors));
}

#[test]
fn editor_footer_stays_visible_when_the_content_scrolls() {
    let ctx = egui::Context::default();
    let theme = Theme::system();
    theme.install(&ctx);
    ctx.set_fonts(theme::fonts());
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(512., 300.));
    let frame = |scroll| {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    super::views::editor_footer(ui, Some(0), &theme, &mut Vec::new());
                    let body = egui::ScrollArea::vertical()
                        .vertical_scroll_offset(scroll)
                        .show(ui, |ui| ui.allocate_space(vec2(300., 900.)));
                    assert!(body.content_size.y > body.inner_rect.height());
                });
            },
        );
        output.textures_delta.clear();
        ["Save", "Cancel", "Apply", "Delete"].map(|caption| {
            output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.text().ends_with(caption) => {
                        let rect = text.galley.rect.translate(text.pos.to_vec2());
                        assert!(shape.clip_rect.contains_rect(rect));
                        assert!(screen.contains_rect(rect));
                        Some(rect)
                    }
                    _ => None,
                })
                .expect("toolbar caption should be on screen")
        })
    };
    frame(0.);
    assert_eq!(frame(0.), frame(650.));
}

#[test]
fn shortcut_field_records_cancels_and_clears_with_keys() {
    let ctx = egui::Context::default();
    let theme = Theme::system();
    theme.install(&ctx);
    ctx.set_fonts(theme::fonts());
    let mut editor = Editor::empty();
    editor.hotkey = "Ctrl+Alt+1".into();
    let frame = |editor: &mut Editor, events| {
        let mut actions = Vec::new();
        let mut next_row_y = 0.;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(320., 180.))),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ui, |ui| {
                    profile_shortcut(ui, editor, &theme, &mut actions);
                    next_row_y = ui.next_widget_position().y;
                });
        });
        output.textures_delta.clear();
        (actions, next_row_y)
    };
    let click = || {
        let pos = pos2(80., 32.);
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        vec![egui::Event::PointerMoved(pos), button(true), button(false)]
    };
    let key = |key, modifiers| egui::Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers,
    };
    let none = egui::Modifiers::NONE;

    let (_, idle_y) = frame(&mut editor, vec![]);
    let (_, capture_y) = frame(&mut editor, click());
    assert!(editor.capturing_hotkey);
    assert_eq!(capture_y, idle_y);

    frame(&mut editor, vec![key(egui::Key::Escape, none)]);
    assert!(!editor.capturing_hotkey);
    assert_eq!(editor.hotkey, "Ctrl+Alt+1");

    frame(&mut editor, click());
    let ctrl = egui::Modifiers::CTRL;
    let (actions, _) = frame(&mut editor, vec![key(egui::Key::F9, ctrl)]);
    assert!(!editor.capturing_hotkey);
    assert_eq!(editor.hotkey, "Ctrl+F9");
    assert!(matches!(actions.as_slice(), [Action::CheckShortcut]));

    editor.hotkey_check = Some(Ok(()));
    let (_, verified_y) = frame(&mut editor, vec![]);
    editor.hotkey_check = Some(Err("Shortcut is already assigned to another profile".into()));
    let (_, error_y) = frame(&mut editor, vec![]);
    assert_eq!(verified_y, idle_y);
    assert_eq!(error_y, idle_y);

    frame(&mut editor, click());
    frame(&mut editor, vec![key(egui::Key::Delete, none)]);
    assert!(!editor.capturing_hotkey);
    assert!(editor.hotkey.is_empty());
}

#[test]
fn centers_profile_name_and_shortcut_text() {
    for scale in [1.0, 1.25] {
        let ctx = egui::Context::default();
        let theme = Theme::system();
        let field_height = theme.style().spacing.interact_size.y;
        theme.install(&ctx);
        ctx.set_fonts(theme::fonts());

        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(560., 100.))),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&input.viewport_id)
            .unwrap()
            .native_pixels_per_point = Some(scale);

        let mut editor = Editor::empty();
        editor.name = "2 SDR".into();
        let mut output = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ui, |ui| {
                    ui.columns(2, |columns| {
                        profile_name(&mut columns[0], &mut editor.name);
                        profile_shortcut(&mut columns[1], &mut editor, &theme, &mut Vec::new());
                    });
                });
        });
        output.textures_delta.clear();

        for text in ["2 SDR", "Click to record"] {
            let text_rect = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(shape) if shape.galley.text() == text => {
                        Some(shape.galley.rect.translate(shape.pos.to_vec2()))
                    }
                    _ => None,
                })
                .expect("field text should be painted");
            let field = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Rect(shape)
                        if (shape.rect.height() - field_height).abs() <= 2.0
                            && shape.rect.contains_rect(text_rect) =>
                    {
                        Some(shape.rect)
                    }
                    _ => None,
                })
                .expect("the text should be inside a field");
            let shift = text_rect.center().y - field.center().y;
            assert!(
                shift.abs() * scale <= 1.0,
                "{text} at {scale}x is offset by {shift} points"
            );
        }
    }
}
