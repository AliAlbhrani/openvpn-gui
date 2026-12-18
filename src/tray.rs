//! StatusNotifierItem tray: connect, switch or disconnect without opening the window.
use ksni::blocking::TrayMethods;
use ksni::menu::{RadioGroup, RadioItem, StandardItem};

use crate::consts::{APP_ID, APP_NAME};
use crate::vpn::{ConfigId, SessionStatus};

#[derive(Clone, Debug, PartialEq)]
pub enum TrayAction {
    Select(ConfigId),
    Disconnect,
    ToggleWindow,
    Quit,
}

pub fn icon_for(status: &SessionStatus) -> &'static str {
    match status {
        SessionStatus::Connected => "network-vpn-symbolic",
        SessionStatus::Connecting
        | SessionStatus::Reconnecting
        | SessionStatus::WaitingForBrowser { .. }
        | SessionStatus::NeedsCredentials => "network-vpn-acquiring-symbolic",
        SessionStatus::Disconnected | SessionStatus::Failed(_) | SessionStatus::Paused => {
            "network-vpn-disconnected-symbolic"
        }
    }
}

struct Tray {
    configs: Vec<(ConfigId, String)>,
    active: Option<ConfigId>,
    status: SessionStatus,
    actions: async_channel::Sender<TrayAction>,
}

impl Tray {
    fn send(&self, a: TrayAction) {
        let _ = self.actions.try_send(a);
    }
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        APP_ID.into()
    }

    fn title(&self) -> String {
        APP_NAME.into()
    }

    fn icon_name(&self) -> String {
        icon_for(&self.status).into()
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.send(TrayAction::ToggleWindow);
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        let selected = self
            .active
            .as_ref()
            .and_then(|a| self.configs.iter().position(|(id, _)| id == a))
            .unwrap_or(self.configs.len());
        let mut items = vec![
            RadioGroup {
                selected,
                select: Box::new(|t: &mut Self, i| {
                    if let Some((id, _)) = t.configs.get(i) {
                        t.send(TrayAction::Select(id.clone()));
                    }
                }),
                options: self
                    .configs
                    .iter()
                    // A single "_" would be read as an access-key marker.
                    .map(|(_, name)| RadioItem { label: name.replace('_', "__"), ..Default::default() })
                    .collect(),
            }
            .into(),
        ];
        if self.active.is_some() {
            items.push(
                StandardItem {
                    label: "Disconnect".into(),
                    activate: Box::new(|t: &mut Self| t.send(TrayAction::Disconnect)),
                    ..Default::default()
                }
                .into(),
            );
        }
        items.push(ksni::MenuItem::Separator);
        items.push(
            StandardItem {
                label: "Show window".into(),
                activate: Box::new(|t: &mut Self| t.send(TrayAction::ToggleWindow)),
                ..Default::default()
            }
            .into(),
        );
        items.push(
            StandardItem {
                label: "Quit".into(),
                activate: Box::new(|t: &mut Self| t.send(TrayAction::Quit)),
                ..Default::default()
            }
            .into(),
        );
        items
    }
}

pub struct TrayHandle(ksni::blocking::Handle<Tray>);

impl TrayHandle {
    pub fn update(&self, configs: Vec<(ConfigId, String)>, active: Option<ConfigId>, status: SessionStatus) {
        self.0.update(|t| {
            t.configs = configs;
            t.active = active;
            t.status = status;
        });
    }
}

/// Starts the tray on its own thread. `None` if the session bus is unavailable.
pub fn spawn(actions: async_channel::Sender<TrayAction>) -> Option<TrayHandle> {
    let tray = Tray { configs: Vec::new(), active: None, status: SessionStatus::Disconnected, actions };
    // Registers now if a tray host is running, or as soon as one appears (e.g. the bar starts
    // after this app at login).
    tray.assume_sni_available(true).spawn().ok().map(TrayHandle)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn icons() {
        assert_eq!(icon_for(&SessionStatus::Connected), "network-vpn-symbolic");
        assert_eq!(icon_for(&SessionStatus::Connecting), "network-vpn-acquiring-symbolic");
        assert_eq!(icon_for(&SessionStatus::Reconnecting), "network-vpn-acquiring-symbolic");
        assert_eq!(icon_for(&SessionStatus::WaitingForBrowser { url: String::new() }), "network-vpn-acquiring-symbolic");
        assert_eq!(icon_for(&SessionStatus::NeedsCredentials), "network-vpn-acquiring-symbolic");
        assert_eq!(icon_for(&SessionStatus::Disconnected), "network-vpn-disconnected-symbolic");
        assert_eq!(icon_for(&SessionStatus::Failed("x".into())), "network-vpn-disconnected-symbolic");
        assert_eq!(icon_for(&SessionStatus::Paused), "network-vpn-disconnected-symbolic");
    }
}
