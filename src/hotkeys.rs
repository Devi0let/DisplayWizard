//! System-wide hotkey registration, kept in sync with the profile list.

use std::collections::{HashMap, HashSet};
use std::str::FromStr;

use anyhow::{bail, Result};
use global_hotkey::hotkey::{Code, HotKey};
use global_hotkey::{Error, GlobalHotKeyManager};

use crate::config::Profile;
use crate::i18n::tr;

pub struct Hotkeys {
    manager: GlobalHotKeyManager,
    registered: HashSet<HotKey>,
    /// Hotkey id -> index into `Config::profiles`.
    by_id: HashMap<u32, usize>,
    /// Human readable reasons why a hotkey could not be registered, shown in the popup.
    pub problems: Vec<String>,
}

impl Hotkeys {
    pub fn new() -> Result<Self> {
        Ok(Self {
            manager: GlobalHotKeyManager::new()
                .map_err(|e| anyhow::anyhow!("cannot initialise the hotkey manager: {e}"))?,
            registered: HashSet::new(),
            by_id: HashMap::new(),
            problems: Vec::new(),
        })
    }

    /// Keep unchanged shortcuts registered while rebuilding the profile index.
    pub fn sync(&mut self, profiles: &[Profile]) {
        let desired: HashSet<_> = profiles
            .iter()
            .filter_map(|profile| parse(profile.hotkey.as_deref()?).ok())
            .collect();
        self.registered
            .retain(|hotkey| desired.contains(hotkey) || self.manager.unregister(*hotkey).is_err());
        self.by_id.clear();
        self.problems.clear();

        for (index, profile) in profiles.iter().enumerate() {
            let Some(spec) = profile
                .hotkey
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let result = parse(spec).and_then(|hotkey| {
                if let Some(owner) = self.profile_index(hotkey.id()) {
                    bail!("{}", profile_conflict(&profiles[owner].name));
                }
                self.reserve(hotkey)?;
                self.by_id.insert(hotkey.id(), index);
                Ok(())
            });
            if let Err(err) = result {
                self.problems
                    .push(format!("{spec} ({}): {err}", profile.name));
            }
        }
    }

    pub fn profile_index(&self, hotkey_id: u32) -> Option<usize> {
        self.by_id.get(&hotkey_id).copied()
    }

    pub fn profile_is_registered(&self, index: usize) -> bool {
        self.by_id.values().any(|&owner| owner == index)
    }

    pub fn probe(&mut self, hotkey: HotKey) -> Result<()> {
        if self.reserve(hotkey)? {
            self.release(hotkey)?;
        }
        Ok(())
    }

    /// Return whether this call acquired a new registration so saving can roll it back on error.
    pub fn reserve(&mut self, hotkey: HotKey) -> Result<bool> {
        if self.registered.contains(&hotkey) {
            return Ok(false);
        }
        self.manager.register(hotkey).map_err(|err| match err {
            Error::AlreadyRegistered(_) => anyhow::anyhow!(tr(
                "This shortcut is already in use or reserved by Windows",
                "Сочетание уже занято или зарезервировано Windows",
            )),
            _ => anyhow::anyhow!(
                "{} ({err})",
                tr(
                    "Windows couldn't register this shortcut",
                    "Windows не удалось зарегистрировать сочетание",
                )
            ),
        })?;
        self.registered.insert(hotkey);
        Ok(true)
    }

    pub fn release(&mut self, hotkey: HotKey) -> Result<()> {
        self.manager.unregister(hotkey)?;
        self.registered.remove(&hotkey);
        Ok(())
    }
}

/// Compare the parsed combination so aliases, case and modifier order are immaterial.
pub fn assignment(
    spec: &str,
    index: Option<usize>,
    profiles: &[Profile],
) -> Result<Option<HotKey>> {
    if spec.trim().is_empty() {
        return Ok(None);
    }
    let hotkey = parse(spec)?;
    if let Some((_, profile)) = profiles.iter().enumerate().find(|(i, profile)| {
        Some(*i) != index && profile.hotkey.as_deref().and_then(|s| parse(s).ok()) == Some(hotkey)
    }) {
        bail!("{}", profile_conflict(&profile.name));
    }
    Ok(Some(hotkey))
}

fn profile_conflict(name: &str) -> String {
    format!(
        "{} «{name}»",
        tr(
            "Shortcut already assigned to profile",
            "Сочетание уже назначено профилю",
        )
    )
}

