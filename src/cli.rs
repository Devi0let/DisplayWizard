//! Command-line tools for scripting and diagnosing display profiles.

use anyhow::{bail, Result};

use crate::config::{Config, Profile, ProfileMonitor};
use crate::display;

fn help() -> String {
    let exe = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "DisplayWizard-cli".into());
    format!(
        "\
DisplayWizard - monitor profile switcher

USAGE:
    {exe} list            list attached monitors and their state
    {exe} profiles        list saved profiles
    {exe} apply <name>    apply a saved profile
    {exe} validate <name> check a profile without changing anything
    {exe} capture <name>  save the current layout as a profile (creates or overwrites)
    {exe} delete <name>   remove a profile
    {exe} probe           dump what we know about the displays (for bug reports)
    {exe} startup [on|off] show or change whether DisplayWizard starts with Windows
    {exe} logs [lines]    print the log path and its last lines (default 40)
    {exe} path            print the configuration file path
    {exe} --version       show the version
    {exe} help            show this text

Run DisplayWizard.exe for the main window, or DisplayWizard.exe --tray for the tray applet.
"
    )
}

pub fn run(args: &[String]) -> Result<()> {
    crate::winutil::attach_parent_console();

    match args.first().map(String::as_str).unwrap_or("help") {
        "list" | "monitors" => list(),
        "profiles" => profiles(),
        "apply" => apply(args.get(1)),
        "validate" => validate(args.get(1)),
        "capture" | "save" => capture(args.get(1)),
        "delete" | "rm" => delete(args.get(1)),
        "probe" => probe(),
        "startup" => startup(args.get(1)),
        "logs" | "log" => logs(args.get(1)),
        "path" | "config" => {
            println!("{}", crate::config::config_path()?.display());
            Ok(())
        }
        "help" | "-h" | "--help" => {
            print!("{}", help());
            Ok(())
        }
        "version" | "-V" | "--version" => {
            println!("DisplayWizard-cli {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        other => {
            eprintln!("unknown command: {other}\n");
            print!("{}", help());
            std::process::exit(2);
        }
    }
}

fn list() -> Result<()> {
    let monitors = display::enumerate()?;
    for (index, m) in monitors.iter().enumerate() {
        let state = if m.active { "on " } else { "off" };
        let number = crate::preview::display_number(m, index);
        let primary = if m.is_primary() { " *" } else { "  " };
        let geometry = match (m.geometry, m.db_geometry) {
            (Some(g), _) => format!("{}x{} at {:+},{:+}", g.width, g.height, g.x, g.y),
            // Windows remembers where a disabled monitor belongs; show that instead of a dash.
            (None, Some(g)) => format!("({}x{} at {:+},{:+})", g.width, g.height, g.x, g.y),
            (None, None) => "-".to_string(),
        };
        let refresh = m
            .refresh_hz
            .map(|hz| format!("{hz:.0} Hz"))
            .unwrap_or_default();
        println!(
            "[{state}]{primary}{number:<3} {:<20} {:<26} {:<8} {}",
            m.name,
            geometry,
            refresh,
            m.gdi_name.as_deref().unwrap_or("-")
        );
    }
    println!("\n* primary");
    Ok(())
}

fn startup(arg: Option<&String>) -> Result<()> {
    match arg.map(String::as_str) {
        None => {
            println!(
                "start with Windows: {}",
                if crate::winutil::is_run_at_startup() {
                    "on"
                } else {
                    "off"
                }
            );
        }
        Some("on") | Some("off") => {
            let enable = arg.is_some_and(|a| a == "on");
            crate::winutil::set_run_at_startup(enable)?;
            println!("start with Windows: {}", if enable { "on" } else { "off" });
        }
        Some(other) => bail!("expected on or off, got {other:?}"),
    }
    Ok(())
}

/// Where the log is, and what it says. One file per week, eight weeks kept.
fn logs(lines: Option<&String>) -> Result<()> {
    let count: usize = lines.and_then(|n| n.parse().ok()).unwrap_or(40);
    let Some(path) = crate::log::current_path() else {
        bail!("cannot work out where the logs live");
    };
    println!("{}", path.display());
    if let Some(dir) = crate::log::directory() {
        let mut files: Vec<_> = std::fs::read_dir(&dir)?
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("displaywizard-"))
            .collect();
        files.sort();
        println!("weeks kept: {}", files.join(", "));
        println!();
    }
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            let all: Vec<&str> = text.lines().collect();
            for line in all.iter().skip(all.len().saturating_sub(count)) {
                println!("{line}");
            }
        }
        Err(_) => println!("(nothing logged yet this week)"),
    }
    Ok(())
}

