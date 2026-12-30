<p align="center">
  <img src="media/displaywizard.png" width="88" height="88" alt="DisplayWizard app icon">
</p>

<h1 align="center">DisplayWizard</h1>

<p align="center">Switch monitor layouts on Windows from the system tray or with a global shortcut.</p>

<p align="center">
  <a href="https://github.com/Devi0let/DisplayWizard/releases/latest">⬇ Download</a> ·
  <a href="#screenshots">🖼 Screenshots</a> ·
  <a href="https://github.com/Devi0let/DisplayWizard/issues/new/choose">💬 Feedback</a> ·
  <a href="README.ru.md">🇷🇺 Русский</a>
</p>

Save a profile for work, gaming, or a single screen. Each profile remembers which monitors are on, where they sit, the main display, resolution, refresh rate, and HDR.

## Screenshots

### Switch profiles from the tray

Click the DisplayWizard tray icon and select a profile to apply it.

[![DisplayWizard tray menu with three monitor profiles](media/tray-en.png)](media/tray-en.png)

### Saved profiles

[![DisplayWizard profile list with three layouts](media/profiles-en.png)](media/profiles-en.png)

### Layout editor

[![Three monitors with per-display resolution, refresh rate, HDR, and X/Y controls](media/editor-en.png)](media/editor-en.png)

## ⬇ Install

Download a package for **64-bit Windows** from [Releases](https://github.com/Devi0let/DisplayWizard/releases/latest).

| Package | How to start |
| --- | --- |
| **Installer** · `DisplayWizard-<version>-setup.exe` | Run Setup. It adds a Start menu shortcut and offers to start DisplayWizard with Windows. |
| **Portable** · `DisplayWizard-<version>-portable.zip` | Extract the archive and open `DisplayWizard.exe`. |

Starting with 1.1.0, both packages from GitHub Releases check for updates at startup. Choose **Yes, update** to install and reopen DisplayWizard with your existing configuration. In Settings, clear **Check for updates automatically** to turn off startup checks, or use **Check for updates** to check manually. Windows may ask for administrator approval when updating an installation for all users.

To upgrade from 1.0.0, download the latest package once. Run Setup for an installed copy, or exit DisplayWizard and extract the new portable archive into the existing folder.

## 🎛 First profile

1. Arrange your monitors in Windows, then choose **Save current layout** in DisplayWizard.
2. Edit the profile to adjust display settings, drag monitors into position, or assign a shortcut.
3. Use the tray icon or your shortcut to apply it. Right-click a profile in the tray to edit it.

**Restore the layout after standby** applies when your PC wakes or a monitor reconnects. If several profiles match the active displays and HDR state but none matches the current layout and refresh rates, DisplayWizard leaves the screens as they are. Choose the profile you want from the tray or with its shortcut.

The portable build stores `config.toml` next to `DisplayWizard.exe` by default. The installed build uses `%APPDATA%\DisplayWizard\config.toml`. Settings can also point to a folder containing an existing configuration.

Use `--tray` to start in the system tray. Run `.\tools\DisplayWizard-cli.exe --help` for command-line options.

## 💬 Feedback

[Report a bug or suggest an improvement](https://github.com/Devi0let/DisplayWizard/issues/new/choose) in GitHub Issues.

## 🛠 Build

On Windows with Rust 1.95 or later, run `cargo build --release --locked`. The binaries go to `target/release`.

Run `pwsh -File installer/package-release.ps1` to build a local portable archive in `dist`. Pass the path to `ISCC.exe` through `-Iscc` to build the installer as well.
