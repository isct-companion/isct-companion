//! Keys wanted by hand: refresh presses, confirmations after a write, and
//! whoever waits for a key's read (`d/cy7j2w`).
#[cfg(any(test, feature = "agent"))]
use super::super::{
    engine::Depth,
    school::{
        holds::{credential_path, request_hold},
        keys::{profile_of, Lane},
    },
};
use super::{
    super::{
        engine::{Lease, Priority},
        school::{Held, KeyEnd},
    },
    plan_engine::State,
    PlanEngine,
};
#[cfg(any(test, feature = "agent"))]
use app_infra::lock::Guarded;
use app_rules::freshness::{failure::ReadFailure, Key};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

/// Why a requested read did not complete.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum ReadRefused {
    /// It cannot run now, for this reason; nothing was sent.
    #[error("The read waits ({0:?})")]
    Held(Held),
    /// A reset or the account's barrier ended it.
    #[error("The read was cancelled")]
    Cancelled,
    #[error("The read timed out")]
    Deadline,
    /// The read ran and failed (a refreshed key's error kind).
    #[error("The read failed ({0})")]
    Failed(ReadFailure),
    #[error("Core has stopped")]
    Stopped,
}

/// A second press of a refresh button within this time joins the first.
pub(super) const MANUAL_JOIN: Duration = Duration::from_secs(30);
/// How long an opened page or a refresh press keeps its keys wanted while
/// they wait (offline, paused host).
pub(crate) const INTENT_LIFETIME: Duration = Duration::from_secs(10 * 60);

/// A key someone asked for by hand since the last evaluation.
pub(crate) struct Asked {
    pub(crate) key: Key,
    /// Narrows the run the key is shown in.
    pub(crate) scope: Option<String>,
    pub(crate) at: Instant,
    /// `None` is a refresh press, which joins a read in flight or a press of
    /// the last 30 s. `Some` wants a read leased at that resource revision or
    /// later (`PlanEngine::bump_resources`).
    pub(crate) after: Option<u64>,
}

/// Someone wants a key read (`d/cy7j2w`): a refresh press, a confirmation
/// after the person used the source's own page, or a one-off read's waiter.
/// It is answered only by a read leased at `revision` or later (the commit
/// gate's resource revision); a press asks for 0, so any read answers it,
/// one running already included.
#[derive(Clone, Debug)]
pub(super) struct Intent {
    pub(super) at: Instant,
    pub(super) scope: Option<String>,
    revision: u64,
}

/// Someone waiting for a key's read that started at `revision` or later.
pub(super) struct Waiter {
    revision: u64,
    pub(super) reply: oneshot::Sender<Result<(), ReadRefused>>,
}

impl PlanEngine {
    /// A write starts on each key's resource: a read leased before now does
    /// not commit. Returns the revisions a read after the write has.
    pub(crate) fn bump_resources(&self, keys: &[Key]) -> Vec<u64> {
        self.0.gate.bump_resources(keys)
    }

    /// Reads `key` in full as a refresh press does, past the 30 s join, and
    /// waits until a read leased at `revision` or later ended: `Ok` once
    /// it landed. Held now by a fact or the key's account, it is refused at
    /// once, as a one-off read is; the caller asks again later. A wait the
    /// key cannot end yet lasts until it can; the caller bounds it.
    #[cfg(any(test, feature = "agent"))]
    pub async fn refresh_key(&self, key: Key, revision: u64) -> Result<(), ReadRefused> {
        let credentials = self.0.job.live();
        let account =
            profile_of(key.dataset).map(|profile| (profile, credential_path(&key, Depth::Full)));
        self.ensure_started();
        let (reply, answer) = oneshot::channel();
        {
            let mut state = self.0.state.guard();
            if state.stopped {
                return Err(ReadRefused::Stopped);
            }
            if let Some(held) = request_hold(
                Lane::of(key.dataset),
                account,
                &state.job.facts,
                Some(&credentials),
                app_infra::clock::now(),
            ) {
                return Err(ReadRefused::Held(held));
            }
            let now = Instant::now();
            // Revisions count from this run's start: after a restart every
            // read is later than a write recorded before it.
            let revision = revision.min(self.0.gate.resource(&key));
            state.last_manual.insert(key.clone(), now);
            want_after(&mut state, key.clone(), None, now, revision);
            state
                .waiters
                .entry(key)
                .or_default()
                .push(Waiter { revision, reply });
            state.evaluate = true;
        }
        self.0.wake.notify_one();
        answer.await.map_err(|_| ReadRefused::Stopped)?
    }
}

/// A refresh press for one key: joins a lease in flight or a press of the
/// last 30 s, else wants the key by hand.
pub(super) fn request_manual(state: &mut State, key: Key, scope: Option<String>, at: Instant) {
    if state.leases.contains_key(&key) {
        if let Some(batch) = state
            .batches
            .iter_mut()
            .find(|batch| batch.running.contains_key(&key))
        {
            batch.priority = Priority::Interactive;
        }
        state.last_manual.insert(key, at);
        return;
    }
    if state
        .last_manual
        .get(&key)
        .is_some_and(|last| at.saturating_duration_since(*last) < MANUAL_JOIN)
    {
        return;
    }
    state.last_manual.insert(key.clone(), at);
    want_after(state, key, scope, at, 0);
}

/// Wants `key` read by a read leased at `revision` or later; an intent
/// already there keeps the later revision and its own scope.
pub(super) fn want_after(
    state: &mut State,
    key: Key,
    scope: Option<String>,
    at: Instant,
    revision: u64,
) {
    let intent = state.manual.entry(key).or_insert(Intent {
        at,
        scope: None,
        revision,
    });
    intent.at = intent.at.max(at);
    intent.revision = intent.revision.max(revision);
    if scope.is_some() {
        intent.scope = scope;
    }
}

/// What `lease`'s end answers of what was wanted of `key`.
pub(super) fn answer(state: &mut State, lease: &Lease, key: &Key, end: &KeyEnd) {
    let revision = lease.pass.revision(key);
    // A read that ended for a reason of its own answers what was wanted of
    // it, if it was leased late enough; a paused host, a cancel or a
    // missing prerequisite leaves the key wanted.
    if end.settles()
        && state
            .manual
            .get(key)
            .is_some_and(|intent| revision >= intent.revision)
    {
        state.manual.remove(key);
    }
    // Someone waits for a read of this key that started late enough.
    if let Some(waiters) = state.waiters.remove(key) {
        let answer = match end {
            KeyEnd::Done { .. } => Some(Ok(())),
            KeyEnd::Failed { kind, .. } => Some(Err(ReadRefused::Failed(kind.clone()))),
            _ => None,
        };
        let mut left = Vec::new();
        // A waiter that stopped waiting wants no read.
        for waiter in waiters
            .into_iter()
            .filter(|waiter| !waiter.reply.is_closed())
        {
            match &answer {
                Some(answer) if revision >= waiter.revision => {
                    let _ = waiter.reply.send(answer.clone());
                }
                _ => left.push(waiter),
            }
        }
        if !left.is_empty() {
            // Still wanted by hand, past the join, until a read late
            // enough ends.
            let now = Instant::now();
            let revision = left.iter().map(|waiter| waiter.revision).max().unwrap_or(0);
            want_after(state, key.clone(), None, now, revision);
            state.waiters.insert(key.clone(), left);
            state.evaluate = true;
        }
    }
}
