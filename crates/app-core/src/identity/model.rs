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
    /// a year. The old one's reviews stay, and their author can no longer
    /// change them.
    Replace,
    /// End the sign-in open in the browser; the action that waits for it
    /// answers `cancelled`.
    CancelSignIn,
    /// Delete the identity: its reviews too unless `keep_reviews`, then the
    /// account's row at the identity service, then the
    /// LMS copy and this device's.
    Delete {
        keep_reviews: bool,
    },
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
    /// The account's row goes in the night of `from` (YYYY-MM-DD), once its
    /// last claim is a year old. Empty when it had none. `copy_left`: the LMS
    /// could not be reached, so the person deletes the file there themselves.
    Deleted {
        from: String,
        copy_left: bool,
    },
}
