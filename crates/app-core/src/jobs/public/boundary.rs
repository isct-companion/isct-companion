//! The moment a stored announcement starts or ends, when what Today shows
//! changes without a commit.
use crate::{
    data::DataStore,
    jobs::engine::{BackgroundWork, Duty},
};
use app_infra::http::BoxFuture;
use chrono::{DateTime, Utc};
use std::sync::{Arc, Mutex};

/// Tells the store's readers when an announcement boundary passes. It asks
/// for no time of its own out of front: announcements are only shown there.
pub(crate) struct AnnouncementBoundary {
    store: DataStore,
    times: Mutex<Times>,
}

struct Times {
    /// When to look at the stored announcements: at their next boundary, or
    /// at once after they changed.
    next: Option<DateTime<Utc>>,
    /// The boundary the last look found ahead.
    ahead: Option<DateTime<Utc>>,
}

impl AnnouncementBoundary {
    pub(crate) fn new(store: DataStore) -> Self {
        Self {
            store,
            times: Mutex::new(Times {
                next: Some(app_infra::clock::now()),
                ahead: None,
            }),
        }
    }

    /// The stored announcements changed: look again now.
    pub(crate) fn changed(&self) {
        if let Ok(mut times) = self.times.lock() {
            times.next = Some(app_infra::clock::now());
        }
    }
}

impl Duty for AnnouncementBoundary {
    fn name(&self) -> &'static str {
        "announcement-boundary"
    }
    fn work(&self) -> BackgroundWork {
        BackgroundWork::Local
    }
    fn next_due(&self) -> Option<DateTime<Utc>> {
        self.times.lock().ok()?.next
    }
    fn run(self: Arc<Self>) -> BoxFuture<'static, ()> {
        Box::pin(async move {
            if let Ok(mut times) = self.times.lock() {
                times.next = None;
            }
            let store = self.store.clone();
            let looked = tokio::task::spawn_blocking(move || {
                let now = app_infra::clock::now();
                (store.next_announcement_boundary(now), now)
            })
            .await;
            let (ahead, now) = match looked {
                Ok((Ok(ahead), now)) => (ahead, now),
                Ok((Err(error), now)) => {
                    crate::diagnostics::report("announcements", &error);
                    (None, now)
                }
                Err(error) => {
                    crate::diagnostics::report("announcements", &error);
                    return;
                }
            };
            let crossed = self.times.lock().is_ok_and(|mut times| {
                let crossed = times.ahead.is_some_and(|at| at <= now);
                times.ahead = ahead;
                // A change since the look keeps its earlier time.
                times.next = times.next.into_iter().chain(ahead).min();
                crossed
            });
            if crossed {
                self.store.announcement_boundary_reached();
            }
        })
    }
    fn front_only(&self) -> bool {
        true
    }
}
