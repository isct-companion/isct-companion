//! What Core knows of one account's identity and what runs for it, with the
//! decisions read from that and every change of it. Nothing here waits:
//! `Identity` holds it under one lock, and the sign-in (`sign_in`) and the
//! verification carry its decisions out.

use super::{problem, sign_in::End, Checked, Ended, How, SignInAdmission};
use crate::session::{
    hold::{Failures, Hold},
    site::Walked,
    SchoolSignInProblem, SchoolSignInProblemKind as Kind, Snapshot, RETRY_NOT_BEFORE,
    VERIFIED_FRESH,
};
use std::{sync::Arc, time::Duration};
use tokio::{sync::watch, time::Instant};
use tokio_util::sync::CancellationToken;

/// The identity, and how far it is trusted.
pub(super) enum Known {
    Nothing,
    /// Read back from the vault, not confirmed since.
    Unverified(Arc<Snapshot>),
    /// Made by a sign-in, or confirmed by the school, at this instant.
    Verified(Arc<Snapshot>, Instant),
    /// The school sent it to the sign-in page.
    Invalid(Arc<Snapshot>),
}

impl Known {
    pub(super) fn snapshot(&self) -> Option<&Arc<Snapshot>> {
        match self {
            Self::Nothing => None,
            Self::Unverified(snapshot) | Self::Verified(snapshot, _) | Self::Invalid(snapshot) => {
                Some(snapshot)
            }
        }
    }

    /// The snapshot, unless the school found it invalid.
    pub(super) fn usable(&self) -> Option<&Arc<Snapshot>> {
        self.snapshot().filter(|_| !self.invalid())
    }

    pub(super) fn invalid(&self) -> bool {
        matches!(self, Self::Invalid(_))
    }
}

/// How a sign-in ended, once it did.
pub(super) type Done = watch::Receiver<Option<Result<u64, Ended>>>;

/// What runs for the account's sign-in. Each attempt has its number, so one
/// that was replaced finds out.
pub(super) enum Activity {
    Idle,
    /// The person's Connect, Retry or OTP confirmation is at the vault, its
    /// sign-in still to come: nothing else starts one meanwhile, or a
    /// background read would send the saved password right before the person's
    /// own attempt. `over` never sends: it closes when the turn is over.
    Person {
        attempt: u64,
        over: watch::Sender<()>,
    },
    SignIn {
        attempt: u64,
        done: Done,
        cancel: CancellationToken,
    },
}

/// What stands in the way of a sign-in.
#[derive(Debug, PartialEq)]
pub(super) enum Obstacle {
    NothingSaved,
    /// The school refused exactly the saved credentials.
    Refused(SchoolSignInProblem),
    Held(Hold),
}

impl From<Obstacle> for Ended {
    fn from(obstacle: Obstacle) -> Self {
        match obstacle {
            Obstacle::NothingSaved => Self::NotConfigured,
            Obstacle::Refused(problem) => Self::Refused(problem),
            Obstacle::Held(hold) => Self::Unavailable(hold.problem),
        }
    }
}

impl From<Option<Obstacle>> for SignInAdmission {
    fn from(obstacle: Option<Obstacle>) -> Self {
        match obstacle {
            None => Self::Allowed,
            Some(Obstacle::NothingSaved | Obstacle::Refused(_)) => Self::Person,
            Some(Obstacle::Held(hold)) => Self::Paused { until: hold.until },
        }
    }
}

/// What somebody who wants an identity does next.
pub(super) enum Next {
    /// Nothing: a newer identity is there, or the sign-in may not start.
    Ends(Result<u64, Ended>),
    /// Takes the running sign-in's.
    Joins(Done),
    /// Looks again when the person's turn is over.
    AwaitsPerson(watch::Receiver<()>),
    Starts,
}

pub(super) struct State {
    /// Saved credentials exist (the status metadata).
    pub(super) configured: bool,
    pub(super) known: Known,
    /// Grows with every new snapshot. A site that finds its copy refused
    /// signs in only while this has not moved since it copied it.
    pub(super) generation: u64,
    /// The account signs in no earlier than its end.
    pub(super) hold: Option<Hold>,
    /// Sign-ins that submitted credentials and failed, lately.
    pub(super) failures: Failures,
    pub(super) activity: Activity,
    /// The last attempt's number.
    attempts: u64,
    /// The one running verification, beside whatever else runs.
    pub(super) check: Option<watch::Receiver<Option<Checked>>>,
    /// How many sign-ins started.
    #[cfg(test)]
    pub(super) started: u64,
}

impl State {
    pub(super) fn new(configured: bool) -> Self {
        Self {
            configured,
            known: Known::Nothing,
            generation: 0,
            hold: None,
            failures: Failures::default(),
            activity: Activity::Idle,
            attempts: 0,
            check: None,
            #[cfg(test)]
            started: 0,
        }
    }

    // What stands in the way.

    pub(super) fn held(&self) -> Option<&Hold> {
        self.hold
            .as_ref()
            .filter(|hold| hold.active(app_infra::clock::now()))
    }

