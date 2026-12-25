use std::time::Instant;

use eframe::egui::{self, pos2, vec2, Pos2, Rect, Ui, Vec2};
use winit::platform::windows::WindowExtWindows;

use super::profile_list::profile_list_height;
use super::{
    App, PopupEntrance, ICON_BUTTON_HEIGHT, PAD, POPUP_BORDER, POPUP_ENTRANCE, POPUP_HEADER_GAP,
    POPUP_MAX_PROFILES, POPUP_TITLE, POPUP_TRAVEL, ROW_H, WIDTH,
};
use crate::theme::Theme;
use crate::winutil;

impl App {
    /// Pick up Windows theme and transparency changes while the app is running.
    pub(super) fn refresh_theme(&mut self, ctx: &egui::Context) {
        let theme = Theme::system();
        if theme != self.theme {
            self.theme = theme;
            theme.install(ctx);
            self.root_acrylic = None;
            self.popup_acrylic = None;
        }
        self.tray.follow_system_theme();
    }

    pub(super) fn window_size(&self, ctx: &egui::Context) -> Vec2 {
        let visible_profiles = self.config.profiles.len().min(POPUP_MAX_PROFILES);
        let height = self
            .measured
            .filter(|(count, _)| *count == visible_profiles)
            .map_or_else(
                || {
                    let gap = ctx.style_of(ctx.theme()).spacing.item_spacing.y;
                    profile_list_height(visible_profiles.max(1), ROW_H, gap)
                        + ICON_BUTTON_HEIGHT
                        + gap
                        + POPUP_HEADER_GAP
                        + 2. * (PAD + POPUP_BORDER)
                },
                |(_, height)| height,
            );
        let scale = ctx.pixels_per_point();
        // Round up before asking Windows for a physical pixel size.
        let height = (height * scale).ceil() / scale;
        vec2(WIDTH, height)
    }

    pub(super) fn popup_position(
        &self,
        ctx: &egui::Context,
        size: Vec2,
        progress: Option<f32>,
    ) -> Pos2 {
        let ppp = ctx.pixels_per_point().max(0.1);
        let monitor = ctx
            .input(|i| i.viewport().monitor_size)
            .unwrap_or(vec2(1920.0, 1080.0));

        let tray = self.tray_rect.or_else(|| self.tray.icon.rect());
        let (center_x, bottom) = match tray {
            Some(r) => (
                (r.position.x as f32 + r.size.width as f32 / 2.0) / ppp,
                r.position.y as f32 / ppp - 8.0,
            ),
            None => (monitor.x - WIDTH / 2.0 - 12.0, monitor.y - 56.0),
        };

        // `size` includes the shadow margin; align the visible panel, not the window.
        let x = (center_x - size.x / 2.0).clamp(0., (monitor.x - size.x).max(0.0));
        let mut y = bottom - size.y;
        if y < 0. {
            // Taskbar at the top (or a very tall popup): drop below the icon instead.
            y = bottom + 16.0;
        }
        if let Some(progress) = progress {
            // Ease out: most of the travel happens early, then the popup settles into place.
            y += POPUP_TRAVEL * (1.0 - progress).powi(3);
        }
        pos2(x.round(), y.round())
    }

    fn popup_progress(&mut self, ctx: &egui::Context) -> Option<f32> {
        let entrance = self.popup_entrance.as_mut()?;
        let started_at = match entrance {
            PopupEntrance::FirstFrame => {
                let now = Instant::now();
                *entrance = PopupEntrance::Running(now);
                now
            }
            PopupEntrance::Running(started_at) => *started_at,
        };
        let progress = started_at.elapsed().as_secs_f32() / POPUP_ENTRANCE.as_secs_f32();
        if progress < 1.0 {
            ctx.request_repaint();
        } else {
            self.popup_entrance = None;
        }
        Some(progress.min(1.0))
    }

