//! One-shot deadline subscriptions. Subscribers can request delivery only in
//! the foreground. Neither class requests an OS background opportunity.
use super::{guard, PlanEngine, Shared};
use crate::plan::Deadline;
use chrono::{DateTime, Duration, Timelike, Utc};
use std::{
    collections::BTreeMap,
    sync::{Arc, Weak},
};
use tokio::sync::oneshot;
use uuid::Uuid;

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

/// Dropping the subscription removes its pending callback.
pub struct DeadlineSubscription {
    engine: Weak<Shared>,
    key: Key,
    foreground_only: bool,
}

impl DeadlineSubscription {
    pub fn unsubscribe(&self) {
        if let Some(engine) = self.engine.upgrade() {
            let mut state = guard(&engine.state);
            if state
                .waits(self.foreground_only)
                .0
                .remove(&self.key)
                .is_some()
            {
                engine.waits_changed.notify_one();
            }
        }
    }
}

impl Drop for DeadlineSubscription {
    fn drop(&mut self) {
        self.unsubscribe();
    }
}

impl super::State {
    fn waits(&mut self, foreground_only: bool) -> &mut Waits {
        if foreground_only {
            &mut self.foreground_waits
        } else {
            &mut self.operations
        }
    }
}

impl Deadline {
    fn at(self) -> DateTime<Utc> {
        let now = crate::clock::now();
        match self {
            Self::At(at) => at,
            Self::After(ms) => now + Duration::milliseconds(i64::from(ms)),
            Self::Retry {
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
            Self::Minute => {
                now + Duration::seconds(60 - i64::from(now.second()))
                    - Duration::nanoseconds(i64::from(now.nanosecond()))
            }
            // OTP changes on real Unix seconds, including in the demo scene.
            Self::Second => {
                let system = now - crate::clock::offset();
                now + Duration::nanoseconds(
                    1_000_000_000 - i64::from(system.timestamp_subsec_nanos()),
                )
            }
        }
    }
}

impl PlanEngine {
    pub(crate) fn subscribe_deadline(
        &self,
        deadline: Deadline,
        foreground_only: bool,
        notify: impl FnOnce() + Send + 'static,
    ) -> DeadlineSubscription {
        let key = self.schedule(foreground_only, deadline.at(), Box::new(notify));
        DeadlineSubscription {
            engine: Arc::downgrade(&self.0),
            key,
            foreground_only,
        }
    }

    pub(crate) async fn operation_delay(&self, delay: Duration) -> bool {
        let (send, due) = oneshot::channel();
        let _subscription = self.subscribe_deadline(
            Deadline::At(crate::clock::now() + delay),
            false,
            move || {
                let _ = send.send(());
            },
        );
        due.await.is_ok()
    }

    fn schedule(
        &self,
        foreground_only: bool,
        at: DateTime<Utc>,
        action: Box<dyn FnOnce() + Send>,
    ) -> Key {
        self.ensure_started();
        let key = (at, Uuid::new_v4());
        let mut state = guard(&self.0.state);
        if !state.stopped {
            state.waits(foreground_only).0.insert(key, action);
            self.0.waits_changed.notify_one();
        }
        key
    }
}

impl super::PlanHints {
    pub(crate) fn after(&self, delay: std::time::Duration, action: Box<dyn FnOnce() + Send>) {
        if let Some(engine) = self.engine() {
            engine.schedule(false, crate::clock::now() + delay, action);
        }
    }
}
