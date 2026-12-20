//! The duties the engine holds, and starting those that are due.
use super::{
    super::engine::{BackgroundWork, Duty},
    plan_engine::State,
    PlanEngine,
};
use app_infra::lock::Guarded;
use std::sync::Arc;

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
pub(super) fn allowed_work(state: &State) -> impl Fn(BackgroundWork) -> bool {
    let all = !state.job.facts.presence.suspended;
    let local = !state.opportunities.is_empty();
    let network = state.opportunities.values().any(|network| *network);
    move |work| {
        all || match work {
            BackgroundWork::Local => local,
            BackgroundWork::Network => network,
        }
    }
}

impl PlanEngine {
    /// Adds a deadline duty; the engine runs it whenever it is due.
    pub fn register(&self, duty: Arc<dyn Duty>) {
        self.0.state.guard().duties.push(Slot::new(duty));
        self.0.wake.notify_one();
    }

    /// A duty brought its next time forward: look again now.
    pub fn duties_changed(&self) {
        self.0.wake.notify_one();
    }

    /// Starts every duty that is due and that the facts allow (a suspended
    /// app runs only what its background opportunity allows).
    pub(super) fn run_duties(&self) {
        let Some(handle) = self.0.runtime.get().cloned() else {
            return;
        };
        let idle = {
            let state = self.0.state.guard();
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
                let mut state = self.0.state.guard();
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
                log::debug!(target: "app_jobs::engine", "{name} runs");
                duty.run().await;
                if let Some(slot) = engine.0.state.guard().duties.get_mut(index) {
                    slot.running = false;
                }
                engine.0.wake.notify_one();
            });
            if !started {
                if let Some(slot) = self.0.state.guard().duties.get_mut(index) {
                    slot.running = false;
                }
            }
        }
    }
}
