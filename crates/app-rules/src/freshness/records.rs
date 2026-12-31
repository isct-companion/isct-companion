//! The freshness of every key as a `Records` answer carries it, for shells that
//! show how old data is.
use crate::freshness::reference::source_of;
use crate::freshness::{Dataset, KeyState, Outcome};
use crate::workspace::contracts::{SchoolPageAvailability, SchoolPageAvailabilityState};
use chrono::{DateTime, Utc};
use serde::Serialize;
use std::collections::BTreeMap;

/// How old each kind of school and reference data is, for the records
/// `freshness` and `pageAvailability`.
#[derive(Clone, Debug, Default)]
pub struct FreshnessRecords {
    /// By `dataset/key`.
    pub freshness: BTreeMap<String, KeyFreshness>,
    /// The latest complete read of each 教務Web page, by `kyomu:<kind>`.
    pub page_availability: BTreeMap<String, SchoolPageAvailability>,
}

/// When a key was last read in full and how its latest attempt went.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyFreshness {
    pub fetched_at: Option<String>,
    pub outcome: Option<Outcome>,
    pub message: Option<String>,
    pub failures: u32,
    pub next_eligible: Option<String>,
    pub last_error: Option<String>,
    /// The file a reference key was read from.
    pub source: Option<String>,
}

impl FreshnessRecords {
    pub fn new(states: &[KeyState]) -> Self {
        let freshness = states.iter().map(|state| {
            let key = format!("{}/{}", state.dataset, state.key);
            (key, KeyFreshness::of(state))
        });
        Self {
            freshness: freshness.collect(),
            page_availability: states.iter().filter_map(page_availability).collect(),
        }
    }
}

impl KeyFreshness {
    fn of(state: &KeyState) -> Self {
        let time = |at: Option<DateTime<Utc>>| at.map(|at| at.to_rfc3339());
        Self {
            fetched_at: time(state.fetched_at),
            outcome: state.outcome,
            message: state.message.clone(),
            failures: state.failures,
            next_eligible: time(state.next_eligible),
            last_error: state.last_error.as_ref().map(ToString::to_string),
            source: source_of(state),
        }
    }
}

fn page_availability(state: &KeyState) -> Option<(String, SchoolPageAvailability)> {
    if state.dataset != Dataset::KyomuPage.name() {
        return None;
    }
    let checked_at = state.fetched_at?.to_rfc3339();
    let unavailable = state.outcome == Some(Outcome::Unavailable);
    let (state_now, message) = if unavailable {
        let message = state.message.clone().unwrap_or_default();
        (SchoolPageAvailabilityState::Unavailable, message)
    } else {
        (SchoolPageAvailabilityState::Available, String::new())
    };
    let availability = SchoolPageAvailability {
        state: state_now,
        checked_at,
        message,
    };
    Some((format!("kyomu:{}", state.key), availability))
}
