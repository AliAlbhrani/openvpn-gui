//! `Vpn` over openvpn3-linux's system-bus D-Bus services.
use std::collections::HashMap;
use std::time::Duration;

use futures_util::StreamExt;
use zbus::proxy::CacheProperties;
use zbus::zvariant::OwnedObjectPath;

use super::status::{map_status, GROUP_OPEN_URL};
use super::*;

#[zbus::proxy(
    interface = "net.openvpn.v3.configuration",
    default_service = "net.openvpn.v3.configuration",
    default_path = "/net/openvpn/v3/configuration"
)]
trait ConfigManager {
    fn fetch_available_configs(&self) -> zbus::Result<Vec<OwnedObjectPath>>;
    fn import(&self, name: &str, config: &str, single_use: bool, persistent: bool) -> zbus::Result<OwnedObjectPath>;
}

#[zbus::proxy(interface = "net.openvpn.v3.configuration", default_service = "net.openvpn.v3.configuration")]
trait Config {
    fn remove(&self) -> zbus::Result<()>;
    #[zbus(property, name = "name")]
    fn name(&self) -> zbus::Result<String>;
    #[zbus(property, name = "import_timestamp")]
    fn import_timestamp(&self) -> zbus::Result<u64>;
    #[zbus(property, name = "last_used_timestamp")]
    fn last_used_timestamp(&self) -> zbus::Result<u64>;
}

#[zbus::proxy(
    interface = "net.openvpn.v3.sessions",
    default_service = "net.openvpn.v3.sessions",
    default_path = "/net/openvpn/v3/sessions"
)]
trait SessionManager {
    fn new_tunnel(&self, config: &OwnedObjectPath) -> zbus::Result<OwnedObjectPath>;
    fn fetch_available_sessions(&self) -> zbus::Result<Vec<OwnedObjectPath>>;
    #[zbus(property, name = "version")]
    fn version(&self) -> zbus::Result<String>;
}

#[zbus::proxy(interface = "net.openvpn.v3.sessions", default_service = "net.openvpn.v3.sessions")]
trait Session {
    fn ready(&self) -> zbus::Result<()>;
    fn connect(&self) -> zbus::Result<()>;
    fn disconnect(&self) -> zbus::Result<()>;
    fn log_forward(&self, enable: bool) -> zbus::Result<()>;
    fn user_input_queue_get_type_group(&self) -> zbus::Result<Vec<(u32, u32)>>;
    fn user_input_queue_check(&self, kind: u32, group: u32) -> zbus::Result<Vec<u32>>;
    fn user_input_queue_fetch(&self, kind: u32, group: u32, id: u32) -> zbus::Result<(u32, u32, u32, String, String, bool)>;
    fn user_input_provide(&self, kind: u32, group: u32, id: u32, value: &str) -> zbus::Result<()>;
    #[zbus(property, name = "status")]
    fn status(&self) -> zbus::Result<(u32, u32, String)>;
    #[zbus(property, name = "statistics")]
    fn statistics(&self) -> zbus::Result<HashMap<String, i64>>;
    #[zbus(property, name = "config_path")]
    fn config_path(&self) -> zbus::Result<OwnedObjectPath>;
    #[zbus(property, name = "config_name")]
    fn config_name(&self) -> zbus::Result<String>;
    #[zbus(property, name = "session_created")]
    fn session_created(&self) -> zbus::Result<u64>;
    #[zbus(signal)]
    fn status_change(&self, major: u32, minor: u32, message: String) -> zbus::Result<()>;
    #[zbus(signal)]
    fn attention_required(&self, kind: u32, group: u32, message: String) -> zbus::Result<()>;
}

fn err(e: zbus::Error) -> VpnError {
    match e {
        zbus::Error::MethodError(name, _, _) if name.as_str() == "org.freedesktop.DBus.Error.ServiceUnknown" => {
            VpnError::ServiceMissing
        }
        zbus::Error::FDO(f) if matches!(*f, zbus::fdo::Error::ServiceUnknown(_)) => VpnError::ServiceMissing,
        zbus::Error::MethodError(_, Some(msg), _) => VpnError::Dbus(msg),
        zbus::Error::FDO(f) => VpnError::Dbus(f.to_string()),
        other => VpnError::Dbus(other.to_string()),
    }
}

fn path(s: &str) -> Result<OwnedObjectPath, VpnError> {
    OwnedObjectPath::try_from(s.to_owned()).map_err(|e| VpnError::Dbus(e.to_string()))
}

#[derive(Clone)]
pub struct DbusVpn {
    conn: zbus::Connection,
}

impl DbusVpn {
    pub async fn connect_system() -> Result<DbusVpn, VpnError> {
        let conn = zbus::Connection::system().await.map_err(err)?;
        Ok(DbusVpn { conn })
    }

