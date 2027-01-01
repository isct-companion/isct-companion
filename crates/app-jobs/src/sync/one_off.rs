//! One-off reads of a school account, for the LMS writes: admitted or refused
//! at once, run in a lane's slot, never queued behind a fact and never tried
//! again.
use super::super::school::{credentials, holds::request_hold};
use super::{
    super::school::{holds::Credential, keys::Lane},
    PlanEngine, ReadRefused,
};
use app_infra::http::BoxFuture;
use app_infra::lock::Guarded;
use app_rules::freshness::Key;
use app_school::moodle::submission::{RemoteSubmission, TransportError};
use app_school::session::auth::SchoolAuthProfile;
use std::time::Duration;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

type Output = Result<RemoteSubmission, TransportError>;
pub(super) type Outcome = Result<Output, ReadRefused>;
type Work = Box<dyn FnOnce() -> BoxFuture<'static, Output> + Send>;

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

#[derive(Default)]
pub(super) struct Queue {
    pub(super) waiting: std::collections::VecDeque<Pending>,
    pub(super) answers: std::collections::HashMap<String, watch::Sender<Option<Outcome>>>,
    pub(super) running: std::collections::HashMap<String, CancellationToken>,
}

pub(super) struct Pending {
    pub(super) request: ReadRequest,
    work: Work,
}

impl Queue {
    pub(super) fn waits_for(&self, lane: Lane) -> bool {
        self.waiting
            .iter()
            .any(|pending| pending.request.lane == lane)
    }

    /// Takes the first read queued for `lane`.
    pub(super) fn take(&mut self, lane: Lane) -> Option<Pending> {
        let index = self
            .waiting
            .iter()
            .position(|pending| pending.request.lane == lane)?;
        self.waiting.remove(index)
    }

    /// Answers everyone who waits for the read `key`.
    pub(super) fn answer(&mut self, key: &str, outcome: Outcome) {
        if let Some(sender) = self.answers.remove(key) {
            sender.send_replace(Some(outcome));
        }
    }

    /// Answer queued reads and cancel running ones, which answer themselves.
    pub(super) fn cancel(&mut self) {
        for pending in std::mem::take(&mut self.waiting) {
            self.answer(&pending.request.key, Err(ReadRefused::Cancelled));
        }
        for cancel in self.running.values() {
            cancel.cancel();
        }
    }
}

impl PlanEngine {
    /// A write starts on `key`'s resource: a read leased before now does not
    /// commit. Returns the revision a read after the write has.
    pub fn bump_resource(&self, key: &Key) -> u64 {
        self.bump_resources(std::slice::from_ref(key))[0]
    }

    /// Runs `work` once the request's lane has a slot. One held now is refused
    /// at once with the reason. The engine owns the read: a caller that stops
    /// waiting leaves it running, and a reset cancels it.
    pub async fn read_submission<F>(
        &self,
        request: ReadRequest,
        work: F,
    ) -> Result<Output, ReadRefused>
    where
        F: FnOnce() -> BoxFuture<'static, Output> + Send + 'static,
    {
        // Without sessions (an engine built alone) the read's own
        // transport decides what it can reach: no credentials, no account.
        let credentials = self.0.job.readers().as_ref().map(credentials);
        self.ensure_started();
        let mut answer = {
            let mut state = self.0.state.guard();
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
            match state.requests.answers.get(&request.key) {
                Some(sender) => sender.subscribe(),
                None => {
                    let (sender, answer) = watch::channel(None);
                    state.requests.answers.insert(request.key.clone(), sender);
                    let work: Work = Box::new(work);
                    state.requests.waiting.push_back(Pending { request, work });
                    answer
                }
            }
        };
        self.0.wake.notify_one();
        let outcome = answer
            .wait_for(Option::is_some)
            .await
            .map_err(|_| ReadRefused::Stopped)?;
        outcome.clone().ok_or(ReadRefused::Stopped)?
    }

    /// One one-off read, from its slot to its answer.
    pub(super) async fn run_request(self, pending: Pending, cancel: CancellationToken) {
        let Pending { request, work } = pending;
        let generation = self.0.gate.generation();
        let read = work();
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
            let mut state = self.0.state.guard();
            state.requests.running.remove(&request.key);
            state.free_slot(request.lane);
            state.requests.answer(&request.key, outcome);
        }
        self.0.wake.notify_one();
    }
}
