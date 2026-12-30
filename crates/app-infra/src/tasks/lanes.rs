//! The lanes transfers wait in, by size: small ones several at a time, the
//! person's ahead of the background's, and large or unknown ones singly.

use super::{RuntimeTaskError, RuntimeTasks};
use std::sync::{Arc, Mutex};
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore};

const SMALL_FILE: u64 = 2 * 1024 * 1024;
/// How many small transfers run at once.
const SMALL_PLACES: usize = 4;

pub struct Lanes {
    small: Arc<SmallPool>,
    large: Arc<Semaphore>,
}

impl Default for Lanes {
    fn default() -> Self {
        Self {
            small: Arc::new(SmallPool::default()),
            large: Arc::new(Semaphore::new(1)),
        }
    }
}

/// A place in a lane, given back when dropped.
pub struct LanePermit {
    _small: Option<SmallPermit>,
    _large: Option<OwnedSemaphorePermit>,
}

impl Lanes {
    /// Waits for a place for `size` bytes (0: unknown), as the person's own
    /// request when `foreground`; `tasks` closing ends the wait.
    pub async fn enter(
        &self,
        size: u64,
        foreground: bool,
        tasks: &RuntimeTasks,
    ) -> Result<LanePermit, RuntimeTaskError> {
        let (small, large) = if uses_small_lane(size) {
            (Some(self.small.acquire(foreground, tasks).await?), None)
        } else {
            let permit = tokio::select! {
                _ = tasks.closed() => return Err(RuntimeTaskError::Stopped),
                permit = self.large.clone().acquire_owned() => {
                    permit.map_err(|_| RuntimeTaskError::Stopped)?
                }
            };
            (None, Some(permit))
        };
        Ok(LanePermit { _small: small, _large: large })
    }
}

fn uses_small_lane(size: u64) -> bool {
    size > 0 && size <= SMALL_FILE
}

#[derive(Default)]
struct SmallPoolState {
    active: usize,
    foreground_waiters: usize,
}

#[derive(Default)]
struct SmallPool {
    state: Mutex<SmallPoolState>,
    changed: Notify,
}

struct SmallPermit(Arc<SmallPool>);

impl Drop for SmallPermit {
    fn drop(&mut self) {
        if let Ok(mut state) = self.0.state.lock() {
            state.active = state.active.saturating_sub(1);
        }
        self.0.changed.notify_waiters();
    }
}

struct ForegroundWaiter {
    pool: Arc<SmallPool>,
    registered: bool,
}

impl Drop for ForegroundWaiter {
    fn drop(&mut self) {
        if !self.registered {
            return;
        }
        if let Ok(mut state) = self.pool.state.lock() {
            state.foreground_waiters = state.foreground_waiters.saturating_sub(1);
        }
        self.pool.changed.notify_waiters();
    }
}

impl SmallPool {
    async fn acquire(
        self: &Arc<Self>,
        foreground: bool,
        tasks: &RuntimeTasks,
    ) -> Result<SmallPermit, RuntimeTaskError> {
        let mut waiter = ForegroundWaiter {
            pool: self.clone(),
            registered: false,
        };
        loop {
            let changed = self.changed.notified();
            tokio::pin!(changed);
            // `notified()` alone is lazy. Enable it before inspecting state so
            // notify_waiters cannot be lost between the check and the await.
            changed.as_mut().enable();
            {
                let mut state = self.state.lock().map_err(|_| RuntimeTaskError::Panicked)?;
                if state.active < SMALL_PLACES && (foreground || state.foreground_waiters == 0) {
                    state.active += 1;
                    if waiter.registered {
                        state.foreground_waiters = state.foreground_waiters.saturating_sub(1);
                        waiter.registered = false;
                    }
                    return Ok(SmallPermit(self.clone()));
                }
                if foreground && !waiter.registered {
                    state.foreground_waiters += 1;
                    waiter.registered = true;
                }
            }
            tokio::select! {
                _ = tasks.closed() => return Err(RuntimeTaskError::Stopped),
                _ = &mut changed => {}
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/lanes.rs"]
mod tests;
