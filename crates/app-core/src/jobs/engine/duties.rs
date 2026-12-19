//! Deadline work besides keyed reads (`approach/core-deadline-plan`).
//!
//! A domain service keeps its own rules and state and answers one question,
//! [`Duty::next_due`]; the engine runs [`Duty::run`] once that time has come,
//! one run of a duty at a time, owned by the engine's tasks so shutdown
//! drains it. A service whose inputs changed brings its own `next_due`
//! forward and calls `PlanEngine::duties_changed`; none keeps a timer.
use super::{guard, BackgroundWork, PlanEngine, ReadJob, State};
use app_infra::http::BoxFuture;
use chrono::{DateTime, Utc};
use std::sync::Arc;

pub(crate) trait Duty: Send + Sync + 'static {
    /// For logs.
    fn name(&self) -> &'static str;
    /// What an OS background opportunity must allow for it to run.
    fn work(&self) -> BackgroundWork;
    /// When it next wants to run; `None` while only an event can make it
    /// due. Called after every engine turn, so it reads memory only.
    fn next_due(&self) -> Option<DateTime<Utc>>;
    /// Runs what is due and notes the next time. Errors are its own to
    /// report.
    fn run(self: Arc<Self>) -> BoxFuture<'static, ()>;
    /// The OS took the background time back while it runs: stop between
    /// steps, keeping what is left for its next run.
    fn interrupt(&self) {}
    /// Whether only someone looking at the app needs it on time: out of
    /// front it sets no timer and asks the OS for no opportunity.
    fn front_only(&self) -> bool {
        false
    }
}

/// One duty as the engine holds it.
pub(super) struct Slot {
    pub(super) duty: Arc<dyn Duty>,
    pub(super) running: bool,
}

impl Slot {
    fn new(duty: Arc<dyn Duty>) -> Self {
        Self {
            duty,
            running: false,
        }
    }
}

/// Which duties the facts allow: all of them in front or running, and in
/// the background what the opportunity allows.
pub(super) fn allowed_work<J: ReadJob>(state: &State<J>) -> impl Fn(BackgroundWork) -> bool {
    let all = !state.presence().suspended;
    let local = !state.opportunities.is_empty();
    let network = state.opportunities.values().any(|network| *network);
    move |work| {
        all || match work {
            BackgroundWork::Local => local,
            BackgroundWork::Network => network,
        }
    }
}

impl<J: ReadJob> PlanEngine<J> {
    /// Adds a deadline duty; the engine runs it whenever it is due.
    pub(crate) fn register(&self, duty: Arc<dyn Duty>) {
        guard(&self.0.state).duties.push(Slot::new(duty));
        self.0.wake.notify_one();
    }

    /// A duty brought its next time forward: look again now.
    pub(crate) fn duties_changed(&self) {
        self.0.wake.notify_one();
    }

    /// Starts every duty that is due and that the facts allow (a suspended
    /// app runs only what its background opportunity allows).
    pub(super) fn run_duties(&self) {
        let Some(handle) = self.0.runtime.get().cloned() else {
            return;
        };
        let idle = {
            let state = guard(&self.0.state);
            if state.stopped {
                return;
            }
            let allowed = allowed_work(&state);
            state
                .duties
                .iter()
                .enumerate()
                .filter(|(_, slot)| !slot.running && allowed(slot.duty.work()))
                .map(|(index, slot)| (index, slot.duty.clone()))
                .collect::<Vec<_>>()
        };
        for (index, duty) in idle {
            if !duty
                .next_due()
                .is_some_and(|at| at <= app_infra::clock::now())
            {
                continue;
            }
            {
                let mut state = guard(&self.0.state);
                let Some(slot) = state.duties.get_mut(index) else {
                    continue;
                };
                if slot.running {
                    continue;
                }
                slot.running = true;
            }
            let engine = self.clone();
            let name = duty.name();
            let started = self.0.tasks.spawn_on(&handle, async move {
                log::debug!(target: "app_core::plan", "{name} runs");
                duty.run().await;
                if let Some(slot) = guard(&engine.0.state).duties.get_mut(index) {
                    slot.running = false;
                }
                engine.0.wake.notify_one();
            });
            if !started {
                if let Some(slot) = guard(&self.0.state).duties.get_mut(index) {
                    slot.running = false;
                }
            }
        }
    }
}
