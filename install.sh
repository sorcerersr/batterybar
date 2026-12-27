#!/bin/sh
# Install the latest BatteryBar release for x86_64 Linux.
#
# Downloads the binary and its published checksum from the GitHub
# release page, verifies the checksum, and installs the binary to
# $INSTALL_DIR, $XDG_BIN_HOME, or $HOME/.local/bin (in that order),
# along with a desktop entry in $XDG_DATA_HOME/applications (or
# $HOME/.local/share/applications) so it can be enabled as a startup
# application from Cosmic Settings.
set -eu

ASSET="batterybar-x86_64-unknown-linux-gnu"
BASE_URL="https://github.com/sorcerersr/batterybar/releases/latest/download"

err() {
    printf 'batterybar: %s\n' "$*" >&2
    exit 1
}

command -v curl >/dev/null 2>&1 || err "curl is required but not found on PATH"
command -v sha256sum >/dev/null 2>&1 ||
    err "sha256sum is required but not found on PATH"

arch=$(uname -m) || err "uname is required but not found on PATH"
case "$arch" in
    x86_64 | amd64) ;;
    *)
        err "unsupported architecture: $arch (only x86_64 builds are published)"
        ;;
esac

if [ -n "${INSTALL_DIR:-}" ]; then
    dest="$INSTALL_DIR"
elif [ -n "${XDG_BIN_HOME:-}" ]; then
    dest="$XDG_BIN_HOME"
elif [ -n "${HOME:-}" ]; then
    dest="$HOME/.local/bin"
else
    err "cannot determine install directory: set INSTALL_DIR, XDG_BIN_HOME, or HOME"
fi
if [ "$dest" != "/" ]; then
    dest=${dest%/}
fi

# Resolve the XDG data directory for the desktop entry before any
# download or directory creation. Only absolute $XDG_DATA_HOME
# values are valid; relative values are ignored per the XDG Base
# Directory specification.
case "${XDG_DATA_HOME:-}" in
    /*)
        data_home="$XDG_DATA_HOME"
        ;;
    *)
        case "${HOME:-}" in
            /*)
                data_home="$HOME/.local/share"
                ;;
            *)
                err "cannot determine data directory: set XDG_DATA_HOME to an absolute path or HOME to an absolute path"
                ;;
        esac
        ;;
esac
if [ "$data_home" != "/" ]; then
    data_home=${data_home%/}
fi
apps_dir="$data_home/applications"

mkdir -p -- "$dest" || err "failed to create install directory $dest"
# Canonicalize to an absolute path: the verification step cds into the
# staging directory, and relative $dest paths must not break afterwards.
dest=$(CDPATH='' cd -- "$dest" && pwd) || err "failed to resolve install directory $dest"

# Stage inside $dest so the final mv is a same-filesystem, atomic rename.
tmpdir=$(mktemp -d "$dest/.batterybar-install.XXXXXX") ||
    err "failed to create temporary directory in $dest"
trap 'rm -rf "$tmpdir"' EXIT
trap 'rm -rf "$tmpdir"; exit 130' INT
trap 'rm -rf "$tmpdir"; exit 143' TERM
trap 'rm -rf "$tmpdir"; exit 129' HUP

curl -fSL --proto '=https' --proto-redir '=https' --tlsv1.2 \
    -o "$tmpdir/$ASSET" "$BASE_URL/$ASSET" ||
    err "failed to download $BASE_URL/$ASSET"
curl -fSL --proto '=https' --proto-redir '=https' --tlsv1.2 \
    -o "$tmpdir/$ASSET.sha256" "$BASE_URL/$ASSET.sha256" ||
    err "failed to download $BASE_URL/$ASSET.sha256"

cd "$tmpdir" || err "failed to enter temporary directory $tmpdir"
if ! sha256sum --strict -c "$ASSET.sha256"; then
    err "checksum verification failed for $ASSET; refusing to install"
fi
chmod +x "$tmpdir/$ASSET" || err "failed to make $ASSET executable"

# Install the desktop entry before the binary, so a failure here
# leaves any previous install untouched. The entry is generated in
# the staging directory (cleaned up by the trap) and moved into
# place, replacing any previous entry. The binary-directory guard
# also runs here, before any install step.
if [ -d "$dest/batterybar" ]; then
    err "refusing to overwrite directory $dest/batterybar"
fi
mkdir -p -- "$apps_dir" || err "failed to create applications directory $apps_dir"
if [ -d "$apps_dir/batterybar.desktop" ]; then
    err "refusing to overwrite directory $apps_dir/batterybar.desktop"
fi
# Quote the Exec value and escape backslashes and double quotes,
# so install paths containing spaces launch correctly. Double %
# as well, so field codes in the path are treated as literal text.
escaped_dest=$(printf '%s' "$dest" | sed 's/[\\"]/\\&/g; s/%/%%/g') ||
    err "failed to escape install directory for desktop entry"
cat > "$tmpdir/batterybar.desktop" <<EOF || err "failed to generate desktop entry"
[Desktop Entry]
Type=Application
Name=BatteryBar
Comment=Battery percentage bar over fullscreen applications
Exec="$escaped_dest/batterybar"
Terminal=false
Categories=Utility;
EOF
mv "$tmpdir/batterybar.desktop" "$apps_dir/batterybar.desktop" ||
    err "failed to install desktop entry to $apps_dir/batterybar.desktop"

mv "$tmpdir/$ASSET" "$dest/batterybar" ||
    err "failed to install batterybar to $dest/batterybar"
if [ -d "$dest/batterybar" ] || [ ! -x "$dest/batterybar" ]; then
    err "install did not produce an executable $dest/batterybar"
fi

case ":${PATH:-}:" in
    *":$dest:"*) ;;
    *)
        # shellcheck disable=SC2016 # $PATH is literal text in the hint, not an expansion
        printf 'batterybar: warning: %s is not on PATH; add it with: export PATH="%s:$PATH"\n' \
            "$dest" "$dest" >&2
        ;;
esac

printf 'Installed batterybar to %s/batterybar\n' "$dest"
printf 'Installed desktop entry to %s/batterybar.desktop\n' "$apps_dir"
printf 'Enable autostart in Cosmic Settings under Applications > Startup applications.\n'
printf 'BatteryBar creates the default config on first run.\n'
