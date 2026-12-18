//! Connection logic shared by the window and the tray: connect, switch, adopt, sign-in, quit.
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use crate::stats::{RateMeter, Rates};
use crate::consts::MIN_OPENVPN3;
use crate::version::{meets_min, parse_version};
use crate::vpn::status::safe_auth_url;
use crate::vpn::{ConfigId, ConfigInfo, InputRequest, RawStats, SessionId, SessionStatus, Vpn, VpnError, VpnEvent};

#[derive(Clone, Debug, PartialEq)]
pub enum UiEvent {
    Configs(Vec<ConfigInfo>),
    State { config: Option<ConfigId>, status: SessionStatus, since: Option<Instant> },
    Stats { rates: Rates, totals: RawStats },
    OpenUrl(String),
    AskCredentials { session: SessionId, requests: Vec<InputRequest> },
    Error(String),
}

struct Active {
    session: SessionId,
    config: ConfigId,
    status: SessionStatus,
    since: Option<Instant>,
    /// A credentials dialog is open for this session; don't open another.
    asking: bool,
}

pub struct Controller<V: Vpn> {
    vpn: V,
    ui: async_channel::Sender<UiEvent>,
    active: RefCell<Option<Active>>,
    generation: Cell<u64>,
    last_url: RefCell<Option<String>>,
    meter: RefCell<RateMeter>,
}

impl<V: Vpn> Controller<V> {
    pub fn new(vpn: V, ui: async_channel::Sender<UiEvent>) -> Rc<Self> {
        Rc::new(Controller {
            vpn,
            ui,
            active: RefCell::new(None),
            generation: Cell::new(0),
            last_url: RefCell::new(None),
            meter: RefCell::new(RateMeter::new()),
        })
    }

    fn send(&self, ev: UiEvent) {
        let _ = self.ui.try_send(ev);
    }

    fn emit_state(&self) {
        let ev = match &*self.active.borrow() {
            Some(a) => UiEvent::State { config: Some(a.config.clone()), status: a.status.clone(), since: a.since },
            None => UiEvent::State { config: None, status: SessionStatus::Disconnected, since: None },
        };
        self.send(ev);
    }

    async fn refresh_configs(&self) -> Result<(), VpnError> {
        let configs = self.vpn.list_configs().await?;
        self.send(UiEvent::Configs(configs));
        Ok(())
    }

    fn is_active(&self, s: &SessionId) -> bool {
        self.active.borrow().as_ref().is_some_and(|a| a.session == *s)
    }

    /// Marks session `s` failed, but only if it is still the active one: a late failure of a
    /// replaced session must not touch the newer connection.
    fn fail(&self, s: &SessionId, msg: String) {
        if !self.is_active(s) {
            return;
        }
        if let Some(a) = self.active.borrow_mut().as_mut() {
            a.status = SessionStatus::Failed(msg.clone());
        }
        self.emit_state();
        self.active.replace(None);
        self.send(UiEvent::Error(msg));
    }

    /// Makes `session` the active one and follows its events until it is replaced.
    /// Subscribes before returning, so callers only Ready/Connect once nothing can be missed.
    async fn adopt(
        self: &Rc<Self>,
        session: SessionId,
        config: ConfigId,
        status: SessionStatus,
        since: Option<Instant>,
    ) -> Result<(), VpnError> {
        self.active.replace(Some(Active { session: session.clone(), config, status, since, asking: false }));
        self.last_url.replace(None);
        self.meter.replace(RateMeter::new());
        let events = match self.vpn.events(&session).await {
            Ok(events) => events,
            Err(e) => {
                if self.is_active(&session) {
                    self.active.replace(None);
                }
                return Err(e);
            }
        };
        let this = Rc::clone(self);
        gtk::glib::MainContext::ref_thread_default().spawn_local(async move {
            while let Ok(ev) = events.recv().await {
                if !this.is_active(&session) {
                    break;
                }
                this.on_event(&session, ev).await;
            }
        });
        self.emit_state();
        Ok(())
    }

