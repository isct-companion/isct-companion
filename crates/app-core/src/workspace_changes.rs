//! Delivers what committed writes changed: a sync commits many keys within
//! seconds, and a shell should hear them as a few events, not dozens. The
//! change names are `app_rules::workspace::changes`'s, which tables make one
//! `data::table_changes`'s.
pub(crate) use crate::data::table_changes::{
    beside_catalog, changes_for, table_changes, touches_user_data,
};
use crate::data::WorkspaceChangeSource;
pub use app_rules::workspace::changes::WorkspaceChange;
pub(crate) use app_rules::workspace::changes::{fed_fields, feeding, loadable, loaded_fields};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How long a shell waits at most to hear a background change, and how
/// often it hears one at most.
pub(crate) const COALESCE_WINDOW: Duration = Duration::from_millis(250);

type Deliver<K, V> = dyn Fn(K, Vec<V>) + Send + Sync;

/// Delivers background changes at most once per window and source. The
/// first change after a quiet window goes out at once; later ones in the
/// window are merged and go out when it ends. User intents do not pass
/// here: the shell that made one waits on it. Catalog changes pass a
/// coalescer of their own, keyed by year.
pub(crate) struct Coalescer<K = WorkspaceChangeSource, V = WorkspaceChange> {
    window: Duration,
    state: Mutex<Window<K, V>>,
    deliver: Box<Deliver<K, V>>,
}

struct Window<K, V> {
    /// Changes before this instant wait for the trailing delivery.
    open_until: Option<Instant>,
    /// Merged per source, in the order sources first appeared.
    pending: Vec<(K, BTreeSet<V>)>,
    /// A thread owns the trailing delivery.
    flushing: bool,
}

impl<K, V> Default for Window<K, V> {
    fn default() -> Self {
        Self {
            open_until: None,
            pending: Vec::new(),
            flushing: false,
        }
    }
}

impl<K, V> Coalescer<K, V>
where
    K: Eq + Send + 'static,
    V: Ord + Send + 'static,
{
    pub(crate) fn new(
        window: Duration,
        deliver: impl Fn(K, Vec<V>) + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            window,
            state: Mutex::default(),
            deliver: Box::new(deliver),
        })
    }

    pub(crate) fn push(self: &Arc<Self>, source: K, changes: BTreeSet<V>) {
        let now = Instant::now();
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.open_until.is_none_or(|until| until <= now) {
            state.open_until = Some(now + self.window);
            drop(state);
            (self.deliver)(source, changes.into_iter().collect());
            return;
        }
        match state
            .pending
            .iter_mut()
            .find(|(pending, _)| *pending == source)
        {
            Some((_, merged)) => merged.extend(changes),
            None => state.pending.push((source, changes)),
        }
        if state.flushing {
            return;
        }
        state.flushing = true;
        drop(state);
        // Commits arrive on whatever thread wrote, with or without an async
        // runtime, so the trailing delivery gets its own thread. It ends one
        // quiet window after its last delivery; after `Core::shutdown` its
        // deliveries reach a cleared sink and are dropped.
        let this = self.clone();
        let spawned = std::thread::Builder::new()
            .name("coalesced-changes".into())
            .spawn(move || this.flush());
        if spawned.is_err() {
            // No thread to wait with: deliver now rather than never.
            self.flush_now();
            self.state
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .flushing = false;
        }
    }

    fn flush(&self) {
        loop {
            let until = self
                .state
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .open_until;
            if let Some(until) = until {
                std::thread::sleep(until.saturating_duration_since(Instant::now()));
            }
            if !self.flush_now() {
                return;
            }
        }
    }

    /// Delivers what is pending and opens a new window; false when nothing
    /// was pending, which ends the trailing thread.
    fn flush_now(&self) -> bool {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let pending = std::mem::take(&mut state.pending);
        if pending.is_empty() {
            state.flushing = false;
            return false;
        }
        state.open_until = Some(Instant::now() + self.window);
        drop(state);
        for (source, changes) in pending {
            (self.deliver)(source, changes.into_iter().collect());
        }
        true
    }
}

#[cfg(test)]
#[path = "tests/workspace_changes.rs"]
mod tests;