    async fn config(&self, p: &str) -> Result<ConfigProxy<'static>, VpnError> {
        ConfigProxy::builder(&self.conn)
            .path(path(p)?)
            .map_err(err)?
            .cache_properties(CacheProperties::No)
            .build()
            .await
            .map_err(err)
    }

    async fn session(&self, s: &SessionId) -> Result<SessionProxy<'static>, VpnError> {
        SessionProxy::builder(&self.conn)
            .path(path(&s.0)?)
            .map_err(err)?
            .cache_properties(CacheProperties::No)
            .build()
            .await
            .map_err(err)
    }
}

impl Vpn for DbusVpn {
    async fn version(&self) -> Result<String, VpnError> {
        let m = SessionManagerProxy::builder(&self.conn)
            .cache_properties(CacheProperties::No)
            .build()
            .await
            .map_err(err)?;
        m.version().await.map_err(err)
    }

    async fn list_configs(&self) -> Result<Vec<ConfigInfo>, VpnError> {
        let m = ConfigManagerProxy::new(&self.conn).await.map_err(err)?;
        let mut out = Vec::new();
        for p in m.fetch_available_configs().await.map_err(err)? {
            let c = self.config(p.as_str()).await?;
            out.push(ConfigInfo {
                id: ConfigId(p.to_string()),
                name: c.name().await.map_err(err)?,
                imported_at: c.import_timestamp().await.unwrap_or(0),
                last_used: c.last_used_timestamp().await.unwrap_or(0),
            });
        }
        Ok(out)
    }

    async fn import(&self, name: &str, contents: &str) -> Result<ConfigId, VpnError> {
        let name = name.trim();
        if self.list_configs().await?.iter().any(|c| c.name.trim() == name) {
            return Err(VpnError::NameTaken(name.into()));
        }
        let m = ConfigManagerProxy::new(&self.conn).await.map_err(err)?;
        let p = m.import(name, contents, false, true).await.map_err(err)?;
        Ok(ConfigId(p.to_string()))
    }

    async fn remove(&self, config: &ConfigId) -> Result<(), VpnError> {
        self.config(&config.0).await?.remove().await.map_err(err)
    }

    async fn sessions(&self) -> Result<Vec<SessionInfo>, VpnError> {
        let m = SessionManagerProxy::new(&self.conn).await.map_err(err)?;
        let mut out = Vec::new();
        for p in m.fetch_available_sessions().await.map_err(err)? {
            let id = SessionId(p.to_string());
            let s = self.session(&id).await?;
            out.push(SessionInfo {
                config: ConfigId(s.config_path().await.map_err(err)?.to_string()),
                config_name: s.config_name().await.unwrap_or_default(),
                created: s.session_created().await.unwrap_or(0),
                id,
            });
        }
        Ok(out)
    }

    async fn session_status(&self, s: &SessionId) -> Result<SessionStatus, VpnError> {
        let (major, minor, msg) = self.session(s).await?.status().await.map_err(err)?;
        Ok(map_status(major, minor, &msg).unwrap_or(SessionStatus::Connecting))
    }

    async fn new_session(&self, config: &ConfigId) -> Result<SessionId, VpnError> {
        let m = SessionManagerProxy::new(&self.conn).await.map_err(err)?;
        let p = m.new_tunnel(&path(&config.0)?).await.map_err(err)?;
        Ok(SessionId(p.to_string()))
    }

    async fn ready(&self, s: &SessionId) -> Result<(), VpnError> {
        let sess = self.session(s).await?;
        // The backend process needs a moment after NewTunnel before it answers Ready().
        let mut last = VpnError::Dbus("The VPN service did not start.".into());
        for _ in 0..20 {
            match sess.ready().await {
                Ok(()) => return Ok(()),
                Err(e) => last = err(e),
            }
            if !self.pending_inputs(s).await.unwrap_or_default().is_empty() {
                return Err(VpnError::NeedsInput);
            }
            gtk::glib::timeout_future(Duration::from_millis(250)).await;
        }
        Err(last)
    }

    async fn connect(&self, s: &SessionId) -> Result<(), VpnError> {
        self.session(s).await?.connect().await.map_err(err)
    }

    async fn disconnect(&self, s: &SessionId) -> Result<(), VpnError> {
        self.session(s).await?.disconnect().await.map_err(err)
    }

    async fn stats(&self, s: &SessionId) -> Result<RawStats, VpnError> {
        let st = self.session(s).await?.statistics().await.map_err(err)?;
        let get = |k: &str| st.get(k).copied().unwrap_or(0).max(0) as u64;
        Ok(RawStats { bytes_in: get("BYTES_IN"), bytes_out: get("BYTES_OUT") })
    }

    async fn pending_inputs(&self, s: &SessionId) -> Result<Vec<InputRequest>, VpnError> {
        let sess = self.session(s).await?;
        let mut out = Vec::new();
        for (kind, group) in sess.user_input_queue_get_type_group().await.map_err(err)? {
            if group == GROUP_OPEN_URL {
                continue;
            }
            for id in sess.user_input_queue_check(kind, group).await.map_err(err)? {
                let (kind, group, id, name, description, hidden) =
                    sess.user_input_queue_fetch(kind, group, id).await.map_err(err)?;
                out.push(InputRequest { kind, group, id, name, description, hidden });
            }
        }
        Ok(out)
    }