    async fn on_event(self: &Rc<Self>, s: &SessionId, ev: VpnEvent) {
        let status = match ev {
            VpnEvent::Attention { .. } => return self.ask_inputs(s).await,
            VpnEvent::Status { status, .. } => status,
        };
        match &status {
            SessionStatus::WaitingForBrowser { url } => {
                if safe_auth_url(url).is_none() {
                    self.send(UiEvent::Error(
                        "The VPN server sent a sign-in link that isn't a web address, so it wasn't opened.".into(),
                    ));
                    return;
                }
                if self.last_url.borrow().as_deref() != Some(url.as_str()) {
                    self.last_url.replace(Some(url.clone()));
                    self.send(UiEvent::OpenUrl(url.clone()));
                }
            }
            SessionStatus::NeedsCredentials => return self.ask_inputs(s).await,
            SessionStatus::Failed(msg) => {
                let _ = self.vpn.disconnect(s).await;
                return self.fail(s, msg.clone());
            }
            SessionStatus::Disconnected => {
                self.active.replace(None);
                return self.emit_state();
            }
            _ => {}
        }
        if let Some(a) = self.active.borrow_mut().as_mut() {
            if status == SessionStatus::Connected && a.since.is_none() {
                a.since = Some(Instant::now());
            }
            a.status = status;
        }
        self.emit_state();
    }

    /// Opens one credentials dialog for session `s`. Ready(), AttentionRequired and the
    /// SESS_AUTH_* status can all report the same request; only the first one asks.
    async fn ask_inputs(self: &Rc<Self>, s: &SessionId) {
        {
            let mut active = self.active.borrow_mut();
            match active.as_mut() {
                Some(a) if a.session == *s && !a.asking => a.asking = true,
                _ => return,
            }
        }
        let result = self.vpn.pending_inputs(s).await;
        if !self.is_active(s) {
            return;
        }
        match result {
            Ok(reqs) if !reqs.is_empty() => {
                if let Some(a) = self.active.borrow_mut().as_mut() {
                    a.status = SessionStatus::NeedsCredentials;
                }
                self.emit_state();
                self.send(UiEvent::AskCredentials { session: s.clone(), requests: reqs });
            }
            Ok(_) => {
                if let Some(a) = self.active.borrow_mut().as_mut() {
                    a.asking = false;
                }
            }
            Err(e) => self.fail(s, e.to_string()),
        }
    }

    /// Ready + Connect for the active session `s`, started by `select` generation `generation`.
    async fn finish_connect(self: &Rc<Self>, s: &SessionId, generation: u64) {
        let stale = || self.generation.get() != generation;
        match self.vpn.ready(s).await {
            _ if stale() => return,
            Ok(()) => {}
            Err(VpnError::NeedsInput) => return self.ask_inputs(s).await,
            Err(e) => return self.fail(s, e.to_string()),
        }
        match self.vpn.connect(s).await {
            _ if stale() => {}
            Ok(()) => {}
            Err(e) => self.fail(s, e.to_string()),
        }
    }

    pub async fn startup(self: &Rc<Self>) -> Result<(), VpnError> {
        let version = self.vpn.version().await?;
        if !parse_version(&version).is_some_and(|v| meets_min(v, MIN_OPENVPN3)) {
            return Err(VpnError::TooOld(version));
        }
        self.refresh_configs().await?;
        let mut sessions = self.vpn.sessions().await?;
        sessions.sort_by_key(|s| std::cmp::Reverse(s.created));
        for info in sessions {
            let status = self.vpn.session_status(&info.id).await?;
            if matches!(
                status,
                SessionStatus::Connected
                    | SessionStatus::Connecting
                    | SessionStatus::Reconnecting
                    | SessionStatus::WaitingForBrowser { .. }
            ) {
                let since = (status == SessionStatus::Connected).then(|| started_at(info.created));
                if let Err(e) = self.adopt(info.id, info.config, status, since).await {
                    self.send(UiEvent::Error(format!("Couldn't follow the running connection: {e}")));
                    break;
                }
                return Ok(());
            }
        }
        self.emit_state();
        Ok(())
    }

