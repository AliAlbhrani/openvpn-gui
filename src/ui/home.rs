//! Home tab: pick a configuration to connect or switch, and watch the live connection.
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use adw::prelude::*;
use gtk::{gio, glib};

use super::{auth, configs, Ctl, Shell};
use crate::controller::UiEvent;
use crate::stats::{fmt_bytes, fmt_duration, fmt_rate};
use crate::vpn::{ConfigId, ConfigInfo, SessionStatus};

pub fn status_text(s: &SessionStatus) -> String {
    match s {
        SessionStatus::Connecting => "Connecting…".into(),
        SessionStatus::WaitingForBrowser { .. } => "Waiting for browser sign-in…".into(),
        SessionStatus::NeedsCredentials => "Waiting for sign-in…".into(),
        SessionStatus::Connected => "Connected".into(),
        SessionStatus::Reconnecting => "Reconnecting…".into(),
        SessionStatus::Paused => "Paused".into(),
        SessionStatus::Disconnected => "Disconnected".into(),
        SessionStatus::Failed(m) => format!("Error: {m}"),
    }
}

/// Shown on Home when there are no configurations: only the import button.
pub fn empty_state(on_import: impl Fn() + 'static) -> gtk::Widget {
    let button = gtk::Button::builder()
        .label("Import configuration")
        .halign(gtk::Align::Center)
        .css_classes(["suggested-action", "pill"])
        .build();
    button.connect_clicked(move |_| on_import());
    adw::StatusPage::builder()
        .icon_name("network-vpn-symbolic")
        .title("No configurations yet")
        .description("Import the .ovpn file from your VPN provider to get started.")
        .child(&button)
        .vexpand(true)
        .build()
        .upcast()
}

#[derive(Default)]
struct State {
    configs: Vec<ConfigInfo>,
    active: Option<ConfigId>,
    status: Option<SessionStatus>,
    since: Option<Instant>,
    last_url: Option<String>,
}

/// The status card under the list, visible while a connection is active.
struct Card {
    root: gtk::Box,
    status: gtk::Label,
    time: gtk::Label,
    rates: gtk::Label,
    totals: gtk::Label,
    disconnect: gtk::Button,
    reopen: gtk::Button,
    cancel: gtk::Button,
}

fn label(classes: &[&str]) -> gtk::Label {
    gtk::Label::builder().xalign(0.0).wrap(true).css_classes(classes.to_vec()).build()
}

fn build_card() -> Card {
    let card = Card {
        root: gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .css_classes(["card"])
            .build(),
        status: label(&["title-3"]),
        time: label(&["numeric"]),
        rates: label(&["numeric"]),
        totals: label(&["dim-label", "numeric"]),
        disconnect: gtk::Button::builder().label("Disconnect").css_classes(["destructive-action", "pill"]).build(),
        reopen: gtk::Button::builder().label("Open sign-in page again").css_classes(["pill"]).build(),
        cancel: gtk::Button::builder().label("Cancel").css_classes(["pill"]).build(),
    };
    let inner = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(6)
        .margin_top(18)
        .margin_bottom(18)
        .margin_start(18)
        .margin_end(18)
        .build();
    let buttons = gtk::Box::builder().spacing(12).halign(gtk::Align::Center).margin_top(12).build();
    buttons.append(&card.reopen);
    buttons.append(&card.cancel);
    buttons.append(&card.disconnect);
    for w in [card.status.upcast_ref::<gtk::Widget>(), card.time.upcast_ref(), card.rates.upcast_ref(), card.totals.upcast_ref()] {
        inner.append(w);
    }
    inner.append(&buttons);
    card.root.append(&inner);
    card
}

