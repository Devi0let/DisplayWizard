use std::sync::{Arc, Mutex};
use std::time::Instant;

use anyhow::Result;
use eframe::egui;
use global_hotkey::{GlobalHotKeyEvent, HotKeyState};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use tray_icon::menu::MenuEvent;
use tray_icon::{MouseButton, MouseButtonState, TrayIconEvent};

use super::events::{push, Queue, Wake};
use super::monitors::active_ids;
use super::{App, Editor, View, APP_NAME, WIDTH};
use crate::config::Config;
use crate::display;
use crate::hotkeys::Hotkeys;
use crate::theme::{self, Theme};
use crate::{logline, tray, winutil};

pub fn launch(open_by_default: bool) -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let show_on_start = (open_by_default || args.iter().any(|a| a == "--show"))
        && !args.iter().any(|a| a == "--tray");
    let commands: Vec<String> = args
        .into_iter()
        .filter(|a| a != "--show" && a != "--tray")
        .collect();
    if !commands.is_empty() {
        return crate::cli::run(&commands);
    }

    if crate::update::install_in_progress() {
        return Ok(());
    }

    // A second tray icon would be confusing, and both instances would fight over hotkeys - so
    // hand the request over to the instance that is already running and step aside.
    let Some(_guard) = crate::winutil::single_instance() else {
        crate::winutil::signal_existing_instance();
        return Ok(());
    };
    run(show_on_start)
}

pub fn run(show_on_start: bool) -> Result<()> {
    let ctx = egui::Context::default();
    // Passing our own context to eframe skips its native desktop defaults.
    ctx.set_embed_viewports(false);
    let queue: Queue = Arc::new(Mutex::new(Vec::new()));

    // Push events from outside egui into the queue and wake the event loop.
    {
        let (q, c) = (queue.clone(), ctx.clone());
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            push(&q, Wake::Menu(event.id.0));
            c.request_repaint();
        }));
    }
    {
        let (q, c) = (queue.clone(), ctx.clone());
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.state() == HotKeyState::Pressed {
                push(&q, Wake::Hotkey(event.id()));
                c.request_repaint();
            }
        }));
    }

    {
        let (q, c) = (queue.clone(), ctx.clone());
        winutil::listen_for_show_requests(move || {
            push(&q, Wake::ShowRequest);
            c.request_repaint();
        });
    }
    {
        let (q, c) = (queue.clone(), ctx.clone());
        winutil::listen_for_display_changes(move |reason| {
            push(&q, Wake::DisplaysChanged(reason));
            c.request_repaint();
        });
    }

    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_NAME)
            .with_icon(egui::IconData {
                rgba: crate::icon::app_rgba(48),
                width: 48,
                height: 48,
            })
            .with_inner_size([WIDTH, 260.0])
            .with_decorations(false)
            .with_resizable(false)
            .with_transparent(true)
            .with_taskbar(false)
            .with_always_on_top()
            // Born off-screen and hidden: DWM must have nothing to composite - and no shadow
            // to leave behind - until the popup is placed next to the tray icon.
            .with_position([-8000.0, -8000.0])
            .with_visible(false),
        ..Default::default()
    };
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
        // Avoid WGL context switches while the display driver is resuming. Use a
        // DirectComposition swap chain so the tray flyout can still be transparent.
        setup.instance_descriptor.backends = eframe::wgpu::Backends::DX12;
        setup
            .instance_descriptor
            .backend_options
            .dx12
            .presentation_system = eframe::wgpu::Dx12SwapchainKind::DxgiFromVisual;
    }

    eframe::run_native_ext(
        APP_NAME,
        options,
        Some(ctx),
        Box::new(move |cc| {
            App::new(cc, queue, show_on_start).map(|app| Box::new(app) as Box<dyn eframe::App>)
        }),
    )
    .map_err(|e| {
        logline!("GUI stopped: {e}");
        anyhow::anyhow!("{e}")
    })
}

impl App {
    fn new(
        cc: &eframe::CreationContext<'_>,
        queue: Queue,
        show_on_start: bool,
    ) -> std::result::Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let theme = Theme::system();
        cc.egui_ctx.set_fonts(theme::fonts());
        theme.install(&cc.egui_ctx);

        let hwnd = match cc.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Win32(handle)) => Some(handle.hwnd.get()),
            _ => None,
        };
        let mut config = Config::load()?;
        config.settings.language.activate();
        // The registry is the source of truth for autostart, not the config file.
        config.settings.start_with_windows = winutil::is_run_at_startup();
        let mut hotkeys = Hotkeys::new()?;
        hotkeys.sync(&config.profiles);

        let monitors = display::enumerate().unwrap_or_default();
        let healed = config.heal_profile_ids(&monitors);
        config.remember(&monitors);
        if healed {
            if let Err(err) = config.save() {
                logline!("could not save updated monitor ids: {err:#}");
            }
        }

        let brand = cc.egui_ctx.load_texture(
            APP_NAME,
            egui::ColorImage::from_rgba_unmultiplied([64, 64], &crate::icon::app_rgba(64)),
            egui::TextureOptions::LINEAR,
        );
        let tray = tray::build()?;
        let tray_hwnd = tray.icon.window_handle() as isize;
        let (q, ctx) = (queue.clone(), cc.egui_ctx.clone());
        TrayIconEvent::set_event_handler(Some(move |event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                rect,
                ..
            } = event
            {
                // Take foreground ownership inside the Shell's notification. The popup's
                // HWND may only exist once egui processes the queued click.
                if !winutil::foreground_on_current_thread() {
                    winutil::activate_window(tray_hwnd);
                }
                push(&q, Wake::TrayClick(rect));
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }
        }));
        let app = Self {
            theme,
            brand,
            active_ids: active_ids(&monitors),
            config,
            monitors,
            hotkeys,
            tray,
            queue,
            view: View::Profiles,
            editor: Editor::empty(),
            toast: None,
            visible: false,
            main_open: false,
            sync_taskbar_on_show: false,
            quit: false,
            updates: super::updates::Updates::new(),
            update_startup: true,
            main_bounds: None,
            automatic_main_size: None,
            snapshot: false,
            choosing_folder: false,
            pending_folder: None,
            popup_needs_focus: false,
            popup_had_focus: false,
            popup_entrance: None,
            checked_at: Instant::now(),
            tray_rect: None,
            // Starting up is its own kind of display change: the app was not running when
            // Windows laid the desktop out at boot, so nothing had a chance to check it.
            displays_changed_at: Some(Instant::now()),
            applied_at: None,
            restore_attempts: 0,
            restore_target: None,
            hwnd,
            root_acrylic: None,
            root_acrylic_size: None,
            popup_acrylic: None,
            measured: None,
        };
        logline!(
            "DisplayWizard {} started, config {}",
            env!("CARGO_PKG_VERSION"),
            crate::config::config_path()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|_| "?".into())
        );
        display::log_state("startup");
        app.update_tooltip();
        if show_on_start {
            push(&app.queue, Wake::ShowRequest);
            cc.egui_ctx.request_repaint();
        }
        Ok(app)
    }
}