/// Everything we can find out about the attached displays, for bug reports.
fn probe() -> Result<()> {
    for (index, m) in display::enumerate()?.iter().enumerate() {
        let modes = display::modes_of(m);
        println!("{} ({})", m.name, crate::preview::display_number(m, index));
        println!("  id          {}", m.id);
        println!("  gdi         {}", m.gdi_name.as_deref().unwrap_or("-"));
        println!("  active      {}", m.active);
        println!("  geometry    {:?}", m.geometry);
        println!("  remembered  {:?}", m.db_geometry);
        println!("  refresh     {:?}", m.refresh_hz);
        let supported = m.hdr_supported();
        match m.hdr {
            Ok(hdr) if supported == Some(hdr.supported) => println!(
                "  hdr         supported={} enabled={}",
                hdr.supported, hdr.enabled
            ),
            result => {
                let state = match result {
                    Err(code) => format!("unknown (Windows error {code})"),
                    Ok(_) => "unknown".to_owned(),
                };
                if let Some(supported) = supported {
                    println!("  hdr         supported={supported} (cached EDID), state {state}");
                } else {
                    println!("  hdr         {state}");
                }
            }
        }
        println!("  modes       {}", modes.len());
        if let Some(gdi) = &m.gdi_name {
            println!("  registry    {}", display::registry_probe(gdi));
        }
        println!();
    }
    println!("display paths as SetDisplayConfig sees them:");
    for line in display::paths_probe() {
        println!("  {line}");
    }
    Ok(())
}

fn profiles() -> Result<()> {
    let config = Config::load()?;
    if config.profiles.is_empty() {
        println!("no profiles yet - create one with: DisplayWizard-cli capture <name>");
        return Ok(());
    }
    for p in &config.profiles {
        let hotkey = p.hotkey.clone().unwrap_or_else(|| "-".into());
        let monitors: Vec<String> = p
            .monitors
            .iter()
            .map(|m| m.label.clone().unwrap_or_else(|| config.label_for(&m.id)))
            .collect();
        println!("{:<20} {:<20} {}", p.name, hotkey, monitors.join(", "));
    }
    Ok(())
}

fn apply(name: Option<&String>) -> Result<()> {
    let Some(name) = name else {
        bail!("usage: DisplayWizard-cli apply <name>");
    };
    let config = Config::load()?;
    let Some(mut profile) = config.find(name).cloned() else {
        bail!("no profile named {name:?}");
    };
    profile.heal_ids(&display::enumerate()?);
    let applied = display::apply(&profile.desired())?;
    if applied.layout_exact {
        println!("applied {:?}", profile.name);
    } else {
        println!(
            "applied {:?}, but Windows refused the saved layout and arranged the displays itself",
            profile.name
        );
    }
    Ok(())
}

/// Check a profile without touching the screens.
fn validate(name: Option<&String>) -> Result<()> {
    let Some(name) = name else {
        bail!("usage: DisplayWizard-cli validate <name>");
    };
    let config = Config::load()?;
    let Some(mut profile) = config.find(name).cloned() else {
        bail!("no profile named {name:?}");
    };
    profile.heal_ids(&display::enumerate()?);
    display::validate(&profile.desired())?;
    println!("{:?} would apply cleanly", profile.name);
    Ok(())
}

fn capture(name: Option<&String>) -> Result<()> {
    let Some(name) = name else {
        bail!("usage: DisplayWizard-cli capture <name>");
    };
    let mut config = Config::load()?;
    let monitors = display::enumerate()?;
    config.remember(&monitors);

    let entries: Vec<ProfileMonitor> = monitors
        .iter()
        .filter(|m| m.active)
        .map(ProfileMonitor::from_monitor)
        .collect();
    if entries.is_empty() {
        bail!("no active monitor to capture");
    }

    match config
        .profiles
        .iter_mut()
        .find(|p| p.name.eq_ignore_ascii_case(name))
    {
        Some(existing) => existing.monitors = entries,
        None => config.profiles.push(Profile {
            name: name.clone(),
            hotkey: None,
            monitors: entries,
        }),
    }
    config.save()?;
    println!("saved profile {name:?}");
    Ok(())
}

fn delete(name: Option<&String>) -> Result<()> {
    let Some(name) = name else {
        bail!("usage: DisplayWizard-cli delete <name>");
    };
    let mut config = Config::load()?;
    let before = config.profiles.len();
    config
        .profiles
        .retain(|p| !p.name.eq_ignore_ascii_case(name));
    if config.profiles.len() == before {
        bail!("no profile named {name:?}");
    }
    config.save()?;
    println!("deleted {name:?}");
    Ok(())
}
