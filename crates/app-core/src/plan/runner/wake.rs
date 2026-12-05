//! The one directive consumed by foreground timers and OS background schedulers.
use super::{
    guard, planner, snapshot, BackgroundRequest, BackgroundWork, CoreEvent, PlanEngine,
    WakeDirective, FAILURE_SHOWN,
};
use chrono::{DateTime, Utc};
use std::time::Instant;
use tokio::sync::watch;

impl PlanEngine {
    /// The shell's timer for `revision` fired. A stale revision only costs
    /// one look; the plan is evaluated again only when its own time came.
    pub(crate) fn deadline_reached(&self, revision: u64) {
        self.ensure_started();
        {
            let mut state = guard(&self.0.state);
            let now = crate::clock::now();
            if state.business_at.is_none_or(|at| at > now) {
                self.0.waits_changed.notify_one();
                return;
            }
            state.business_fired = Some(now);
            if state
                .plan_next
                .into_iter()
                .chain(state.announcement_boundary)
                .any(|at| at <= now)
            {
                state.evaluate = true;
            }
        }
        log::debug!(target: "app_core::plan", "deadline {revision} reached");
        self.0.wake.notify_one();
    }

    /// The directive as last published.
    pub(crate) fn wake_directive(&self) -> WakeDirective {
        self.0.directive.borrow().clone()
    }

    /// Every directive from now on, for a shell timer in this process.
    pub(crate) fn wake_directives(&self) -> watch::Receiver<WakeDirective> {
        self.0.directive.subscribe()
    }

    /// The earliest deadline of the plan and every duty, and what an OS
    /// background opportunity would find due, sent when it changed.
    pub(super) fn publish_directive(&self) {
        let now = crate::clock::now();
        let (plan, background_plan, waiting, duties, failures, announcement, fired) = {
            let state = guard(&self.0.state);
            let instant = Instant::now();
            // A failed run without a retry time leaves the snapshot then.
            let failures = state
                .batches
                .iter()
                .filter(|batch| {
                    snapshot::shows_run(batch.group.dataset)
                        && batch.idle()
                        && batch.failed.values().all(|failed| failed.retry.is_none())
                        && !batch.failed.is_empty()
                })
                .filter_map(|batch| batch.finished_at)
                .map(|at| {
                    now + chrono::Duration::from_std(
                        FAILURE_SHOWN.saturating_sub(instant.saturating_duration_since(at)),
                    )
                    .unwrap_or_default()
                })
                .min();
            let waiting = state.plan.iter().any(|candidate| {
                candidate.held.is_none() && planner::can_run_in_background(candidate.key.dataset)
            }) || !state.reads.is_empty();
            let duties = state
                .duties
                .iter()
                .map(|slot| (slot.duty.clone(), slot.running))
                .collect::<Vec<_>>();
            let announcement = state
                .announcement_boundary
                .filter(|_| state.facts.foreground);
            (
                state.plan_next,
                state.background_next,
                waiting,
                duties,
                failures,
                announcement,
                state.business_fired.filter(|fired| *fired <= now),
            )
        };
        // Work waiting only for a lane slot needs no timer (a read ending
        // wakes the engine), but an OS opportunity would find it due.
        // The OS background request includes all due work. The process timer
        // skips an instant it already reported so a held duty cannot hide a
        // later deadline from another duty.
        let second = |at: DateTime<Utc>| {
            DateTime::from_timestamp(
                at.timestamp() + i64::from(at.timestamp_subsec_nanos() > 0),
                0,
            )
            .unwrap_or(at)
        };
        let unreported = |at| fired.is_none_or(|fired| at > fired);
        let mut at = [plan, failures, announcement]
            .into_iter()
            .flatten()
            .map(second)
            .filter(|at| unreported(*at))
            .min();
        let mut background_network = background_plan.map(second);
        let mut local = None;
        for (duty, running) in duties {
            let Some(due) = (!running).then(|| duty.next_due()).flatten().map(second) else {
                continue;
            };
            if unreported(due) {
                at = Some(at.map_or(due, |next| due.min(next)));
            }
            let slot = match duty.work() {
                BackgroundWork::Network => &mut background_network,
                BackgroundWork::Local => &mut local,
            };
            *slot = Some(slot.map_or(due, |next| due.min(next)));
        }
        let background = [
            (
                BackgroundWork::Network,
                background_network
                    .into_iter()
                    .chain(waiting.then(|| second(now)))
                    .min(),
            ),
            (BackgroundWork::Local, local),
        ]
        .into_iter()
        .filter_map(|(work, earliest)| {
            earliest.map(|earliest| BackgroundRequest {
                work,
                earliest: earliest.max(second(now)),
            })
        })
        .collect::<Vec<_>>();
        {
            let mut state = guard(&self.0.state);
            if state.business_fired.is_some_and(|last| last > now) {
                state.business_fired = None;
            }
            state.business_at = at;
            state.business_background = background;
        }
        self.publish_wake();
    }

    /// A display-only wake never reads duties, storage or the sync plan.
    pub(super) fn publish_wake(&self) {
        let now = crate::clock::now();
        let mut due = Vec::new();
        let (at, background) = {
            let mut state = guard(&self.0.state);
            let display = state.facts.foreground && !state.facts.suspended;
            let screen = display
                .then(|| state.foreground_waits.collect_due(now, &mut due))
                .flatten();
            let operation = (!state.facts.suspended)
                .then(|| state.operations.collect_due(now, &mut due))
                .flatten();
            (
                state
                    .business_at
                    .into_iter()
                    .chain(screen)
                    .chain(operation)
                    .min(),
                state.business_background.clone(),
            )
        };
        for action in due {
            action();
        }
        let mut published = None;
        self.0.directive.send_if_modified(|current| {
            // Only a move of the deadline or of what is asked of the OS is
            // news; a past deadline renewed to now is the same one.
            let same_at = match (current.at, at) {
                (Some(current), Some(at)) => current == at || (current <= now && at <= now),
                (current, at) => current == at,
            };
            let same_background = current.background.len() == background.len()
                && current.background.iter().zip(&background).all(|(a, b)| {
                    a.work == b.work
                        && (a.earliest == b.earliest || (a.earliest <= now && b.earliest <= now))
                });
            if same_at && same_background {
                return false;
            }
            *current = WakeDirective {
                revision: current.revision.wrapping_add(1),
                at,
                background,
            };
            published = Some(current.clone());
            true
        });
        if let (Some(directive), Some(events)) = (published, self.0.events.get()) {
            let _ = events.emit(CoreEvent::WakeDirective(directive));
        }
    }
}
