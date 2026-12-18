pub mod auth;
pub mod configs;
pub mod home;
pub mod missing;
pub mod settings_page;
pub mod style;

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use crate::consts::APP_NAME;
use crate::controller::{Controller, UiEvent};
use crate::settings::{self, Settings};
use crate::vpn::dbus::DbusVpn;
use crate::tray::{self, TrayAction};
use crate::vpn::{SessionStatus, VpnError};

pub type Ctl = Rc<Controller<DbusVpn>>;
type Listener = Box<dyn Fn(&UiEvent)>;

/// The main window and the pieces pages plug into.
pub struct Shell {
    pub window: adw::ApplicationWindow,
    pub toasts: adw::ToastOverlay,
    pub stack: adw::ViewStack,
    pub content: gtk::Box,
    listeners: RefCell<Vec<Listener>>,
}

impl Shell {
    pub fn toast(&self, msg: &str) {
        self.toasts.add_toast(adw::Toast::new(msg));
    }

    /// Calls `f` for every controller event.
    pub fn subscribe(&self, f: impl Fn(&UiEvent) + 'static) {
        self.listeners.borrow_mut().push(Box::new(f));
    }

    /// Replaces everything below the header with the "OpenVPN 3 missing / too old" page.
    pub fn show_missing(&self, err: &VpnError) {
        while let Some(child) = self.content.first_child() {
            self.content.remove(&child);
        }
        self.content.append(&adw::HeaderBar::new());
        self.content.append(&missing::page(err));
    }
}

/// True when a StatusNotifierItem tray host is running on the session bus.
pub async fn tray_available() -> bool {
    async {
        let conn = zbus::Connection::session().await.ok()?;
        let dbus = zbus::fdo::DBusProxy::new(&conn).await.ok()?;
        let name = zbus::names::BusName::try_from("org.kde.StatusNotifierWatcher").ok()?;
        dbus.name_has_owner(name).await.ok()
    }
    .await
    .unwrap_or(false)
}

pub fn build_window(
    app: &adw::Application,
    settings: Rc<RefCell<Settings>>,
    events: async_channel::Receiver<UiEvent>,
) -> Rc<Shell> {
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title(APP_NAME)
        .default_width(style::DEFAULT_SIZE.0)
        .default_height(style::DEFAULT_SIZE.1)
        .build();
    let stack = adw::ViewStack::new();
    #[allow(deprecated)]
    let switcher_title = adw::ViewSwitcherTitle::builder().stack(&stack).title(APP_NAME).build();
    let header = adw::HeaderBar::builder().title_widget(&switcher_title).build();
    let switcher_bar = adw::ViewSwitcherBar::builder().stack(&stack).build();
    #[allow(deprecated)]
    switcher_title
        .bind_property("title-visible", &switcher_bar, "reveal")
        .sync_create()
        .build();
    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&stack));
    toasts.set_vexpand(true);
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.append(&header);
    content.append(&toasts);
    content.append(&switcher_bar);
    window.set_content(Some(&content));
    style::apply_window_mode(&window, settings.borrow().window_mode);

    let shell = Rc::new(Shell { window: window.clone(), toasts, stack, content, listeners: RefCell::default() });

    // Whether a tray exists is checked at close time: the bar may have started after the app.
    window.connect_close_request(glib::clone!(
        #[weak]
        shell,
        #[upgrade_or]
        glib::Propagation::Stop,
        move |_| {
            let settings = settings.clone();
            glib::MainContext::default().spawn_local(async move {
                if tray_available().await {
                    shell.window.set_visible(false);
                    return;
                }
                shell.window.minimize();
                let mut s = settings.borrow_mut();
                if !s.tray_note_shown {
                    shell.toast("There's no system tray on this desktop, so the app was minimized instead.");
                    s.tray_note_shown = true;
                    let _ = s.save(&settings::default_path());
                }
            });
            glib::Propagation::Stop
        }
    ));

    shell.subscribe(glib::clone!(
        #[weak]
        shell,
        move |ev| {
            if let UiEvent::Error(msg) = ev {
                shell.toast(msg);
            }
        }
    ));
    // This loop runs for the app's lifetime and is what keeps the shell alive.
    let owner = shell.clone();
    glib::MainContext::default().spawn_local(async move {
        while let Ok(ev) = events.recv().await {
            for f in owner.listeners.borrow().iter() {
                f(&ev);
            }
        }
    });
    shell
}