    pub(super) fn held_firm(&self) -> Option<&Hold> {
        self.held().filter(|hold| hold.firm())
    }

    /// What stands in the way of a sign-in on Core's own, the first that
    /// does. `refusal`: the school's, of the saved credentials.
    pub(super) fn obstacle(
        &self,
        refusal: impl FnOnce() -> Option<SchoolSignInProblem>,
    ) -> Option<Obstacle> {
        if !self.configured {
            return Some(Obstacle::NothingSaved);
        }
        if let Some(hold) = self.held_firm() {
            return Some(Obstacle::Held(hold.clone()));
        }
        refusal()
            .map(Obstacle::Refused)
            .or_else(|| self.held().cloned().map(Obstacle::Held))
    }

    /// What of it stops a sign-in asked for as `how`. The person goes through
    /// everything but a firm hold, which stops them with nothing saved too
    /// (d/wkdrtx): a Connect brings its credentials, and a Retry finds out
    /// that there are none.
    fn stops(
        &self,
        how: &How,
        refusal: impl FnOnce() -> Option<SchoolSignInProblem>,
    ) -> Option<Obstacle> {
        if let Some(hold) = self.held_firm() {
            return Some(Obstacle::Held(hold.clone()));
        }
        match how {
            How::Person(_) => None,
            How::Web { past_pause: true } => self
                .obstacle(refusal)
                .filter(|obstacle| !matches!(obstacle, Obstacle::Held(_))),
            How::Background | How::Web { past_pause: false } => self.obstacle(refusal),
        }
    }

    /// The next step of whoever asked as `how` for an identity newer than
    /// `seen`. The person never takes another's: their turn (`begin_turn`)
    /// retired what ran, and only the newest turn signs in.
    pub(super) fn next(
        &self,
        seen: u64,
        how: &How,
        refusal: impl FnOnce() -> Option<SchoolSignInProblem>,
    ) -> Next {
        if let How::Person(asked) = how {
            if !self.in_turn(asked.attempt) {
                return Next::Ends(Err(Ended::Stopped));
            }
        } else {
            if self.generation > seen && self.known.usable().is_some() {
                return Next::Ends(Ok(self.generation));
            }
            match &self.activity {
                Activity::SignIn { done, .. } => return Next::Joins(done.clone()),
                Activity::Person { over, .. } => return Next::AwaitsPerson(over.subscribe()),
                Activity::Idle => {}
            }
        }
        match self.stops(how, refusal) {
            Some(obstacle) => Next::Ends(Err(obstacle.into())),
            None => Next::Starts,
        }
    }

    /// Whether a site may take a new instance from the snapshot without a
    /// password now: there is one the school has not found invalid, and no
    /// anomaly pause runs. During that pause the school has just refused a
    /// session recovered from this identity, so neither SSO nor a sign-in
    /// on Core's own goes again until it ends; the snapshot itself is kept
    /// (a site's refusal says nothing about the identity) and serves after.
    pub(super) fn silent_sso(&self) -> bool {
        self.known.usable().is_some()
            && !self
                .held()
                .is_some_and(|hold| hold.problem.kind == Kind::Anomaly)
    }

    // The identity.

    /// The generation verified less than `VERIFIED_FRESH` ago.
    pub(super) fn fresh(&self) -> Option<u64> {
        match &self.known {
            Known::Verified(_, at) if at.elapsed() < VERIFIED_FRESH => Some(self.generation),
            _ => None,
        }
    }

    /// The school verified `snapshot`: the new generation.
    pub(super) fn renew(&mut self, snapshot: Snapshot) -> u64 {
        self.generation += 1;
        self.known = Known::Verified(Arc::new(snapshot), Instant::now());
        self.generation
    }

    /// The school sent `generation` to its sign-in page.
    pub(super) fn invalidate(&mut self, generation: u64) {
        if self.generation != generation {
            return;
        }
        if let Some(snapshot) = self.known.snapshot().cloned() {
            self.known = Known::Invalid(snapshot);
        }
    }

    /// The verification of `generation` ended as `walked`, or stopped: its
    /// verdict, unless a sign-in made a newer identity meanwhile, which has
    /// the last word.
    pub(super) fn checked(&mut self, generation: u64, walked: Option<Walked>) -> Checked {
        self.check = None;
        if self.generation != generation {
            return match self.known {
                Known::Verified(..) => Checked::Verified(self.generation),
                _ => Checked::Unconfirmed,
            };
        }
        match walked {
            Some(Walked::Ready(fresh)) => {
                self.accepted();
                Checked::Verified(self.renew(fresh))
            }
            Some(Walked::SignIn) => {
                self.invalidate(generation);
                Checked::Expired
            }
            Some(Walked::Failed) | None => Checked::Unconfirmed,
        }
    }

    // The holds.

    /// Holds sign-ins back, unless a stronger hold already runs.
    pub(super) fn set_hold(&mut self, hold: Hold) {
        let running = self.held().cloned();
        self.hold = Some(hold.or_stronger(running));
    }

