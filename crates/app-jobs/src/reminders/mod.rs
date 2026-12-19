//! The reminder services: what is due is `app_rules::schedule::reminders`'s; here
//! it is delivered, once each, through the shell's port.
mod duty;

use app_rules::error::{Coded, ErrorCode, RuleError as ScheduleError};
use app_rules::schedule::reminders::{
    notification_plan, NotificationItem, FIRED_TTL_SECONDS, REMINDER_FIELDS, REMINDER_GRACE_SECONDS,
};
use app_rules::workspace::changes::loaded_fields;
pub use duty::Reminders;
use std::{
    collections::BTreeMap,
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{Arc, Mutex},
};

use chrono::{DateTime, Duration, FixedOffset, Utc};
use serde::Serialize;
use serde_json::Value;

#[cfg(any(test, feature = "mobile-reminders"))]
mod mobile;
#[cfg(any(test, feature = "mobile-reminders"))]
pub use mobile::{ReminderDeliveryPlan, ReminderPort, ReminderPortFacts, ReminderReceipt};

#[derive(Clone, Debug, thiserror::Error, Eq, PartialEq)]
pub enum NotificationSinkError {
    #[error("{0}")]
    Delivery(String),
}

impl Coded for NotificationSinkError {
    fn code(&self) -> ErrorCode {
        ErrorCode::Callback
    }
}

pub trait NotificationSink: Send + Sync {
    fn deliver<'a>(
        &'a self,
        item: NotificationItem,
    ) -> Pin<Box<dyn Future<Output = Result<(), NotificationSinkError>> + Send + 'a>>;
}

