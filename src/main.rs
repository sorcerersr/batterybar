mod app;
mod battery;
mod config;
mod render;

use std::process::ExitCode;

const HELP: &str = "batterybar — battery percentage bar over fullscreen apps on Wayland (Cosmic)

Usage:
    batterybar [--help]

Config: $XDG_CONFIG_HOME/batterybar/config.toml (created with defaults on
first run). Restart batterybar after editing it.

    position = \"top\" | \"bottom\"   # edge of the screen
    height = 4                     # logical pixels
    battery_path = \"/sys/class/power_supply/BAT0/capacity\"  # optional
";

fn main() -> ExitCode {
    let raw: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let args: Vec<&str> = raw.iter().filter_map(|arg| arg.to_str()).collect();
    if args.len() != raw.len() {
        eprintln!("batterybar: unknown argument; try --help");
        return ExitCode::from(2);
    }
    if args.len() == 1 && (args[0] == "--help" || args[0] == "-h") {
        print!("{HELP}");
        return ExitCode::SUCCESS;
    }
    if !args.is_empty() {
        eprintln!("batterybar: unknown argument; try --help");
        return ExitCode::from(2);
    }

    let Some(path) = config::config_path() else {
        eprintln!("batterybar: cannot determine XDG config directory");
        return ExitCode::FAILURE;
    };
    let config = config::load_or_create(&path);

    if let Err(err) = app::run(config) {
        eprintln!("batterybar: {err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::fs;
    use std::path::PathBuf;

    pub(crate) fn unique_temp_dir(prefix: &str, name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("batterybar-{prefix}-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }
}
