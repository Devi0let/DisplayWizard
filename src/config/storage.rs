use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use super::Config;

impl Config {
    pub fn load() -> Result<Self> {
        Self::load_from(&config_path()?)
    }

    pub fn load_from(path: &Path) -> Result<Self> {
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))
    }

    pub fn save(&self) -> Result<()> {
        self.save_to(&config_path()?)
    }

    pub(super) fn save_to(&self, path: &Path) -> Result<()> {
        let dir = path
            .parent()
            .context("config path has no parent directory")?;
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;

        let text = toml::to_string_pretty(self).context("serialising the configuration")?;
        // Write-then-rename so a crash mid-write cannot leave a truncated config behind.
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text).with_context(|| format!("writing {}", tmp.display()))?;
        std::fs::rename(&tmp, path).with_context(|| format!("replacing {}", path.display()))?;
        Ok(())
    }
}

/// Switch GUI and CLI together, after the destination has been read or written successfully.
pub fn select_folder(folder: &Path, current: &Config, use_existing: bool) -> Result<Config> {
    select_folder_at(&config_dir()?, folder, current, use_existing)
}

pub(super) fn select_folder_at(
    base: &Path,
    folder: &Path,
    current: &Config,
    use_existing: bool,
) -> Result<Config> {
    anyhow::ensure!(
        folder.is_absolute() && folder.is_dir(),
        "Invalid configuration folder"
    );
    let file = folder.join("config.toml");
    let config = if use_existing {
        anyhow::ensure!(file.is_file(), "config.toml is missing");
        Config::load_from(&file)?
    } else {
        let text = toml::to_string_pretty(current)?;
        // Publish a complete file without replacing a config created by another process.
        use std::os::windows::ffi::OsStrExt;
        use windows::{
            core::PCWSTR,
            Win32::Storage::FileSystem::{MoveFileExW, MOVE_FILE_FLAGS},
        };
        let temp = folder.join(format!(".displaywizard-{}.tmp", std::process::id()));
        std::fs::write(&temp, text)?;
        let wide = |path: &Path| {
            path.as_os_str()
                .encode_wide()
                .chain(Some(0))
                .collect::<Vec<_>>()
        };
        let (from, to) = (wide(&temp), wide(&file));
        if let Err(e) = unsafe {
            MoveFileExW(
                PCWSTR(from.as_ptr()),
                PCWSTR(to.as_ptr()),
                MOVE_FILE_FLAGS(0),
            )
        } {
            let _ = std::fs::remove_file(&temp);
            return Err(e.into());
        }
        current.clone()
    };
    std::fs::create_dir_all(base)?;
    let pointer = base.join("config-folder.txt");
    let temp = pointer.with_extension("tmp");
    std::fs::write(&temp, folder.to_str().context("Unsupported folder path")?)?;
    std::fs::rename(temp, pointer)?;
    Ok(config)
}

pub fn config_dir() -> Result<PathBuf> {
    if cfg!(feature = "portable") {
        return Ok(crate::winutil::app_dir(&std::env::current_exe()?)?.to_path_buf());
    }

    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .context("APPDATA is not set")?;
    Ok(base.join("DisplayWizard"))
}

pub fn config_path() -> Result<PathBuf> {
    let base = config_dir()?;
    let pointer = base.join("config-folder.txt");
    let folder = match std::fs::read_to_string(&pointer) {
        Ok(path) => PathBuf::from(path.trim_end()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => base,
        Err(e) => return Err(e.into()),
    };
    Ok(folder.join("config.toml"))
}
