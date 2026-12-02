//! The user's settings, read from wat's config file.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The user's settings. Keys missing from the config file keep their defaults.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// Whether the app looks for a newer release of wat, at launch and then daily, and offers it
    /// (ADR 0004). CLI calls never look.
    pub check_for_updates: bool,
    /// The shade of the menu bar icon on Linux, where the panel doesn't tint it. macOS always tints
    /// its icon to fit the menu bar, so it ignores this.
    pub menu_bar_icon: MenuBarIcon,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { check_for_updates: true, menu_bar_icon: MenuBarIcon::default() }
    }
}

/// The shade of the menu bar icon on Linux. Nothing tells wat the panel's colour, so the user picks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MenuBarIcon {
    /// White, for a dark panel such as Ubuntu's.
    #[default]
    Light,
    /// Black, for a light panel.
    Dark,
}

/// Why the config file couldn't be read.
#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    #[error("can't read {path}: {source}")]
    Read { path: PathBuf, source: std::io::Error },
    #[error("{path} is not a valid wat config: {source}")]
    Parse { path: PathBuf, source: Box<toml::de::Error> },
}

impl Settings {
    /// The config file: `WAT_CONFIG`, else `config.toml` in the platform's config dir
    /// (`~/.config/wat` on Linux, `~/Library/Application Support/wat` on macOS).
    pub fn file_from_env() -> PathBuf {
        std::env::var_os("WAT_CONFIG")
            .map(PathBuf::from)
            .unwrap_or_else(|| dirs::config_dir().unwrap_or_else(std::env::temp_dir).join("wat").join("config.toml"))
    }

    /// Reads the settings from the TOML file at `path`; defaults when there is no such file.
    pub fn load(path: &Path) -> Result<Settings, SettingsError> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Settings::default()),
            Err(source) => return Err(SettingsError::Read { path: path.to_owned(), source }),
        };
        toml::from_str(&text).map_err(|source| SettingsError::Parse { path: path.to_owned(), source: Box::new(source) })
    }
}
