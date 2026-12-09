//! DisplayWizard desktop entry point. Autostart uses --tray.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> anyhow::Result<()> {
    displaywizard::app::launch(true)
}
