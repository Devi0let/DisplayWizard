use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Vec2};

use super::widgets::{card, glyph_label};
use super::{App, PAD};
use crate::theme::glyph;

pub(super) enum ToastKind {
    Success,
    Error,
}

pub(super) struct Toast {
    text: String,
    kind: ToastKind,
    started_at: Option<Instant>,
}

impl App {
    pub(super) fn notify(&mut self, text: impl Into<String>, kind: ToastKind) {
        // Background errors stay available until a window can display them.
        let started_at = matches!(kind, ToastKind::Success).then(Instant::now);
        self.toast = Some(Toast {
            text: text.into(),
            kind,
            started_at,
        });
    }

    pub(super) fn show_toast(&mut self, ctx: &egui::Context) {
        const FADE: Duration = Duration::from_millis(350);

        let Some(toast) = &mut self.toast else {
            return;
        };
        let (icon, color, hold) = match toast.kind {
            ToastKind::Success => (glyph::CHECK, self.theme.accent, Duration::from_secs(2)),
            ToastKind::Error => (glyph::WARNING, self.theme.danger, Duration::from_secs(6)),
        };
        let elapsed = toast.started_at.get_or_insert_with(Instant::now).elapsed();
        if elapsed >= hold + FADE {
            self.toast = None;
            return;
        }
        if elapsed < hold {
            ctx.request_repaint_after(hold - elapsed);
        } else {
            ctx.request_repaint();
        }
        let opacity = 1.0 - elapsed.saturating_sub(hold).as_secs_f32() / FADE.as_secs_f32();
        let width = (ctx.content_rect().width() - 2.0 * PAD).min(400.0);

        egui::Area::new(egui::Id::new("toast"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .interactable(false)
            .fade_in(false)
            .show(ctx, |ui| {
                ui.set_opacity(opacity);
                ui.set_max_width(width.max(1.0));
                card(&self.theme, 12)
                    .fill(self.theme.bg.to_opaque())
                    .shadow(ui.visuals().popup_shadow)
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(glyph_label(
                                icon,
                                &toast.text,
                                color,
                                self.theme.text,
                            ))
                            .wrap(),
                        );
                    });
            });
    }
}
