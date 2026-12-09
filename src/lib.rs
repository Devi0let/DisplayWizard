//! DisplayWizard - monitor profile switching for Windows.
//!
//! The crate is split so the same logic backs two executables: `DisplayWizard.exe` (the tray
//! applet, GUI subsystem) and `DisplayWizard-cli.exe` (console subsystem, so its output can be
//! piped like any other command line tool).

pub mod app;
pub mod cli;
pub mod config;
pub mod display;
pub mod hotkeys;
pub mod i18n;
pub mod icon;
pub mod log;
pub mod preview;
pub mod theme;
pub mod tray;
mod update;
pub mod winutil;
