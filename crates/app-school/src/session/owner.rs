//! The account owner: every change of an account's session passes it.
//!
//! An operation first takes a permit stamped with the account generation;
//! it stores rows, saves jars, renames a download or writes the account's
//! vault items (credentials, refusals, the saved session, the LMS token)
//! only while it holds one. A write to the vault takes a permit of its own
//! generation (`permit_of`) into the blocking task that runs it, so it holds
//! until the write lands, even when the read that started it was cancelled
//! and dropped; once a barrier began, it gets none. Signing out or a reset
//! runs the barrier: stop issuing permits, cancel the reads (writes run on
//! to their end), wait until every permit is back, and only then delete, in
//! a fixed order, before the next generation opens. A write the platform
//! was already handed lands before the delete; none begins after it. No
//! lock spans the database, the vault and the platform's cookie store, so
//! the order is the guarantee.

use app_infra::lock::Guarded;
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

struct State {
    generation: u64,
    open: bool,
    sign_out_pending: bool,
    permits: usize,
    /// Cancelled by the barrier: the reads and the sign-in of this generation.
    cancel: CancellationToken,
}

struct Shared {
    state: Mutex<State>,
    returned: Notify,
    /// One barrier at a time.
    turn: tokio::sync::Mutex<()>,
}

#[derive(Clone)]
pub(super) struct Owner(Arc<Shared>);

/// The right to change one account's session, for one generation.
pub struct Permit {
    shared: Arc<Shared>,
    generation: u64,
    cancel: CancellationToken,
}

impl Permit {
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    /// Cancelled when the barrier stops this generation's reads.
    pub(crate) fn cancel(&self) -> &CancellationToken {
        &self.cancel
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        {
            let mut state = self.shared.state.guard();
            state.permits = state.permits.saturating_sub(1);
        }
        self.shared.returned.notify_waiters();
    }
}

/// The barrier in progress: dropping it opens the next generation.
pub(super) struct Closed<'a> {
    owner: &'a Owner,
    _turn: tokio::sync::MutexGuard<'a, ()>,
}

impl Drop for Closed<'_> {
    fn drop(&mut self) {
        let mut state = self.owner.0.state.guard();
        state.generation = state.generation.saturating_add(1);
        state.cancel = CancellationToken::new();
        state.open = true;
    }
}

impl Owner {
    pub(super) fn new() -> Self {
        Self(Arc::new(Shared {
            state: Mutex::new(State {
                generation: 1,
                open: true,
                sign_out_pending: false,
                permits: 0,
                cancel: CancellationToken::new(),
            }),
            returned: Notify::new(),
            turn: tokio::sync::Mutex::new(()),
        }))
    }

    pub(super) fn set_sign_out_pending(&self, pending: bool) {
        self.0.state.guard().sign_out_pending = pending;
    }

    pub(super) fn sign_out_pending(&self) -> bool {
        self.0.state.guard().sign_out_pending
    }

    pub(super) fn generation(&self) -> u64 {
        self.0.state.guard().generation
    }

    /// Whether a permit would be issued now: no barrier runs and no
    /// sign-out is pending.
    pub(super) fn admits(&self) -> bool {
        let state = self.0.state.guard();
        state.open && !state.sign_out_pending
    }

    /// A permit for the current generation; `None` while a barrier runs.
    pub(super) fn permit(&self) -> Option<Permit> {
        let mut state = self.0.state.guard();
        if !state.open || state.sign_out_pending {
            return None;
        }
        state.permits += 1;
        Some(Permit {
            shared: self.0.clone(),
            generation: state.generation,
            cancel: state.cancel.clone(),
        })
    }

    /// A permit for `generation` only: `None` while a barrier runs and once
    /// it closed that generation. Issued under the lock the barrier takes,
    /// so a write that gets one is waited for, and one that does not never
    /// lands after the barrier's delete.
    pub(super) fn permit_of(&self, generation: u64) -> Option<Permit> {
        self.permit()
            .filter(|permit| permit.generation == generation)
    }

    /// Stops issuing permits, cancels this generation's reads and sign-in,
    /// and waits until every permit is back. Writes are not cancelled: the
    /// wait lasts until they end.
    pub(super) async fn close(&self) -> Closed<'_> {
        self.drain(self.0.turn.lock().await).await
    }

    pub(super) async fn close_generation(&self, generation: u64) -> Option<Closed<'_>> {
        let turn = self.0.turn.lock().await;
        if self.generation() != generation || self.sign_out_pending() {
            return None;
        }
        Some(self.drain(turn).await)
    }

    async fn drain<'a>(&'a self, turn: tokio::sync::MutexGuard<'a, ()>) -> Closed<'a> {
        {
            let mut state = self.0.state.guard();
            state.open = false;
            state.cancel.cancel();
        }
        loop {
            let returned = self.0.returned.notified();
            tokio::pin!(returned);
            // Registered before the count is read, so a permit returned in
            // between still wakes this wait.
            returned.as_mut().enable();
            if self.0.state.guard().permits == 0 {
                break;
            }
            returned.await;
        }
        Closed {
            owner: self,
            _turn: turn,
        }
    }
}

#[cfg(all(feature = "agent", feature = "test-support"))]
#[path = "../tests/school__session__owner.rs"]
mod test_support;
