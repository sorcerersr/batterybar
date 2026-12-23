//! Battery percentage reading from sysfs.
//!
//! Reads a plain integer percentage from a `capacity` file under
//! `/sys/class/power_supply/`, or from an explicitly configured path.
//! All failures are reported as [`BatteryError`] so the caller can hide
//! the bar and keep polling instead of crashing.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

/// Root of the power-supply sysfs directory.
pub const SYSFS_ROOT: &str = "/sys/class/power_supply";

/// Why a battery reading could not be obtained.
#[derive(Debug)]
pub enum BatteryError {
    /// The `capacity` file does not exist or could not be read.
    Unreadable(PathBuf, std::io::Error),
    /// The file contents were not a valid integer.
    InvalidValue(PathBuf, String),
    /// No `BAT*` entry with a `capacity` file was found under the root.
    NoBatteryFound(PathBuf),
}

impl fmt::Display for BatteryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable(path, err) => write!(f, "cannot read {}: {err}", path.display()),
            Self::InvalidValue(path, text) => {
                write!(f, "invalid battery value in {}: {text:?}", path.display())
            }
            Self::NoBatteryFound(root) => {
                write!(f, "no BAT* battery found under {}", root.display())
            }
        }
    }
}

impl std::error::Error for BatteryError {}

/// Parses a `capacity` file's contents into a percentage clamped to 0..=100.
pub fn parse_percentage(text: &str) -> Result<u8, String> {
    // i128 so absurdly large numeric values clamp to 100 instead of
    // being rejected as unparseable; a value too large even for i128
    // saturates by sign.
    let trimmed = text.trim();
    let value: i128 = match trimmed.parse() {
        Ok(value) => value,
        Err(_)
            if trimmed.len() > 1
                && trimmed.starts_with('-')
                && trimmed[1..].bytes().all(|b| b.is_ascii_digit()) =>
        {
            return Ok(0);
        }
        Err(_)
            if !trimmed.is_empty()
                && !trimmed.starts_with('-')
                && trimmed.bytes().all(|b| b.is_ascii_digit()) =>
        {
            return Ok(100);
        }
        Err(_) => return Err(trimmed.to_owned()),
    };
    Ok(value.clamp(0, 100) as u8)
}

/// Reads and parses the percentage at `path`.
pub fn read_percentage(path: &Path) -> Result<u8, BatteryError> {
    let text = fs::read_to_string(path)
        .map_err(|err| BatteryError::Unreadable(path.to_path_buf(), err))?;
    parse_percentage(&text).map_err(|bad| BatteryError::InvalidValue(path.to_path_buf(), bad))
}

/// Finds the `capacity` path of the first `BAT*` entry under `root`,
/// ordered by directory entry name (so `BAT0` wins over `BAT1`).
pub fn detect_battery_path(root: &Path) -> Option<PathBuf> {
    let mut entries: Vec<PathBuf> = fs::read_dir(root)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("BAT"))
                && path.join("capacity").is_file()
        })
        .collect();
    entries.sort();
    entries.into_iter().next().map(|dir| dir.join("capacity"))
}

/// Resolves the effective `capacity` path: the explicit one, or the
/// first auto-detected battery under `root`.
pub fn resolve_path(explicit: Option<&Path>, root: &Path) -> Result<PathBuf, BatteryError> {
    match explicit {
        Some(path) => Ok(path.to_path_buf()),
        None => detect_battery_path(root)
            .ok_or_else(|| BatteryError::NoBatteryFound(root.to_path_buf())),
    }
}

/// Reads the current battery percentage, using `explicit` when given
/// and auto-detection under [`SYSFS_ROOT`] otherwise.
pub fn read_percentage_auto(explicit: Option<&Path>) -> Result<u8, BatteryError> {
    let path = resolve_path(explicit, Path::new(SYSFS_ROOT))?;
    read_percentage(&path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_temp_dir(name: &str) -> PathBuf {
        crate::test_support::unique_temp_dir("battery", name)
    }

    fn write_capacity(dir: &Path, name: &str, value: &str) -> PathBuf {
        let battery = dir.join(name);
        fs::create_dir_all(&battery).expect("create battery dir");
        let path = battery.join("capacity");
        fs::write(&path, value).expect("write capacity");
        path
    }

    #[test]
    fn parses_plain_percentage() {
        assert_eq!(parse_percentage("66\n").expect("parse"), 66);
        assert_eq!(parse_percentage("  42 ").expect("parse"), 42);
    }

    #[test]
    fn clamps_huge_values_instead_of_rejecting() {
        assert_eq!(
            parse_percentage("99999999999999999999999").expect("parse"),
            100
        );
    }

    #[test]
    fn clamps_out_of_range_values() {
        assert_eq!(parse_percentage("150").expect("parse"), 100);
        assert_eq!(parse_percentage("-5").expect("parse"), 0);
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse_percentage("full").is_err());
        assert!(parse_percentage("").is_err());
    }

    #[test]
    fn read_percentage_reports_missing_file() {
        let err = read_percentage(Path::new("/nonexistent/BAT0/capacity")).expect_err("missing");
        assert!(matches!(err, BatteryError::Unreadable(..)));
    }

    #[test]
    fn detect_prefers_bat0_over_bat1() {
        let dir = unique_temp_dir("detect");
        write_capacity(&dir, "BAT1", "50");
        write_capacity(&dir, "BAT0", "80");
        assert_eq!(
            detect_battery_path(&dir),
            Some(dir.join("BAT0").join("capacity"))
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn detect_ignores_non_bat_entries() {
        let dir = unique_temp_dir("detect-ac");
        write_capacity(&dir, "AC", "100");
        assert_eq!(detect_battery_path(&dir), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_prefers_explicit_path() {
        let dir = unique_temp_dir("resolve");
        write_capacity(&dir, "BAT1", "70");
        let explicit = PathBuf::from("/custom/capacity");
        assert_eq!(
            resolve_path(Some(&explicit), &dir).expect("resolve"),
            explicit
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_reports_no_battery() {
        let dir = unique_temp_dir("resolve-none");
        assert!(matches!(
            resolve_path(None, &dir),
            Err(BatteryError::NoBatteryFound(_))
        ));
        let _ = fs::remove_dir_all(&dir);
    }
}
