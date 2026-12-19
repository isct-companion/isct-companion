//! The commit gate: whether what a lease read may still be written.
use super::guard;
use app_rules::freshness::Key;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tokio::sync::watch;

#[derive(Default)]
struct GateState {
    generation: u64,
    committing: usize,
    /// Moves when something else writes a key's resource; a lease taken
    /// before it never commits.
    resources: HashMap<Key, u64>,
}

/// Every write of a lease passes here. Closing admission bumps the
/// generation under the same lock, so a commit either entered before the
/// bump (and `wait_idle` waits for it) or is refused; likewise a write that
/// started on the key's resource after the lease was taken.
pub(super) struct Gate {
    state: Mutex<GateState>,
    /// The commits in progress, for `wait_idle`.
    pub(super) committing: watch::Sender<usize>,
}

impl Default for Gate {
    fn default() -> Self {
        Self {
            state: Mutex::default(),
            committing: watch::channel(0).0,
        }
    }
}

impl Gate {
    pub(super) fn generation(&self) -> u64 {
        guard(&self.state).generation
    }

    pub(super) fn bump(&self) -> u64 {
        let mut state = guard(&self.state);
        state.generation = state.generation.saturating_add(1);
        state.generation
    }

    pub(super) fn resource(&self, key: &Key) -> u64 {
        guard(&self.state).resources.get(key).copied().unwrap_or(0)
    }

    /// Moves every key's resource under one lock, so no commit lands
    /// between them; returns their new revisions in order.
    pub(super) fn bump_resources(&self, keys: &[Key]) -> Vec<u64> {
        let mut state = guard(&self.state);
        keys.iter()
            .map(|key| {
                let revision = state.resources.entry(key.clone()).or_default();
                *revision = revision.saturating_add(1);
                *revision
            })
            .collect()
    }

    fn enter(self: &Arc<Self>, generation: u64, resources: &[(Key, u64)]) -> Option<GateGuard> {
        let mut state = guard(&self.state);
        if state.generation != generation {
            return None;
        }
        if resources.iter().any(|(key, revision)| {
            state
                .resources
                .get(key)
                .is_some_and(|current| current > revision)
        }) {
            return None;
        }
        state.committing += 1;
        self.committing.send_replace(state.committing);
        Some(GateGuard(self.clone()))
    }
}

/// Holds the gate for one commit; leaving it may let a reset proceed.
pub(crate) struct GateGuard(Arc<Gate>);

impl Drop for GateGuard {
    fn drop(&mut self) {
        let mut state = guard(&self.0.state);
        state.committing = state.committing.saturating_sub(1);
        self.0.committing.send_replace(state.committing);
    }
}

/// What one lease shows the gate.
#[derive(Clone)]
pub(crate) struct Pass {
    pub(super) gate: Arc<Gate>,
    pub(super) generation: u64,
    /// The resource revision, when it was leased, of each key the read
    /// writes: its own and the one it reads beside it (`Candidate::beside`).
    pub(super) resources: Vec<(Key, u64)>,
}

impl Pass {
    /// Holds the gate while the caller writes. `None`: the lease is stale.
    pub(crate) fn enter(&self) -> Option<GateGuard> {
        self.gate.enter(self.generation, &self.resources)
    }

    /// `key`'s resource revision the lease was taken at.
    pub(super) fn revision(&self, key: &Key) -> u64 {
        self.resources
            .iter()
            .find(|(written, _)| written == key)
            .map_or(0, |(_, revision)| *revision)
    }
}
