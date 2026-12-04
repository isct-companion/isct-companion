//! One-shot waits owned by a page or an in-flight desktop operation. Neither
//! requests an OS background opportunity or wakes the business planner.
use super::{guard, PlanEngine, Shared};
use chrono::{DateTime, Duration, Timelike, Utc};
use std::{
    collections::BTreeMap,
    sync::{Arc, Weak},
};
use tokio::sync::watch;
use uuid::Uuid;

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ScreenDeadline {
    Minute,
    Second,
    At(DateTime<Utc>),
    After(u32),
    Retry {
        first_ms: u32,
        factor: u32,
        max_ms: u32,
        attempt: u32,
    },
    ExamSearch,
}

type Key = (DateTime<Utc>, Uuid);

#[derive(Default)]
pub(super) struct Waits(BTreeMap<Key, Box<dyn FnOnce() + Send>>);

impl Waits {
    pub(super) fn clear(&mut self) {
        self.0.clear();
    }

    pub(super) fn collect_due(
        &mut self,
        now: DateTime<Utc>,
        due: &mut Vec<Box<dyn FnOnce() + Send>>,
    ) -> Option<DateTime<Utc>> {
        while let Some((&(at, _), _)) = self.0.first_key_value() {
            if at > now {
                return Some(at);
            }
            if let Some((_, action)) = self.0.pop_first() {
                due.push(action);
            }
        }
        None
    }
}

#[derive(Clone, Copy)]
enum Owner {
    Screen,
    Operation,
}

impl Owner {
    fn queue(self, state: &mut super::State) -> &mut Waits {
        match self {
            Self::Screen => &mut state.screen,
            Self::Operation => &mut state.operations,
        }
    }
}

pub struct DeadlineWait {
    owner: Owner,
    engine: Weak<Shared>,
    key: Key,
    ready: watch::Receiver<bool>,
}

impl DeadlineWait {
    /// A cancellation or engine shutdown closes the channel without firing.
    pub fn reached(&self) -> impl std::future::Future<Output = bool> + Send + 'static {
        let mut ready = self.ready.clone();
        async move {
            let result = ready.wait_for(|reached| *reached).await;
            result.is_ok()
        }
    }

    pub fn cancel(&self) {
        if let Some(engine) = self.engine.upgrade() {
            if self
                .owner
                .queue(&mut guard(&engine.state))
                .0
                .remove(&self.key)
                .is_some()
            {
                engine.waits_changed.notify_one();
            }
        }
    }
}

impl Drop for DeadlineWait {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl PlanEngine {
    pub(crate) fn screen_wait(&self, deadline: ScreenDeadline) -> DeadlineWait {
        let now = crate::clock::now();
        let at = match deadline {
            ScreenDeadline::At(at) => at,
            ScreenDeadline::ExamSearch => now + crate::exam_share::SEARCH_DELAY,
            ScreenDeadline::After(ms) => now + Duration::milliseconds(i64::from(ms)),
            ScreenDeadline::Retry {
                first_ms,
                factor,
                max_ms,
                attempt,
            } => {
                now + Duration::milliseconds(crate::backoff::delay(
                    first_ms.into(),
                    factor.into(),
                    max_ms.into(),
                    attempt,
                ))
            }
            ScreenDeadline::Minute => {
                now + Duration::seconds(60 - i64::from(now.second()))
                    - Duration::nanoseconds(i64::from(now.nanosecond()))
            }
            // OTP changes on real Unix seconds, including in the demo scene.
            ScreenDeadline::Second => {
                let system = now - crate::clock::offset();
                now + Duration::nanoseconds(
                    1_000_000_000 - i64::from(system.timestamp_subsec_nanos()),
                )
            }
        };
        self.wait_at(Owner::Screen, at)
    }

    pub(crate) async fn operation_delay(&self, delay: Duration) -> bool {
        let wait = self.wait_at(Owner::Operation, crate::clock::now() + delay);
        wait.reached().await
    }

    fn wait_at(&self, owner: Owner, at: DateTime<Utc>) -> DeadlineWait {
        let (sender, ready) = watch::channel(false);
        let key = self.schedule(
            owner,
            at,
            Box::new(move || {
                sender.send_replace(true);
            }),
        );
        DeadlineWait {
            owner,
            engine: Arc::downgrade(&self.0),
            key,
            ready,
        }
    }

    fn schedule(&self, owner: Owner, at: DateTime<Utc>, action: Box<dyn FnOnce() + Send>) -> Key {
        self.ensure_started();
        let key = (at, Uuid::new_v4());
        let mut state = guard(&self.0.state);
        if !state.stopped {
            owner.queue(&mut state).0.insert(key, action);
            self.0.waits_changed.notify_one();
        }
        key
    }
}

impl super::PlanHints {
    pub(crate) fn after(&self, delay: std::time::Duration, action: Box<dyn FnOnce() + Send>) {
        if let Some(engine) = self.engine() {
            engine.schedule(Owner::Operation, crate::clock::now() + delay, action);
        }
    }
}