    pub(super) fn show(&mut self, ctx: &egui::Context) {
        self.refresh_theme(ctx);
        self.refresh_monitors();
        self.popup_entrance =
            winutil::client_area_animations_enabled().then_some(PopupEntrance::FirstFrame);
        if self.main_open {
            ctx.send_viewport_cmd_to(
                egui::ViewportId::ROOT,
                egui::ViewportCommand::Minimized(false),
            );
        } else {
            self.root_style(ctx, false);
            self.sync_taskbar_on_show = true;
            let size = self.window_size(ctx);
            let position =
                self.popup_position(ctx, size, self.popup_entrance.as_ref().map(|_| 0.0));
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(position));
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        }
        self.visible = true;
        self.popup_needs_focus = true;
        self.popup_had_focus = false;
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }

    pub(super) fn hide(&mut self, ctx: &egui::Context) {
        if !self.main_open {
            self.toast = None;
            ctx.send_viewport_cmd_to(
                egui::ViewportId::ROOT,
                egui::ViewportCommand::Visible(false),
            );
        }
        self.visible = false;
        self.popup_needs_focus = false;
        self.popup_entrance = None;
        // Deliberately keep the current view: losing focus in the middle of editing a profile
        // must not throw the half-typed hotkey away. Escape is the way out.
    }

    fn activate_popup(&mut self, ctx: &egui::Context, hwnd: isize) {
        if std::mem::take(&mut self.popup_needs_focus) && !winutil::activate_window(hwnd) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }

    fn popup_should_dismiss(&mut self, ui: &Ui) -> bool {
        let (focused, escape) =
            ui.input(|i| (i.viewport().focused, i.key_pressed(egui::Key::Escape)));
        // Windows can delay or deny activation. Wait for a real focus loss before dismissing.
        self.popup_had_focus |= focused == Some(true);
        escape
            || (self.popup_had_focus
                && focused == Some(false)
                && std::env::var_os("DISPLAYWIZARD_PIN").is_none())
    }

    pub(super) fn open_main(&mut self, ctx: &egui::Context) {
        self.refresh_theme(ctx);
        self.refresh_monitors();
        if !self.main_open {
            self.main_open = true;
            self.sync_taskbar_on_show = true;
            self.root_style(ctx, true);
            let monitor = ctx
                .input(|i| i.viewport().monitor_size)
                .unwrap_or(vec2(1440., 900.));
            let size = vec2(1040., 740.).min(monitor * 0.9);
            if self.main_bounds.is_none() {
                self.automatic_main_size = Some(size);
            }
            let bounds = self
                .main_bounds
                .unwrap_or(Rect::from_center_size((monitor / 2.).to_pos2(), size));
            ctx.send_viewport_cmd_to(
                egui::ViewportId::ROOT,
                egui::ViewportCommand::InnerSize(bounds.size()),
            );
            ctx.send_viewport_cmd_to(
                egui::ViewportId::ROOT,
                egui::ViewportCommand::OuterPosition(bounds.min),
            );
        }
        self.visible = false;
        self.popup_needs_focus = false;
        self.popup_entrance = None;
        let root = egui::ViewportId::ROOT;
        ctx.send_viewport_cmd_to(root, egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd_to(root, egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd_to(root, egui::ViewportCommand::Focus);
        ctx.request_repaint_of(root);
    }

    pub(super) fn grow_editor_window(&mut self, ctx: &egui::Context, overflow: f32) {
        let (Some(bounds), Some(requested)) = (self.main_bounds, self.automatic_main_size) else {
            return;
        };
        let size = bounds.size();
        if overflow <= 1. || (size - requested).abs().max_elem() > 1. {
            return;
        }

        let outer = ctx.input(|i| i.viewport().outer_rect).unwrap_or(bounds);
        let decorations = (outer.height() - size.y).max(0.);
        let work_area = self
            .hwnd
            .and_then(winutil::monitor_work_area)
            .map(|work| (work.top as f32, work.bottom as f32));
        let limit = work_area.map_or_else(
            || {
                ctx.input(|i| i.viewport().monitor_size)
                    .map_or(size.y, |monitor| monitor.y * 0.9)
            },
            |(top, bottom)| (bottom - top) / ctx.pixels_per_point() - decorations,
        );
        let height = (size.y + overflow + 2.).ceil().min(limit);
        if height <= size.y + 1. {
            return;
        }

        let size = vec2(size.x, height);
        self.automatic_main_size = Some(size);
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
        if let Some((top, bottom)) = work_area {
            let ppp = ctx.pixels_per_point();
            let top = top / ppp;
            let last_y = (bottom / ppp - height - decorations).max(top);
            let y = outer.min.y.clamp(top, last_y);
            if (y - outer.min.y).abs() > 1. {
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos2(outer.min.x, y)));
            }
        }
    }

    fn root_style(&mut self, ctx: &egui::Context, main: bool) {
        use egui::ViewportCommand as Cmd;
        if let Some(hwnd) = self.hwnd {
            winutil::set_popup_frame(hwnd, !main);
        }
        let root = egui::ViewportId::ROOT;
        ctx.send_viewport_cmd_to(root, Cmd::Decorations(main));
        ctx.send_viewport_cmd_to(root, Cmd::Resizable(main));
        ctx.send_viewport_cmd_to(
            root,
            Cmd::MinInnerSize(if main { vec2(560., 420.) } else { vec2(1., 1.) }),
        );
        ctx.send_viewport_cmd_to(
            root,
            Cmd::WindowLevel(if main {
                egui::WindowLevel::Normal
            } else {
                egui::WindowLevel::AlwaysOnTop
            }),
        );
        self.root_acrylic = None;
    }

    pub(super) fn render_windows(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let showing = self.main_open || self.visible;
        let changing_frame = showing && std::mem::take(&mut self.sync_taskbar_on_show);
        if changing_frame {
            // Use winit's taskbar setting so it survives window style changes and shell restarts.
            if let Some(window) = frame.winit_window() {
                window.set_skip_taskbar(!self.main_open);
            }
            // Viewport commands are applied after this pass. Give Windows the final position
            // and frame styles before it creates the backdrop for the root window.
            ctx.request_repaint();
        }
        let acrylic = if showing && !changing_frame {
            if !self.main_open {
                if let Some(hwnd) = self.hwnd {
                    self.activate_popup(&ctx, hwnd);
                }
            }
            let acrylic = *self.root_acrylic.get_or_insert_with(|| {
                self.root_acrylic_size = None;
                self.hwnd.is_some_and(|hwnd| {
                    winutil::apply_window_chrome(
                        hwnd,
                        self.theme.dark,
                        self.theme.transparency,
                        if self.main_open {
                            winutil::WindowChrome::Main
                        } else {
                            winutil::WindowChrome::Tray
                        },
                    )
                })
            });
            if acrylic {
                if let Some((hwnd, window)) = self.hwnd.zip(frame.winit_window()) {
                    let size = window.inner_size();
                    if self.root_acrylic_size.replace(size) != Some(size) {
                        winutil::clear_acrylic_underlay(hwnd);
                    }
                }
            }
            acrylic
        } else {
            false
        };
        if self.main_open {
            if let Some((position, size, maximized)) = ctx.input(|i| {
                Some((
                    i.viewport().outer_rect?.min,
                    i.viewport().inner_rect?.size(),
                    i.viewport().maximized == Some(true),
                ))
            }) {
                // Ignore our own resize requests and the switch from the tray's window style.
                let resized = self
                    .main_bounds
                    .is_some_and(|bounds| (bounds.size() - size).abs().max_elem() > 1.);
                if maximized
                    || (!changing_frame
                        && resized
                        && self
                            .automatic_main_size
                            .is_some_and(|requested| (requested - size).abs().max_elem() > 1.))
                {
                    self.automatic_main_size = None;
                }
                self.main_bounds = Some(Rect::from_min_size(position, size));
            }
            self.main_ui(ui, acrylic);
            self.render_flyout(&ctx);
            if !self.visible {
                self.show_toast(&ctx);
            }
        } else if self.visible {
            if self.popup_should_dismiss(ui) {
                self.hide(&ctx);
            } else {
                let progress = self.popup_progress(&ctx);
                self.quick_ui(ui, progress, acrylic);
            }
        }
    }

    fn render_flyout(&mut self, ctx: &egui::Context) {
        // Restoring the main window can take foreground focus before the flyout activates.
        if (!self.visible && self.popup_acrylic.is_none())
            || ctx.input(|i| i.viewport().minimized == Some(true))
        {
            return;
        }
        let progress = if !self.visible || self.popup_needs_focus {
            self.popup_entrance.as_ref().map(|_| 0.0)
        } else {
            self.popup_progress(ctx)
        };
        let size = self.window_size(ctx);
        let builder = egui::ViewportBuilder::default()
            .with_title(POPUP_TITLE)
            .with_position(self.popup_position(ctx, size, progress))
            .with_inner_size(size)
            .with_decorations(false)
            .with_taskbar(false)
            .with_resizable(false)
            .with_transparent(true)
            .with_visible(false)
            .with_always_on_top();
        let popup_id = egui::ViewportId::from_hash_of("quick profiles");
        let reveal = ctx.show_viewport_immediate(popup_id, builder, |ui, _| {
            if ui.input(|i| i.viewport().close_requested()) || self.popup_should_dismiss(ui) {
                self.hide(ui.ctx());
            }
            if !self.visible {
                // Keep the native window hidden for the next click. Destroying a
                // visible Acrylic window can leave its system caption on screen.
                if let Some((hwnd, _)) = self.popup_acrylic {
                    if winutil::is_window_visible(hwnd) {
                        winutil::set_flyout_visible(hwnd, false);
                    }
                }
                return None;
            }
            let Some(hwnd) = winutil::window_on_current_thread(POPUP_TITLE) else {
                ctx.request_repaint_of(egui::ViewportId::ROOT);
                return None;
            };
            let acrylic = match self.popup_acrylic {
                Some((cached_hwnd, acrylic)) if hwnd == cached_hwnd => acrylic,
                _ => {
                    let acrylic = winutil::apply_window_chrome(
                        hwnd,
                        self.theme.dark,
                        self.theme.transparency,
                        winutil::WindowChrome::Flyout,
                    );
                    self.popup_acrylic = Some((hwnd, acrylic));
                    acrylic
                }
            };
            let was_visible = winutil::is_window_visible(hwnd);
            if was_visible && self.popup_needs_focus {
                self.activate_popup(ui.ctx(), hwnd);
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }
            self.quick_ui(ui, progress, acrylic);
            if was_visible && !self.visible {
                winutil::set_flyout_visible(hwnd, false);
            }
            (!was_visible && self.visible).then_some((hwnd, acrylic))
        });
        if let Some((hwnd, acrylic)) = reveal {
            // The child frame has been presented. Wait for another hidden frame if
            // measuring the contents changed the requested size.
            if self.window_size(ctx) == size {
                winutil::set_flyout_visible(hwnd, true);
                if acrylic {
                    winutil::clear_acrylic_underlay(hwnd);
                }
            }
            ctx.request_repaint();
        }
    }
}
