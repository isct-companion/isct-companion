//! Wire format between IsctCompanion and the campus VPN privileged helper.
//!
//! One JSON object per line over the helper's local socket: a Unix socket on
//! macOS, a named pipe on Windows. The app keeps one connection open for as
//! long as it runs: it sends `Command`s, and the helper sends an `Event` only
//! when something changed. Closing the connection is how the helper learns
//! the app has gone. Both the desktop shell and the privileged daemon depend
//! on this crate alone, so the two ends cannot drift apart and the daemon
//! never links the app's domain code.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::net::{Ipv4Addr, Ipv6Addr};

/// The helper this app bundles. An installed helper that answers `Hello`
/// with another revision, or with anything but `Event::Hello` (as every
/// helper before the event protocol does), is installed again.
pub const HELPER_REVISION: u32 = 10;

/// Socket the daemon listens on; the daemon creates it as root:staff 0660.
#[cfg(unix)]
pub const SOCKET_PATH: &str = "/var/run/app.isctcompanion.vpnhelper.sock";

/// Pipe the Windows service listens on; its DACL admits the interactive user
/// and refuses remote clients.
#[cfg(windows)]
pub const PIPE_PATH: &str = r"\\.\pipe\app.isctcompanion.vpnhelper";

/// The Windows service the installer registers; the app asks the service
/// manager for it to tell a missing helper from a stopped one.
#[cfg(windows)]
pub const SERVICE_NAME: &str = "IsctCompanionVpnHelper";

/// The `Cookie:` header openconnect's F5 mode takes, e.g.
/// `MRHSession=…; F5_ST=…`. It is a live login: it is never logged, never put
/// in argv, and `Debug` prints only a placeholder.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SessionCookie(String);

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CookieError {
    #[error("session cookie is empty")]
    Empty,
    /// Line breaks or NUL would split the request on the wire or the helper's
    /// stdin, so they are refused rather than escaped.
    #[error("session cookie contains a control character")]
    ControlCharacter,
}

impl SessionCookie {
    pub fn new(value: impl Into<String>) -> Result<Self, CookieError> {
        let value = value.into();
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return Err(CookieError::Empty);
        }
        if trimmed.chars().any(|c| c.is_control()) {
            return Err(CookieError::ControlCharacter);
        }
        Ok(Self(trimmed.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for SessionCookie {
    type Error = CookieError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<SessionCookie> for String {
    fn from(cookie: SessionCookie) -> Self {
        cookie.0
    }
}

impl fmt::Debug for SessionCookie {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SessionCookie(<redacted>)")
    }
}

/// What the app sends, one line each. The first line on a connection is
/// `Hello`; the rest follow in any order and are applied in the order sent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum Command {
    /// Opens the session; the helper answers `Event::Hello`.
    Hello,
    /// Starts a tunnel, ending any other first. The helper ends it itself
    /// once it is unused by `idle`'s measure, whether or not the app is still
    /// running: the school asks for disconnecting as soon as possible.
    Start {
        cookie: SessionCookie,
        idle: IdleLimits,
    },
    Stop,
    /// Holds the campus routes on the helper's standby interface while this
    /// connection stays open and until `Release`. Something using them while
    /// no tunnel is up is told as `Event::Demand`. `bypass` are campus
    /// addresses the sign-in and the app itself reach directly, which standby
    /// must not capture.
    Standby {
        #[serde(default)]
        bypass: Vec<Ipv4Addr>,
    },
    /// Takes standby's routes away.
    Release,
    /// The publisher sites' addresses, which go through the tunnel like the
    /// campus network (their papers are licensed to campus addresses), and
    /// to standby while it holds the routes. The tunnel carries IPv4 only,
    /// so their IPv6 addresses are refused instead, while a tunnel or
    /// standby is up, and browsers fall back to IPv4. Replaces the last set.
    Routes {
        #[serde(default)]
        v4: Vec<Ipv4Addr>,
        #[serde(default)]
        v6: Vec<Ipv6Addr>,
    },
}

impl Command {
    /// Parse one command line. An unknown `op` or a malformed cookie is an
    /// error, never a default.
    pub fn from_line(line: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(line.trim())
    }

    pub fn to_line(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

/// When the helper ends a tunnel nobody uses, as the app decides it. Use is
/// at least `use_bytes` through the tunnel within `use_window_secs`; less is
/// keepalives (an SSH `ServerAliveInterval` sends some tens of bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdleLimits {
    /// No use and no open TCP connection through the tunnel for this long
    /// ends it (`End::Idle`).
    pub quiet_secs: u64,
    /// No use for this long ends it whatever connections it still holds
    /// (`End::Unused`): forgotten ones, kept up by keepalives alone.
    pub unused_secs: u64,
    pub use_bytes: u64,
    pub use_window_secs: u64,
}

/// What the helper sends, one line each, only when it changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// The answer to `Command::Hello`: who answers, and the tunnel now.
    Hello {
        revision: u32,
        /// The file the helper runs from. On macOS launchd runs the helper
        /// inside whichever copy of the app registered it, so the app tells
        /// its own helper from another copy's by this.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        program: Option<String>,
        tunnel: Tunnel,
    },
    /// The tunnel changed.
    Tunnel { tunnel: Tunnel },
    /// Something used the campus network through standby while no tunnel
    /// was up. Sent on the connection that holds standby.
    Demand,
    /// Standby could not be set up or ended; its routes are gone.
    StandbyFailed { detail: String },
}

impl Event {
    pub fn to_line(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

/// Where the tunnel stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum Tunnel {
    /// None is up; `end` is how the last one ended, if one has.
    Down {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        end: Option<End>,
    },
    /// openconnect runs and the campus route is not up yet.
    Connecting,
    /// The campus route goes through the tunnel.
    Up {
        address: String,
        /// When the tunnel's session ends (Unix seconds), as openconnect
        /// reported.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expires: Option<i64>,
    },
}

/// How a tunnel ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cause", rename_all = "lowercase")]
pub enum End {
    /// `Command::Stop`, or a newer `Start`.
    Stopped,
    /// openconnect exited after the tunnel was up: its session ended, or the
    /// network under it did.
    Exited,
    /// It never came up; `detail` says why.
    Failed { detail: String },
    /// Unused past `IdleLimits::quiet_secs`.
    Idle,
    /// Unused past `IdleLimits::unused_secs`, connections still open.
    Unused,
}

#[cfg(test)]
#[path = "tests/protocol.rs"]
mod tests;
