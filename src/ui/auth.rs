//! Username/password (and other prompt) sign-in dialog.
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use super::{run_dialog, Ctl, Shell};
use crate::vpn::{InputRequest, SessionId};

pub fn ask_credentials(shell: &Rc<Shell>, session: SessionId, reqs: Vec<InputRequest>, ctl: &Ctl) {
    let (shell, ctl) = (shell.clone(), ctl.clone());
    glib::MainContext::default().spawn_local(async move {
        let fields = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let entries: Vec<gtk::Editable> = reqs
            .iter()
            .map(|r| {
                fields.append(&gtk::Label::builder().label(&r.description).xalign(0.0).build());
                let entry: gtk::Editable = if r.hidden {
                    gtk::PasswordEntry::builder().show_peek_icon(true).activates_default(true).build().upcast()
                } else {
                    gtk::Entry::builder().activates_default(true).build().upcast()
                };
                fields.append(&entry);
                entry
            })
            .collect();
        let dialog = adw::MessageDialog::new(Some(&shell.window), Some("Sign in"), Some("This VPN needs you to sign in."));
        dialog.set_extra_child(Some(&fields));
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("connect", "Connect");
        dialog.set_response_appearance("connect", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("connect"));
        dialog.set_close_response("cancel");
        if run_dialog(&dialog).await == "connect" {
            let answers = reqs.into_iter().zip(entries.iter().map(|e| e.text().to_string())).collect();
            ctl.submit_credentials(&session, answers).await;
        } else {
            ctl.cancel_auth(&session).await;
        }
    });
}