    async fn provide_input(&self, s: &SessionId, req: &InputRequest, value: &str) -> Result<(), VpnError> {
        self.session(s)
            .await?
            .user_input_provide(req.kind, req.group, req.id, value)
            .await
            .map_err(err)
    }

    async fn events(&self, s: &SessionId) -> Result<async_channel::Receiver<VpnEvent>, VpnError> {
        let (tx, rx) = async_channel::unbounded();
        let (mut stream, log) = self.subscribe(s).await?;
        let s = s.clone();
        gtk::glib::MainContext::ref_thread_default().spawn_local(async move {
            while let Some(msg) = stream.next().await {
                let Ok(msg) = msg else { continue };
                // Only trust signals that really come from openvpn3's log service.
                if msg.header().sender().is_none_or(|snd| *snd != *log) {
                    continue;
                }
                let Ok((major, minor, message)) = msg.body().deserialize::<(u32, u32, String)>() else { continue };
                let ev = match msg.header().member().map(|m| m.as_str()) {
                    Some("StatusChange") => match map_status(major, minor, &message) {
                        Some(status) => VpnEvent::Status { session: s.clone(), status },
                        None => continue,
                    },
                    Some("AttentionRequired") => VpnEvent::Attention { session: s.clone() },
                    _ => continue,
                };
                if tx.send(ev).await.is_err() {
                    break;
                }
            }
        });
        Ok(rx)
    }
}

impl DbusVpn {
    /// openvpn3 only forwards a session's StatusChange/AttentionRequired to clients that asked
    /// with LogForward(true). They arrive addressed to us, sent by the log service under the
    /// `net.openvpn.v3.backends` interface, so a proxy for the session interface never sees them.
    async fn subscribe(&self, s: &SessionId) -> Result<(zbus::MessageStream, zbus::names::OwnedUniqueName), VpnError> {
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface("net.openvpn.v3.backends")
            .map_err(err)?
            .path(s.0.clone())
            .map_err(err)?
            .build();
        // Subscribe first, so nothing sent right after LogForward is missed.
        let stream = zbus::MessageStream::for_match_rule(rule, &self.conn, None).await.map_err(err)?;
        self.session(s).await?.log_forward(true).await.map_err(err)?;
        let dbus = zbus::fdo::DBusProxy::new(&self.conn).await.map_err(err)?;
        let name = zbus::names::BusName::try_from("net.openvpn.v3.log").map_err(|e| VpnError::Dbus(e.to_string()))?;
        let log = dbus.get_name_owner(name).await.map_err(|e| err(e.into()))?;
        Ok((stream, log))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_CONFIG: &str = "client\nremote 192.0.2.1 1194\ndev tun\n";

    /// Needs a running openvpn3 on the system bus: `cargo test -- --ignored real_openvpn3`.
    #[test]
    #[ignore]
    fn real_openvpn3_import_list_remove() {
        crate::vpn::fake::block_on(async {
            let vpn = DbusVpn::connect_system().await.unwrap();
            assert!(vpn.version().await.unwrap().starts_with('v'));
            let id = vpn.import("ovpn-gui-test", TEST_CONFIG).await.unwrap();
            let listed = vpn.list_configs().await.unwrap();
            assert!(listed.iter().any(|c| c.id == id && c.name == "ovpn-gui-test"));
            assert_eq!(vpn.import("ovpn-gui-test", TEST_CONFIG).await, Err(VpnError::NameTaken("ovpn-gui-test".into())));
            vpn.remove(&id).await.unwrap();
            assert!(!vpn.list_configs().await.unwrap().iter().any(|c| c.id == id));
        });
    }

    /// Starts a session for an unreachable test server, checks the session API, then cleans up.
    #[test]
    #[ignore]
    fn real_openvpn3_session_lifecycle() {
        crate::vpn::fake::block_on(async {
            let vpn = DbusVpn::connect_system().await.unwrap();
            let cfg = vpn.import("ovpn-gui-test-session", TEST_CONFIG).await.unwrap();
            let s = vpn.new_session(&cfg).await.unwrap();
            let result = async {
                let intro = std::process::Command::new("busctl")
                    .args(["--system", "introspect", "net.openvpn.v3.sessions", &s.0])
                    .output()
                    .unwrap();
                println!("{}", String::from_utf8_lossy(&intro.stdout));
                let events = vpn.events(&s).await?;
                vpn.ready(&s).await?;
                vpn.connect(&s).await?;
                let first = gtk::glib::future_with_timeout(std::time::Duration::from_secs(5), events.recv()).await;
                println!("first event: {first:?}");
                if !matches!(first, Ok(Ok(VpnEvent::Status { .. }))) {
                    return Err(VpnError::Dbus(format!("no status event: {first:?}")));
                }
                Ok::<_, VpnError>(())
            }
            .await;
            let _ = vpn.disconnect(&s).await;
            vpn.remove(&cfg).await.unwrap();
            result.unwrap();
        });
    }
}
