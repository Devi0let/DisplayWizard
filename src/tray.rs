//! Tray icon plus its right-click menu.
//!
//! The icon is rasterised at runtime from signed-distance fields, so it is crisp at whatever
//! size the shell asks for (16 px at 100% DPI, 32 px at 200%), needs no binary assets, and can
//! follow the taskbar between light and dark mode.

use anyhow::{Context, Result};
use tray_icon::menu::{Menu, MenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::theme;

pub struct Tray {
    pub icon: TrayIcon,
    pub open: MenuItem,
    pub quit: MenuItem,
    /// Taskbar theme the current icon was drawn for.
    dark_taskbar: bool,
}

pub fn build() -> Result<Tray> {
    let open = MenuItem::new(
        crate::i18n::tr("Open DisplayWizard", "Открыть DisplayWizard"),
        true,
        None,
    );
    let quit = MenuItem::new(crate::i18n::tr("Quit", "Выход"), true, None);
    let menu = Menu::with_items(&[&open, &quit]).context("building the tray menu")?;
    let dark_taskbar = theme::taskbar_is_dark();
    let icon = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false) // left click opens our own popup
        .with_tooltip("DisplayWizard")
        .with_icon(monitor_icon()?)
        .build()
        .context("creating the tray icon")?;

    Ok(Tray {
        icon,
        open,
        quit,
        dark_taskbar,
    })
}

impl Tray {
    /// Redraw the icon if the user switched the system between light and dark mode.
    pub fn follow_system_theme(&mut self) {
        let dark = theme::taskbar_is_dark();
        if dark == self.dark_taskbar {
            return;
        }
        self.dark_taskbar = dark;
        if let Ok(icon) = monitor_icon() {
            let _ = self.icon.set_icon(Some(icon));
        }
    }
}

/// A Fluent-style line-art monitor at the size the shell asks for.
fn monitor_icon() -> Result<Icon> {
    let size = crate::winutil::small_icon_size();
    let pixels = crate::icon::tray_rgba(size, theme::taskbar_is_dark());
    Icon::from_rgba(pixels, size, size).context("building the tray icon bitmap")
}
