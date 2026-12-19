//! Daily maintenance: what is thrown away, and the copy of the person's
//! tables that is kept.
mod school_cache;

use super::engine::{BackgroundWork, Duty};
use crate::data::DataStore;
use app_infra::http::BoxFuture;
use chrono::{DateTime, Duration, Utc};
use std::sync::{Arc, Mutex};

/// Maintenance runs this often, and first this long after start, clear of
/// startup work.
const MAINTENANCE_EVERY: Duration = Duration::days(1);
const MAINTENANCE_START: Duration = Duration::minutes(1);
const MAINTENANCE_RETRY: Duration = Duration::hours(1);
const MAINTENANCE_KEY: &str = "daily";
/// Under `local/`: the latest copy of the user tables, in the format Settings
/// imports.
pub(crate) const USER_SNAPSHOT_DIR: &str = "user-snapshot";

/// Clears what one feature outside the jobs keeps for a while. Every cleaner
/// runs on every pass, whatever the others answer.
pub(crate) type Cleaner = Box<dyn Fn(DateTime<Utc>) -> Result<(), String> + Send + Sync>;

/// Low-frequency maintenance, the only place stored things are collected:
/// unused school content (`school_cache`), retired store generations, and
/// what its `cleaners` keep (exam file caches, course downloads, on the
/// desktop the LMS write ledger). It also keeps a copy of the user tables
/// outside the store: they share one file with everything else, and cloud
/// sync is optional, so a damaged file would otherwise take them with it. Its
/// schedule survives restarts in `store-index.db`.
pub(crate) struct Maintenance {
    store: DataStore,
    cleaners: Vec<Cleaner>,
    next: Mutex<DateTime<Utc>>,
}

impl Maintenance {
    pub(crate) fn new(store: DataStore, cleaners: Vec<Cleaner>) -> Self {
        let earliest = app_infra::clock::now() + MAINTENANCE_START;
        let next = store
            .root()
            .maintenance_due(MAINTENANCE_KEY)
            .ok()
            .flatten()
            .and_then(|at| DateTime::from_timestamp(at, 0))
            .map_or(earliest, |at| at.max(earliest));
        Self {
            store,
            cleaners,
            next: Mutex::new(next),
        }
    }

    pub(crate) fn pass(&self, now: DateTime<Utc>) -> Result<(), String> {
        let cleaned: Vec<_> = self.cleaners.iter().map(|clean| clean(now)).collect();
        let gc = self
            .store
            .write(None, |transaction| school_cache::gc(transaction, now))
            .map_err(|error| error.to_string());
        let retired = self
            .store
            .root()
            .collect_retired(now)
            .map_err(|error| error.to_string());
        let snapshot = crate::backup::BackupService::new(self.store.clone())
            .write_scheduled(&self.store.paths().local(USER_SNAPSHOT_DIR))
            .map_err(|error| error.to_string());
        gc.map(|_| ())
            .and(retired.map(|_| ()))
            .and(snapshot.map(|_| ()))
            .and(cleaned.into_iter().collect())
    }
}

impl Duty for Maintenance {
    fn name(&self) -> &'static str {
        "maintenance"
    }
    fn work(&self) -> BackgroundWork {
        BackgroundWork::Local
    }
    fn next_due(&self) -> Option<DateTime<Utc>> {
        self.next.lock().ok().map(|next| *next)
    }
    fn run(self: Arc<Self>) -> BoxFuture<'static, ()> {
        Box::pin(async move {
            let duty = self.clone();
            let ran = tokio::task::spawn_blocking(move || {
                let now = app_infra::clock::now();
                let passed = duty.pass(now);
                let next = match &passed {
                    Ok(()) => now + MAINTENANCE_EVERY,
                    Err(_) => now + MAINTENANCE_RETRY,
                };
                let succeeded = passed.is_ok().then_some(now.timestamp());
                if let Err(error) = duty.store.root().schedule_maintenance(
                    MAINTENANCE_KEY,
                    succeeded,
                    next.timestamp(),
                ) {
                    crate::diagnostics::report("maintenance", &error);
                }
                if let Ok(mut slot) = duty.next.lock() {
                    *slot = next;
                }
                passed
            })
            .await;
            match ran {
                Ok(Ok(())) => {}
                Ok(Err(error)) => crate::diagnostics::report("maintenance", &error),
                Err(error) => crate::diagnostics::report("maintenance", &error),
            }
        })
    }
}
