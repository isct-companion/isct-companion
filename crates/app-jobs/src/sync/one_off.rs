//! One-off reads of a school account, for the LMS writes: admitted or refused
//! at once, run in a lane's slot, never queued behind a fact and never tried
//! again.
#[cfg(any(test, feature = "agent"))]
use super::super::school::{credentials, holds::request_hold};
use super::{
    super::{
        engine::guard,
        school::{holds::Credential, keys::Lane, Held},
    },
    plan_engine::State,
    PlanEngine,
};
use app_infra::http::BoxFuture;
use app_rules::freshness::failure::ReadFailure;
#[cfg(any(test, feature = "agent"))]
use app_rules::freshness::Key;
use app_school::session::auth::SchoolAuthProfile;
use std::{any::Any, sync::Arc, time::Duration};
#[cfg(any(test, feature = "agent"))]
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// Why a one-off read did not run. Only the desktop's LMS writes read
/// this way today (`approach/desktop-only-features-compiled-out`).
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

type Output = Arc<dyn Any + Send + Sync>;
pub(super) type Outcome = Result<Output, ReadRefused>;
type Work = Box<dyn FnOnce(CancellationToken) -> BoxFuture<'static, Output> + Send>;

/// A one-off read the engine admits like a key: the same holds, the lane's
/// slots, the engine's ownership and a reset's cancellation. Requests with
/// the same `key` join the one queued or running.
pub struct ReadRequest {
    /// What the read is for and how fresh it must be; equal keys share one
    /// read.
    pub key: String,
    pub lane: Lane,
    /// The account and the credential path the read uses.
    pub account: Option<(SchoolAuthProfile, &'static [Credential])>,
    pub deadline: Duration,
}

pub(super) struct Pending {
    pub(super) request: ReadRequest,
    work: Work,
}

/// Ends every one-off read: the queued ones answered, the running ones
/// cancelled (they answer themselves).
pub(super) fn cancel_requests(state: &mut State) {
    for pending in std::mem::take(&mut state.reads) {
        if let Some(sender) = state.answers.remove(&pending.request.key) {
            sender.send_replace(Some(Err(ReadRefused::Cancelled)));
        }
    }
    for cancel in state.running.values() {
        cancel.cancel();
    }
}

#[cfg(any(test, feature = "agent"))]
impl PlanEngine {
    /// A write starts on `key`'s resource: a read leased before now does not
    /// commit. Returns the revision a read after the write has.
    pub fn bump_resource(&self, key: &Key) -> u64 {
        self.bump_resources(std::slice::from_ref(key))[0]
    }

    /// Runs `work` once the request's lane has a slot. One held now is refused
    /// at once with the reason. The engine owns the read: a caller that stops
    /// waiting leaves it running, and a reset cancels it.
    pub async fn read<T, F>(&self, request: ReadRequest, work: F) -> Result<T, ReadRefused>
    where
        T: Clone + Send + Sync + 'static,
        F: FnOnce(CancellationToken) -> BoxFuture<'static, T> + Send + 'static,
    {
        // Without sessions (an engine built alone) the read's own
        // transport decides what it can reach: no credentials, no account.
        let credentials = self.job().readers().as_ref().map(credentials);
        self.ensure_started();
        let mut answer = {
            let mut state = guard(&self.0.state);
            if state.stopped {
                return Err(ReadRefused::Stopped);
            }
            if let Some(held) = request_hold(
                request.lane,
                request.account,
                &state.job.facts,
                credentials.as_ref(),
                app_infra::clock::now(),
            ) {
                return Err(ReadRefused::Held(held));
            }
            match state.answers.get(&request.key) {
                Some(sender) => sender.subscribe(),
                None => {
                    let (sender, answer) = watch::channel(None);
                    state.answers.insert(request.key.clone(), sender);
                    let work: Work = Box::new(move |cancel| {
                        let read = work(cancel);
                        Box::pin(async move { Arc::new(read.await) as Output })
                    });
                    state.reads.push_back(Pending { request, work });
                    answer
                }
            }
        };
        self.0.wake.notify_one();
        let outcome = answer
            .wait_for(Option::is_some)
            .await
            .map_err(|_| ReadRefused::Stopped)?
            .clone()
            .ok_or(ReadRefused::Stopped)?;
        outcome?
            .downcast_ref::<T>()
            .cloned()
            .ok_or(ReadRefused::Stopped)
    }
}

impl PlanEngine {
    /// One one-off read, from its slot to its answer.
    pub(super) async fn run_request(self, pending: Pending, cancel: CancellationToken) {
        let Pending { request, work } = pending;
        let generation = self.0.gate.generation();
        let read = work(cancel.clone());
        let outcome = tokio::select! {
            biased;
            _ = cancel.cancelled() => Err(ReadRefused::Cancelled),
            ended = tokio::time::timeout(request.deadline, read) => {
                ended.map_err(|_| ReadRefused::Deadline)
            }
        };
        // A reset during the read leaves its answer to nobody.
        let outcome = if self.0.gate.generation() == generation {
            outcome
        } else {
            Err(ReadRefused::Cancelled)
        };
        {
            let mut state = guard(&self.0.state);
            state.running.remove(&request.key);
            state.free_slot(request.lane);
            if let Some(sender) = state.answers.remove(&request.key) {
                sender.send_replace(Some(outcome));
            }
        }
        self.0.wake.notify_one();
    }
}
