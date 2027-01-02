//! The wake directive's upkeep, and the background opportunities the OS gives.
use super::{
    super::engine::{BackgroundRequest, BackgroundWork, Duty, OpportunityEnd, WakeDirective},
    plan_engine::State,
    runs::failure_leaves,
    PlanEngine,
};
use app_infra::lock::Guarded;
use chrono::{DateTime, Utc};
use std::sync::Arc;
use tokio::sync::watch;

impl PlanEngine {
    /// Ignore early callbacks and timers the shell has since replaced.
    pub fn deadline_reached(&self, revision: u64) -> bool {
        self.ensure_started();
        {
            let mut state = self.0.state.guard();
            let now = app_infra::clock::now();
            let current = self.0.directive.borrow();
            if current.revision != revision || current.at.is_none_or(|at| at > now) {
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
        let deadlines = Deadlines::read(&mut self.0.state.guard(), now);
        // The duties are asked outside the engine's lock.
        let duties = deadlines.duties_due();
        let at = deadlines.timer(&duties);
        let background = deadlines.background(&duties, now);

        let mut published = None;
        self.0.directive.send_if_modified(|current| {
            // Only a move of the deadline or of what is asked of the OS is
            // news; a past deadline renewed to now is the same one.
            let same_at = match (current.at, at) {
                (Some(current), Some(at)) => is_same_deadline(current, at, now),
                (current, at) => current == at,
            };
            let same_background = current.background.len() == background.len()
                && current.background.iter().zip(&background).all(|(a, b)| {
                    a.work == b.work && is_same_deadline(a.earliest, b.earliest, now)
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

/// What the engine waits for on time, as one turn finds it.
struct Deadlines {
    /// `State::plan_next`.
    plan: Option<DateTime<Utc>>,
    /// `State::background_next`.
    background_plan: Option<DateTime<Utc>>,
    /// `failure_leaves`.
    failures: Option<DateTime<Utc>>,
    /// Work waits only for a lane slot. It needs no timer (a read ending
    /// wakes the engine), but an OS opportunity would find it due.
    waits_for_slot: bool,
    /// The duties that are not running.
    idle_duties: Vec<Arc<dyn Duty>>,
    foreground: bool,
    /// The deadline the process timer reported last.
    reported: Option<DateTime<Utc>>,
}

/// When one duty is next due.
struct DutyDue {
    at: DateTime<Utc>,
    work: BackgroundWork,
    front_only: bool,
}

impl Deadlines {
    fn read(state: &mut State, now: DateTime<Utc>) -> Self {
        state.last_deadline_wake = state.last_deadline_wake.filter(|fired| *fired <= now);
        let waits_for_slot = state
            .plan
            .iter()
            .any(|candidate| candidate.held.is_none() && !candidate.front_only);
        #[cfg(feature = "agent")]
        let waits_for_slot = waits_for_slot || !state.requests.waiting.is_empty();
        let idle = state.duties.iter().filter(|slot| !slot.running);
        Self {
            plan: state.plan_next,
            background_plan: state.background_next,
            failures: failure_leaves(state, now),
            waits_for_slot,
            idle_duties: idle.map(|slot| slot.duty.clone()).collect(),
            foreground: state.job.facts.presence.foreground,
            reported: state.last_deadline_wake,
        }
    }

    fn duties_due(&self) -> Vec<DutyDue> {
        let due = self.idle_duties.iter().filter_map(|duty| {
            Some(DutyDue {
                at: whole_second(duty.next_due()?),
                work: duty.work(),
                front_only: duty.front_only(),
            })
        });
        due.collect()
    }

    /// When the process timer fires next. It skips an instant it already
    /// reported, so a held duty cannot hide a later deadline from another
    /// duty.
    fn timer(&self, duties: &[DutyDue]) -> Option<DateTime<Utc>> {
        let own = [self.plan, self.failures].into_iter().flatten();
        let duties = duties
            .iter()
            .filter(|duty| self.foreground || !duty.front_only)
            .map(|duty| duty.at);
        own.map(whole_second)
            .chain(duties)
            .filter(|at| self.reported.is_none_or(|reported| *at > reported))
            .min()
    }

    /// What to ask the OS for: all due work, by kind.
    fn background(&self, duties: &[DutyDue], now: DateTime<Utc>) -> Vec<BackgroundRequest> {
        let now = whole_second(now);
        let duty = |work| {
            let duties = duties
                .iter()
                .filter(move |duty| !duty.front_only && duty.work == work);
            duties.map(|duty| duty.at).min()
        };
        let plan = self.background_plan.map(whole_second);
        let slot = self.waits_for_slot.then_some(now);
        let network = [plan, slot, duty(BackgroundWork::Network)];
        let earliest = [
            (BackgroundWork::Network, network.into_iter().flatten().min()),
            (BackgroundWork::Local, duty(BackgroundWork::Local)),
        ];
        let requests = earliest.into_iter().filter_map(|(work, earliest)| {
            Some(BackgroundRequest {
                work,
                earliest: earliest?.max(now),
            })
        });
        requests.collect()
    }
}

/// `at`, rounded up to a whole second.
fn whole_second(at: DateTime<Utc>) -> DateTime<Utc> {
    DateTime::from_timestamp(at.timestamp() + i64::from(at.timestamp_subsec_nanos() > 0), 0)
        .unwrap_or(at)
}

/// Whether two deadlines ask for the same wake; past ones all mean now.
fn is_same_deadline(a: DateTime<Utc>, b: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    a == b || (a <= now && b <= now)
}
