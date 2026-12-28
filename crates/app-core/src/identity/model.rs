//! The anonymous identity as shells see it and ask for it.
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

/// Where this device stands. Shells show it in Settings → Anonymous
/// identity; every rule about what comes next is Core's. Asking for it looks at the LMS
/// for an identity of the person's other devices.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum IdentityStatus {
    /// This build has no identity service configured.
    Unavailable,
    /// No identity on this device, nor one at the LMS to bring here.
    None,
    /// A sign-in was started and did not finish; signing in again finishes
    /// it with the same pen.
    Enrolling,
    Ready,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum IdentityAction {
    Status,
    /// Sign in with the school Google account and receive the pen's
    /// certificate.
    Enrol,
    /// Neither a device nor the LMS has the identity any more: a new pen, once
    /// per account. The old one's reviews stay, and their author can no longer
    /// change them.
    Replace,
    /// End the sign-in open in the browser; the action that waits for it
    /// answers `cancelled`.
    CancelSignIn,
    /// Delete the identity for good. Its public reviews stay without an author,
    /// one with a change still waiting goes, and the account gets no other
    /// identity.
    Delete,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum IdentityAnswer {
    Status {
        status: IdentityStatus,
    },
    /// `copy_left`: the LMS could not be reached, so the person deletes the
    /// file there themselves.
    Deleted {
        copy_left: bool,
    },
}
