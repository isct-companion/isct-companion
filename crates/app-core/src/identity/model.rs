//! The anonymous identity as shells see it and ask for it.
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

/// Where this device stands. Shells show it in Settings → Anonymous
/// identity; every rule about what comes next is Core's.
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
    /// No identity on this device. `synced`: one is in iCloud Keychain and
    /// can be used here instead.
    None { synced: bool },
    /// A sign-in was started and did not finish; signing in again finishes
    /// it with the same pen.
    Enrolling,
    /// A lost identity's replacement, signed from `from` (YYYY-MM-DD).
    Waiting { from: String },
    /// The identity is ready. `registered`: the review service knows the pen,
    /// which is when the recovery phrase can be shown.
    Ready { registered: bool },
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
    /// Everything was lost: ask for a new pen, signed after a wait.
    Replace,
    /// Use the identity iCloud Keychain brought to this device.
    UseSynced,
    /// The 12 words, typed or read from another device's QR code.
    Restore {
        phrase: String,
    },
    /// Delete the identity: its reviews too unless `keep_reviews`, then the
    /// account's row at the identity service, then this device's copy.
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
    /// The account's row goes in the night of `from` (YYYY-MM-DD): 30 days
    /// from now, or once its last claim is a year old. Empty when it had none.
    Deleted {
        from: String,
    },
}