    pub async fn select(self: &Rc<Self>, config: &ConfigId) {
        let current = self.active.borrow().as_ref().map(|a| (a.config.clone(), a.status.clone()));
        if let Some((c, st)) = &current
            && c == config
            && !matches!(st, SessionStatus::Failed(_) | SessionStatus::Disconnected)
        {
            return;
        }
        let generation = self.generation.get() + 1;
        self.generation.set(generation);
        if let Some(old) = self.active.take() {
            let _ = self.vpn.disconnect(&old.session).await;
        }
        self.send(UiEvent::State { config: Some(config.clone()), status: SessionStatus::Connecting, since: None });
        let s = match self.vpn.new_session(config).await {
            Ok(s) => s,
            Err(e) if self.generation.get() == generation => {
                self.emit_state();
                return self.send(UiEvent::Error(e.to_string()));
            }
            Err(_) => return,
        };
        if self.generation.get() != generation {
            // A newer selection started while this session was being created.
            let _ = self.vpn.disconnect(&s).await;
            return;
        }
        let adopted = self.adopt(s.clone(), config.clone(), SessionStatus::Connecting, None).await;
        if self.generation.get() != generation {
            return;
        }
        if let Err(e) = adopted {
            // Without status events the app would show "Connecting…" forever: stop instead.
            let _ = self.vpn.disconnect(&s).await;
            self.emit_state();
            return self.send(UiEvent::Error(format!("Couldn't follow the connection's status: {e}")));
        }
        self.finish_connect(&s, generation).await;
    }

    pub async fn disconnect(self: &Rc<Self>) {
        self.generation.set(self.generation.get() + 1);
        if let Some(a) = self.active.take()
            && let Err(e) = self.vpn.disconnect(&a.session).await
        {
            self.send(UiEvent::Error(e.to_string()));
        }
        self.emit_state();
    }

    pub async fn quit(self: &Rc<Self>) {
        self.disconnect().await;
    }

    pub async fn import(self: &Rc<Self>, name: &str, contents: &str) -> Result<(), VpnError> {
        self.vpn.import(name, contents).await?;
        self.refresh_configs().await
    }

    pub async fn delete(self: &Rc<Self>, config: &ConfigId) -> Result<(), VpnError> {
        let is_active = self.active.borrow().as_ref().is_some_and(|a| a.config == *config);
        if is_active {
            self.disconnect().await;
        }
        self.vpn.remove(config).await?;
        self.refresh_configs().await
    }

    /// Answers from the dialog opened for `session`. Ignored if the user switched away since.
    pub async fn submit_credentials(self: &Rc<Self>, session: &SessionId, answers: Vec<(InputRequest, String)>) {
        if !self.is_active(session) {
            return;
        }
        let generation = self.generation.get();
        for (req, value) in &answers {
            let result = self.vpn.provide_input(session, req, value).await;
            if !self.is_active(session) {
                return;
            }
            if let Err(e) = result {
                return self.fail(session, e.to_string());
            }
        }
        if let Some(a) = self.active.borrow_mut().as_mut() {
            a.status = SessionStatus::Connecting;
            a.asking = false;
        }
        self.emit_state();
        self.finish_connect(session, generation).await;
    }

    /// Cancel in the dialog opened for `session`. Ignored if the user switched away since.
    pub async fn cancel_auth(self: &Rc<Self>, session: &SessionId) {
        if self.is_active(session) {
            self.disconnect().await;
        }
    }

    pub async fn tick_stats(self: &Rc<Self>) {
        let Some(s) = self
            .active
            .borrow()
            .as_ref()
            .filter(|a| a.status == SessionStatus::Connected)
            .map(|a| a.session.clone())
        else {
            return;
        };
        if let Ok(totals) = self.vpn.stats(&s).await {
            let rates = self.meter.borrow_mut().push(totals, Instant::now());
            self.send(UiEvent::Stats { rates, totals });
        }
    }
}

