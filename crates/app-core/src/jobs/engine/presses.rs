//! Keys wanted by hand: refresh presses, confirmations after a write, and
//! whoever waits for a key's read (`d/cy7j2w`).
use super::{guard, Lease, PlanEngine, Priority, ReadJob, ReadRefused, State, Verdict};
use app_rules::freshness::Key;
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

/// A second press of a refresh button within this time joins the first.
pub(super) const MANUAL_JOIN: Duration = Duration::from_secs(30);
/// How long an opened page or a refresh press keeps its keys wanted while
/// they wait (offline, paused host).
pub(crate) const INTENT_LIFETIME: Duration = Duration::from_secs(10 * 60);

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
pub(super) struct Waiter<H> {
    revision: u64,
    pub(super) reply: oneshot::Sender<Result<(), ReadRefused<H>>>,
}

impl<J: ReadJob> PlanEngine<J> {
    /// A write starts on each key's resource: a read leased before now does
    /// not commit. Returns the revisions a read after the write has.
    pub(crate) fn bump_resources(&self, keys: &[Key]) -> Vec<u64> {
        self.0.gate.bump_resources(keys)
    }

    /// Reads `key` in full as a refresh press does, past the 30 s join, and
    /// waits until a read leased at `revision` or later ended: `Ok` once
    /// it landed. Held by a fact now (`held`), it is refused at once, as a
    /// one-off read is; the caller asks again later. A wait the key cannot
    /// end yet lasts until it can; the caller bounds it.
    #[cfg_attr(not(feature = "agent"), allow(dead_code))]
    pub(crate) async fn refresh(
        &self,
        key: Key,
        revision: u64,
        held: impl FnOnce(&J::State) -> Option<J::Held>,
    ) -> Result<(), ReadRefused<J::Held>> {
        self.ensure_started();
        let (reply, answer) = oneshot::channel();
        {
            let mut state = guard(&self.0.state);
            if state.stopped {
                return Err(ReadRefused::Stopped);
            }
            if let Some(held) = held(&state.job) {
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
pub(super) fn request_manual<J: ReadJob>(
    state: &mut State<J>,
    key: Key,
    scope: Option<String>,
    at: Instant,
) {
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
pub(super) fn want_after<J: ReadJob>(
    state: &mut State<J>,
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
pub(super) fn answer<J: ReadJob>(
    state: &mut State<J>,
    lease: &Lease<J::Store>,
    key: &Key,
    end: &Verdict<'_>,
) {
    let revision = lease.pass.revision(key);
    // A read that ended for a reason of its own answers what was wanted of
    // it, if it was leased late enough; a paused host, a cancel or a
    // missing prerequisite leaves the key wanted.
    if !matches!(end, Verdict::Waits)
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
            Verdict::Done { .. } => Some(Ok(())),
            Verdict::Failed { kind, .. } => Some(Err(ReadRefused::Failed((*kind).clone()))),
            Verdict::Stale | Verdict::Waits => None,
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
