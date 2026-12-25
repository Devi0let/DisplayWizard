//! The tray applet.
//!
//! The window exists for the whole session but stays hidden; a left click on the tray icon
//! moves it next to the icon and shows it. eframe keeps calling [`eframe::App::logic`] even
//! while the window is invisible (no egui pass runs then, so no ui state is disturbed), which
//! is what lets us react to tray clicks, menu commands and global hotkeys from one place.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui::{self, Rect, Ui};

use crate::config::Config;
use crate::display::Monitor;
use crate::hotkeys::Hotkeys;
use crate::theme::Theme;
use crate::tray::Tray;

use self::editor::Editor;
use self::events::Queue;
use self::toast::Toast;

mod actions;
mod editor;
mod editor_view;
mod events;
mod monitors;
mod profile_list;
mod settings;
mod startup;
mod toast;
mod updates;
mod views;
mod widgets;
mod window;

#[cfg(test)]
mod profile_form_tests;

pub use startup::{launch, run};

const APP_NAME: &str = "DisplayWizard";
const POPUP_TITLE: &str = "DisplayWizard · Profiles";
const WIDTH: f32 = 410.0;
const ROW_H: f32 = 60.0;
const MAIN_ROW_H: f32 = 72.0;
const POPUP_MAX_PROFILES: usize = 6;
const POPUP_HEADER_GAP: f32 = 3.0;
const POPUP_BORDER: f32 = 1.0;
const POPUP_TRAVEL: f32 = 16.0;
const POPUP_ENTRANCE: Duration = Duration::from_millis(180);
const ICON_BUTTON_HEIGHT: f32 = 32.0;
const PAD: f32 = 12.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum View {
    Profiles,
    Editor,
    Settings,
}

/// A UI interaction, collected while drawing and applied afterwards (keeps the borrow checker
/// happy and the drawing code free of side effects).
enum Action {
    Apply(usize),
    Edit(usize),
    MoveProfile { from: usize, to: usize },
    OpenMain,
    New,
    Snapshot,
    ChooseFolder,
    UseFolder(PathBuf, bool),
    Save,
    Delete,
    Cancel,
    CheckShortcut,
    OpenSettings,
    SaveConfig,
    SetStartup(bool),
    RevealConfig,
    ReloadConfig,
    CheckUpdates,
    InstallUpdate,
    DeferUpdate,
    DismissUpdateStatus,
}

/// Per-monitor choices while editing a profile.
enum PopupEntrance {
    FirstFrame,
    Running(Instant),
}

pub struct App {
    theme: Theme,
    brand: egui::TextureHandle,
    config: Config,
    monitors: Vec<Monitor>,
    active_ids: HashSet<String>,
    hotkeys: Hotkeys,
    tray: Tray,
    queue: Queue,
    view: View,
    editor: Editor,
    toast: Option<Toast>,
    visible: bool,
    main_open: bool,
    sync_taskbar_on_show: bool,
    quit: bool,
    updates: Option<updates::Updates>,
    update_startup: bool,
    main_bounds: Option<Rect>,
    automatic_main_size: Option<egui::Vec2>,
    snapshot: bool,
    choosing_folder: bool,
    pending_folder: Option<PathBuf>,
    popup_needs_focus: bool,
    popup_had_focus: bool,
    popup_entrance: Option<PopupEntrance>,
    /// Last time the monitor list was re-read while the popup was open.
    checked_at: Instant,
    tray_rect: Option<tray_icon::Rect>,
    /// When the display set last changed, while we wait for it to stop changing.
    displays_changed_at: Option<Instant>,
    /// When we last drove SetDisplayConfig ourselves. Only used to ignore the events our own
    /// call produces while it is still in flight.
    applied_at: Option<Instant>,
    /// Consecutive automatic restores, and the display set they were for. Something else on
    /// the machine - the graphics driver, Windows itself - can re-assert its own arrangement
    /// seconds after ours, and two programs taking turns forever would be worse than a wrong
    /// layout. Bounded, and reset as soon as the layout sticks or the displays change.
    restore_attempts: u32,
    restore_target: Option<Vec<String>>,
    hwnd: Option<isize>,
    /// Cache the DWM result after the window is shown, so hidden windows leave no shadow.
    root_acrylic: Option<bool>,
    root_acrylic_size: Option<winit::dpi::PhysicalSize<u32>>,
    popup_acrylic: Option<(isize, bool)>,
    /// Last measured popup height, keyed by the number of visible profiles.
    measured: Option<(usize, f32)>,
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    /// Runs every frame, and - unlike [`Self::ui`] - also while the window is hidden. This is
    /// where tray clicks, menu commands and hotkeys are picked up.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // The event handlers already wake the loop via `request_repaint`; this is only a
        // safety net, so keep it slow while hidden to stay off the CPU.
        ctx.request_repaint_after(Duration::from_millis(if self.visible || self.main_open {
            120
        } else {
            1000
        }));
        self.pump(ctx);
        self.poll_updates(ctx);

        if self.main_open && ctx.input(|i| i.viewport().close_requested()) && !self.quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.main_open = false;
            self.editor.capturing_hotkey = false;
            self.hide(ctx);
            return;
        }
        if let Some(changed_at) = self.displays_changed_at {
            if changed_at.elapsed() > Duration::from_millis(1500) {
                self.displays_changed_at = None;
                self.restore_layout();
            } else {
                ctx.request_repaint_after(Duration::from_millis(400));
            }
        }
        if !self.visible && !self.main_open {
            return;
        }
        // Applying a profile takes Windows a moment to settle, and the layout can also change
        // behind our back. Re-read it while the popup is open so the "current" marker and the
        // previews stay honest.
        if self.checked_at.elapsed() > Duration::from_millis(900) {
            self.checked_at = Instant::now();
            self.refresh_monitors();
            self.refresh_theme(ctx);
        }
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        self.render_windows(ui, frame);
    }
}
