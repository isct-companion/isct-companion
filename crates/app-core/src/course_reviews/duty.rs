//! When reviews act without the person: what waited for the network is sent,
//! and once a day the review file is asked for and the identity's copy at the
//! LMS looked at.
use super::CourseReviews;
use app_infra::{http::BoxFuture, lock::Guarded};
use app_jobs::engine::{BackgroundWork, Duty};
use app_rules::{freshness::backoff, workspace::dates::japan_today};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use std::sync::Arc;

/// The service publishes the day's file at 03:40 in Japan.
const PUBLISHED_AFTER: Duration = Duration::hours(4);
/// A page's requests within this long are one visit to the reviews.
const VISIT: Duration = Duration::minutes(10);

pub(super) struct Due {
    send: Option<DateTime<Utc>>,
    refresh: Option<DateTime<Utc>>,
    look: Option<DateTime<Utc>>,
    /// When the LMS copy was last looked at, found or not.
    looked: Option<DateTime<Utc>>,
    failures: u32,
}

impl Due {
    pub(super) fn now() -> Self {
        let now = Some(app_infra::clock::now());
        Self {
            send: now,
            refresh: now,
            look: now,
            looked: None,
            failures: 0,
        }
    }

    pub(super) fn refresh_now(&mut self) {
        // A failed try keeps its pause.
        if self.failures == 0 {
            self.refresh = Some(app_infra::clock::now());
        }
    }

    /// Whether this visit is the first in a while, which looks now.
    pub(super) fn look_now(&mut self) -> bool {
        let now = app_infra::clock::now();
        let due = self.looked.is_none_or(|at| now - at >= VISIT);
        if due {
            self.look = Some(now);
        }
        due
    }

    pub(super) fn send_later(&mut self) {
        self.failures += 1;
        self.send = Some(app_infra::clock::now() + backoff(self.failures));
    }
}

/// The day of the newest file the service has: before today's is out, yesterday.
pub(super) fn file_day(now: DateTime<Utc>) -> NaiveDate {
    japan_today(now - PUBLISHED_AFTER)
}

/// When the next file is out, spread over three hours so that not every device
/// asks at once.
fn next_file(now: DateTime<Utc>) -> DateTime<Utc> {
    let today = file_day(now).and_time(chrono::NaiveTime::MIN).and_utc();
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
        [due.send, due.refresh, due.look]
            .into_iter()
            .flatten()
            .min()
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
                (due.send, due.refresh, due.look) = (None, None, None);
                return;
            }
            let now = app_infra::clock::now();
            let (send, refresh, look) = {
                let due = self.due.guard();
                let past = |at: Option<DateTime<Utc>>| at.is_some_and(|at| at <= now);
                (past(due.send), past(due.refresh), past(due.look))
            };
            if look {
                {
                    let mut due = self.due.guard();
                    due.looked = Some(now);
                    due.look = Some(next_file(now));
                }
                self.learn_own().await;
                // Another device may have deleted the identity.
                if !self.identity.found().await && self.identity.gone() {
                    if let Err(error) = self.forget_on_device() {
                        app_infra::diagnostics::report("course-reviews", &error);
                    }
                    return;
                }
            }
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
                    next_file(now)
                });
            }
        })
    }
}
