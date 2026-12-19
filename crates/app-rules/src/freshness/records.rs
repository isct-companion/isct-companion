//! The freshness of every key as the workspace carries it, for shells that show
//! how old data is.
use crate::error::RuleError;
use crate::freshness::reference::source_of;
use crate::freshness::{Dataset, KeyState, Outcome};
use crate::workspace::contracts::{SchoolPageAvailability, SchoolPageAvailabilityState};
use chrono::{DateTime, Utc};
use serde_json::{json, Map, Value};

/// The workspace fields the keys' states make: `freshness` and
/// `pageAvailability`.
pub fn freshness_records(states: &[KeyState]) -> Result<Value, RuleError> {
    Ok(json!({
        "freshness": freshness_from(states),
        "pageAvailability": page_availability_from(states)?,
    }))
}

/// `dataset/key` → when the key was last read in full and how its latest
/// attempt went, for shells that show data age.
fn freshness_from(states: &[KeyState]) -> Value {
    let time = |at: Option<DateTime<Utc>>| at.map(|at| at.to_rfc3339());
    Value::Object(
        states
            .iter()
            .map(|state| {
                (
                    format!("{}/{}", state.dataset, state.key),
                    json!({
                        "fetchedAt": time(state.fetched_at),
                        "outcome": state.outcome,
                        "message": state.message,
                        "failures": state.failures,
                        "nextEligible": time(state.next_eligible),
                        "lastError": state.last_error.as_ref().map(ToString::to_string),
                        "source": source_of(state),
                    }),
                )
            })
            .collect(),
    )
}

/// The latest complete read of each 教務Web page, keyed `kyomu:<kind>`.
fn page_availability_from(states: &[KeyState]) -> Result<Value, RuleError> {
    let mut availability = Map::new();
    for state in states
        .iter()
        .filter(|state| state.dataset == Dataset::KyomuPage.name())
    {
        let Some(checked_at) = state.fetched_at else {
            continue;
        };
        let unavailable = state.outcome == Some(Outcome::Unavailable);
        availability.insert(
            format!("kyomu:{}", state.key),
            serde_json::to_value(SchoolPageAvailability {
                state: if unavailable {
                    SchoolPageAvailabilityState::Unavailable
                } else {
                    SchoolPageAvailabilityState::Available
                },
                checked_at: checked_at.to_rfc3339(),
                message: if unavailable {
                    state.message.clone().unwrap_or_default()
                } else {
                    String::new()
                },
            })
            .map_err(RuleError::from)?,
        );
    }
    Ok(Value::Object(availability))
}
