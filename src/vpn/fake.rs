//! In-memory `Vpn` for controller tests. Records every call in `calls`.
use std::cell::RefCell;
use std::rc::Rc;

use super::*;

#[derive(Default)]
pub struct FakeState {
    pub version: String,
    pub configs: Vec<ConfigInfo>,
    pub sessions: Vec<(SessionInfo, SessionStatus)>,
    pub calls: Vec<String>,
    pub inputs: Vec<InputRequest>,
    pub stats: RawStats,
    pub hold_ready: bool,
    /// The next disconnect() waits for release_ready(); later ones don't.
    pub hold_disconnect_once: bool,
    pub fail_events: bool,
    waiters: Vec<async_channel::Sender<()>>,
    listeners: Vec<(SessionId, async_channel::Sender<VpnEvent>)>,
    next_session: u32,
}

#[derive(Clone, Default)]
pub struct FakeVpn(pub Rc<RefCell<FakeState>>);

impl FakeVpn {
    pub fn new() -> Self {
        let f = FakeVpn::default();
        f.0.borrow_mut().version = "v27.2".into();
        f
    }

    pub fn add_config(&self, id: &str, name: &str) {
        self.0.borrow_mut().configs.push(ConfigInfo {
            id: ConfigId(id.into()),
            name: name.into(),
            imported_at: 0,
            last_used: 0,
        });
    }

    pub fn add_session(&self, id: &str, config: &str, created: u64, status: SessionStatus) {
        self.0.borrow_mut().sessions.push((
            SessionInfo {
                id: SessionId(id.into()),
                config: ConfigId(config.into()),
                config_name: config.into(),
                created,
            },
            status,
        ));
    }

    pub fn calls(&self) -> Vec<String> {
        self.0.borrow().calls.clone()
    }

    pub fn release_ready(&self) {
        let waiters = std::mem::take(&mut self.0.borrow_mut().waiters);
        self.0.borrow_mut().hold_ready = false;
        for w in waiters {
            let _ = w.try_send(());
        }
    }

    pub fn emit(&self, ev: VpnEvent) {
        let target = match &ev {
            VpnEvent::Status { session, .. } | VpnEvent::Attention { session } => session.clone(),
        };
        for (s, tx) in &self.0.borrow().listeners {
            if *s == target {
                let _ = tx.try_send(ev.clone());
            }
        }
    }

    fn log(&self, c: String) {
        self.0.borrow_mut().calls.push(c);
    }
}

impl Vpn for FakeVpn {
    async fn version(&self) -> Result<String, VpnError> {
        Ok(self.0.borrow().version.clone())
    }

    async fn list_configs(&self) -> Result<Vec<ConfigInfo>, VpnError> {
        Ok(self.0.borrow().configs.clone())
    }

    async fn import(&self, name: &str, _contents: &str) -> Result<ConfigId, VpnError> {
        self.log(format!("import:{name}"));
        if self.0.borrow().configs.iter().any(|c| c.name == name) {
            return Err(VpnError::NameTaken(name.into()));
        }
        let id = format!("/c/{name}");
        self.add_config(&id, name);
        Ok(ConfigId(id))
    }

    async fn remove(&self, config: &ConfigId) -> Result<(), VpnError> {
        self.log(format!("remove:{}", config.0));
        self.0.borrow_mut().configs.retain(|c| c.id != *config);
        Ok(())
    }

    async fn sessions(&self) -> Result<Vec<SessionInfo>, VpnError> {
        Ok(self.0.borrow().sessions.iter().map(|(s, _)| s.clone()).collect())
    }

    async fn session_status(&self, s: &SessionId) -> Result<SessionStatus, VpnError> {
        let st = self.0.borrow();
        let found = st.sessions.iter().find(|(i, _)| i.id == *s);
        Ok(found.map(|(_, status)| status.clone()).unwrap_or(SessionStatus::Disconnected))
    }

    async fn new_session(&self, config: &ConfigId) -> Result<SessionId, VpnError> {
        self.log(format!("new_session:{}", config.0));
        let id = {
            let mut st = self.0.borrow_mut();
            st.next_session += 1;
            format!("/s/{}", st.next_session)
        };
        self.add_session(&id, &config.0, 0, SessionStatus::Connecting);
        Ok(SessionId(id))
    }

    async fn ready(&self, s: &SessionId) -> Result<(), VpnError> {
        self.log(format!("ready:{}", s.0));
        if self.0.borrow().hold_ready {
            let (tx, rx) = async_channel::bounded(1);
            self.0.borrow_mut().waiters.push(tx);
            let _ = rx.recv().await;
        }
        if self.0.borrow().inputs.is_empty() { Ok(()) } else { Err(VpnError::NeedsInput) }
    }

    async fn connect(&self, s: &SessionId) -> Result<(), VpnError> {
        self.log(format!("connect:{}", s.0));
        Ok(())
    }

    async fn disconnect(&self, s: &SessionId) -> Result<(), VpnError> {
        self.log(format!("disconnect:{}", s.0));
        if std::mem::take(&mut self.0.borrow_mut().hold_disconnect_once) {
            let (tx, rx) = async_channel::bounded(1);
            self.0.borrow_mut().waiters.push(tx);
            let _ = rx.recv().await;
        }
        self.0.borrow_mut().sessions.retain(|(i, _)| i.id != *s);
        Ok(())
    }

    async fn stats(&self, _s: &SessionId) -> Result<RawStats, VpnError> {
        Ok(self.0.borrow().stats)
    }

    async fn pending_inputs(&self, _s: &SessionId) -> Result<Vec<InputRequest>, VpnError> {
        Ok(self.0.borrow().inputs.clone())
    }

    async fn provide_input(&self, s: &SessionId, req: &InputRequest, value: &str) -> Result<(), VpnError> {
        self.log(format!("provide:{}:{}={value}", s.0, req.name));
        self.0.borrow_mut().inputs.retain(|i| i != req);
        Ok(())
    }

    async fn events(&self, s: &SessionId) -> Result<async_channel::Receiver<VpnEvent>, VpnError> {
        self.log(format!("events:{}", s.0));
        if self.0.borrow().fail_events {
            return Err(VpnError::Dbus("no signals".into()));
        }
        let (tx, rx) = async_channel::unbounded();
        self.0.borrow_mut().listeners.push((s.clone(), tx));
        Ok(rx)
    }
}

/// Runs `f` on a private GLib main context, so parallel tests don't share the global one.
pub fn block_on<F: std::future::Future>(f: F) -> F::Output {
    let ctx = gtk::glib::MainContext::new();
    ctx.with_thread_default(|| ctx.block_on(f)).expect("fresh main context")
}
