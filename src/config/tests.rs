use super::storage::select_folder_at;
use super::*;

fn panel(id: &str, x: i32, hz: u32) -> Monitor {
    let mut monitor = Monitor::for_test(
        id,
        Geometry {
            x,
            y: 0,
            width: 2560,
            height: 1440,
        },
        true,
    );
    monitor.refresh_hz = Some(hz);
    monitor
}

fn saved(monitors: &[Monitor]) -> Profile {
    Profile {
        monitors: monitors.iter().map(ProfileMonitor::from_monitor).collect(),
        ..Default::default()
    }
}

#[test]
fn current_profile_respects_refresh_even_when_the_first_profile_has_the_same_displays() {
    let live = [
        panel("left", -2560, 165),
        panel("main", 0, 280),
        panel("right", 2560, 144),
    ];
    let fast = saved(&live);
    let mut slow = fast.clone();
    slow.monitors[1].refresh_hz = Some(60);
    assert!(fast.matches_current(&live));
    assert!(!slow.matches_current(&live));
    let mut custom = live.clone();
    custom[1].refresh_hz = Some(120);
    assert!(!fast.matches_current(&custom));
    assert!(!slow.matches_current(&custom));
}

#[test]
fn current_profile_respects_resolution_positions_and_primary() {
    let live = [panel("main", 0, 280), panel("right", 2560, 144)];
    let mut profile = saved(&live);
    profile.monitors[1].y = Some(360);
    assert!(!profile.matches_current(&live));
    profile.monitors[1].y = Some(0);
    profile.monitors[1].width = Some(1920);
    assert!(!profile.matches_current(&live));
    profile.monitors[1].width = Some(2560);
    profile.monitors[0].x = Some(-2560);
    profile.monitors[1].x = Some(0);
    assert!(!profile.matches_current(&live));
}

#[test]
fn an_empty_profile_is_never_current() {
    assert!(!Profile::default().matches_current(&[]));
}

#[test]
#[ignore = "requires an interactive Windows desktop with an active display"]
fn live_capture_matches_only_its_own_refresh_rate_without_applying_anything() {
    let live = display::enumerate_for_restore().expect("read the active Windows desktop");
    let active: Vec<_> = live.iter().filter(|m| m.active).cloned().collect();
    let actual = saved(&active);
    let mut other = actual.clone();
    let primary = other
        .monitors
        .iter_mut()
        .find(|m| m.x == Some(0) && m.y == Some(0))
        .expect("primary monitor");
    let hz = primary.refresh_hz.expect("primary refresh rate");
    primary.refresh_hz = Some(if hz == 60 { 120 } else { 60 });
    println!("{} active displays, primary {hz} Hz", active.len());
    let mut config = Config {
        profiles: vec![other, actual],
        ..Default::default()
    };
    assert_eq!(config.profile_match(&live), ProfileMatch::Current(1));
    config.profiles.reverse();
    assert_eq!(config.profile_match(&live), ProfileMatch::Current(0));
}

#[test]
fn matching_and_restoring_are_independent_of_list_order() {
    for mut live in [
        vec![panel("main", 0, 280)],
        vec![
            panel("left", -2560, 165),
            panel("main", 0, 280),
            panel("right", 2560, 144),
        ],
    ] {
        let main = live.len() / 2;
        let fast = saved(&live);
        let mut slow = fast.clone();
        slow.monitors[main].refresh_hz = Some(60);
        let mut config = Config {
            profiles: vec![slow, fast],
            ..Default::default()
        };
        for fast_index in [1, 0] {
            live[main].refresh_hz = Some(280);
            assert_eq!(
                config.profile_match(&live),
                ProfileMatch::Current(fast_index)
            );
            live[main].refresh_hz = Some(60);
            assert_eq!(
                config.profile_match(&live),
                ProfileMatch::Current(1 - fast_index)
            );
            live[main].refresh_hz = Some(120);
            assert_eq!(config.profile_match(&live), ProfileMatch::None);
            config.profiles.reverse();
        }
        config.profiles.remove(0);
        assert_eq!(config.profile_match(&live), ProfileMatch::Restore(0));
    }
}

#[test]
fn position_only_variants_and_overlapping_profiles_never_pick_the_first_match() {
    let live = [panel("main", 0, 280), panel("right", 2560, 144)];
    let mut config = Config {
        profiles: vec![saved(&live), saved(&live)],
        ..Default::default()
    };
    config.profiles[0].monitors[1].y = Some(360);
    assert_eq!(config.profile_match(&live), ProfileMatch::Current(1));
    config.profiles[0].monitors[1].y = Some(0);
    assert_eq!(config.profile_match(&live), ProfileMatch::Multiple);
    config.profiles[0].monitors[1].refresh_hz = None;
    assert_eq!(config.profile_match(&live), ProfileMatch::Multiple);
    config.profiles[1].monitors[1].refresh_hz = Some(60);
    assert_eq!(config.profile_match(&live), ProfileMatch::Current(0));
}

#[test]
fn restore_requires_the_same_active_set_and_readable_requested_modes() {
    let mut live = [panel("main", 0, 280), panel("right", 2560, 144)];
    let mut config = Config {
        profiles: vec![saved(&live[..1])],
        ..Default::default()
    };
    live[0].refresh_hz = Some(60);
    assert_eq!(config.profile_match(&live), ProfileMatch::None);
    live[1].active = false;
    assert_eq!(config.profile_match(&live), ProfileMatch::Restore(0));
    live[0].refresh_hz = None;
    assert_eq!(config.profile_match(&live), ProfileMatch::None);
    live[0].refresh_hz = Some(60);
    live[0].geometry = None;
    assert_eq!(config.profile_match(&live), ProfileMatch::None);
    live[0].geometry = live[0].db_geometry;
    config.profiles[0].monitors[0].hdr = Some(true);
    assert_eq!(config.profile_match(&live), ProfileMatch::None);
    config.profiles[0].monitors[0].hdr = None;
    live[0].active = false;
    live[1].active = true;
    assert_eq!(config.profile_match(&live), ProfileMatch::None);
}