/// Parse an accelerator such as `Ctrl+Alt+1`, `Ctrl+Shift+F9`, `Alt+Up`.
pub fn parse(spec: &str) -> Result<HotKey> {
    let spec = spec
        .split('+')
        .map(str::trim)
        .map(|token| {
            if token.eq_ignore_ascii_case("Win") {
                "Super"
            } else {
                token
            }
        })
        .collect::<Vec<_>>()
        .join("+");
    let hotkey = HotKey::from_str(&spec).map_err(|_| {
        anyhow::anyhow!(tr(
            "Use a combination such as Ctrl+Alt+1",
            "Введите сочетание в формате Ctrl+Alt+1",
        ))
    })?;
    if hotkey.mods.is_empty() {
        bail!(
            "{}",
            tr(
                "Add Ctrl, Alt, Shift or Win",
                "Добавьте Ctrl, Alt, Shift или Win"
            )
        );
    }
    // Windows uses the same virtual key for both Enter keys.
    if hotkey.key == Code::NumpadEnter {
        return Ok(HotKey::new(Some(hotkey.mods), Code::Enter));
    }
    Ok(hotkey)
}

/// Turn a key press captured inside the UI into an accelerator string.
///
/// Returns `None` for a bare key: grabbing e.g. `A` system-wide would break typing everywhere.
pub fn from_key_press(modifiers: &egui::Modifiers, win: bool, key: egui::Key) -> Option<String> {
    let mut parts = Vec::new();
    if modifiers.ctrl || modifiers.command {
        parts.push("Ctrl".to_string());
    }
    if modifiers.alt {
        parts.push("Alt".to_string());
    }
    if modifiers.shift {
        parts.push("Shift".to_string());
    }
    if win {
        parts.push("Win".to_string());
    }
    if parts.is_empty() {
        return None;
    }

    let name = match key {
        egui::Key::Backtick => "Backquote",
        egui::Key::Equals => "Equal",
        egui::Key::OpenBracket => "BracketLeft",
        egui::Key::CloseBracket => "BracketRight",
        egui::Key::Plus => "NumpadAdd",
        _ => key.name(),
    };
    parts.push(name.to_string());

    let spec = parts.join("+");
    parse(&spec).is_ok().then_some(spec)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_aliases_and_keeps_numpad_digits_distinct() {
        let profiles = [Profile {
            name: "Desk".into(),
            hotkey: Some("Ctrl+Alt+1".into()),
            ..Profile::default()
        }];
        let alias = "option + CONTROL + Digit1";
        assert!(assignment(alias, None, &profiles)
            .unwrap_err()
            .to_string()
            .contains("Desk"));
        assert!(assignment(alias, Some(0), &profiles).unwrap().is_some());
        assert!(assignment("Ctrl+Alt+Numpad1", None, &profiles)
            .unwrap()
            .is_some());
        assert_eq!(parse("Win+B").unwrap(), parse("Super+B").unwrap());
        assert_eq!(
            parse("Ctrl+NumpadEnter").unwrap(),
            parse("Ctrl+Enter").unwrap()
        );
        assert_eq!(
            from_key_press(&egui::Modifiers::CTRL, false, egui::Key::Equals).as_deref(),
            Some("Ctrl+Equal")
        );
    }

    #[test]
    #[ignore = "requires an interactive Windows desktop with permission to register global shortcuts"]
    fn windows_probe_reports_an_occupied_shortcut_and_releases_a_free_one() {
        let mut hotkeys = Hotkeys::new().unwrap();
        let other = GlobalHotKeyManager::new().unwrap();
        let (spec, key) = ["Ctrl+Alt+Shift+9", "Ctrl+Alt+Shift+8", "Ctrl+Alt+Shift+7"]
            .into_iter()
            .find_map(|spec| {
                let key = parse(spec).unwrap();
                other.register(key).ok().map(|()| (spec, key))
            })
            .expect("at least one test shortcut must be available");
        assert!(hotkeys
            .probe(key)
            .unwrap_err()
            .to_string()
            .contains("already in use"));
        other.unregister(key).unwrap();
        hotkeys.probe(key).unwrap();
        other.register(key).unwrap();
        other.unregister(key).unwrap();

        assert!(hotkeys.reserve(key).unwrap());
        hotkeys.sync(&[Profile {
            hotkey: Some(spec.into()),
            ..Profile::default()
        }]);
        assert_eq!(hotkeys.profile_index(key.id()), Some(0));
        assert!(!hotkeys.reserve(key).unwrap());
        hotkeys.sync(&[]);
        other.register(key).unwrap();
        other.unregister(key).unwrap();
    }
}