/// Builds the app once the D-Bus connection is up: window, pages, quit handling, startup.
pub async fn start(app: &adw::Application, hidden: bool) {
    let settings = Rc::new(RefCell::new(Settings::load(&settings::default_path())));
    style::apply_font_scale(settings.borrow().font_scale);
    let tray = tray_available().await;
    let (tx, rx) = async_channel::unbounded();
    let vpn = DbusVpn::connect_system().await;
    let shell = build_window(app, settings.clone(), rx);

    let ctl = vpn.ok().map(|vpn| Controller::new(vpn, tx));
    let quit = gtk::gio::SimpleAction::new("quit", None);
    quit.connect_activate(glib::clone!(
        #[strong]
        app,
        #[strong]
        ctl,
        move |_, _| {
            let app = app.clone();
            let ctl = ctl.clone();
            glib::MainContext::default().spawn_local(async move {
                if let Some(ctl) = ctl {
                    ctl.quit().await;
                }
                app.quit();
            });
        }
    ));
    app.add_action(&quit);
    app.set_accels_for_action("app.quit", &["<Ctrl>q"]);
    // Logout and `kill` send SIGTERM: disconnect exactly like Quit.
    if let Ok(mut signals) = async_signal::Signals::new([async_signal::Signal::Term, async_signal::Signal::Int]) {
        let app = app.clone();
        glib::MainContext::default().spawn_local(async move {
            use futures_util::StreamExt;
            if signals.next().await.is_some() {
                app.activate_action("quit", None);
            }
        });
    }

    if !hidden || !tray {
        shell.window.present();
        if hidden {
            shell.window.minimize();
        }
    }

    let Some(ctl) = ctl else {
        shell.show_missing(&VpnError::ServiceMissing);
        return;
    };
    add_pages(&shell, &ctl, &settings);
    start_tray(app, &shell, &ctl);
    match ctl.startup().await {
        Ok(()) => {}
        Err(e @ (VpnError::ServiceMissing | VpnError::TooOld(_))) => shell.show_missing(&e),
        Err(e) => shell.toast(&e.to_string()),
    }
}

/// Mirrors configs and connection state into the tray, and runs the tray's menu actions.
fn start_tray(app: &adw::Application, shell: &Rc<Shell>, ctl: &Ctl) {
    let (tx, actions) = async_channel::unbounded();
    let Some(handle) = tray::spawn(tx) else { return };
    let model = RefCell::new((Vec::new(), None, SessionStatus::Disconnected));
    shell.subscribe(move |ev| {
        let mut m = model.borrow_mut();
        match ev {
            UiEvent::Configs(c) => m.0 = c.iter().map(|c| (c.id.clone(), c.name.clone())).collect(),
            UiEvent::State { config, status, .. } => {
                m.1 = config.clone();
                m.2 = status.clone();
            }
            _ => return,
        }
        handle.update(m.0.clone(), m.1.clone(), m.2.clone());
    });
    let (app, window, ctl) = (app.clone(), shell.window.clone(), ctl.clone());
    glib::MainContext::default().spawn_local(async move {
        while let Ok(action) = actions.recv().await {
            match action {
                TrayAction::Select(id) => ctl.select(&id).await,
                TrayAction::Disconnect => ctl.disconnect().await,
                TrayAction::ToggleWindow if window.is_visible() && window.is_active() => window.set_visible(false),
                TrayAction::ToggleWindow => window.present(),
                TrayAction::Quit => app.activate_action("quit", None),
            }
        }
    });
}

fn add_pages(shell: &Rc<Shell>, ctl: &Ctl, settings: &Rc<RefCell<Settings>>) {
    let home = home::page(shell, ctl);
    shell.stack.add_titled_with_icon(&home, Some("home"), "Home", "go-home-symbolic");
    shell.stack.add_titled_with_icon(&configs::page(shell, ctl), Some("configs"), "Configurations", "document-open-symbolic");
    shell.stack.add_titled_with_icon(&settings_page::page(shell, settings), Some("settings"), "Settings", "emblem-system-symbolic");
}

/// Presents `dialog` and resolves to the id of the response the user picked.
pub async fn run_dialog(dialog: &adw::MessageDialog) -> String {
    let (tx, rx) = async_channel::bounded(1);
    dialog.connect_response(None, move |_, response| {
        let _ = tx.try_send(response.to_string());
    });
    dialog.present();
    rx.recv().await.unwrap_or_default()
}
