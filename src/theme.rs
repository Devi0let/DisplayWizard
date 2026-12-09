//! Fluent controls with DisplayWizard's colours. Windows supplies the light/dark and
//! transparency preferences, and Segoe fonts are loaded from the system font directory.

use std::sync::Arc;

use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, Style, TextStyle,
    Visuals,
};

/// Family holding Segoe Fluent Icons, the icon font Windows 11 ships.
pub const ICONS: &str = "fluent-icons";
/// Family holding Segoe UI Semibold, for headings and emphasis.
pub const STRONG: &str = "segoe-semibold";

/// The handful of Segoe Fluent Icons code points the UI uses.
pub mod glyph {
    pub const SETTINGS: &str = "\u{E713}";
    pub const ADD: &str = "\u{E710}";
    pub const BACK: &str = "\u{E72B}";
    pub const CANCEL: &str = "\u{E711}";
    pub const DELETE: &str = "\u{E74D}";
    pub const EDIT: &str = "\u{E70F}";
    pub const DISPLAY: &str = "\u{E7F4}";
    pub const OPEN: &str = "\u{E8A7}";
    pub const SAVE: &str = "\u{E74E}";
    pub const KEYBOARD: &str = "\u{E765}";
    pub const PLAY: &str = "\u{E768}";
    pub const WARNING: &str = "\u{E7BA}";
    pub const CHECK: &str = "\u{E73E}";
    pub const FOLDER: &str = "\u{E838}";
    pub const REFRESH: &str = "\u{E72C}";
    pub const BRIGHTNESS: &str = "\u{E706}";
}

pub fn icon_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(ICONS.into()))
}

pub fn strong_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(STRONG.into()))
}

/// Colour tokens, named after their WinUI counterparts.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Theme {
    pub dark: bool,
    pub transparency: bool,
    pub bg: Color32,
    pub bg_stroke: Color32,
    pub card: Color32,
    pub card_hover: Color32,
    pub card_press: Color32,
    pub card_stroke: Color32,
    pub control: Color32,
    pub control_hover: Color32,
    pub control_press: Color32,
    pub control_stroke: Color32,
    pub text: Color32,
    pub text_secondary: Color32,
    pub text_tertiary: Color32,
    pub accent: Color32,
    pub hdr: Color32,
    pub on_hdr: Color32,
    pub accent_hover: Color32,
    pub on_accent: Color32,
    pub danger: Color32,
}

