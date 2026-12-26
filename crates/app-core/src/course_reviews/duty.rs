//! When reviews act without the person: what waited for the network is sent,
//! and the review file is asked for once a day.
use super::CourseReviews;
use app_infra::{http::BoxFuture, lock::Guarded};
use app_jobs::engine::{BackgroundWork, Duty};
use app_rules::{freshness::backoff, workspace::dates::japan_today};
use chrono::{DateTime, Duration, Utc};
use std::sync::Arc;

/// The service publishes the day's file at 03:40 in Japan.
const PUBLISHED_AFTER: Duration = Duration::hours(4);

pub(super) struct Due {
    send: Option<DateTime<Utc>>,
    refresh: Option<DateTime<Utc>>,
    failures: u32,
}

impl Due {
    pub(super) fn now() -> Self {
        let now = Some(app_infra::clock::now());
        Self {
            send: now,
            refresh: now,
            failures: 0,
        }
    }

    pub(super) fn refresh_now(&mut self) {
        // A failed try keeps its pause.
        if self.failures == 0 {
            self.refresh = Some(app_infra::clock::now());
        }
    }

    pub(super) fn send_later(&mut self) {
        self.failures += 1;
        self.send = Some(app_infra::clock::now() + backoff(self.failures));
    }
}

/// The next day's file, spread over three hours so that not every device
/// asks at once.
fn tomorrow(now: DateTime<Utc>) -> DateTime<Utc> {
    let today = japan_today(now).and_time(chrono::NaiveTime::MIN).and_utc();
    let spread = i64::from(uuid::Uuid::new_v4().as_bytes()[0]) * 180 / 256;
    today - Duration::hours(9) + Duration::days(1) + PUBLISHED_AFTER + Duration::minutes(spread)
}

impl Duty for CourseReviews {
    fn name(&self) -> &'static str {
        "course-reviews"
    }

    fn work(&self) -> BackgroundWork {
        BackgroundWork::Network
    }

    fn next_due(&self) -> Option<DateTime<Utc>> {
        let due = self.due.guard();
        [due.send, due.refresh].into_iter().flatten().min()
    }

    fn run(self: Arc<Self>) -> BoxFuture<'static, ()> {
        Box::pin(async move {
            // The first visit to the reviews registers the pen; nothing
            // happens before the person made it.
            if !self
                .identity
                .held()
                .is_ok_and(|identity| identity.registered)
            {
                let mut due = self.due.guard();
                (due.send, due.refresh) = (None, None);
                return;
            }
            let now = app_infra::clock::now();
            let (send, refresh) = {
                let due = self.due.guard();
                let past = |at: Option<DateTime<Utc>>| at.is_some_and(|at| at <= now);
                (past(due.send), past(due.refresh))
            };
            let sent = if send { self.send().await } else { Ok(()) };
            let refreshed = if refresh {
                self.refresh().await
            } else {
                Ok(())
            };
            let mut due = self.due.guard();
            for error in [&sent, &refreshed]
                .into_iter()
                .filter_map(|done| done.as_ref().err())
            {
                app_infra::diagnostics::report("course-reviews", error);
            }
            // A refused draft waits for its author, so only a service that
            // could not be reached is tried again.
            let again_send = sent.as_ref().is_err_and(|error| error.offline());
            due.failures = if again_send || refreshed.is_err() {
                due.failures + 1
            } else {
                0
            };
            let later = now + backoff(due.failures.max(1));
            if send {
                due.send = again_send.then_some(later);
            }
            if refresh {
                due.refresh = Some(if refreshed.is_err() {
                    later
                } else {
                    tomorrow(now)
                });
            }
        })
    }
}
