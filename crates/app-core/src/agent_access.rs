//! Whether local agents may connect: the desktop's MCP listener as a duty of
//! the plan engine, started and stopped to match the person's setting. The
//! shell owns the socket and `agent` the tools.
use app_infra::{clock, http::BoxFuture};
use app_jobs::engine::{BackgroundWork, Duty};
use app_local::store::DataStore;
use app_rules::freshness::backoff;
use chrono::{DateTime, Duration, Utc};
use std::sync::{Arc, Mutex};

/// The desktop's MCP listener: started or stopped to match the "Allow
/// local agents" setting, which may change outside Settings (a backup
/// restore, cloud sync). The shell owns the socket.
pub trait AgentListener: Send + Sync {
    /// Starts or stops listening to match `enabled`. `false` when a start
    /// failed, which the shell logs and shows; Core tries again later.
    fn reconcile(&self, enabled: bool) -> BoxFuture<'_, bool>;
}

/// When a failed start is tried again: 5 s, doubled, at most 5 min.
const LISTENER_RETRY: i64 = 5;
const LISTENER_RETRY_MAX: i64 = 5 * 60;

pub(crate) struct AgentAccess {
    store: DataStore,
    listener: Mutex<Option<Arc<dyn AgentListener>>>,
    /// When to reconcile again: at once after the setting changed, later
    /// after a failed start, never otherwise.
    next: Mutex<Option<DateTime<Utc>>>,
    failures: std::sync::atomic::AtomicU32,
}

impl AgentAccess {
    pub(crate) fn new(store: DataStore) -> Self {
        Self {
            store,
            listener: Mutex::new(None),
            next: Mutex::new(None),
            failures: std::sync::atomic::AtomicU32::new(0),
        }
    }

    pub(crate) fn attach(&self, listener: Arc<dyn AgentListener>) {
        if let Ok(mut slot) = self.listener.lock() {
            *slot = Some(listener);
        }
        self.changed();
    }

    /// The setting may have changed: reconcile now.
    pub(crate) fn changed(&self) {
        if let Ok(mut next) = self.next.lock() {
            *next = Some(clock::now());
        }
    }

    pub(crate) fn detach(&self) {
        if let Ok(mut slot) = self.listener.lock() {
            *slot = None;
        }
    }
}

impl Duty for AgentAccess {
    fn name(&self) -> &'static str {
        "agent-listener"
    }
    fn work(&self) -> BackgroundWork {
        BackgroundWork::Local
    }
    fn next_due(&self) -> Option<DateTime<Utc>> {
        self.listener.lock().ok()?.as_ref()?;
        self.next.lock().ok().and_then(|next| *next)
    }
    fn run(self: Arc<Self>) -> BoxFuture<'static, ()> {
        Box::pin(async move {
            let Some(listener) = self.listener.lock().ok().and_then(|slot| slot.clone()) else {
                return;
            };
            if let Ok(mut next) = self.next.lock() {
                *next = None;
            }
            let store = self.store.clone();
            // A setting that cannot be read stops the listener (fail closed).
            let enabled = tokio::task::spawn_blocking(move || store.agent_access_enabled())
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or(false);
            use std::sync::atomic::Ordering;
            if listener.reconcile(enabled).await {
                self.failures.store(0, Ordering::Release);
                return;
            }
            let failures = self.failures.fetch_add(1, Ordering::AcqRel);
            let wait = backoff::delay(LISTENER_RETRY, 2, LISTENER_RETRY_MAX, failures);
            if let Ok(mut next) = self.next.lock() {
                let retry = clock::now() + Duration::seconds(wait);
                *next = Some(next.map_or(retry, |next| next.min(retry)));
            }
        })
    }
}
