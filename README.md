# OpenVPN 3 GUI

A small desktop app for [OpenVPN 3 Linux](https://community.openvpn.net/openvpn/wiki/OpenVPN3Linux):
import your `.ovpn` files, switch between servers in one click, and see the connection's live
speed and traffic. It lives in the system tray like other VPN apps.

- **Home**: your configurations. Click one to connect; click another to switch.
- **Browser sign-in**: servers that sign in through a web page open it in your browser.
- **Configurations**: import and remove `.ovpn` files.
- **Settings**: window size, text size, start on login.
- **Tray**: connect, switch or disconnect without opening the window. Quitting disconnects.

Not affiliated with OpenVPN Inc. This app is a front end for the `openvpn3` service that
OpenVPN 3 Linux installs; your configurations live in that service, so `openvpn3` in a
terminal sees the same ones.

## Install

Paste this into a terminal:

```sh
curl -fsSL https://github.com/AliAlbhrani/openvpn-gui/releases/latest/download/install.sh | bash
```

It installs OpenVPN 3 if you don't have it yet (it asks for your password for that), then
installs the app for your user. Open **OpenVPN 3** from your app launcher afterwards.

Supported: Debian 12+, Ubuntu 24.04+, Linux Mint 22+ and LMDE 6+, Fedora, Arch, CachyOS,
Omarchy, and other distributions based on these. (Ubuntu 22.04 and Mint 21 ship a GTK that's
too old for this app.)

Other options:

```sh
# Build the app on your machine instead of downloading it (any distro, any CPU)
curl -fsSL https://github.com/AliAlbhrani/openvpn-gui/releases/latest/download/install.sh | bash -s -- --from-source

# Remove the app (OpenVPN 3 and your configurations stay)
curl -fsSL https://github.com/AliAlbhrani/openvpn-gui/releases/latest/download/install.sh | bash -s -- --uninstall
```

## Using it

1. **Import a configuration.** On first start the Home page shows **Import configuration**.
   Pick the `.ovpn` file your VPN provider or company gave you and give it a name.
   More can be added later from the **Configurations** tab (the **+** button).
2. **Connect.** Click a configuration on Home. If the server signs in through a web page, it
   opens in your browser; finish signing in there and the app connects by itself. If it asks
   for a username and password, a dialog appears.
3. **Watch the connection.** Home shows the status, how long you've been connected, the current
   download and upload speed, and the total traffic.
4. **Switch or disconnect.** Click another configuration to switch to it (the current one is
   disconnected first), or press **Disconnect**.
5. **Close the window.** The app keeps running in the tray. Use **Quit** in the tray menu, or
   `Ctrl+Q`, to exit; quitting disconnects the VPN.

## Requirements

- Linux with GTK 4.8+ and libadwaita 1.2+ (the installer adds them if missing)
- OpenVPN 3 Linux v24 or newer (the installer adds it if missing)
- The prebuilt download is for x86_64; other CPUs (ARM) use `--from-source`

## Troubleshooting

- **"OpenVPN 3 isn't installed"**: run the install command above again, or install
  `openvpn3-client` from [OpenVPN's repositories](https://community.openvpn.net/openvpn/wiki/OpenVPN3Linux).
- **A configuration imports but fails to connect with a certificate error**: the `.ovpn` file
  refers to separate `ca`, `cert` or `key` files. Import it once from a terminal with
  `openvpn3 config-import --config file.ovpn --persistent` (run in the folder that holds those
  files); it bundles them in, and the app will list it.
- **The sign-in page didn't open**: press **Open sign-in page again** on Home.
- **Still connected after quitting?** Check with `openvpn3 sessions-list`, and disconnect with
  `openvpn3 session-manage --disconnect --config <name>`.

## Desktop notes

- **GNOME (Fedora, Debian)** shows no tray icons by default. Install the
  [AppIndicator extension](https://extensions.gnome.org/extension/615/appindicator-support/) to
  get the tray. Without it, closing the window minimizes the app instead.
- **Logging out**: the app disconnects when it's told to close (Quit, or the system stopping it
  at logout). Some desktops end the session without asking apps first; if the VPN is still
  connected when you log back in, the app picks it up and shows it, so you can disconnect it.
- **Hyprland**: to open the app as a small floating window, add a window rule:

  ```
  windowrule = float, class:^(io.github.AliAlbhrani.OpenVPN3GUI)$
  ```

## Development

```sh
cargo run                                   # needs GTK 4 and libadwaita development files
cargo test                                  # unit tests
cargo test -- --ignored real_openvpn3       # also talk to the openvpn3 service on this machine
bash tests/install_test.sh                  # install.sh tests
```

## License

[MIT](LICENSE)
