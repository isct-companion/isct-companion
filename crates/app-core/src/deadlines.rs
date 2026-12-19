//! The old path of the jobs' duties (`app_jobs`), and the [`Duty`]s of
//! features that live outside the jobs: these adapters tell the engine when
//! each is next due and run it then.
#[cfg(any(feature = "agent", feature = "campus-vpn"))]
use app_infra::http::BoxFuture;
#[cfg(test)]
pub(crate) use app_jobs::cleanup::USER_SNAPSHOT_DIR;
#[cfg(any(feature = "agent", feature = "campus-vpn"))]
use app_jobs::engine::{BackgroundWork, Duty};
pub(crate) use app_jobs::{
    cleanup::{Cleaner, Maintenance},
    cloud::Cloud,
    exports::Scheduled,
    reminders::Reminders,
    school::SessionPauses,
};
#[cfg(feature = "agent")]
use app_local::store::DataStore;
#[cfg(feature = "agent")]
use chrono::Duration;
#[cfg(any(feature = "agent", feature = "campus-vpn"))]
use chrono::{DateTime, Utc};
#[cfg(any(feature = "agent", feature = "campus-vpn"))]
use std::sync::Arc;
#[cfg(feature = "agent")]
use std::sync::Mutex;

/// Where Core keeps the ScienceTokyoExam client once a shell opens it.
#[cfg(not(feature = "demo"))]
pub(crate) type ExamShareSlot =
    std::sync::Arc<std::sync::OnceLock<std::sync::Arc<crate::exam_share::ExamShare>>>;

/// The desktop's MCP listener: started or stopped to match the "Allow
/// local agents" setting, which may change outside Settings (a backup
/// restore, cloud sync). The shell owns the socket.
#[cfg(feature = "agent")]
pub trait AgentListener: Send + Sync {
    /// Starts or stops listening to match `enabled`. `false` when a start
    /// failed, which the shell logs and shows; Core tries again later.
    fn reconcile(&self, enabled: bool) -> BoxFuture<'_, bool>;
}

/// When a failed start is tried again: 5 s, doubled, at most 5 min.
#[cfg(feature = "agent")]
const LISTENER_RETRY: i64 = 5;
#[cfg(feature = "agent")]
const LISTENER_RETRY_MAX: i64 = 5 * 60;

#[cfg(feature = "agent")]
pub(crate) struct AgentAccess {
    store: DataStore,
    listener: Mutex<Option<Arc<dyn AgentListener>>>,
    /// When to reconcile again: at once after the setting changed, later
    /// after a failed start, never otherwise.
    next: Mutex<Option<DateTime<Utc>>>,
    failures: std::sync::atomic::AtomicU32,
}

#[cfg(feature = "agent")]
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
            *next = Some(crate::clock::now());
        }
    }

    pub(crate) fn detach(&self) {
        if let Ok(mut slot) = self.listener.lock() {
            *slot = None;
        }
    }
}

#[cfg(feature = "agent")]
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
            let wait = crate::backoff::delay(LISTENER_RETRY, 2, LISTENER_RETRY_MAX, failures);
            if let Ok(mut next) = self.next.lock() {
                let retry = crate::clock::now() + Duration::seconds(wait);
                *next = Some(next.map_or(retry, |next| next.min(retry)));
            }
        })
    }
}

/// The LMS writes whose outcome is unknown, read until the LMS shows one,
/// and the assignments a settled write changed, read again
/// (`approach/lms-submission-contract`).
#[cfg(feature = "agent")]
pub(crate) struct SubmissionChecks(pub(crate) crate::submissions::SubmissionService);

#[cfg(feature = "agent")]
impl Duty for SubmissionChecks {
    fn name(&self) -> &'static str {
        "submission-checks"
    }
    fn work(&self) -> BackgroundWork {
        BackgroundWork::Network
    }
    fn next_due(&self) -> Option<DateTime<Utc>> {
        self.0.next_due()
    }
    fn run(self: Arc<Self>) -> BoxFuture<'static, ()> {
        Box::pin(async move {
            if let Err(error) = self.0.run_due().await {
                crate::diagnostics::report("submissions", &error);
            }
        })
    }
}

/// The campus VPN session's end, and the tunnel's state while it is up.
#[cfg(feature = "campus-vpn")]
pub(crate) struct VpnDeadlines {
    pub(crate) service: Arc<crate::vpn::VpnService>,
    pub(crate) listener: Arc<dyn crate::vpn::VpnListener>,
}

#[cfg(feature = "campus-vpn")]
impl Duty for VpnDeadlines {
    fn name(&self) -> &'static str {
        "campus-vpn"
    }
    fn work(&self) -> BackgroundWork {
        BackgroundWork::Local
    }
    fn next_due(&self) -> Option<DateTime<Utc>> {
        self.service.next_due()
    }
    fn run(self: Arc<Self>) -> BoxFuture<'static, ()> {
        Box::pin(async move {
            let service = self.service.clone();
            // The helper's socket blocks.
            match tokio::task::spawn_blocking(move || service.watch(crate::clock::now())).await {
                Ok(check) => self.listener.checked(check),
                Err(error) => crate::diagnostics::report("campus-vpn", &error),
            }
        })
    }
}
