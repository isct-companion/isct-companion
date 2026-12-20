//! The one directive consumed by foreground timers and OS background
//! schedulers, and the background opportunities the OS gives.
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// When Core next has work: a shell keeps one timer for `at` and calls
/// `Core::deadline_reached` with this revision when it fires, and asks its
/// OS for a background opportunity from `background`. Read
/// `Core::wake_directive` on start and after a missed `wake-directive`
/// event; a revision lower than the one held is older.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WakeDirective {
    pub revision: u64,
    /// The earliest deadline, possibly already past. `None`: nothing waits
    /// on time; an event or the person moves Core next.
    pub at: Option<DateTime<Utc>>,
    /// What an OS background opportunity would find due, by kind.
    pub background: Vec<BackgroundRequest>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundRequest {
    pub work: BackgroundWork,
    /// The earliest the work is due. An OS window before it finds nothing;
    /// the OS decides how late it comes.
    pub earliest: DateTime<Utc>,
}

/// What a background opportunity needs from the OS.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BackgroundWork {
    /// School and reference reads and cloud sync.
    Network,
    /// Reminders, the person's tasks and maintenance.
    Local,
}

/// Why a background opportunity ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OpportunityEnd {
    /// Core went quiet or its budget ran out.
    Finished,
    /// The OS took the time back early.
    Expired,
}
