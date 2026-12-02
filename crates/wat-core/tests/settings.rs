//! Seam A: the user's settings, read from a throwaway config file.

use wat_core::{MenuBarIcon, Settings, SettingsError};
use wat_testkit::TestDirs;

#[test]
fn without_a_config_file_wat_checks_for_updates() {
    let dirs = TestDirs::new();

    let settings = Settings::load(&dirs.config()).unwrap();

    assert!(settings.check_for_updates);
}

#[test]
fn the_update_check_can_be_turned_off() {
    let dirs = TestDirs::new();
    std::fs::write(dirs.config(), "check_for_updates = false\n").unwrap();

    let settings = Settings::load(&dirs.config()).unwrap();

    assert!(!settings.check_for_updates);
}

#[test]
fn an_unknown_key_is_an_error_naming_the_file() {
    let dirs = TestDirs::new();
    std::fs::write(dirs.config(), "check_for_update = false\n").unwrap();

    let error = Settings::load(&dirs.config()).unwrap_err();

    assert!(matches!(error, SettingsError::Parse { .. }), "{error:?}");
    assert!(error.to_string().contains("config.toml"), "{error}");
}

#[test]
fn without_a_config_file_the_menu_bar_icon_is_light() {
    let dirs = TestDirs::new();

    let settings = Settings::load(&dirs.config()).unwrap();

    assert_eq!(settings.menu_bar_icon, MenuBarIcon::Light);
}

#[test]
fn the_menu_bar_icon_can_be_dark_for_a_light_panel() {
    let dirs = TestDirs::new();
    std::fs::write(dirs.config(), "menu_bar_icon = \"dark\"\n").unwrap();

    let settings = Settings::load(&dirs.config()).unwrap();

    assert_eq!(settings.menu_bar_icon, MenuBarIcon::Dark);
}

#[test]
fn an_unknown_menu_bar_icon_is_an_error_naming_the_file() {
    let dirs = TestDirs::new();
    std::fs::write(dirs.config(), "menu_bar_icon = \"black\"\n").unwrap();

    let error = Settings::load(&dirs.config()).unwrap_err();

    assert!(error.to_string().contains("config.toml"), "{error}");
}
