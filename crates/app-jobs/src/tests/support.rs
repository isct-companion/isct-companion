use app_rules::freshness::{Dataset, Key, KeyState, Outcome};
use chrono::{DateTime, Duration, Utc};

/// 12:00 in Japan on a weekday of the third quarter.
pub(crate) fn now() -> DateTime<Utc> {
    "2026-10-20T03:00:00Z".parse().unwrap()
}

pub(crate) fn read_ago(dataset: Dataset, name: &str, age: Duration) -> (Key, KeyState) {
    stored(dataset, name, Some(now() - age), None, None)
}

pub(crate) fn stored(
    dataset: Dataset,
    name: &str,
    fetched: Option<DateTime<Utc>>,
    changed: Option<DateTime<Utc>>,
    retry_at: Option<DateTime<Utc>>,
) -> (Key, KeyState) {
    (
        Key::new(dataset, name),
        KeyState {
            dataset: dataset.name().into(),
            key: name.into(),
            fetched_at: fetched,
            validator: None,
            outcome: fetched.map(|_| Outcome::Complete),
            message: None,
            failures: u32::from(retry_at.is_some()),
            next_eligible: retry_at,
            last_error: retry_at.map(|_| app_rules::freshness::failure::ReadFailure::Timeout),
            last_used: None,
            changed_at: changed,
            due_marks: Vec::new(),
        },
    )
}
