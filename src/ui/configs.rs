//! Configurations tab: list, import, delete.
use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};

use super::{run_dialog, Ctl, Shell};
use crate::controller::UiEvent;
use crate::vpn::{ConfigInfo, VpnError};

pub fn page(shell: &Rc<Shell>, ctl: &Ctl) -> gtk::Widget {
    let import = gtk::Button::builder()
        .icon_name("list-add-symbolic")
        .tooltip_text("Import configuration")
        .css_classes(["flat"])
        .build();
    import.connect_clicked(glib::clone!(
        #[weak]
        shell,
        #[strong]
        ctl,
        move |_| run_import(&shell, &ctl)
    ));
    let group = adw::PreferencesGroup::builder()
        .title("Configurations")
        .description("Import the .ovpn file from your VPN provider.")
        .header_suffix(&import)
        .build();
    let rows: Rc<RefCell<Vec<adw::ActionRow>>> = Rc::default();
    shell.subscribe(glib::clone!(
        #[weak]
        shell,
        #[weak]
        group,
        #[strong]
        ctl,
        move |ev| {
            if let UiEvent::Configs(configs) = ev {
                for row in rows.borrow_mut().drain(..) {
                    group.remove(&row);
                }
                for c in configs {
                    let row = config_row(&shell, &ctl, c);
                    group.add(&row);
                    rows.borrow_mut().push(row);
                }
            }
        }
    ));
    let page = adw::PreferencesPage::new();
    page.add(&group);
    page.upcast()
}

fn config_row(shell: &Rc<Shell>, ctl: &Ctl, c: &ConfigInfo) -> adw::ActionRow {
    let imported = glib::DateTime::from_unix_local(c.imported_at as i64)
        .ok()
        .and_then(|d| d.format("%e %b %Y").ok())
        .map(|d| format!("Imported {}", d.trim()))
        .unwrap_or_default();
    let row = adw::ActionRow::builder().title(glib::markup_escape_text(&c.name)).subtitle(imported).build();
    let delete = gtk::Button::builder()
        .icon_name("user-trash-symbolic")
        .tooltip_text("Remove")
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .build();
    let (id, name) = (c.id.clone(), c.name.clone());
    delete.connect_clicked(glib::clone!(
        #[weak]
        shell,
        #[strong]
        ctl,
        move |_| {
            let (id, name, ctl) = (id.clone(), name.clone(), ctl.clone());
            glib::MainContext::default().spawn_local(async move {
                let dialog = adw::MessageDialog::new(
                    Some(&shell.window),
                    Some(&format!("Remove “{name}” from OpenVPN 3?")),
                    Some("This can't be undone."),
                );
                dialog.add_response("cancel", "Cancel");
                dialog.add_response("remove", "Remove");
                dialog.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
                dialog.set_close_response("cancel");
                if run_dialog(&dialog).await == "remove" {
                    match ctl.delete(&id).await {
                        Ok(()) => shell.toast(&format!("Removed “{name}”")),
                        Err(e) => shell.toast(&e.to_string()),
                    }
                }
            });
        }
    ));
    row.add_suffix(&delete);
    row
}

/// File chooser, then a name prompt; re-asks while the name is already taken.
pub fn run_import(shell: &Rc<Shell>, ctl: &Ctl) {
    let (shell, ctl) = (shell.clone(), ctl.clone());
    glib::MainContext::default().spawn_local(async move {
        let Some(file) = pick_file(&shell.window).await else { return };
        let contents = match file.load_contents_future().await {
            Ok((bytes, _)) => match String::from_utf8(bytes.to_vec()) {
                Ok(s) => s,
                Err(_) => return shell.toast("This file isn't a text OpenVPN configuration."),
            },
            Err(e) => return shell.toast(&format!("Couldn't read the file: {e}")),
        };
        let mut name = file
            .path()
            .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "VPN".into());
        let mut error = None;
        loop {
            let Some(chosen) = ask_name(&shell.window, &name, error.as_deref()).await else { return };
            match ctl.import(&chosen, &contents).await {
                Ok(()) => return shell.toast(&format!("Imported “{chosen}”")),
                Err(e @ VpnError::NameTaken(_)) => {
                    error = Some(e.to_string());
                    name = chosen;
                }
                Err(e) => return shell.toast(&e.to_string()),
            }
        }
    });
}

async fn pick_file(parent: &adw::ApplicationWindow) -> Option<gio::File> {
    let filter = gtk::FileFilter::new();
    filter.set_name(Some("OpenVPN configuration"));
    filter.add_pattern("*.ovpn");
    filter.add_pattern("*.conf");
    #[allow(deprecated)]
    let chooser = gtk::FileChooserNative::new(
        Some("Import configuration"),
        Some(parent),
        gtk::FileChooserAction::Open,
        Some("Import"),
        Some("Cancel"),
    );
    #[allow(deprecated)]
    {
        chooser.add_filter(&filter);
        let (tx, rx) = async_channel::bounded(1);
        chooser.connect_response(move |c, r| {
            let _ = tx.try_send((r == gtk::ResponseType::Accept).then(|| c.file()).flatten());
        });
        chooser.show();
        rx.recv().await.ok().flatten()
    }
}

async fn ask_name(parent: &adw::ApplicationWindow, name: &str, error: Option<&str>) -> Option<String> {
    let entry = gtk::Entry::builder().text(name).activates_default(true).build();
    let extra = gtk::Box::new(gtk::Orientation::Vertical, 6);
    extra.append(&entry);
    if let Some(err) = error {
        extra.append(&gtk::Label::builder().label(err).css_classes(["error"]).wrap(true).xalign(0.0).build());
    }
    let dialog = adw::MessageDialog::new(Some(parent), Some("Name this configuration"), None);
    dialog.set_extra_child(Some(&extra));
    dialog.add_response("cancel", "Cancel");
    dialog.add_response("import", "Import");
    dialog.set_response_appearance("import", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("import"));
    dialog.set_close_response("cancel");
    entry.connect_changed(glib::clone!(
        #[weak]
        dialog,
        move |e| dialog.set_response_enabled("import", !e.text().trim().is_empty())
    ));
    (run_dialog(&dialog).await == "import").then(|| entry.text().trim().to_string())
}
