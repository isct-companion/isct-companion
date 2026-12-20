//! What the plan engine (`crate::sync::PlanEngine`) and the work it runs have
//! in common: the [`Duty`]s it runs when they are due, the one
//! [`WakeDirective`], and the lease a key is read under with the gate its
//! commit passes (`approach/core-deadline-plan`, `d/cy7j2w`).
mod duties;
mod gate;
mod lease;
mod wake;

pub use duties::Duty;
pub(crate) use gate::{Gate, GateGuard, Pass};
pub(crate) use lease::{Cut, Lease, LeaseControl};
pub use wake::{BackgroundRequest, BackgroundWork, OpportunityEnd, WakeDirective};

use serde::{Deserialize, Serialize};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Interactive beats Visible beats Background. A higher tier is leased
/// first but never interrupts a key that is already being read.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "SyncPriority"))]
#[serde(rename_all = "kebab-case")]
pub enum Priority {
    Background,
    Visible,
    Interactive,
}

/// Locks `mutex`, also after a holder panicked.
pub(super) fn guard<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Which form of a key a read takes, where its reader has two.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(crate) enum Depth {
    /// An automatic read: only what changes in use, over the light path.
    Light,
    /// The refresh button or the key's first read: everything the key holds.
    Full,
}

/// Why a key is wanted, leased in this order before priority
/// (`d/cy7j2w`): a refresh press, then what a visible page shows, then
/// what Core keeps current on its own.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(crate) enum Tier {
    Manual,
    Shown,
    Automatic,
}

/// Where the app stands, as the shell and a reset last said.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Presence {
    pub(crate) foreground: bool,
    pub(crate) suspended: bool,
    pub(crate) resetting: bool,
}

impl Default for Presence {
    fn default() -> Self {
        Self {
            foreground: true,
            suspended: false,
            resetting: false,
        }
    }
}
