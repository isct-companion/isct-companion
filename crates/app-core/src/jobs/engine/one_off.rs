//! One-off reads: admitted or refused at once, run in a lane's slot, never
//! queued behind a fact and never tried again.
use super::{guard, PlanEngine, ReadJob, State};
use app_infra::http::BoxFuture;
use app_rules::freshness::failure::ReadFailure;
use std::{any::Any, sync::Arc, time::Duration};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// Why a one-off read did not run. Only the desktop's LMS writes read
/// this way today (`approach/desktop-only-features-compiled-out`).
#[cfg_attr(not(feature = "agent"), allow(dead_code))]
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub(crate) enum ReadRefused<H> {
    /// It cannot run now, for this reason; nothing was sent.
    #[error("The read waits ({0:?})")]
    Held(H),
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
pub(super) type Outcome<H> = Result<Output, ReadRefused<H>>;
type Work = Box<dyn FnOnce(CancellationToken) -> BoxFuture<'static, Output> + Send>;

/// A one-off read of `lane`. Requests with the same `key` share one read.
pub(crate) struct OneOff<L> {
    pub(crate) key: String,
    pub(crate) lane: L,
    pub(crate) deadline: Duration,
}

/// A one-off read waiting for a slot of its lane.
pub(super) struct Pending<L> {
    pub(super) request: OneOff<L>,
    work: Work,
}

/// Ends every one-off read: the queued ones answered, the running ones
/// cancelled (they answer themselves).
pub(super) fn cancel_requests<J: ReadJob>(state: &mut State<J>) {
    for pending in std::mem::take(&mut state.reads) {
        if let Some(sender) = state.answers.remove(&pending.request.key) {
            sender.send_replace(Some(Err(ReadRefused::Cancelled)));
        }
    }
    for cancel in state.running.values() {
        cancel.cancel();
    }
}

impl<J: ReadJob> PlanEngine<J> {
    /// Runs `work` as a one-off read, once its lane has a slot, unless it is
    /// held now (`held`): a held read is refused at once with the reason,
    /// never queued behind a fact. The engine owns the read: a caller that
    /// stops waiting leaves it running, and a reset cancels it.
    #[cfg_attr(not(feature = "agent"), allow(dead_code))]
    pub(crate) async fn one_off<T, F>(
        &self,
        request: OneOff<J::Lane>,
        held: impl FnOnce(&J::State) -> Option<J::Held>,
        work: F,
    ) -> Result<T, ReadRefused<J::Held>>
    where
        T: Clone + Send + Sync + 'static,
        F: FnOnce(CancellationToken) -> BoxFuture<'static, T> + Send + 'static,
    {
        self.ensure_started();
        let mut answer = {
            let mut state = guard(&self.0.state);
            if state.stopped {
                return Err(ReadRefused::Stopped);
            }
            if let Some(held) = held(&state.job) {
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

    /// One one-off read, from its slot to its answer.
    pub(super) async fn run_request(self, pending: Pending<J::Lane>, cancel: CancellationToken) {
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