impl Theme {
    pub fn system() -> Self {
        let dark = !system_uses_light_theme();
        let transparency = crate::winutil::read_dword(PERSONALIZE, "EnableTransparency") != Some(0);
        if dark {
            let accent = Color32::from_rgb(186, 171, 214);
            Self {
                dark,
                transparency,
                bg: Color32::from_rgb(33, 30, 39),
                hdr: Color32::from_rgb(219, 208, 240),
                on_hdr: Color32::from_rgb(64, 50, 84),
                bg_stroke: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x18),
                card: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x0D),
                card_hover: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x17),
                card_press: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x08),
                card_stroke: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x12),
                control: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x0F),
                control_hover: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x15),
                control_press: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x0A),
                control_stroke: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x14),
                text: Color32::WHITE,
                text_secondary: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0xC5),
                text_tertiary: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0x87),
                accent,
                accent_hover: lighten(accent, 0.1),
                on_accent: Color32::from_rgb(42, 34, 54),
                danger: Color32::from_rgb(0xFF, 0x99, 0xA4),
            }
        } else {
            let accent = Color32::from_rgb(99, 81, 131);
            Self {
                dark,
                transparency,
                bg: Color32::from_rgb(247, 244, 250),
                hdr: Color32::from_rgb(230, 221, 245),
                on_hdr: Color32::from_rgb(68, 52, 90),
                bg_stroke: Color32::from_rgba_unmultiplied(0x00, 0x00, 0x00, 0x1A),
                card: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0xB3),
                card_hover: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0xE6),
                card_press: Color32::from_rgba_unmultiplied(0xF5, 0xF5, 0xF5, 0xB3),
                card_stroke: Color32::from_rgba_unmultiplied(0x00, 0x00, 0x00, 0x0F),
                control: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0xB3),
                control_hover: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0xE6),
                control_press: Color32::from_rgba_unmultiplied(0xF5, 0xF5, 0xF5, 0xC0),
                control_stroke: Color32::from_rgba_unmultiplied(0x00, 0x00, 0x00, 0x14),
                text: Color32::from_rgba_unmultiplied(0x00, 0x00, 0x00, 0xE4),
                text_secondary: Color32::from_rgba_unmultiplied(0x00, 0x00, 0x00, 0x9E),
                text_tertiary: Color32::from_rgba_unmultiplied(0x00, 0x00, 0x00, 0x72),
                accent,
                accent_hover: lighten(accent, -0.08),
                on_accent: Color32::WHITE,
                danger: Color32::from_rgb(0xC4, 0x2B, 0x1C),
            }
        }
    }

    /// A light tint over the native blur, or a solid surface when blur is unavailable.
    pub fn window_background(self, acrylic: bool) -> Color32 {
        if acrylic {
            let [r, g, b, _] = self.bg.to_array();
            Color32::from_rgba_unmultiplied(r, g, b, if self.dark { 46 } else { 66 })
        } else {
            self.bg
        }
    }

    /// Push this palette into an egui context. Both egui themes get the same style, so the
    /// popup follows Windows rather than egui's own light/dark detection.
    pub fn install(&self, ctx: &egui::Context) {
        let style = std::sync::Arc::new(self.style());
        ctx.set_style_of(egui::Theme::Dark, style.clone());
        ctx.set_style_of(egui::Theme::Light, style);
        ctx.set_theme(if self.dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
    }

    /// egui style matching Windows 11 control metrics.
    pub fn style(&self) -> Style {
        let mut visuals = if self.dark {
            Visuals::dark()
        } else {
            Visuals::light()
        };

        visuals.panel_fill = Color32::TRANSPARENT;
        // Menus are painted over other widgets and need a solid background.
        visuals.window_fill = self.bg.to_opaque();
        visuals.extreme_bg_color = self.control; // text edit background
        visuals.faint_bg_color = self.card;
        visuals.window_corner_radius = CornerRadius::same(8);
        visuals.menu_corner_radius = CornerRadius::same(8);
        visuals.selection.bg_fill = self.accent;
        visuals.selection.stroke = Stroke::new(1.0, self.on_accent);
        visuals.text_cursor.stroke = Stroke::new(1.0, self.accent);

        let radius = CornerRadius::same(6);
        let widgets = &mut visuals.widgets;
        widgets.noninteractive.bg_fill = Color32::TRANSPARENT;
        widgets.noninteractive.weak_bg_fill = Color32::TRANSPARENT;
        widgets.noninteractive.bg_stroke = Stroke::new(1.0, self.card_stroke);
        widgets.noninteractive.fg_stroke = Stroke::new(1.0, self.text_secondary);
        widgets.noninteractive.corner_radius = radius;

        widgets.inactive.bg_fill = self.control;
        widgets.inactive.weak_bg_fill = self.control;
        widgets.inactive.bg_stroke = Stroke::new(1.0, self.control_stroke);
        widgets.inactive.fg_stroke = Stroke::new(1.0, self.text);
        widgets.inactive.corner_radius = radius;

        widgets.hovered.bg_fill = self.control_hover;
        widgets.hovered.weak_bg_fill = self.control_hover;
        widgets.hovered.bg_stroke = Stroke::new(1.0, self.control_stroke);
        widgets.hovered.fg_stroke = Stroke::new(1.0, self.text);
        widgets.hovered.corner_radius = radius;

        widgets.active.bg_fill = self.control_press;
        widgets.active.weak_bg_fill = self.control_press;
        widgets.active.bg_stroke = Stroke::new(1.0, self.control_stroke);
        widgets.active.fg_stroke = Stroke::new(1.0, self.text_secondary);
        widgets.active.corner_radius = radius;

        widgets.open = widgets.hovered;

        let mut style = Style {
            visuals,
            ..Default::default()
        };
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(12.0, 6.0);
        style.spacing.interact_size = egui::vec2(40.0, 30.0);
        style.spacing.icon_width = 18.0;
        style.spacing.icon_spacing = 8.0;
        style.spacing.window_margin = egui::Margin::same(0);

        // The Windows 11 type ramp: caption 12, body 14, subtitle 20.
        style.text_styles = [
            (TextStyle::Small, FontId::proportional(12.0)),
            (TextStyle::Body, FontId::proportional(14.0)),
            (TextStyle::Button, FontId::proportional(14.0)),
            (TextStyle::Heading, strong_font(20.0)),
            (TextStyle::Monospace, FontId::monospace(12.0)),
        ]
        .into();
        style
    }
}

/// Segoe UI (+ Semibold) and Segoe Fluent Icons, loaded straight from the system font folder.
pub fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let dir = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()) + "\\Fonts\\";

    let mut load = |file: &str, key: &str| -> bool {
        match std::fs::read(format!("{dir}{file}")) {
            Ok(bytes) => {
                fonts
                    .font_data
                    .insert(key.to_owned(), Arc::new(FontData::from_owned(bytes)));
                true
            }
            Err(_) => false,
        }
    };

    let body = load("segoeui.ttf", "segoe");
    let semibold = load("seguisb.ttf", "segoe-sb");
    let icons = load("SegoeIcons.ttf", "segoe-icons") || load("segmdl2.ttf", "segoe-icons");

    if body {
        // Keep egui's own font as a fallback for anything Segoe UI does not cover.
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "segoe".to_owned());
    }
    if semibold {
        fonts.families.insert(
            FontFamily::Name(STRONG.into()),
            vec!["segoe-sb".to_owned(), "segoe".to_owned()],
        );
    } else if body {
        fonts
            .families
            .insert(FontFamily::Name(STRONG.into()), vec!["segoe".to_owned()]);
    }
    if icons {
        fonts.families.insert(
            FontFamily::Name(ICONS.into()),
            vec!["segoe-icons".to_owned()],
        );
    }
    fonts
}

/// The taskbar follows the *system* theme, which the user can set separately from apps.
pub fn taskbar_is_dark() -> bool {
    crate::winutil::read_dword(PERSONALIZE, "SystemUsesLightTheme").unwrap_or(0) == 0
}

const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

/// True when the user picked the light theme for apps.
fn system_uses_light_theme() -> bool {
    crate::winutil::read_dword(PERSONALIZE, "AppsUseLightTheme").unwrap_or(0) != 0
}

fn lighten(color: Color32, amount: f32) -> Color32 {
    let mix = |c: u8| {
        let target = if amount >= 0.0 { 255.0 } else { 0.0 };
        let a = amount.abs();
        (c as f32 * (1.0 - a) + target * a)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgba_unmultiplied(mix(color.r()), mix(color.g()), mix(color.b()), color.a())
}
