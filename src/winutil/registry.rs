use anyhow::{bail, Result};
use windows::core::{w, PCWSTR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
};

use super::wide;

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_VALUE: PCWSTR = w!("DisplayWizard");

/// Path of the tray applet.
///
/// Autostart uses the desktop app even when enabled from the console companion.
fn tray_exe_path() -> Result<std::path::PathBuf> {
    let mut path = std::env::current_exe()?;
    if path
        .file_stem()
        .is_some_and(|stem| stem.eq_ignore_ascii_case("DisplayWizard-cli"))
    {
        path = super::app_dir(&path)?.join("DisplayWizard.exe");
        anyhow::ensure!(
            path.is_file(),
            "DisplayWizard.exe is missing from the application folder"
        );
    }
    Ok(path)
}

fn open_run_key(access: u32) -> Result<HKEY> {
    let mut key = HKEY::default();
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            windows::Win32::System::Registry::REG_SAM_FLAGS(access),
            None,
            &mut key,
            None,
        )
    };
    if status.is_err() {
        bail!("cannot open the Run registry key (error {})", status.0);
    }
    Ok(key)
}

pub fn is_run_at_startup() -> bool {
    let Ok(key) = open_run_key(KEY_READ.0) else {
        return false;
    };
    let mut size = 0u32;
    let status = unsafe { RegQueryValueExW(key, RUN_VALUE, None, None, None, Some(&mut size)) };
    unsafe {
        let _ = RegCloseKey(key);
    }
    status.is_ok() && size > 0
}

pub fn set_run_at_startup(enable: bool) -> Result<()> {
    let path = enable.then(tray_exe_path).transpose()?;
    let key = open_run_key(KEY_WRITE.0 | KEY_READ.0)?;
    let result = if let Some(path) = path {
        let command = format!("\"{}\" --tray", path.display());
        let data = wide(&command);
        let bytes = unsafe {
            std::slice::from_raw_parts(data.as_ptr().cast::<u8>(), std::mem::size_of_val(&data[..]))
        };
        unsafe { RegSetValueExW(key, RUN_VALUE, None, REG_SZ, Some(bytes)) }
    } else {
        unsafe { RegDeleteValueW(key, RUN_VALUE) }
    };
    unsafe {
        let _ = RegCloseKey(key);
    }
    if result.is_err() && enable {
        bail!("cannot write the Run registry value (error {})", result.0);
    }
    Ok(())
}

fn open_key_read(subkey: &str) -> Option<HKEY> {
    let mut key = HKEY::default();
    let path = wide(subkey);
    let status = unsafe {
        windows::Win32::System::Registry::RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(path.as_ptr()),
            None,
            KEY_READ,
            &mut key,
        )
    };
    status.is_ok().then_some(key)
}

/// Read a `REG_DWORD` from `HKCU`.
pub fn read_dword(subkey: &str, value: &str) -> Option<u32> {
    let key = open_key_read(subkey)?;
    let name = wide(value);
    let mut data = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(name.as_ptr()),
            None,
            None,
            Some(&mut data as *mut u32 as *mut u8),
            Some(&mut size),
        )
    };
    unsafe {
        let _ = RegCloseKey(key);
    }
    status.is_ok().then_some(data)
}

/// Read a `REG_BINARY` blob from `HKCU`.
pub fn read_binary(subkey: &str, value: &str) -> Option<Vec<u8>> {
    let key = open_key_read(subkey)?;
    let name = wide(value);
    let mut size = 0u32;
    let mut status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(name.as_ptr()),
            None,
            None,
            None,
            Some(&mut size),
        )
    };
    let mut buffer = vec![0u8; size as usize];
    if status.is_ok() && size > 0 {
        status = unsafe {
            RegQueryValueExW(
                key,
                PCWSTR(name.as_ptr()),
                None,
                None,
                Some(buffer.as_mut_ptr()),
                Some(&mut size),
            )
        };
    }
    unsafe {
        let _ = RegCloseKey(key);
    }
    (status.is_ok() && !buffer.is_empty()).then_some(buffer)
}
