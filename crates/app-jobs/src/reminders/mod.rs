//! The reminder services: what is due is `app_rules::schedule::reminders`'s; here
//! it is delivered, once each, through the shell's port.
mod duty;

use app_rules::error::{Coded, ErrorCode, RuleError as ScheduleError};
use app_rules::schedule::reminders::{
    notification_plan, NotificationItem, FIRED_TTL_SECONDS, REMINDER_FIELDS, REMINDER_GRACE_SECONDS,
};
use app_rules::workspace::changes::loaded_fields;

use std::{
    collections::BTreeMap,
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{Arc, Mutex},
};

use chrono::{DateTime, Duration, FixedOffset, Utc};
use serde::Serialize;

#[cfg(any(test, feature = "mobile-reminders"))]
mod mobile;
#[cfg(any(test, feature = "mobile-reminders"))]
pub use mobile::ReminderPort;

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

    fn params(&self) -> std::collections::HashMap<String, String> {
        match self {
            Self::Data(error) => error.params(),
            Self::Policy(error) => error.params(),
            Self::Delivery(error) => error.params(),
            Self::Task(error) => error.params(),
            _ => Default::default(),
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
            return Err(ReminderError::Task(app_infra::tasks::RuntimeTaskError::Stopped));
        }
        let Ok(permit) = self.0.pass.clone().try_acquire_owned() else {
            return Ok(false);
        };
        let service = self.clone();
        self.0
            .tasks
            .run(async move {
                let _permit = permit;
                service.pass(sink, now).await
            })
            .await?
    }

    async fn pass(
        &self,
        sink: Arc<dyn NotificationSink>,
        now: DateTime<FixedOffset>,
    ) -> Result<bool, ReminderError> {
        let horizon = now + Duration::hours(LOOKAHEAD_HOURS);
        let Some(items) = self.reminders_until(horizon, now).await? else {
            // Turning permission on is a workspace change.
            self.plan_next(horizon.with_timezone(&Utc));
            return Ok(false);
        };

        let at = |item: &NotificationItem| {
            DateTime::parse_from_rfc3339(&item.at)
                .ok()
                .map(|at| at.with_timezone(&Utc))
        };
        let now_utc = now.with_timezone(&Utc);
        let (due, later): (Vec<_>, Vec<_>) = items
            .into_iter()
            .partition(|item| at(item).is_none_or(|at| at <= now_utc));
        let next = later.iter().filter_map(at).min();
        let next = next.unwrap_or_else(|| horizon.with_timezone(&Utc));
        self.plan_next(next);

        let delivered = deliver_items(self.0.fired_path.clone(), sink, due, now).await;
        if delivered.is_err() {
            // A reminder the port refused is claimed again soon.
            self.plan_next(next.min(now_utc + Duration::minutes(1)));
        }
        delivered
    }

    /// The reminders from the grace window on; `None` while the person does
    /// not let the app notify.
    async fn reminders_until(
        &self,
        horizon: DateTime<FixedOffset>,
        now: DateTime<FixedOffset>,
    ) -> Result<Option<Vec<NotificationItem>>, ReminderError> {
        let inner = self.0.clone();
        blocking(move || {
            if !inner.fired_path.is_file() {
                write_log(&inner.fired_path, &BTreeMap::<String, i64>::new())?;
            }
            // Only what the notification plan reads.
            let fields = loaded_fields(REMINDER_FIELDS.iter().copied());
            let (workspace, school, _) = inner.store.view(&fields)?;
            if workspace.settings.notifications.local_permission != "granted" {
                return Ok(None);
            }
            let since = now - Duration::seconds(REMINDER_GRACE_SECONDS);
            let plan = notification_plan(&workspace, &school, since, horizon)?;
            Ok(Some(plan.items))
        })
        .await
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

/// Tells the service that the workspace changed, through a weak handle.
#[derive(Clone)]
pub struct ReminderChanges(std::sync::Weak<ReminderInner>);

impl ReminderChanges {
    pub fn changed(&self) {
        let Some(inner) = self.0.upgrade() else {
            return;
        };
        let delay = Duration::seconds(5);
        #[cfg(feature = "mobile-reminders")]
        let delay = if inner.mobile_port.lock().is_ok_and(|port| port.is_some()) {
            // Include reconciliation in the OS opportunity that committed the
            // change. The planner can go quiet while a future duty is pending.
            Duration::zero()
        } else {
            delay
        };
        inner.bring_next_forward(app_infra::clock::now() + delay);
    }
}

impl ReminderInner {
    fn bring_next_forward(&self, at: DateTime<Utc>) {
        if let Ok(mut next) = self.next.lock() {
            *next = Some(next.map_or(at, |next| next.min(at)));
        }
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
        let (log, key) = (path.clone(), item.key.clone());
        if !blocking(move || claim_fired(&log, &key, now)).await? {
            continue;
        }
        delivered = true;
        let (log, key) = (path.clone(), item.key.clone());
        if let Err(error) = sink.deliver(item).await {
            blocking(move || unclaim_fired(&log, &key)).await?;
            first_error.get_or_insert(error);
        }
    }
    match first_error {
        Some(error) => Err(ReminderError::Delivery(error)),
        None => Ok(delivered),
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, ReminderError> + Send + 'static,
) -> Result<T, ReminderError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(app_infra::tasks::RuntimeTaskError::from)?
}

pub(super) fn read_fired(path: &Path) -> Result<BTreeMap<String, i64>, ReminderError> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes).unwrap_or_default()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(error) => Err(ReminderError::Storage(error.to_string())),
    }
}

fn write_log(path: &Path, log: &impl Serialize) -> Result<(), ReminderError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| ReminderError::Storage(error.to_string()))?;
    }
    let bytes =
        serde_json::to_vec(log).map_err(|error| ReminderError::Storage(error.to_string()))?;
    app_infra::files::durable_replace(path, &bytes)
        .map_err(|error| ReminderError::Storage(app_infra::files::failure_text(&error)))
}

fn unclaim_fired(path: &Path, key: &str) -> Result<(), ReminderError> {
    let mut fired = read_fired(path)?;
    fired.remove(key);
    write_log(path, &fired)
}

pub(super) fn claim_fired(
    path: &Path,
    key: &str,
    now: DateTime<FixedOffset>,
) -> Result<bool, ReminderError> {
    let mut fired = read_fired(path)?;
    if fired.contains_key(key) {
        return Ok(false);
    }
    fired.insert(key.to_owned(), now.timestamp_millis());
    let oldest = (now - Duration::seconds(FIRED_TTL_SECONDS)).timestamp_millis();
    fired.retain(|_, fired_at| *fired_at >= oldest);
    write_log(path, &fired)?;
    Ok(true)
}

#[cfg(test)]
#[path = "../tests/schedule__reminders.rs"]
mod tests;
