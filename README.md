# BatteryBar

BatteryBar is a thin battery-percentage bar that stays visible over fullscreen applications on Wayland. It requires a Wayland compositor with `zwlr_layer_shell_v1` `Overlay` support (tested on Cosmic).

## Installation

```sh
curl -fsSL https://raw.githubusercontent.com/sorcerersr/batterybar/main/install.sh | sh
```

Requires Linux `x86_64`, plus `curl` and `sha256sum`. The script downloads the latest release and installs it to `$INSTALL_DIR` if set, else `$XDG_BIN_HOME`, else `~/.local/bin`. The one-liner fetches `install.sh` from the `main` branch over HTTPS and runs it immediately — the script itself has no hash or signature check; its integrity rests on the HTTPS connection.

The script also installs a `batterybar.desktop` entry to `$XDG_DATA_HOME/applications/` (default `~/.local/share/applications/`). The entry is not enabled automatically; to start BatteryBar on login, enable it under Cosmic Settings → Applications → Startup applications.

### From source

Source-only; requires a Rust toolchain.

```sh
cargo build --release  # binary at target/release/batterybar
cargo install --path .
```

## Usage

```sh
batterybar
batterybar --help  # or -h
```

BatteryBar creates the default config on first run.

## Configuration

Config: `$XDG_CONFIG_HOME/batterybar/config.toml` (created with defaults on first run). Changes require a restart.

```toml
position = "top"  # "top" or "bottom"
height = 4
# battery_path = "/sys/class/power_supply/BAT0/capacity"
```

## License

This project is licensed under the MIT License. See [LICENSE](LICENSE) for details.
