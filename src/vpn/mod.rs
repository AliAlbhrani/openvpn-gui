pub mod dbus;
pub mod status;
pub mod types;

#[cfg(test)]
pub mod fake;

pub use types::*;

#[allow(async_fn_in_trait)]
pub trait Vpn: Clone + 'static {
    async fn version(&self) -> Result<String, VpnError>;
    async fn list_configs(&self) -> Result<Vec<ConfigInfo>, VpnError>;
    async fn import(&self, name: &str, contents: &str) -> Result<ConfigId, VpnError>;
    async fn remove(&self, config: &ConfigId) -> Result<(), VpnError>;
    async fn sessions(&self) -> Result<Vec<SessionInfo>, VpnError>;
    async fn session_status(&self, s: &SessionId) -> Result<SessionStatus, VpnError>;
    async fn new_session(&self, config: &ConfigId) -> Result<SessionId, VpnError>;
    /// `Err(NeedsInput)` when the session's user-input queue has requests.
    async fn ready(&self, s: &SessionId) -> Result<(), VpnError>;
    async fn connect(&self, s: &SessionId) -> Result<(), VpnError>;
    async fn disconnect(&self, s: &SessionId) -> Result<(), VpnError>;
    async fn stats(&self, s: &SessionId) -> Result<RawStats, VpnError>;
    async fn pending_inputs(&self, s: &SessionId) -> Result<Vec<InputRequest>, VpnError>;
    async fn provide_input(&self, s: &SessionId, req: &InputRequest, value: &str) -> Result<(), VpnError>;
    /// Resolves once the subscription is live, so no event after this call is missed.
    async fn events(&self, s: &SessionId) -> Result<async_channel::Receiver<VpnEvent>, VpnError>;
}
