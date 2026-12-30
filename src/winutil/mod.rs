//! Windows integration for the tray app and the console companion.

use std::path::Path;

use anyhow::{Context, Result};

mod dialogs;
mod display_events;
mod process;
mod registry;
mod window;

pub(crate) use dialogs::choose_folder;
pub use dialogs::open_in_editor;
pub use display_events::{listen_for_display_changes, DisplayChange};
pub use process::{
    attach_parent_console, listen_for_show_requests, signal_existing_instance, single_instance,
    InstanceGuard,
};
pub use registry::{is_run_at_startup, read_binary, read_dword, set_run_at_startup};
pub(crate) use window::monitor_work_area;
pub use window::{
    activate_window, apply_window_chrome, clear_acrylic_underlay, client_area_animations_enabled,
    foreground_on_current_thread, is_window_visible, set_flyout_visible, set_popup_frame,
    small_icon_size, window_on_current_thread, WindowChrome,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub(crate) fn app_dir(exe: &Path) -> Result<&Path> {
    let dir = exe.parent().context("Executable has no parent directory")?;
    // Packaged CLI binaries live in tools; Cargo puts both binaries side by side.
    if exe
        .file_stem()
        .is_some_and(|stem| stem.eq_ignore_ascii_case("DisplayWizard-cli"))
        && dir
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("tools"))
    {
        return dir.parent().context("Tools directory has no parent");
    }
    Ok(dir)
}
