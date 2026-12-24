# BatteryBar

BatteryBar is a thin battery-percentage bar that stays visible over fullscreen applications on Wayland. It requires a Wayland compositor with `zwlr_layer_shell_v1` `Overlay` support (tested on Cosmic).

## Installation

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
