use std::fmt;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RawStats {
    pub bytes_in: u64,
    pub bytes_out: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ConfigId(pub String);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SessionId(pub String);

#[derive(Clone, Debug, PartialEq)]
pub struct ConfigInfo {
    pub id: ConfigId,
    pub name: String,
    pub imported_at: u64,
    pub last_used: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SessionInfo {
    pub id: SessionId,
    pub config: ConfigId,
    pub config_name: String,
    pub created: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SessionStatus {
    Connecting,
    WaitingForBrowser { url: String },
    NeedsCredentials,
    Connected,
    Reconnecting,
    Paused,
    Disconnected,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct InputRequest {
    pub kind: u32,
    pub group: u32,
    pub id: u32,
    pub name: String,
    pub description: String,
    pub hidden: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum VpnEvent {
    Status { session: SessionId, status: SessionStatus },
    Attention { session: SessionId },
}

#[derive(Clone, Debug, PartialEq)]
pub enum VpnError {
    ServiceMissing,
    TooOld(String),
    NameTaken(String),
    NeedsInput,
    Dbus(String),
}

impl fmt::Display for VpnError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VpnError::ServiceMissing => write!(f, "OpenVPN 3 is not installed."),
            VpnError::TooOld(v) => write!(f, "OpenVPN 3 {v} is too old. Please update it."),
            VpnError::NameTaken(n) => write!(f, "A configuration named “{n}” already exists."),
            VpnError::NeedsInput => write!(f, "This connection needs you to sign in."),
            VpnError::Dbus(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for VpnError {}
