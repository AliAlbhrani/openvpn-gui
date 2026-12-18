use adw::prelude::*;

use crate::consts::MIN_OPENVPN3;
use crate::vpn::VpnError;

pub const INSTALL_URL: &str = "https://community.openvpn.net/openvpn/wiki/OpenVPN3Linux";

/// Full-window page shown when openvpn3 is missing or too old.
pub fn page(err: &VpnError) -> gtk::Widget {
    let (title, description) = match err {
        VpnError::TooOld(found) => (
            "OpenVPN 3 needs an update".to_string(),
            format!(
                "This app needs OpenVPN 3 version {}.{} or newer, but {found} is installed.",
                MIN_OPENVPN3.0, MIN_OPENVPN3.1
            ),
        ),
        _ => (
            "OpenVPN 3 is not installed".to_string(),
            "This app needs OpenVPN 3 to connect. Install it, then open this app again.".to_string(),
        ),
    };
    let button = gtk::Button::builder()
        .label("How to install OpenVPN 3")
        .halign(gtk::Align::Center)
        .css_classes(["suggested-action", "pill"])
        .build();
    button.connect_clicked(|_| {
        let _ = gtk::gio::AppInfo::launch_default_for_uri(INSTALL_URL, None::<&gtk::gio::AppLaunchContext>);
    });
    adw::StatusPage::builder()
        .icon_name("network-vpn-disconnected-symbolic")
        .title(title)
        .description(description)
        .child(&button)
        .vexpand(true)
        .build()
        .upcast()
}