#[test]
fn automatic_update_checks_default_on_and_respect_a_saved_opt_out() {
    let existing: Config = toml::from_str("[settings]\nshow_hotkey_hints = false").unwrap();
    assert!(existing.settings.check_updates_automatically);

    let mut opted_out = existing;
    opted_out.settings.check_updates_automatically = false;
    let saved = toml::to_string(&opted_out).unwrap();
    let reloaded: Config = toml::from_str(&saved).unwrap();
    assert!(!reloaded.settings.check_updates_automatically);
}

#[test]
fn heals_driver_reinstall_only_for_an_unambiguous_monitor() {
    let old = r"\\?\DISPLAY#MSI3CF1#5&225d6f95&0&UID184576#{guid}";
    let new = r"\\?\DISPLAY#MSI3CF1#5&225d6f95&1&UID184576#{guid}";
    let second = r"\\?\DISPLAY#MSI3CF1#5&225d6f95&2&UID184576#{guid}";
    let other_port = r"\\?\DISPLAY#MSI3CF1#5&225d6f95&1&UID184577#{guid}";
    let other_model = r"\\?\DISPLAY#MSI3CF2#5&225d6f95&1&UID184576#{guid}";
    let geometry = Geometry {
        x: 0,
        y: 0,
        width: 2560,
        height: 1440,
    };
    let monitor = |id| Monitor::for_test(id, geometry, false);
    let mut profile = Profile {
        monitors: vec![ProfileMonitor {
            id: old.into(),
            x: Some(geometry.x),
            y: Some(geometry.y),
            width: Some(geometry.width),
            height: Some(geometry.height),
            refresh_hz: Some(280),
            hdr: Some(true),
            ..Default::default()
        }],
        ..Default::default()
    };

    assert!(!profile.heal_ids(&[monitor(other_port), monitor(other_model)]));
    assert!(!profile.heal_ids(&[monitor(new), monitor(second)]));
    let mut conflicting = profile.clone();
    conflicting
        .monitors
        .push(ProfileMonitor::from_monitor(&monitor(new)));
    assert!(!conflicting.heal_ids(&[monitor(new)]));
    assert_eq!(conflicting.monitors[0].id, old);

    assert!(profile.heal_ids(&[monitor(other_port), monitor(new)]));
    assert_eq!(profile.monitors[0].id, new);
    assert_eq!(profile.monitors[0].geometry(), Some(geometry));
    assert_eq!(profile.monitors[0].refresh_hz, Some(280));
    assert_eq!(profile.monitors[0].hdr, Some(true));
}

#[test]
fn switching_folder_preserves_existing_profiles_and_rejects_invalid_files() {
    let root = std::env::temp_dir().join(format!(
        "displaywizard-folder-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let first = root.join("first");
    let second = root.join("second");
    let state = root.join("state");
    std::fs::create_dir_all(&first).unwrap();
    std::fs::create_dir_all(&second).unwrap();
    let mut original = Config::default();
    original.profiles.push(Profile {
        name: "Desk".into(),
        ..Default::default()
    });
    select_folder_at(&state, &first, &original, false).unwrap();
    let found = select_folder_at(&state, &first, &Config::default(), true).unwrap();
    assert!(found.find("Desk").is_some());
    assert!(select_folder_at(&state, &first, &Config::default(), false).is_err());
    assert!(Config::load_from(&first.join("config.toml"))
        .unwrap()
        .find("Desk")
        .is_some());
    std::fs::write(second.join("config.toml"), "[broken").unwrap();
    assert!(select_folder_at(&state, &second, &original, true).is_err());
    assert_eq!(
        std::fs::read_to_string(state.join("config-folder.txt")).unwrap(),
        first.to_str().unwrap()
    );
    std::fs::remove_dir_all(&root).unwrap();
}

/// A profile with everything set has to survive a round trip through TOML. Guards against
/// the classic "values must be emitted before tables" trap: serde emits struct fields in
/// declaration order, and TOML rejects a scalar that follows a table.
#[test]
fn full_config_round_trips() {
    let config = Config {
        settings: Settings::default(),
        profiles: vec![Profile {
            name: "Desk".into(),
            hotkey: Some("Ctrl+Alt+1".into()),
            monitors: vec![ProfileMonitor {
                id: r"\\?\DISPLAY#ABC1234#5&1&0&UID4353#{guid}".into(),
                label: Some("OMEN 27q".into()),
                x: Some(0),
                y: Some(0),
                width: Some(2560),
                height: Some(1440),
                refresh_hz: Some(120),
                hdr: Some(true),
            }],
        }],
        known_monitors: vec![KnownMonitor {
            id: r"\\?\DISPLAY#ABC1234#5&1&0&UID4353#{guid}".into(),
            label: "OMEN 27q".into(),
            x: Some(0),
            y: Some(0),
            width: Some(2560),
            height: Some(1440),
        }],
    };

    let text = toml::to_string_pretty(&config).expect("serialising must not fail");
    let parsed: Config = toml::from_str(&text).expect("and it must parse back");
    assert_eq!(parsed.profiles.len(), 1);
    assert_eq!(parsed.profiles[0].hotkey.as_deref(), Some("Ctrl+Alt+1"));
    assert_eq!(parsed.profiles[0].monitors[0].refresh_hz, Some(120));
    assert_eq!(parsed.profiles[0].monitors[0].hdr, Some(true));
}
