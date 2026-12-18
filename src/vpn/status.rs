//! Numeric codes copied from openvpn3-linux v27.2 `src/dbus/constants.hpp`.
use super::types::SessionStatus;

// StatusMajor
pub const MAJ_CONFIG: u32 = 1;
#[allow(dead_code)] // minors identify these statuses on their own; kept to mirror upstream
pub const MAJ_CONNECTION: u32 = 2;
#[allow(dead_code)]
pub const MAJ_SESSION: u32 = 3;

// StatusMinor
pub const CFG_ERROR: u32 = 1;
pub const CONN_CONNECTING: u32 = 6;
pub const CONN_CONNECTED: u32 = 7;
pub const CONN_DISCONNECTED: u32 = 9;
pub const CONN_FAILED: u32 = 10;
pub const CONN_AUTH_FAILED: u32 = 11;
pub const CONN_RECONNECTING: u32 = 12;
pub const CONN_PAUSING: u32 = 13;
pub const CONN_PAUSED: u32 = 14;
pub const CONN_RESUMING: u32 = 15;
pub const CONN_DONE: u32 = 16;
pub const SESS_NEW: u32 = 17;
pub const SESS_BACKEND_COMPLETED: u32 = 18;
pub const SESS_REMOVED: u32 = 19;
pub const SESS_AUTH_USERPASS: u32 = 20;
pub const SESS_AUTH_CHALLENGE: u32 = 21;
pub const SESS_AUTH_URL: u32 = 22;

// ClientAttentionGroup
pub const GROUP_OPEN_URL: u32 = 9;

pub fn map_status(major: u32, minor: u32, message: &str) -> Option<SessionStatus> {
    use SessionStatus::*;
    let failed = || Failed(if message.is_empty() { "Connection failed.".into() } else { message.into() });
    Some(match (major, minor) {
        (MAJ_CONFIG, CFG_ERROR) => failed(),
        (_, CONN_CONNECTING | CONN_RESUMING | SESS_NEW) => Connecting,
        (_, CONN_CONNECTED) => Connected,
        (_, CONN_RECONNECTING) => Reconnecting,
        (_, CONN_PAUSING | CONN_PAUSED) => Paused,
        // SESS_BACKEND_COMPLETED: the VPN process exited.
        (_, CONN_DISCONNECTED | CONN_DONE | SESS_REMOVED | SESS_BACKEND_COMPLETED) => Disconnected,
        (_, CONN_AUTH_FAILED) => Failed("Sign-in failed. Try connecting again.".into()),
        (_, CONN_FAILED) => failed(),
        (_, SESS_AUTH_URL) => WaitingForBrowser { url: message.into() },
        (_, SESS_AUTH_USERPASS | SESS_AUTH_CHALLENGE) => NeedsCredentials,
        _ => return None,
    })
}

pub fn safe_auth_url(s: &str) -> Option<&str> {
    let lower = s.get(..8).unwrap_or(s).to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://")).then_some(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn connected() { assert_eq!(map_status(MAJ_CONNECTION, CONN_CONNECTED, ""), Some(SessionStatus::Connected)); }
    #[test] fn auth_url() { assert_eq!(map_status(MAJ_SESSION, SESS_AUTH_URL, "https://vpn.example/auth?x=1"), Some(SessionStatus::WaitingForBrowser{url:"https://vpn.example/auth?x=1".into()})); }
    #[test] fn auth_failed() { assert!(matches!(map_status(MAJ_CONNECTION, CONN_AUTH_FAILED, ""), Some(SessionStatus::Failed(_)))); }
    #[test] fn backend_completed_is_disconnected() { assert_eq!(map_status(MAJ_SESSION, SESS_BACKEND_COMPLETED, ""), Some(SessionStatus::Disconnected)); }
    #[test] fn disconnected() { assert_eq!(map_status(MAJ_CONNECTION, CONN_DISCONNECTED, ""), Some(SessionStatus::Disconnected)); }
    #[test] fn config_error() { assert_eq!(map_status(MAJ_CONFIG, CFG_ERROR, "bad cert"), Some(SessionStatus::Failed("bad cert".into()))); }
    #[test] fn rejects_non_http_auth_url() { assert_eq!(safe_auth_url("file:///etc/passwd"), None); assert_eq!(safe_auth_url("javascript:alert(1)"), None); assert_eq!(safe_auth_url("https://a.b/c"), Some("https://a.b/c")); }
}
