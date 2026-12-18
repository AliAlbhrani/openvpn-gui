mod autostart;
mod consts;
mod controller;
mod settings;
mod stats;
mod tray;
mod ui;
mod version;
mod vpn;

use adw::prelude::*;
use gtk::glib;

fn main() -> glib::ExitCode {
    let hidden = std::env::args().skip(1).any(|a| a == "--hidden");
    let app = adw::Application::builder().application_id(consts::APP_ID).build();
    app.connect_activate(move |app| {
        if let Some(w) = app.windows().first() {
            w.present();
            return;
        }
        // Keep running while the window is hidden in the tray.
        std::mem::forget(app.hold());
        let app = app.clone();
        glib::MainContext::default().spawn_local(async move { ui::start(&app, hidden).await });
    });
    // GApplication would reject our own flags, so it only sees the program name.
    app.run_with_args(&std::env::args().take(1).collect::<Vec<_>>())
}
