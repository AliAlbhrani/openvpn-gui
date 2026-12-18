#!/usr/bin/env bash
# Installs the OpenVPN 3 GUI for the current user, plus OpenVPN 3 itself when it's missing.
#
#   install.sh                 download the prebuilt app (default)
#   install.sh --from-source   build it on this machine instead
#   install.sh --uninstall     remove the app (leaves OpenVPN 3 and your configurations)
#   install.sh --dry-run       print what would be done
#
# OpenVPN 3 install steps follow https://community.openvpn.net/openvpn/wiki/OpenVPN3Linux
set -euo pipefail

REPO="AliAlbhrani/openvpn-gui"
APP_ID="io.github.AliAlbhrani.OpenVPN3GUI"
BIN=openvpn-gui

OS_RELEASE="${OS_RELEASE:-/etc/os-release}"
DRY_RUN="${DRY_RUN:-0}"
BIN_PATH="$HOME/.local/bin/$BIN"
DESKTOP_PATH="$HOME/.local/share/applications/$APP_ID.desktop"
ICON_PATH="$HOME/.local/share/icons/hicolor/scalable/apps/$APP_ID.svg"
AUTOSTART_PATH="${XDG_CONFIG_HOME:-$HOME/.config}/autostart/$APP_ID.desktop"
RELEASE_URL="https://github.com/$REPO/releases/latest/download"
# Oldest Rust that builds the app (edition 2024 + let chains); matches rust-version in Cargo.toml.
MIN_RUST_MINOR=88
# Temporary directory removed on exit (global: an EXIT trap can't see a function's locals).
CLEANUP_DIR=""

say() { printf '==> %s\n' "$*"; }
die() {
    printf 'Error: %s\n' "$*" >&2
    exit 1
}
# Every command that changes the system goes through run, so --dry-run only prints it.
run() {
    if [ "$DRY_RUN" = 1 ]; then
        printf '+ %s\n' "$*"
    else
        "$@"
    fi
}

# Prints one field of os-release, e.g. `os_field ID`.
os_field() {
    (
        # shellcheck disable=SC1090
        . "$OS_RELEASE"
        eval "printf '%s' \"\${$1:-}\""
    )
}

# Prints apt, dnf, pacman or unknown.
detect_family() {
    local x
    for x in $(os_field ID) $(os_field ID_LIKE); do
        case "$x" in
        debian | ubuntu) echo apt && return ;;
        fedora) echo dnf && return ;;
        arch) echo pacman && return ;;
        esac
    done
    echo unknown
}

# Derivatives (Mint, Pop!_OS, LMDE, ...) have their own VERSION_CODENAME, but OpenVPN's
# repository only knows the Ubuntu or Debian release they're built on.
apt_codename() {
    local c
    c=$(os_field UBUNTU_CODENAME)
    [ -n "$c" ] || c=$(os_field DEBIAN_CODENAME)
    [ -n "$c" ] || c=$(os_field VERSION_CODENAME)
    echo "$c"
}

# The app needs GTK 4.8 and libadwaita 1.2, which these releases don't have.
check_release() {
    if [ "$1" = apt ]; then
        case "$(apt_codename)" in
        focal | jammy | buster | bullseye)
            die "This system is too old for the app. It needs Ubuntu 24.04, Linux Mint 22, Debian 12 or newer."
            ;;
        esac
    fi
}

# True if a `cargo --version` line is at least 1.$MIN_RUST_MINOR.
cargo_new_enough() {
    local minor
    minor=$(printf '%s' "$1" | sed -n 's/^cargo 1\.\([0-9]*\).*/\1/p')
    [ -n "$minor" ] && [ "$minor" -ge "$MIN_RUST_MINOR" ]
}

install_openvpn3() {
    if command -v openvpn3 >/dev/null 2>&1; then
        say "OpenVPN 3 is already installed"
        return
    fi
    say "Installing OpenVPN 3"
    case "$1" in
    apt)
        local codename
        codename=$(apt_codename)
        [ -n "$codename" ] || die "Couldn't tell which release this is, so OpenVPN 3 can't be installed automatically."
        run sudo apt-get install -y apt-transport-https curl
        run sudo mkdir -p /etc/apt/keyrings
        run sudo sh -c "curl -fsSL https://packages.openvpn.net/packages-repo.gpg > /etc/apt/keyrings/openvpn.asc"
        run sudo sh -c "echo 'deb [signed-by=/etc/apt/keyrings/openvpn.asc] https://packages.openvpn.net/openvpn3/debian $codename main' > /etc/apt/sources.list.d/openvpn3.list"
        run sudo apt-get update
        run sudo apt-get install -y openvpn3-client
        ;;
    dnf)
        run sudo dnf install -y dnf-plugins-core
        run sudo dnf copr enable -y dsommers/openvpn3
        run sudo dnf install -y openvpn3-client
        ;;
    pacman)
        local helper
        for helper in paru yay; do
            if command -v "$helper" >/dev/null 2>&1; then
                run "$helper" -S --needed --noconfirm openvpn3
                return
            fi
        done
        die "OpenVPN 3 comes from the AUR (https://aur.archlinux.org/packages/openvpn3). Install it with your AUR helper, then run this script again."
        ;;
    esac
}

install_runtime_libs() {
    say "Installing GTK 4 and libadwaita"
    case "$1" in
    apt) run sudo apt-get install -y libgtk-4-1 libadwaita-1-0 curl ;;
    dnf) run sudo dnf install -y gtk4 libadwaita curl ;;
    pacman) run sudo pacman -S --needed --noconfirm gtk4 libadwaita curl ;;
    esac
}

