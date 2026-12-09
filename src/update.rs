use std::env;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{ensure, Context, Result};

pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");
const MARKER: &str = "DisplayWizard.portable.json";
const WORKSPACE: &str = "DWU_WORKSPACE";
const SCRIPT: &str = include_str!("../installer/portable-update.ps1");
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone)]
pub(crate) struct Portable {
    executable: PathBuf,
    pub configured: bool,
}

pub(crate) struct Release {
    pub version: String,
    pub notes: String,
}

impl Portable {
    pub fn detect() -> Option<Self> {
        if !cfg!(feature = "portable") {
            return None;
        }
        let executable = env::current_exe().ok()?;
        let name = executable.file_name()?.to_str()?;
        if !name.eq_ignore_ascii_case("DisplayWizard.exe") {
            return None;
        }
        let marker = fs::read_to_string(executable.parent()?.join(MARKER)).ok()?;
        Some(Self {
            executable,
            configured: marker.trim() != "{}",
        })
    }

    pub fn check(&self) -> Result<Option<Release>> {
        let output = self.run("Check", None, None)?;
        let Some((version, notes)) = output.split_once('\n') else {
            ensure!(output.trim().is_empty(), "Invalid update response");
            return Ok(None);
        };
        let version = version.trim();
        ensure!(stable_version(version), "Invalid release version");
        Ok(Some(Release {
            version: version.to_owned(),
            notes: notes.trim().chars().take(1600).collect(),
        }))
    }

    pub fn install(&self, version: &str, workspace: &Path) -> Result<()> {
        self.run("Install", Some(version), Some(workspace))?;
        Ok(())
    }

    fn run(&self, mode: &str, version: Option<&str>, workspace: Option<&Path>) -> Result<String> {
        let system_root = env::var_os("SystemRoot").context("SystemRoot is missing")?;
        let mut command = Command::new(
            PathBuf::from(system_root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"),
        );
        command
            .creation_flags(CREATE_NO_WINDOW)
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "& ([scriptblock]::Create($env:DWU_SCRIPT))",
            ])
            .env("DWU_SCRIPT", SCRIPT)
            .env("DWU_MODE", mode)
            .env("DWU_EXE", &self.executable)
            .env("DWU_VERSION", VERSION)
            .env("DWU_PID", std::process::id().to_string())
            .env("DWU_TARGET", version.unwrap_or_default())
            .env_remove(WORKSPACE);
        if let Some(workspace) = workspace {
            command.env(WORKSPACE, workspace);
        }
        let result = command.output().context("Starting the portable updater")?;
        ensure!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr).trim()
        );
        Ok(String::from_utf8(result.stdout)?)
    }
}

fn stable_version(version: &str) -> bool {
    version.split('.').count() == 3 && version.split('.').all(|part| part.parse::<u32>().is_ok())
}

pub(crate) fn workspace() -> Result<PathBuf> {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let path = env::temp_dir().join(format!(
        "DisplayWizard-update-{}-{stamp}",
        std::process::id()
    ));
    fs::create_dir(&path)?;
    Ok(path)
}

pub(crate) fn acknowledge_start() {
    if let Some(path) = env::var_os("DWU_READY") {
        if let Err(error) = fs::write(path, VERSION) {
            crate::logline!("could not acknowledge update: {error:#}");
        }
    }
}

pub(crate) fn install_in_progress() -> bool {
    if !cfg!(feature = "portable")
        || env::var_os("DWU_READY").is_some()
        || env::var_os("DWU_ROLLBACK").is_some()
    {
        return false;
    }
    let Ok(exe) = env::current_exe() else {
        return false;
    };
    let lock = exe.with_file_name(".displaywizard-update.lock");
    // The helper opens this file without sharing while it owns the handoff.
    fs::File::open(lock).is_err_and(|error| error.raw_os_error() == Some(32))
}