    pub(super) fn hold_for(&mut self, left: Duration, problem: SchoolSignInProblem) {
        self.set_hold(Hold {
            until: app_infra::clock::now() + chrono::Duration::from_std(left).unwrap_or_default(),
            problem,
        });
    }

    /// The school accepted the identity: an ordinary hold is over. Whether
    /// one ran.
    pub(super) fn accepted(&mut self) -> bool {
        let ran = self.held().is_some_and(|hold| !hold.firm());
        self.hold = self.held_firm().cloned();
        ran
    }

    /// A sign-in submitted credentials and the school did not accept them: it
    /// counts toward a firm hold.
    pub(super) fn count_failure(&mut self) {
        if let Some(hold) = self.failures.record(app_infra::clock::now()) {
            log::warn!(target: "app_school::session", "sign-ins stopped after repeated failures");
            self.set_hold(hold);
        }
    }

    // What runs.

    fn number(&mut self) -> u64 {
        self.attempts += 1;
        self.attempts
    }

    /// A person's turn begins: in one step, an older one is superseded and
    /// the running sign-in cancelled and retired, so its result applies to
    /// nothing whether or not this turn gets as far as its own sign-in.
    pub(super) fn begin_turn(&mut self) -> u64 {
        let attempt = self.number();
        let turn = Activity::Person {
            attempt,
            over: watch::channel(()).0,
        };
        if let Activity::SignIn { cancel, .. } = std::mem::replace(&mut self.activity, turn) {
            cancel.cancel();
        }
        attempt
    }

    /// Whether the person's turn `attempt` runs, its sign-in still to come.
    pub(super) fn in_turn(&self, attempt: u64) -> bool {
        matches!(self.activity, Activity::Person { attempt: newest, .. } if newest == attempt)
    }

    /// The turn `attempt` is over, unless its sign-in took over or a newer
    /// turn did.
    pub(super) fn end_turn(&mut self, attempt: u64) {
        if self.in_turn(attempt) {
            self.activity = Activity::Idle;
        }
    }

    /// The sign-in of `how` runs from now on, a person's in the place of
    /// their turn: its number, and what ran before, for `start` to put back
    /// if it cannot run after all.
    pub(super) fn begin_sign_in(
        &mut self,
        how: &How,
        done: Done,
        cancel: CancellationToken,
    ) -> (u64, Activity) {
        #[cfg(test)]
        {
            self.started += 1;
        }
        let attempt = match how {
            How::Person(asked) => asked.attempt,
            How::Background | How::Web { .. } => self.number(),
        };
        let runs = Activity::SignIn {
            attempt,
            done,
            cancel,
        };
        (attempt, std::mem::replace(&mut self.activity, runs))
    }

    /// Whether sign-in `attempt` is still the account's: none replaced it.
    pub(super) fn signing_in(&self, attempt: u64) -> bool {
        matches!(self.activity, Activity::SignIn { attempt: running, .. } if running == attempt)
    }

    /// Applies sign-in `attempt`'s end to the identity, while it is still the
    /// account's sign-in; `None` once another replaced it. Only a sign-in
    /// that is not a Connect holds the next one after no verdict.
    pub(super) fn apply(
        &mut self,
        attempt: u64,
        connect: bool,
        end: End,
    ) -> Option<Result<u64, Ended>> {
        if !self.signing_in(attempt) {
            return None;
        }
        Some(match end {
            End::SignedIn(snapshot) => {
                self.hold = None;
                self.failures = Failures::default();
                Ok(self.renew(snapshot))
            }
            End::Refused { problem, .. } => Err(Ended::Refused(problem)),
            End::Unavailable(problem) => {
                if !connect {
                    self.hold_for(RETRY_NOT_BEFORE, problem.clone());
                }
                Err(Ended::Unavailable(problem))
            }
            End::Maintenance { left } => {
                let problem = problem(Kind::Network, "the school's site is under maintenance");
                if !connect {
                    self.hold_for(left, problem.clone());
                }
                Err(Ended::Unavailable(problem))
            }
            End::RateLimited(until) => Err(Ended::Unavailable(Hold::rate_limited(until).problem)),
            End::NotConfigured => Err(Ended::NotConfigured),
            End::Offline => Err(Ended::Offline),
            End::Stopped => Err(Ended::Stopped),
        })
    }

    /// Sign-in `attempt` is over.
    pub(super) fn land(&mut self, attempt: u64) {
        if self.signing_in(attempt) {
            self.activity = Activity::Idle;
        }
    }

    /// Drops the account's identity and what held its sign-ins back (the
    /// barrier). A person's turn ends by itself.
    pub(super) fn forget(&mut self) {
        self.known = Known::Nothing;
        self.generation += 1;
        self.hold = None;
        self.failures = Failures::default();
        self.check = None;
        if matches!(self.activity, Activity::SignIn { .. }) {
            self.activity = Activity::Idle;
        }
    }
}
