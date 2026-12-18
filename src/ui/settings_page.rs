//! Settings tab: window size, text size, start on login. Every change applies and saves at once.
use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use super::{style, Shell};
use crate::autostart;
use crate::settings::{self, Settings, WindowMode};

const MODES: [(WindowMode, &str); 3] = [
    (WindowMode::Normal, "Small window"),
    (WindowMode::Maximized, "Maximized"),
    (WindowMode::Fullscreen, "Full screen"),
];

fn save(shell: &Shell, s: &Settings) {
    if let Err(e) = s.save(&settings::default_path()) {
        shell.toast(&format!("Couldn't save settings: {e}"));
    }
}

pub fn page(shell: &Rc<Shell>, settings: &Rc<RefCell<Settings>>) -> gtk::Widget {
    let current = settings.borrow().clone();

    let mode = adw::ComboRow::builder()
        .title("Window size")
        .model(&gtk::StringList::new(&MODES.map(|(_, label)| label)))
        .selected(MODES.iter().position(|(m, _)| *m == current.window_mode).unwrap_or(0) as u32)
        .build();
    mode.connect_selected_notify(glib::clone!(
        #[weak]
        shell,
        #[strong]
        settings,
        move |row| {
            let Some((m, _)) = MODES.get(row.selected() as usize) else { return };
            style::apply_window_mode(&shell.window, *m);
            settings.borrow_mut().window_mode = *m;
            save(&shell, &settings.borrow());
        }
    ));

    let size = gtk::SpinButton::with_range(80.0, 150.0, 10.0);
    size.set_value(current.font_scale as f64);
    size.set_valign(gtk::Align::Center);
    size.connect_value_changed(glib::clone!(
        #[weak]
        shell,
        #[strong]
        settings,
        move |spin| {
            let pct = spin.value() as u32;
            style::apply_font_scale(pct);
            settings.borrow_mut().font_scale = pct;
            save(&shell, &settings.borrow());
        }
    ));
    let text = adw::ActionRow::builder().title("Text size").build();
    text.add_suffix(&size);
    text.add_suffix(&gtk::Label::new(Some("%")));

    let login = gtk::Switch::builder().active(current.start_on_login).valign(gtk::Align::Center).build();
    login.connect_state_set(glib::clone!(
        #[weak]
        shell,
        #[strong]
        settings,
        #[upgrade_or]
        glib::Propagation::Stop,
        move |switch, on| {
            let result = std::env::current_exe().and_then(|exe| autostart::set(&autostart::default_dir(), on, &exe));
            if let Err(e) = result {
                shell.toast(&format!("Couldn't change start on login: {e}"));
                switch.set_active(!on);
                return glib::Propagation::Stop;
            }
            settings.borrow_mut().start_on_login = on;
            save(&shell, &settings.borrow());
            glib::Propagation::Proceed
        }
    ));
    let start = adw::ActionRow::builder()
        .title("Start on login")
        .subtitle("Open in the background when you log in")
        .activatable_widget(&login)
        .build();
    start.add_suffix(&login);

    let group = adw::PreferencesGroup::builder().title("Settings").build();
    group.add(&mode);
    group.add(&text);
    group.add(&start);
    let page = adw::PreferencesPage::new();
    page.add(&group);
    page.upcast()
}
