#!/bin/sh
# Install the latest BatteryBar release for x86_64 Linux.
#
# Downloads the binary and its published checksum from the GitHub
# release page, verifies the checksum, and installs the binary to
# $INSTALL_DIR, $XDG_BIN_HOME, or $HOME/.local/bin (in that order).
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
if [ -d "$dest/batterybar" ]; then
    err "refusing to overwrite directory $dest/batterybar"
fi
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
printf 'BatteryBar creates the default config on first run.\n'
