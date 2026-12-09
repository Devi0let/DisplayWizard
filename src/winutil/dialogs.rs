use std::path::Path;

use anyhow::{Context, Result};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use super::wide;

/// Open a file with whatever the user edits that kind of file with.
///
/// `explorer.exe /select,<path>` looks like the obvious way to show a file, but Explorer parses
/// that command line loosely and answers with "path not available" often enough to be useless.
/// ShellExecute is both more direct and what the button actually promises: open the config.
pub fn open_in_editor(path: &Path) -> Result<()> {
    let file = wide(&path.to_string_lossy());
    // ShellExecuteW reports failure as a "HINSTANCE" of 32 or less.
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(file.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    if result.0 as usize > 32 {
        return Ok(());
    }

    // A clean Windows has no association for .toml, so fall back to Notepad rather than
    // dropping the user into the "how do you want to open this file?" picker.
    // Absolute path on purpose: resolving a helper through PATH (or, worse, the working
    // directory) is how executable-planting attacks get a foothold.
    let system_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let notepad = std::path::Path::new(&system_root)
        .join("System32")
        .join("notepad.exe");
    std::process::Command::new(notepad)
        .arg(path)
        .spawn()
        .with_context(|| format!("opening {}", path.display()))?;
    Ok(())
}

/// Run the native picker on a dedicated STA thread while its owner pumps messages.
pub(crate) fn choose_folder(owner: Option<isize>) -> Result<Option<std::path::PathBuf>> {
    use windows::Win32::Foundation::ERROR_CANCELLED;
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::*;
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let result = (|| -> Result<_> {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            dialog.SetOptions(dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
            if let Err(e) = dialog.Show(owner.map(|hwnd| HWND(hwnd as _))) {
                if e.code() == ERROR_CANCELLED.to_hresult() {
                    return Ok(None);
                }
                return Err(e.into());
            }
            let text = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = text.to_string();
            CoTaskMemFree(Some(text.0.cast()));
            Ok(Some(std::path::PathBuf::from(path?)))
        })();
        CoUninitialize();
        result
    }
}
