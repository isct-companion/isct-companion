//! The one directive consumed by foreground timers and OS background
//! schedulers, and the background opportunities the OS gives.
use super::{guard, runs::failure_leaves, PlanEngine, ReadJob};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;

/// When Core next has work: a shell keeps one timer for `at` and calls
/// `Core::deadline_reached` with this revision when it fires, and asks its
/// OS for a background opportunity from `background`. Read
/// `Core::wake_directive` on start and after a missed `wake-directive`
/// event; a revision lower than the one held is older.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WakeDirective {
    pub revision: u64,
    /// The earliest deadline, possibly already past. `None`: nothing waits
    /// on time; an event or the person moves Core next.
    pub at: Option<DateTime<Utc>>,
    /// What an OS background opportunity would find due, by kind.
    pub background: Vec<BackgroundRequest>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundRequest {
    pub work: BackgroundWork,
    /// The earliest the work is due. An OS window before it finds nothing;
    /// the OS decides how late it comes.
    pub earliest: DateTime<Utc>,
}

/// What a background opportunity needs from the OS.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BackgroundWork {
    /// School and reference reads and cloud sync.
    Network,
    /// Reminders, the person's tasks and maintenance.
    Local,
}

/// Why a background opportunity ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OpportunityEnd {
    /// Core went quiet or its budget ran out.
    Finished,
    /// The OS took the time back early.
    Expired,
}

impl<J: ReadJob> PlanEngine<J> {
    /// Ignore early callbacks from a timer the shell has since rearmed.
    pub(crate) fn deadline_reached(&self, revision: u64) -> bool {
        self.ensure_started();
        {
            let mut state = guard(&self.0.state);
            let now = app_infra::clock::now();
            if self.0.directive.borrow().at.is_none_or(|at| at > now) {
                return false;
            }
            state.last_deadline_wake = Some(now);
            if state.plan_next.is_some_and(|at| at <= now) {
                state.evaluate = true;
            }
        }
        log::debug!(target: "app_core::plan", "deadline {revision} reached");
        self.0.wake.notify_one();
        true
    }

    pub(crate) fn wake_directive(&self) -> WakeDirective {
        self.0.directive.borrow().clone()
    }

    pub(crate) fn wake_directives(&self) -> watch::Receiver<WakeDirective> {
        self.0.directive.subscribe()
    }

    /// An OS background opportunity begins: reads run again when it allows
    /// the network, and the duties its kind of work allows run.
    pub(crate) fn begin_opportunity(&self, id: String, network: bool) {
        self.ensure_started();
        {
            let mut state = guard(&self.0.state);
            if network {
                state.presence_mut().suspended = false;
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
    pub(crate) fn end_opportunity(&self, id: &str, reason: OpportunityEnd) -> bool {
        let (suspended, interrupt) = {
            let mut state = guard(&self.0.state);
            let Some(network) = state.opportunities.remove(id) else {
                return false;
            };
            log::info!(target: "app_core::plan", "background opportunity {id} ended ({reason:?})");
            let foreground = state.presence().foreground;
            let network_left = state.opportunities.values().any(|network| *network);
            let mut interrupt = Vec::new();
            if network && !network_left && !foreground {
                state.presence_mut().suspended = true;
                for lease in state.leases.values() {
                    lease.cancel.cancel();
                }
                for cancel in state.running.values() {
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
            let mut state = guard(&self.0.state);
            state.last_deadline_wake = state.last_deadline_wake.filter(|fired| *fired <= now);
            let waiting = state
                .plan
                .iter()
                .any(|candidate| candidate.held.is_none() && !candidate.front_only)
                || !state.reads.is_empty();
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
                state.presence().foreground,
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
