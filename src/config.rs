//! Configuration loading for batterybar.
//!
//! The config lives at `$XDG_CONFIG_HOME/batterybar/config.toml`
//! (falling back to `~/.config/batterybar/config.toml`) and is created
//! with defaults on first run. Changes take effect only after a restart.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

/// Edge of the screen the bar is anchored to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Position {
    Top,
    Bottom,
}

/// Runtime configuration, deserialized from TOML.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Config {
    /// Edge the bar is anchored to. Defaults to [`Position::Top`].
    #[serde(default = "default_position")]
    pub position: Position,
    /// Bar height in logical pixels. Defaults to `4`; must be greater than zero.
    #[serde(default = "default_height")]
    pub height: u32,
    /// Explicit sysfs `capacity` path. `None` auto-detects the first `BAT*`.
    #[serde(default)]
    pub battery_path: Option<PathBuf>,
}

fn default_position() -> Position {
    Position::Top
}

fn default_height() -> u32 {
    4
}

impl Default for Config {
    fn default() -> Self {
        Self {
            position: default_position(),
            height: default_height(),
            battery_path: None,
        }
    }
}

/// TOML written when the config file does not exist yet.
pub const DEFAULT_CONFIG_TEXT: &str = "position = \"top\"\nheight = 4\n";

/// Resolves the config file path from the XDG config directory, if any.
pub fn config_path() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join("batterybar").join("config.toml"))
}

/// Loads the config at `path`, creating it with defaults when missing.
///
/// A missing file is created (including parent directories) and the
/// defaults are returned. An unreadable or malformed file warns on
/// stderr and falls back to the defaults instead of refusing to start.
/// A `height` of zero is treated as invalid.
pub fn load_or_create(path: &Path) -> Config {
    if !path.exists() {
        create_default(path);
        return Config::default();
    }
    match fs::read_to_string(path) {
        Ok(text) => match parse_config(&text) {
            Ok(config) => config,
            Err(err) => {
                eprintln!(
                    "batterybar: warning: invalid config {}: {err}; using defaults",
                    path.display()
                );
                Config::default()
            }
        },
        Err(err) => {
            eprintln!(
                "batterybar: warning: cannot read config {}: {err}; using defaults",
                path.display()
            );
            Config::default()
        }
    }
}

fn create_default(path: &Path) {
    if let Some(parent) = path.parent()
        && let Err(err) = fs::create_dir_all(parent)
    {
        eprintln!(
            "batterybar: warning: cannot create config directory {}: {err}",
            parent.display()
        );
        return;
    }
    if let Err(err) = fs::write(path, DEFAULT_CONFIG_TEXT) {
        eprintln!(
            "batterybar: warning: cannot create default config {}: {err}",
            path.display()
        );
    }
}

/// Parses and validates config TOML text.
pub fn parse_config(text: &str) -> Result<Config, String> {
    let config: Config = toml::from_str(text).map_err(|err| err.to_string())?;
    if config.height == 0 {
        return Err("height must be greater than zero".to_owned());
    }
    Ok(config)
}

impl fmt::Display for Position {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Top => f.write_str("top"),
            Self::Bottom => f.write_str("bottom"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_temp_dir(name: &str) -> PathBuf {
        crate::test_support::unique_temp_dir("test", name)
    }

    #[test]
    fn parse_full_config() {
        let config = parse_config(
            "position = \"bottom\"\nheight = 8\nbattery_path = \"/x/BAT1/capacity\"\n",
        )
        .expect("parse");
        assert_eq!(config.position, Position::Bottom);
        assert_eq!(config.height, 8);
        assert_eq!(config.battery_path, Some(PathBuf::from("/x/BAT1/capacity")));
    }

    #[test]
    fn missing_keys_use_defaults() {
        assert_eq!(parse_config("").expect("parse empty"), Config::default());
    }

    #[test]
    fn bad_position_is_rejected() {
        assert!(parse_config("position = \"left\"\n").is_err());
    }

    #[test]
    fn zero_height_is_rejected() {
        assert!(parse_config("height = 0\n").is_err());
    }

    #[test]
    fn malformed_toml_is_rejected() {
        assert!(parse_config("position = \n").is_err());
    }

    #[test]
    fn default_text_round_trips() {
        assert_eq!(
            parse_config(DEFAULT_CONFIG_TEXT).expect("parse default"),
            Config::default()
        );
    }

    #[test]
    fn load_or_create_creates_default_file() {
        let dir = unique_temp_dir("create");
        let path = dir.join("nested").join("batterybar").join("config.toml");
        assert_eq!(load_or_create(&path), Config::default());
        let written = fs::read_to_string(&path).expect("default file written");
        assert_eq!(written, DEFAULT_CONFIG_TEXT);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_or_create_reads_existing_file() {
        let dir = unique_temp_dir("existing");
        let path = dir.join("config.toml");
        fs::write(&path, "position = \"bottom\"\nheight = 12\n").expect("write config");
        let config = load_or_create(&path);
        assert_eq!(config.position, Position::Bottom);
        assert_eq!(config.height, 12);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_or_create_falls_back_on_malformed_file() {
        let dir = unique_temp_dir("malformed");
        let path = dir.join("config.toml");
        fs::write(&path, "height = 0\n").expect("write config");
        assert_eq!(load_or_create(&path), Config::default());
        let _ = fs::remove_dir_all(&dir);
    }
}
