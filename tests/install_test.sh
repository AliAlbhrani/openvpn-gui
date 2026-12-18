#!/usr/bin/env bash
# Tests for install.sh: distro detection, apt codename, dry runs. Run from anywhere.
set -u
cd "$(dirname "$0")/.." || exit 1
fail=0
check() {
    if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1: expected '$3', got '$2'"; fail=1; fi
}
lib() { # lib <fixture> <function>
    INSTALL_SH_LIB=1 OS_RELEASE="tests/install/$1.os-release" bash -c ". ./install.sh; $2"
}

for d in ubuntu linuxmint debian; do check "family $d" "$(lib "$d" detect_family)" apt; done
check "family fedora" "$(lib fedora detect_family)" dnf
for d in arch cachyos; do check "family $d" "$(lib "$d" detect_family)" pacman; done
check "family opensuse" "$(lib opensuse detect_family)" unknown

check mint_uses_ubuntu_codename "$(lib linuxmint apt_codename)" noble
check lmde_uses_debian_codename "$(lib lmde apt_codename)" bookworm
check "family lmde" "$(lib lmde detect_family)" apt
check debian_codename "$(lib debian apt_codename)" bookworm

home=$(mktemp -d)
out=$(env -u XDG_CONFIG_HOME DRY_RUN=1 HOME="$home" OS_RELEASE=tests/install/fedora.os-release bash ./install.sh 2>&1)
check "dry run install exits 0" "$?" 0
check "dry run install prints no shell errors" "$(grep -c 'unbound variable' <<<"$out" | tr -d ' ')" 0
check "fedora dry run uses dnf" "$(grep -c 'dnf install' <<<"$out" | tr -d ' ' | sed 's/^[1-9][0-9]*$/yes/')" yes
check "dry run installs nothing" "$(find "$home" -type f | wc -l | tr -d ' ')" 0

out=$(env -u XDG_CONFIG_HOME DRY_RUN=1 HOME="$home" OS_RELEASE=tests/install/fedora.os-release bash ./install.sh --uninstall 2>&1)
check "dry run uninstall exits 0" "$?" 0
for f in ".local/bin/openvpn-gui" ".local/share/applications/io.github.AliAlbhrani.OpenVPN3GUI.desktop" \
    ".local/share/icons/hicolor/scalable/apps/io.github.AliAlbhrani.OpenVPN3GUI.svg" \
    ".config/autostart/io.github.AliAlbhrani.OpenVPN3GUI.desktop"; do
    check "uninstall lists $f" "$(grep -c "$home/$f" <<<"$out" | tr -d ' ')" 1
done

out=$(env -u XDG_CONFIG_HOME DRY_RUN=1 HOME="$home" OS_RELEASE=tests/install/opensuse.os-release bash ./install.sh 2>&1)
check "unknown distro suggests --from-source" "$(grep -c -- '--from-source' <<<"$out" | tr -d ' ' | sed 's/^[1-9][0-9]*$/yes/')" yes

for d in ubuntu2204 linuxmint21; do
    out=$(env -u XDG_CONFIG_HOME DRY_RUN=1 HOME="$home" OS_RELEASE="tests/install/$d.os-release" bash ./install.sh 2>&1)
    check "$d refused" "$?" 1
    check "$d says why" "$(grep -c 'Ubuntu 24.04' <<<"$out" | tr -d ' ')" 1
done

check "old cargo rejected" "$(INSTALL_SH_LIB=1 bash -c '. ./install.sh; cargo_new_enough "cargo 1.75.0 (1d8b05cdd 2023-11-20)" && echo yes || echo no')" no
check "new cargo accepted" "$(INSTALL_SH_LIB=1 bash -c '. ./install.sh; cargo_new_enough "cargo 1.100.1 (3acc79c0c 2026-11-05)" && echo yes || echo no')" yes
check "minimum cargo accepted" "$(INSTALL_SH_LIB=1 bash -c '. ./install.sh; cargo_new_enough "cargo 1.88.0" && echo yes || echo no')" yes

check "help works when piped" "$(bash -s -- --help < install.sh 2>&1 | grep -c -- '--from-source')" 1

rm -rf "$home"
exit $fail
