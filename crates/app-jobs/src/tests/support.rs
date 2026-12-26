use crate::exports::ScheduledExporter;
use app_local::{backup::BackupError, store::DataStore};
use app_rules::freshness::{Dataset, Key, KeyState, Outcome};
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Default)]
pub(crate) struct CountingExporter(pub(crate) AtomicUsize);

impl ScheduledExporter for CountingExporter {
    fn export(&self) -> Result<(), BackupError> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
}

pub(crate) fn store(name: &str) -> DataStore {
    app_local::test_support::data(&format!("isct-scheduler-{name}"))
}

pub(crate) fn add_task(store: &DataStore, id: &str, action: &str, enabled: bool) -> Value {
    store
        .put_user_record(
            "scheduled_tasks",
            json!({
                "id":id,"rev":0,"updatedAt":"2026-10-13T00:00:00Z","updatedBy":"test",
                "name":"Test task","action":action,"schedule":"launch","enabled":enabled
            }),
        )
        .unwrap()
}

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