install_build_deps() {
    say "Installing build tools"
    case "$1" in
    apt) run sudo apt-get install -y build-essential pkg-config git curl libgtk-4-dev libadwaita-1-dev ;;
    dnf) run sudo dnf install -y gcc pkgconf-pkg-config git curl gtk4-devel libadwaita-devel ;;
    pacman) run sudo pacman -S --needed --noconfirm base-devel git curl gtk4 libadwaita ;;
    esac
    # Distro cargo is often too old for this app, so only trust a new enough one.
    local cargo
    cargo=$(PATH="$HOME/.cargo/bin:$PATH" command -v cargo || true)
    if [ -n "$cargo" ] && cargo_new_enough "$("$cargo" --version 2>/dev/null)"; then
        return
    fi
    if [ -x "$HOME/.cargo/bin/rustup" ]; then
        say "Updating Rust"
        run "$HOME/.cargo/bin/rustup" toolchain install stable --profile minimal
        run "$HOME/.cargo/bin/rustup" default stable
    else
        say "Installing Rust"
        run sh -c "curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal"
    fi
}

# Copies the binary, launcher entry and icon into place. $1 = binary, $2 = .desktop, $3 = icon.
place_files() {
    run install -Dm755 "$1" "$BIN_PATH"
    run install -Dm644 "$3" "$ICON_PATH"
    run mkdir -p "$(dirname "$DESKTOP_PATH")"
    # The launcher must work even when ~/.local/bin isn't on PATH.
    run sh -c "sed 's|^Exec=.*|Exec=\"$BIN_PATH\"|' '$2' > '$DESKTOP_PATH'"
    if [ "$DRY_RUN" != 1 ]; then
        update-desktop-database "$(dirname "$DESKTOP_PATH")" >/dev/null 2>&1 || true
        gtk-update-icon-cache -q "$HOME/.local/share/icons/hicolor" >/dev/null 2>&1 || true
    fi
}

install_prebuilt() {
    [ "$(uname -m)" = x86_64 ] || die "There's no prebuilt app for $(uname -m) yet. Run this script with --from-source instead."
    local tmp
    tmp=$(mktemp -d)
    CLEANUP_DIR=$tmp
    say "Downloading the app"
    local f
    for f in "$BIN-x86_64" "$APP_ID.desktop" "$APP_ID.svg" SHA256SUMS; do
        run curl -fsSL -o "$tmp/$f" "$RELEASE_URL/$f"
    done
    run sh -c "cd '$tmp' && sha256sum --quiet -c SHA256SUMS" || die "The download is damaged (checksum mismatch). Please try again."
    place_files "$tmp/$BIN-x86_64" "$tmp/$APP_ID.desktop" "$tmp/$APP_ID.svg"
}

install_from_source() {
    local src=""
    if [ -n "${BASH_SOURCE[0]:-}" ] && [ -f "$(dirname "${BASH_SOURCE[0]}")/Cargo.toml" ]; then
        src=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
    fi
    if [ -z "$src" ]; then
        src=$(mktemp -d)
        CLEANUP_DIR=$src
        say "Downloading the source"
        run git clone --depth 1 "https://github.com/$REPO.git" "$src"
    fi
    say "Building (this takes a few minutes)"
    run sh -c "cd '$src' && PATH=\"\$HOME/.cargo/bin:\$PATH\" cargo build --release --locked"
    place_files "$src/target/release/$BIN" "$src/data/$APP_ID.desktop" "$src/data/$APP_ID.svg"
}

uninstall() {
    say "Removing the app"
    local f
    for f in "$BIN_PATH" "$DESKTOP_PATH" "$ICON_PATH" "$AUTOSTART_PATH"; do
        run rm -f "$f"
    done
    say "Done. OpenVPN 3 and your configurations were left in place."
}

main() {
    local mode=prebuilt arg
    for arg in "$@"; do
        case "$arg" in
        --from-source) mode=source ;;
        --uninstall) mode=uninstall ;;
        --dry-run) DRY_RUN=1 ;;
        -h | --help)
            # Printed from here, not read from this file: with `curl | bash` there is no file.
            cat <<'EOF'
Installs the OpenVPN 3 GUI for the current user, plus OpenVPN 3 itself when it's missing.

  install.sh                 download the prebuilt app (default)
  install.sh --from-source   build it on this machine instead
  install.sh --uninstall     remove the app (leaves OpenVPN 3 and your configurations)
  install.sh --dry-run       print what would be done
EOF
            return
            ;;
        *) die "Unknown option: $arg (try --help)" ;;
        esac
    done
    if [ "$(id -u)" = 0 ] && [ "$DRY_RUN" != 1 ]; then
        die "Run this as your normal user. It asks for your password when it needs to install packages."
    fi
    if [ "$mode" = uninstall ]; then
        uninstall
        return
    fi

    trap 'if [ -n "$CLEANUP_DIR" ]; then rm -rf "$CLEANUP_DIR"; fi' EXIT
    local family
    family=$(detect_family)
    if [ "$family" = unknown ]; then
        die "This distribution isn't supported automatically. Install OpenVPN 3, GTK 4 and libadwaita yourself, then run this script with --from-source."
    fi
    check_release "$family"
    install_openvpn3 "$family"
    if [ "$mode" = source ]; then
        install_build_deps "$family"
        install_from_source
    else
        install_runtime_libs "$family"
        install_prebuilt
    fi
    say "Installed. Open \"OpenVPN 3\" from your app launcher."
}

if [ -z "${INSTALL_SH_LIB:-}" ]; then
    main "$@"
fi