#[derive(Debug, thiserror::Error)]
pub enum ReminderError {
    #[error(transparent)]
    Data(#[from] app_local::store::DataError),
    #[error("{0}")]
    Storage(String),
    #[error(transparent)]
    Policy(#[from] ScheduleError),
    #[error(transparent)]
    Task(#[from] app_infra::tasks::RuntimeTaskError),
    #[error(transparent)]
    Delivery(#[from] NotificationSinkError),
}

impl Coded for ReminderError {
    fn code(&self) -> ErrorCode {
        match self {
            ReminderError::Data(e) => e.code(),
            ReminderError::Storage(_) => ErrorCode::Storage,
            ReminderError::Policy(e) => e.code(),
            ReminderError::Task(e) => e.code(),
            ReminderError::Delivery(e) => e.code(),
        }
    }
}

#[derive(Clone)]
pub struct ReminderService(Arc<ReminderInner>);

/// The reminder log's file name in `StorePaths::local`.
const REMINDER_LOG: &str = "reminders-fired.json";
/// How far ahead a pass looks for the next reminder; with none in it, the
/// next pass is this far out. A workspace change brings it forward.
const LOOKAHEAD_HOURS: i64 = 36;

struct ReminderInner {
    store: app_local::store::DataStore,
    tasks: app_infra::tasks::RuntimeTasks,
    pass: Arc<tokio::sync::Semaphore>,
    /// The desktop port posts directly when a reminder is due.
    sink: Mutex<Option<Arc<dyn NotificationSink>>>,
    /// The phone port reconciles Core's plan with its OS scheduler.
    #[cfg(feature = "mobile-reminders")]
    mobile_port: Mutex<Option<Arc<dyn ReminderPort>>>,
    /// When the next pass is due (`PlanEngine` asks); `None` before the
    /// first pass, which is due at once.
    next: Mutex<Option<DateTime<Utc>>>,
    fired_path: PathBuf,
}

impl ReminderService {
    pub fn new(store: app_local::store::DataStore) -> Self {
        let fired_path = store.paths().local(REMINDER_LOG);
        Self(Arc::new(ReminderInner {
            store,
            tasks: app_infra::tasks::RuntimeTasks::default(),
            pass: Arc::new(tokio::sync::Semaphore::new(1)),
            sink: Mutex::new(None),
            #[cfg(feature = "mobile-reminders")]
            mobile_port: Mutex::new(None),
            next: Mutex::new(None),
            fired_path,
        }))
    }

    /// The shell's notifications, for every later pass.
    pub fn attach(&self, sink: Arc<dyn NotificationSink>) {
        if let Ok(mut slot) = self.0.sink.lock() {
            *slot = Some(sink);
        }
    }

    pub(crate) fn sink(&self) -> Option<Arc<dyn NotificationSink>> {
        self.0.sink.lock().ok().and_then(|sink| sink.clone())
    }

    /// When the next pass is due. `None` without a notification port.
    pub(crate) fn next_due(&self) -> Option<DateTime<Utc>> {
        #[cfg(not(feature = "mobile-reminders"))]
        self.sink()?;
        #[cfg(feature = "mobile-reminders")]
        if self.sink().is_none() && self.mobile_port().is_none() {
            return None;
        }
        Some(
            self.0
                .next
                .lock()
                .ok()
                .and_then(|next| *next)
                .unwrap_or_else(app_infra::clock::now),
        )
    }

    /// A handle for the store's commit observer, which must not keep the
    /// service (and so the store) alive.
    pub fn changes(&self) -> ReminderChanges {
        ReminderChanges(Arc::downgrade(&self.0))
    }

    fn plan_next(&self, at: DateTime<Utc>) {
        if let Ok(mut next) = self.0.next.lock() {
            *next = Some(at);
        }
    }

    /// Claims and delivers reminders due within the five-minute grace
    /// window, and notes when the next one is due. Concurrent passes
    /// coalesce into one.
    pub(crate) async fn deliver_due(
        &self,
        sink: Arc<dyn NotificationSink>,
        now: DateTime<FixedOffset>,
    ) -> Result<bool, ReminderError> {
        if self.0.tasks.is_closed() {
            return Err(ReminderError::Task(
                app_infra::tasks::RuntimeTaskError::Stopped,
            ));
        }
        let Ok(permit) = self.0.pass.clone().try_acquire_owned() else {
            return Ok(false);
        };
        let inner = self.0.clone();
        let service = self.clone();
        self.0
            .tasks
            .run(async move {
                let _permit = permit;
                let store = inner.store.clone();
                let fired_path = inner.fired_path.clone();
                let horizon = now + Duration::hours(LOOKAHEAD_HOURS);
                let plan = tokio::task::spawn_blocking(move || {
                    if !fired_path.is_file() {
                        write_fired(&fired_path, &BTreeMap::new())?;
                    }
                    // Only what the notification plan reads.
                    let fields = loaded_fields(REMINDER_FIELDS.iter().copied());
                    let (workspace, school, _) = store.view(&fields)?;
                    let permission = workspace
                        .pointer("/settings/notifications/localPermission")
                        .and_then(Value::as_str)
                        == Some("granted");
                    if !permission {
                        return Ok::<_, ReminderError>(None);
                    }
                    Ok(Some(notification_plan(
                        &workspace,
                        &school,
                        now - Duration::seconds(REMINDER_GRACE_SECONDS),
                        horizon,
                    )?))
                })
                .await
                .map_err(app_infra::tasks::RuntimeTaskError::from)??;
                let Some(plan) = plan else {
                    // Turning permission on is a workspace change.
                    service.plan_next(horizon.with_timezone(&Utc));
                    return Ok(false);
                };
                let at = |item: &NotificationItem| {
                    DateTime::parse_from_rfc3339(&item.at)
                        .ok()
                        .map(|at| at.with_timezone(&Utc))
                };
                let now_utc = now.with_timezone(&Utc);
                let (due, later): (Vec<_>, Vec<_>) = plan
                    .items
                    .into_iter()
                    .partition(|item| at(item).is_none_or(|at| at <= now_utc));
                let next = later
                    .iter()
                    .filter_map(at)
                    .min()
                    .unwrap_or_else(|| horizon.with_timezone(&Utc));
                service.plan_next(next);
                let delivered = deliver_items(inner.fired_path.clone(), sink, due, now).await;
                if delivered.is_err() {
                    // A reminder the port refused is claimed again soon.
                    service.plan_next(next.min(now_utc + Duration::minutes(1)));
                }
                delivered
            })
            .await?
    }

    pub async fn shutdown(&self) {
        self.0.tasks.close();
        self.0.tasks.wait().await;
        if let Ok(mut sink) = self.0.sink.lock() {
            *sink = None;
        }
        #[cfg(feature = "mobile-reminders")]
        if let Ok(mut port) = self.0.mobile_port.lock() {
            *port = None;
        }
    }
}

/// [`ReminderService::changed`] through a weak handle.
#[derive(Clone)]
pub struct ReminderChanges(std::sync::Weak<ReminderInner>);

impl ReminderChanges {
    pub fn changed(&self) {
        if let Some(inner) = self.0.upgrade() {
            changed(&inner);
        }
    }
}

fn changed(inner: &ReminderInner) {
    let delay = Duration::seconds(5);
    #[cfg(feature = "mobile-reminders")]
    let delay = if inner.mobile_port.lock().is_ok_and(|port| port.is_some()) {
        // Include reconciliation in the OS opportunity that committed the
        // change. The planner can go quiet while a future duty is pending.
        Duration::zero()
    } else {
        delay
    };
    let soon = app_infra::clock::now() + delay;
    if let Ok(mut next) = inner.next.lock() {
        *next = Some(next.map_or(soon, |next| next.min(soon)));
    }
}

pub(super) async fn deliver_items(
    path: PathBuf,
    sink: Arc<dyn NotificationSink>,
    items: Vec<NotificationItem>,
    now: DateTime<FixedOffset>,
) -> Result<bool, ReminderError> {
    let mut delivered = false;
    let mut first_error = None;
    for item in items {
        let key = item.key.clone();
        let claim_path = path.clone();
        let claim_key = key.clone();
        let claimed =
            tokio::task::spawn_blocking(move || claim_fired(&claim_path, &claim_key, now))
                .await
                .map_err(app_infra::tasks::RuntimeTaskError::from)??;
        if !claimed {
            continue;
        }
        delivered = true;
        if let Err(error) = sink.deliver(item).await {
            let rollback_path = path.clone();
            let rollback_key = key.clone();
            tokio::task::spawn_blocking(move || unclaim_fired(&rollback_path, &rollback_key))
                .await
                .map_err(app_infra::tasks::RuntimeTaskError::from)??;
            if first_error.is_none() {
                first_error = Some(error);
            }
        }
    }
    if let Some(error) = first_error {
        Err(ReminderError::Delivery(error))
    } else {
        Ok(delivered)
    }
}

pub(super) fn read_fired(path: &Path) -> Result<BTreeMap<String, i64>, ReminderError> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes).unwrap_or_default()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(error) => Err(ReminderError::Storage(error.to_string())),
    }
}

fn write_fired(path: &Path, fired: &BTreeMap<String, i64>) -> Result<(), ReminderError> {
    write_history(path, fired)
}

fn write_history(path: &Path, history: &impl Serialize) -> Result<(), ReminderError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| ReminderError::Storage(error.to_string()))?;
    }
    let bytes =
        serde_json::to_vec(history).map_err(|error| ReminderError::Storage(error.to_string()))?;
    app_local::files::storage::durable_replace(path, &bytes)
        .map_err(|error| ReminderError::Storage(error.to_string()))
}

fn unclaim_fired(path: &Path, key: &str) -> Result<(), ReminderError> {
    let mut fired = read_fired(path)?;
    fired.remove(key);
    write_fired(path, &fired)
}

pub(super) fn claim_fired(
    path: &Path,
    key: &str,
    now: DateTime<FixedOffset>,
) -> Result<bool, ReminderError> {
    let mut fired = read_fired(path)?;
    if !claim_fired_entry(&mut fired, key, now) {
        return Ok(false);
    }
    write_fired(path, &fired)?;
    Ok(true)
}

fn claim_fired_entry(
    fired: &mut BTreeMap<String, i64>,
    key: &str,
    now: DateTime<FixedOffset>,
) -> bool {
    if fired.contains_key(key) {
        return false;
    }
    let now_millis = now.timestamp_millis();
    fired.insert(key.to_owned(), now_millis);
    let oldest = (now - Duration::seconds(FIRED_TTL_SECONDS)).timestamp_millis();
    fired.retain(|_, fired_at| *fired_at >= oldest);
    true
}

#[cfg(test)]
#[path = "../tests/schedule__reminders.rs"]
mod tests;