/// Converts openvpn3's unix `session_created` into an `Instant` for the connected-time clock.
fn started_at(created_unix: u64) -> Instant {
    let now_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let ago = std::time::Duration::from_secs(now_unix.saturating_sub(created_unix));
    Instant::now().checked_sub(ago).unwrap_or_else(Instant::now)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::vpn::fake::{block_on, FakeVpn};

    type Ctl = Rc<Controller<FakeVpn>>;

    fn setup() -> (FakeVpn, Ctl, async_channel::Receiver<UiEvent>) {
        let fake = FakeVpn::new();
        fake.add_config("/c/a", "a");
        fake.add_config("/c/b", "b");
        fake.add_config("/c/c", "c");
        let (tx, rx) = async_channel::unbounded();
        let ctl = Controller::new(fake.clone(), tx);
        (fake, ctl, rx)
    }

    fn id(s: &str) -> ConfigId {
        ConfigId(s.into())
    }

    fn drain(rx: &async_channel::Receiver<UiEvent>) -> Vec<UiEvent> {
        std::iter::from_fn(|| rx.try_recv().ok()).collect()
    }

    /// Lets spawned listener tasks run.
    async fn settle() {
        for _ in 0..10 {
            gtk::glib::timeout_future(Duration::ZERO).await;
        }
    }

    fn spawn(f: impl std::future::Future<Output = ()> + 'static) {
        gtk::glib::MainContext::ref_thread_default().spawn_local(f);
    }

    fn status(fake: &FakeVpn, s: &str, status: SessionStatus) {
        fake.emit(VpnEvent::Status { session: SessionId(s.into()), status });
    }

    #[test]
    fn select_when_idle_starts_session() {
        let (fake, ctl, _rx) = setup();
        block_on(async { ctl.select(&id("/c/a")).await });
        assert_eq!(fake.calls(), ["new_session:/c/a", "events:/s/1", "ready:/s/1", "connect:/s/1"]);
    }

    #[test]
    fn select_other_while_connected_disconnects_first() {
        let (fake, ctl, _rx) = setup();
        block_on(async {
            ctl.select(&id("/c/a")).await;
            ctl.select(&id("/c/b")).await;
        });
        let calls = fake.calls();
        let disc = calls.iter().position(|c| c == "disconnect:/s/1").expect("disconnected a");
        let new_b = calls.iter().position(|c| c == "new_session:/c/b").expect("started b");
        assert!(disc < new_b, "{calls:?}");
    }

    #[test]
    fn select_same_while_connected_is_noop() {
        let (fake, ctl, _rx) = setup();
        block_on(async {
            ctl.select(&id("/c/a")).await;
            settle().await;
            status(&fake, "/s/1", SessionStatus::Connected);
            settle().await;
            let before = fake.calls().len();
            ctl.select(&id("/c/a")).await;
            assert_eq!(fake.calls().len(), before);
        });
    }

    #[test]
    fn rapid_switch_leaves_one_session() {
        let (fake, ctl, rx) = setup();
        fake.0.borrow_mut().hold_ready = true;
        block_on(async {
            let c = ctl.clone();
            spawn(async move { c.select(&id("/c/b")).await });
            settle().await;
            let c = ctl.clone();
            spawn(async move { c.select(&id("/c/c")).await });
            settle().await;
            fake.release_ready();
            settle().await;
        });
        let calls = fake.calls();
        assert!(calls.contains(&"disconnect:/s/1".to_string()), "{calls:?}");
        assert!(calls.contains(&"connect:/s/2".to_string()), "{calls:?}");
        assert!(!calls.contains(&"connect:/s/1".to_string()), "{calls:?}");
        let live: Vec<_> = fake.0.borrow().sessions.iter().map(|(s, _)| s.id.0.clone()).collect();
        assert_eq!(live, ["/s/2"]);
        let last_state = drain(&rx).into_iter().rev().find_map(|e| match e {
            UiEvent::State { config, .. } => Some(config),
            _ => None,
        });
        assert_eq!(last_state, Some(Some(id("/c/c"))));
    }

    fn req(name: &str) -> InputRequest {
        InputRequest { kind: 1, group: 1, id: 0, name: name.into(), description: name.into(), hidden: name == "password" }
    }

    #[test]
    fn needs_input_asks_credentials() {
        let (fake, ctl, rx) = setup();
        fake.0.borrow_mut().inputs = vec![req("username"), req("password")];
        block_on(async {
            ctl.select(&id("/c/a")).await;
            let asked = drain(&rx).into_iter().find_map(|e| match e {
                UiEvent::AskCredentials { requests, .. } => Some(requests),
                _ => None,
            });
            assert_eq!(asked.map(|r| r.len()), Some(2));
            ctl.submit_credentials(&SessionId("/s/1".into()), vec![(req("username"), "u".into()), (req("password"), "p".into())]).await;
        });
        let calls = fake.calls();
        assert_eq!(
            &calls[calls.len() - 4..],
            ["provide:/s/1:username=u", "provide:/s/1:password=p", "ready:/s/1", "connect:/s/1"]
        );
    }

    #[test]
    fn browser_auth_event_emits_open_url_once() {
        let (fake, ctl, rx) = setup();
        let url = "https://vpn.example/auth".to_string();
        block_on(async {
            ctl.select(&id("/c/a")).await;
            settle().await;
            status(&fake, "/s/1", SessionStatus::WaitingForBrowser { url: url.clone() });
            status(&fake, "/s/1", SessionStatus::WaitingForBrowser { url: url.clone() });
            settle().await;
        });
        let opened: Vec<_> = drain(&rx).into_iter().filter(|e| *e == UiEvent::OpenUrl(url.clone())).collect();
        assert_eq!(opened.len(), 1);
    }

    #[test]
    fn unsafe_url_not_opened() {
        let (fake, ctl, rx) = setup();
        block_on(async {
            ctl.select(&id("/c/a")).await;
            settle().await;
            status(&fake, "/s/1", SessionStatus::WaitingForBrowser { url: "file:///x".into() });
            settle().await;
        });
        let events = drain(&rx);
        assert!(!events.iter().any(|e| matches!(e, UiEvent::OpenUrl(_))), "{events:?}");
        assert!(events.iter().any(|e| matches!(e, UiEvent::Error(_))), "{events:?}");
    }

    #[test]
    fn startup_adopts_latest_session() {
        let (fake, ctl, rx) = setup();
        fake.add_session("/s/old", "/c/a", 10, SessionStatus::Connected);
        fake.add_session("/s/new", "/c/b", 20, SessionStatus::Connected);
        block_on(async { ctl.startup().await.unwrap() });
        let events = drain(&rx);
        assert!(events.iter().any(|e| matches!(e, UiEvent::Configs(c) if c.len() == 3)), "{events:?}");
        let state = events.iter().find_map(|e| match e {
            UiEvent::State { config, status, .. } => Some((config.clone(), status.clone())),
            _ => None,
        });
        assert_eq!(state, Some((Some(id("/c/b")), SessionStatus::Connected)));
    }

    #[test]
    fn startup_too_old() {
        let (fake, ctl, _rx) = setup();
        fake.0.borrow_mut().version = "v20.1".into();
        assert_eq!(block_on(async { ctl.startup().await }), Err(VpnError::TooOld("v20.1".into())));
    }

    #[test]
    fn quit_disconnects_active() {
        let (fake, ctl, _rx) = setup();
        block_on(async {
            ctl.select(&id("/c/a")).await;
            ctl.quit().await;
        });
        assert_eq!(fake.calls().last().map(String::as_str), Some("disconnect:/s/1"));
    }

    #[test]
    fn delete_active_disconnects_then_removes() {
        let (fake, ctl, _rx) = setup();
        block_on(async {
            ctl.select(&id("/c/a")).await;
            ctl.delete(&id("/c/a")).await.unwrap();
        });
        let calls = fake.calls();
        assert_eq!(&calls[calls.len() - 2..], ["disconnect:/s/1", "remove:/c/a"]);
    }

    #[test]
    fn cancel_auth_disconnects() {
        let (fake, ctl, _rx) = setup();
        fake.0.borrow_mut().inputs = vec![req("username")];
        block_on(async {
            ctl.select(&id("/c/a")).await;
            ctl.cancel_auth(&SessionId("/s/1".into())).await;
        });
        assert_eq!(fake.calls().last().map(String::as_str), Some("disconnect:/s/1"));
    }

    fn sid(s: &str) -> SessionId {
        SessionId(s.into())
    }

    fn asked(events: &[UiEvent]) -> usize {
        events.iter().filter(|e| matches!(e, UiEvent::AskCredentials { .. })).count()
    }

    /// Review I1: a dialog left open for A must not act on B after a switch.
    #[test]
    fn stale_credentials_dialog_is_ignored_after_switch() {
        let (fake, ctl, _rx) = setup();
        fake.0.borrow_mut().inputs = vec![req("password")];
        block_on(async {
            ctl.select(&id("/c/a")).await; // asks for /s/1's password
            fake.0.borrow_mut().inputs.clear();
            ctl.select(&id("/c/b")).await; // /s/2 connects
            let before = fake.calls().len();
            ctl.submit_credentials(&sid("/s/1"), vec![(req("password"), "secret".into())]).await;
            ctl.cancel_auth(&sid("/s/1")).await;
            assert_eq!(fake.calls()[before..], [] as [String; 0], "stale dialog touched the new session");
        });
    }

    /// Review I2: AttentionRequired while Ready() is retrying must not open a second dialog.
    #[test]
    fn one_dialog_per_credentials_request() {
        let (fake, ctl, rx) = setup();
        fake.0.borrow_mut().inputs = vec![req("password")];
        fake.0.borrow_mut().hold_ready = true;
        block_on(async {
            let c = ctl.clone();
            spawn(async move { c.select(&id("/c/a")).await });
            settle().await;
            fake.emit(VpnEvent::Attention { session: sid("/s/1") });
            status(&fake, "/s/1", SessionStatus::NeedsCredentials);
            settle().await;
            fake.release_ready();
            settle().await;
        });
        assert_eq!(asked(&drain(&rx)), 1);
    }

    /// Review I3: a Failed event for A, finishing after the user switched to B, must not wipe B.
    #[test]
    fn late_failure_does_not_wipe_newer_session() {
        let (fake, ctl, rx) = setup();
        block_on(async {
            ctl.select(&id("/c/a")).await;
            settle().await;
            fake.0.borrow_mut().hold_disconnect_once = true;
            status(&fake, "/s/1", SessionStatus::Failed("boom".into()));
            settle().await; // on_event is now waiting in disconnect(/s/1)
            ctl.select(&id("/c/b")).await;
            settle().await;
            fake.release_ready();
            settle().await;
            ctl.quit().await;
        });
        assert_eq!(fake.calls().last().map(String::as_str), Some("disconnect:/s/2"), "B was forgotten");
        let last_state = drain(&rx).into_iter().rev().find_map(|e| match e {
            UiEvent::State { config: Some(c), .. } => Some(c),
            _ => None,
        });
        assert_eq!(last_state, Some(id("/c/b")));
    }

    /// Review I7: if status events can't be followed, say so and don't leave a session running.
    #[test]
    fn subscription_failure_is_reported() {
        let (fake, ctl, rx) = setup();
        fake.0.borrow_mut().fail_events = true;
        block_on(async { ctl.select(&id("/c/a")).await });
        let calls = fake.calls();
        assert!(calls.contains(&"disconnect:/s/1".to_string()), "{calls:?}");
        assert!(!calls.contains(&"connect:/s/1".to_string()), "{calls:?}");
        assert!(drain(&rx).iter().any(|e| matches!(e, UiEvent::Error(_))));
    }
}