pub fn page(shell: &Rc<Shell>, ctl: &Ctl) -> gtk::Widget {
    let state = Rc::new(RefCell::new(State::default()));
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
    let card = Rc::new(build_card());
    card.root.set_visible(false);

    let body = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(18)
        .margin_top(24)
        .margin_bottom(24)
        .margin_start(12)
        .margin_end(12)
        .build();
    body.append(&list);
    body.append(&card.root);
    let scroller = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&adw::Clamp::builder().maximum_size(600).child(&body).build())
        .build();

    let empty = empty_state(glib::clone!(
        #[weak]
        shell,
        #[strong]
        ctl,
        move || configs::run_import(&shell, &ctl)
    ));
    let stack = gtk::Stack::new();
    stack.add_named(&empty, Some("empty"));
    stack.add_named(&scroller, Some("list"));

    let render = {
        let (list, card, state, ctl) = (list.clone(), card.clone(), state.clone(), ctl.clone());
        move || render(&list, &card, &state.borrow(), &ctl)
    };

    card.disconnect.connect_clicked(glib::clone!(
        #[strong]
        ctl,
        move |_| spawn(ctl.clone(), |c| async move { c.disconnect().await })
    ));
    // Cancel on the card stops whatever connection the card shows.
    card.cancel.connect_clicked(glib::clone!(
        #[strong]
        ctl,
        move |_| spawn(ctl.clone(), |c| async move { c.disconnect().await })
    ));
    card.reopen.connect_clicked(glib::clone!(
        #[strong]
        state,
        #[weak]
        shell,
        move |_| {
            if let Some(url) = state.borrow().last_url.clone() {
                open_url(&shell, &url);
            }
        }
    ));

    shell.subscribe(glib::clone!(
        #[weak]
        shell,
        #[weak]
        stack,
        #[strong]
        state,
        #[strong]
        card,
        #[strong]
        ctl,
        move |ev| match ev {
            UiEvent::Configs(c) => {
                stack.set_visible_child_name(if c.is_empty() { "empty" } else { "list" });
                state.borrow_mut().configs = c.clone();
                render();
            }
            UiEvent::State { config, status, since } => {
                {
                    let mut st = state.borrow_mut();
                    st.active = config.clone();
                    st.status = Some(status.clone());
                    st.since = *since;
                }
                card.rates.set_label("");
                card.totals.set_label("");
                render();
            }
            UiEvent::Stats { rates, totals } => {
                card.rates.set_label(&format!("↓ {}   ↑ {}", fmt_rate(rates.down_bps), fmt_rate(rates.up_bps)));
                card.totals.set_label(&format!("Total {}", fmt_bytes(totals.bytes_in + totals.bytes_out)));
            }
            UiEvent::OpenUrl(url) => {
                state.borrow_mut().last_url = Some(url.clone());
                open_url(&shell, url);
            }
            UiEvent::AskCredentials { session, requests } => auth::ask_credentials(&shell, session.clone(), requests.clone(), &ctl),
            UiEvent::Error(_) => {}
        }
    ));

    // Once a second: connected-time clock and stats.
    glib::timeout_add_seconds_local(
        1,
        glib::clone!(
            #[weak]
            card,
            #[strong]
            state,
            #[strong]
            ctl,
            #[upgrade_or]
            glib::ControlFlow::Break,
            move || {
                let st = state.borrow();
                if st.status == Some(SessionStatus::Connected) {
                    if let Some(since) = st.since {
                        card.time.set_label(&format!("Connected for {}", fmt_duration(since.elapsed().as_secs())));
                    }
                    spawn(ctl.clone(), |c| async move { c.tick_stats().await });
                }
                glib::ControlFlow::Continue
            }
        ),
    );
    stack.upcast()
}

fn spawn<F: std::future::Future<Output = ()> + 'static>(ctl: Ctl, f: impl FnOnce(Ctl) -> F) {
    glib::MainContext::default().spawn_local(f(ctl));
}

fn open_url(shell: &Shell, url: &str) {
    if let Err(e) = gio::AppInfo::launch_default_for_uri(url, None::<&gio::AppLaunchContext>) {
        shell.toast(&format!("Couldn't open the browser: {e}"));
    }
}

fn render(list: &gtk::ListBox, card: &Card, st: &State, ctl: &Ctl) {
    while let Some(row) = list.first_child() {
        list.remove(&row);
    }
    let status = st.status.clone().unwrap_or(SessionStatus::Disconnected);
    for c in &st.configs {
        let is_active = st.active.as_ref() == Some(&c.id);
        let row = adw::ActionRow::builder()
            .title(glib::markup_escape_text(&c.name))
            .activatable(true)
            .build();
        if is_active {
            row.set_subtitle(&status_text(&status));
        }
        let dot = gtk::Label::new(Some(if is_active && status == SessionStatus::Connected { "●" } else { "○" }));
        if is_active && status == SessionStatus::Connected {
            dot.add_css_class("success");
        }
        row.add_prefix(&dot);
        let id = c.id.clone();
        row.connect_activated(glib::clone!(
            #[strong]
            ctl,
            move |_| {
                let id = id.clone();
                spawn(ctl.clone(), |c| async move { c.select(&id).await });
            }
        ));
        list.append(&row);
    }

    let active_name = st
        .active
        .as_ref()
        .and_then(|id| st.configs.iter().find(|c| c.id == *id))
        .map(|c| c.name.clone());
    let showing = matches!(&status, SessionStatus::Failed(_)) || (st.active.is_some() && status != SessionStatus::Disconnected);
    card.root.set_visible(showing);
    card.status.set_label(&match &active_name {
        Some(name) => format!("{name} · {}", status_text(&status)),
        None => status_text(&status),
    });
    let waiting = matches!(status, SessionStatus::WaitingForBrowser { .. });
    card.reopen.set_visible(waiting && st.last_url.is_some());
    card.cancel.set_visible(waiting || status == SessionStatus::NeedsCredentials);
    card.disconnect.set_visible(!waiting && st.active.is_some());
    card.time.set_visible(status == SessionStatus::Connected);
    card.rates.set_visible(status == SessionStatus::Connected);
    card.totals.set_visible(status == SessionStatus::Connected);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn status_texts() {
        assert_eq!(status_text(&SessionStatus::Connecting), "Connecting…");
        assert_eq!(status_text(&SessionStatus::WaitingForBrowser { url: "https://x".into() }), "Waiting for browser sign-in…");
        assert_eq!(status_text(&SessionStatus::NeedsCredentials), "Waiting for sign-in…");
        assert_eq!(status_text(&SessionStatus::Connected), "Connected");
        assert_eq!(status_text(&SessionStatus::Reconnecting), "Reconnecting…");
        assert_eq!(status_text(&SessionStatus::Paused), "Paused");
        assert_eq!(status_text(&SessionStatus::Disconnected), "Disconnected");
        assert_eq!(status_text(&SessionStatus::Failed("Bad cert".into())), "Error: Bad cert");
    }
}
