//! The one status of a Settings → Data updates row
//! (`goal/core-decides-shells-render`): a source (LMS, 教務Web, the
//! official data) or one official dataset. Every row is decided here in one
//! order from the facts of its freshness keys and the planner, so shells
//! render it instead of combining records themselves.
use super::{DataState, DataStatus, SyncFailure};
use crate::school::Held;
use app_school::session::AccountWait;
use app_school::session::SchoolSessionState;
use chrono::{DateTime, Utc};

/// What one row is decided from.
#[derive(Clone, Copy, Debug)]
pub(super) struct StatusFacts<'a> {
    /// The person follows the dataset; a source always is.
    pub(super) followed: bool,
    /// The dataset's year is known; a source always has one.
    pub(super) has_year: bool,
    pub(super) resetting: bool,
    /// A key is leased, or planned with nothing holding it.
    pub(super) checking: bool,
    /// The school's maintenance notice; `Some("")` without text.
    pub(super) maintenance: Option<&'a str>,
    /// The account's session, for school sources.
    pub(super) session: Option<SchoolSessionState>,
    /// Why the due keys wait, when nothing is checking.
    pub(super) held: Option<&'a Held>,
    /// The failed keys still waiting for their retry.
    pub(super) failure: Option<&'a SyncFailure>,
    pub(super) checked_at: Option<DateTime<Utc>>,
    pub(super) changed_at: Option<DateTime<Utc>>,
}

impl Default for StatusFacts<'_> {
    fn default() -> Self {
        Self {
            followed: true,
            has_year: true,
            resetting: false,
            checking: false,
            maintenance: None,
            session: None,
            held: None,
            failure: None,
            checked_at: None,
            changed_at: None,
        }
    }
}

/// The first state that matches, in the order the person needs to know:
/// whether the row is followed at all, work underway, what the school or the
/// account stands in the way with, the network, a failure, then a wait, and
/// only last whether a read ever succeeded.
pub(super) fn decide(facts: &StatusFacts<'_>) -> DataStatus {
    let held = facts.held.filter(|held| **held != Held::Prerequisite);
    let state = if !facts.followed {
        DataState::Off
    } else if !facts.has_year {
        DataState::NeedsYear
    } else if facts.resetting || held == Some(&Held::Resetting) {
        DataState::Resetting
    } else if facts.checking {
        DataState::Checking
    } else if let Some(note) = facts.maintenance {
        // Even a signed-in account reads nothing during maintenance.
        DataState::Maintenance {
            note: (!note.is_empty()).then(|| note.to_string()),
        }
    } else if facts.session == Some(SchoolSessionState::NotConfigured) {
        DataState::NotConnected
    } else if matches!(
        facts.session,
        Some(SchoolSessionState::Refused | SchoolSessionState::NeedsWeb)
    ) || matches!(
        held,
        Some(Held::Account {
            wait: AccountWait::Person,
            ..
        })
    ) {
        DataState::NeedsYou
    } else if held == Some(&Held::Offline) {
        // Offline explains a failed read; its retry waits for the network.
        DataState::Offline
    } else if let Some(failure) = facts.failure {
        DataState::Failed {
            failure: failure.clone(),
        }
    } else if let Some(held) = held {
        DataState::Waiting { held: held.clone() }
    } else if facts.checked_at.is_none() {
        DataState::NeverChecked
    } else {
        DataState::Current
    };
    // A row that follows nothing has no check of its own to show.
    let follows = !matches!(state, DataState::Off | DataState::NeedsYear);
    DataStatus {
        state,
        checked_at: facts.checked_at.filter(|_| follows),
        changed_at: facts.changed_at.filter(|_| follows),
    }
}

#[cfg(test)]
#[path = "../tests/jobs__status__row.rs"]
mod tests;
