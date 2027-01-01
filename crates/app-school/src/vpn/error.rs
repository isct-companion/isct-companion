//! How a connect fails, and which failures installing the helper again fixes.

use crate::session::CampusVpnError;
use thiserror::Error;

/// Failures the person can act on. `code` is the stable name the UI keys its
/// guidance on, e.g. "helper_not_installed" leads to the install step.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum VpnError {
    #[error("the campus VPN helper is not installed")]
    HelperNotInstalled,
    /// The helper is registered but waits for the person to allow it in the
    /// system's own settings (macOS Login Items).
    #[error("the campus VPN helper waits to be allowed in System Settings")]
    HelperNeedsApproval,
    /// The installed helper is older than the one this app bundles.
    #[error("the campus VPN helper needs an update")]
    HelperOutdated,
    /// The helper is registered and allowed, yet the system does not run it.
    /// On macOS this is a daemon bound to a copy of the app that has since
    /// been moved or deleted: launchd cannot find the program and gives up
    /// (EX_CONFIG). Registering it again from this app fixes it.
    #[error("the campus VPN helper is registered but the system does not start it")]
    HelperNotStarting,
    /// The helper that answers runs from another copy of the app, which
    /// this app's updates do not reach and which may be deleted under it.
    #[error("the campus VPN helper runs from another copy of the app: {0}")]
    HelperElsewhere(String),
    /// The system keeps an old registration of the helper that this app can
    /// neither take away nor replace (macOS: a Background Task Management
    /// record whose app copy is gone). Installing again cannot fix it; the
    /// person resets the system's record and restarts.
    #[error("the system keeps an old registration of the campus VPN helper")]
    HelperRegistrationStuck,
    #[error("the campus VPN helper is unreachable: {0}")]
    HelperUnreachable(String),
    #[error("the campus VPN helper did not answer in time")]
    Timeout,
    #[error("the campus VPN helper sent an unexpected reply: {0}")]
    Protocol(String),
    #[error("the campus VPN tunnel failed: {0}")]
    Tunnel(String),
    /// Signing in to the APM failed; the helper was not asked.
    #[error("{0}")]
    Login(CampusVpnError),
}

impl VpnError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::HelperNotInstalled => "helper_not_installed",
            Self::HelperNeedsApproval => "helper_needs_approval",
            Self::HelperOutdated => "helper_outdated",
            Self::HelperNotStarting => "helper_not_starting",
            Self::HelperElsewhere(_) => "helper_elsewhere",
            Self::HelperRegistrationStuck => "helper_registration_stuck",
            Self::HelperUnreachable(_) => "helper_unreachable",
            Self::Timeout => "helper_timeout",
            Self::Protocol(_) => "helper_protocol",
            Self::Tunnel(_) => "tunnel_failed",
            Self::Login(error) => error.code(),
        }
    }

    /// Whether installing the helper again is the fix: none yet, an older
    /// one, one the system does not start or from another copy of the app,
    /// or one that does not answer. An install registers it afresh.
    pub fn install_fixes(&self) -> bool {
        matches!(
            self,
            Self::HelperNotInstalled
                | Self::HelperOutdated
                | Self::HelperNotStarting
                | Self::HelperElsewhere(_)
                | Self::HelperUnreachable(_)
        )
    }
}
