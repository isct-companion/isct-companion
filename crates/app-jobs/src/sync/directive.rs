//! The wake directive's upkeep, and the background opportunities the OS gives.
use super::{
    super::engine::{BackgroundRequest, BackgroundWork, OpportunityEnd, WakeDirective},
    runs::failure_leaves,
    PlanEngine,
};
use app_infra::lock::Guarded;
use chrono::{DateTime, Utc};
use tokio::sync::watch;

impl PlanEngine {
    /// Ignore early callbacks from a timer the shell has since rearmed.
    pub fn deadline_reached(&self, revision: u64) -> bool {
        self.ensure_started();
        {
            let mut state = self.0.state.guard();
            let now = app_infra::clock::now();
            if self.0.directive.borrow().at.is_none_or(|at| at > now) {
                return false;
            }
            state.last_deadline_wake = Some(now);
            if state.plan_next.is_some_and(|at| at <= now) {
                state.evaluate = true;
            }
        }
        log::debug!(target: "app_jobs::engine", "deadline {revision} reached");
        self.0.wake.notify_one();
        true
    }

    pub fn wake_directive(&self) -> WakeDirective {
        self.0.directive.borrow().clone()
    }

    pub fn wake_directives(&self) -> watch::Receiver<WakeDirective> {
        self.0.directive.subscribe()
    }

    /// An OS background opportunity begins: reads run again when it allows
    /// the network, and the duties its kind of work allows run.
    pub fn begin_opportunity(&self, id: String, network: bool) {
        self.ensure_started();
        {
            let mut state = self.0.state.guard();
            if network {
                state.job.facts.presence.suspended = false;
            }
            state.opportunities.insert(id, network);
            state.evaluate = true;
        }
        self.0.wake.notify_one();
    }

    /// The opportunity `id` ended. Once no opportunity that allows the
    /// network is left and the app is not in front, no new key is leased,
    /// the rebuildable reads stop (what they leave stays wanted for the
    /// next one) and the network duties are asked to stop between steps;
    /// local commits finish. Returns whether the app is out of front with
    /// no opportunity left, so Core suspends its sessions too.
    pub fn end_opportunity(&self, id: &str, reason: OpportunityEnd) -> bool {
        let (suspended, interrupt) = {
            let mut state = self.0.state.guard();
            let Some(network) = state.opportunities.remove(id) else {
                return false;
            };
            log::info!(target: "app_jobs::engine", "background opportunity {id} ended ({reason:?})");
            let foreground = state.job.facts.presence.foreground;
            let network_left = state.opportunities.values().any(|network| *network);
            let mut interrupt = Vec::new();
            if network && !network_left && !foreground {
                state.job.facts.presence.suspended = true;
                for lease in state.leases.values() {
                    lease.cancel.cancel();
                }
                #[cfg(feature = "agent")]
                for cancel in state.requests.running.values() {
                    cancel.cancel();
                }
                interrupt = state
                    .duties
                    .iter()
                    .filter(|slot| slot.running && slot.duty.work() == BackgroundWork::Network)
                    .map(|slot| slot.duty.clone())
                    .collect();
            }
            state.evaluate = true;
            (state.opportunities.is_empty() && !foreground, interrupt)
        };
        for duty in interrupt {
            duty.interrupt();
        }
        self.0.wake.notify_one();
        suspended
    }

    /// The earliest deadline of the plan and every duty, and what an OS
    /// background opportunity would find due; `Some` when it changed.
    pub(super) fn next_directive(&self) -> Option<WakeDirective> {
        let now = app_infra::clock::now();
        let (plan, background_plan, waiting, duties, failures, foreground, fired) = {
            let mut state = self.0.state.guard();
            state.last_deadline_wake = state.last_deadline_wake.filter(|fired| *fired <= now);
            let waiting = state
                .plan
                .iter()
                .any(|candidate| candidate.held.is_none() && !candidate.front_only);
            #[cfg(feature = "agent")]
            let waiting = waiting || !state.requests.waiting.is_empty();
            let duties = state
                .duties
                .iter()
                .map(|slot| (slot.duty.clone(), slot.running))
                .collect::<Vec<_>>();
            (
                state.plan_next,
                state.background_next,
                waiting,
                duties,
                failure_leaves(&state, now),
                state.job.facts.presence.foreground,
                state.last_deadline_wake,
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
        let mut at = [plan, failures]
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
            let front_only = duty.front_only();
            if unreported(due) && (foreground || !front_only) {
                at = Some(at.map_or(due, |next| due.min(next)));
            }
            if front_only {
                continue;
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
        published
    }
}
