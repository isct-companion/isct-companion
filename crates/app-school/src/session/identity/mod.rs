//! An account's identity: the facts Core keeps about it, the one sign-in
//! and the one verification that may run for it, and the state shells see,
//! derived from those facts.
//!
//! The facts: whether credentials are saved (and the school's refusal of
//! exact credentials, which `auth` keeps with them); the time before
//! which it does not sign in (`hold`); the identity cookie snapshot, whether the
//! school found it invalid and when it last confirmed it; and the running
//! sign-in. No state is stored and moved from one value to another: `view`
//! derives what shells render.
//!
//! A snapshot is trusted in generations. One read back from the vault is
//! unverified; a sign-in makes a verified one; a verification (a bounded
//! SSO from a new jar holding the snapshot) turns an unverified or aging one
//! into a new verified generation, or finds it invalid when the school
//! sends it to the sign-in page. A network failure, the device offline or a
//! site's maintenance leaves it unverified. A web page landing on the
//! sign-in page says nothing about the identity, unless that page's view was
//! just written with it unverified (`exchange::cold_refused`); a sign-in by
//! hand that ends with it confirms it; and a read that reused a site's
//! instance verifies nothing.
//!
//! The sign-in belongs to the identity, not to whoever asked: a caller that
//! stops waiting leaves it running for the others; signing out, a reset,
//! Core's shutdown and the system taking the background time back end it,
//! and the person's Connect replaces it. A sign-in's result applies only to
//! its own credentials, and only while it is still the account's sign-in: a
//! replaced one changes nothing. It holds its permit from its start until
//! its vault writes landed, so signing out deletes only after them.
//! Passwords go out only when the identity provider shows its sign-in page,
//! and a refusal is kept with the credentials it is about, so Core does not
//! send them again on its own until they change or the person retries.

mod sign_in;
mod verification;

pub(super) use sign_in::How;
pub(super) use verification::Checked;

use self::sign_in::End;
use super::{
    guard,
    hold::{Failures, Hold},
    SchoolSessionState, SchoolSignInProblem, SchoolSignInProblemKind as Kind, Snapshot,
    RETRY_NOT_BEFORE, VERIFIED_FRESH,
};
use chrono::{DateTime, Utc};
use std::sync::{Arc, Mutex};
use tokio::{sync::watch, time::Instant};
use tokio_util::sync::CancellationToken;

/// How far a snapshot is trusted.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Trust {
    /// Read back from the vault, or not confirmed since.
    Unverified,
    /// Made by a sign-in, or confirmed by a verification, at this instant.
    Verified(Instant),
    /// The school sent it to the sign-in page.
    Invalid,
}

/// Why a sign-in gave no identity.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Ended {
    /// No credentials are saved.
    NotConfigured,
    /// The school refused the credentials, or wants the person on its page
    /// (`SchoolSignInProblemKind::needs_web`).
    Refused(SchoolSignInProblem),
    /// No verdict: the network, an unanswered password, an anomaly. A
    /// sign-in other than a Connect then holds the next one (`hold`).
    Unavailable(SchoolSignInProblem),
    /// The shell reports no network: nothing was sent.
    Offline,
    /// A Connect replaced it, or a sign-out, a reset or the system stopped
    /// it, before the school's verdict.
    Stopped,
    /// A Connect the school accepted made identity `generation`, and the
    /// vault did not save its credentials. Only the Connect hears it: a
    /// caller that joined it gets the identity.
    NotSaved { generation: u64 },
}

/// Whether a sign-in on Core's own may start now, as sync reads it: the
/// verdict `Inner::admission` gives a background sign-in.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SignInAdmission {
    Allowed,
    /// No credentials, or the school refused them or wants its own page:
    /// until they change or the person retries.
    Person,
    /// The account signs in no earlier than `until` (`hold`).
    Paused {
        until: DateTime<Utc>,
    },
}

/// The Connect or Retry whose sign-in is about to start, and the channel a
/// sign-in that would join it waits on. It never sends: it closes when the
/// person's sign-in took over or the Connect ended without one.
struct PersonReading {
    intent: u64,
    closes: watch::Sender<Option<Result<u64, Ended>>>,
}

/// A person's Connect or Retry from its first step on. While it reads the
/// vault no sign-in is running, and without this a background read would
/// start one in that window and send the saved password right before the
/// person's own attempt. Dropping it ends the hold however the Connect ended.
pub(super) struct PersonTurn<'a> {
    identity: &'a Identity,
    pub(super) intent: u64,
}

impl Drop for PersonTurn<'_> {
    fn drop(&mut self) {
        let mut state = guard(&self.identity.state);
        if state
            .person
            .as_ref()
            .is_some_and(|person| person.intent == self.intent)
        {
            state.person = None;
        }
    }
}

struct State {
    /// Saved credentials exist (the status metadata).
    configured: bool,
    snapshot: Option<Arc<Snapshot>>,
    trust: Trust,
    /// Grows with every new snapshot. A site that finds its copy refused
    /// signs in only while this has not moved since it copied it.
    generation: u64,
    /// The account signs in no earlier than its end.
    hold: Option<Hold>,
    /// Sign-ins that submitted credentials and failed, lately.
    failures: Failures,
    flight: Option<Flight>,
    /// A person's Connect or Retry is reading the vault, its sign-in still to
    /// come (`PersonTurn`). Nothing else starts one meanwhile.
    person: Option<PersonReading>,
    /// Numbers the sign-ins, so one applies its result only while it is
    /// still the account's.
    flights: u64,
    connect_intent: u64,
    /// The one running verification.
    check: Option<watch::Receiver<Option<Checked>>>,
}

impl State {
    fn current(&self, flight: u64) -> bool {
        self.flight
            .as_ref()
            .is_some_and(|running| running.id == flight)
    }

    fn held(&self) -> Option<&Hold> {
        self.hold
            .as_ref()
            .filter(|hold| hold.active(app_infra::clock::now()))
    }

    fn held_firm(&self) -> Option<&Hold> {
        self.held().filter(|hold| hold.firm())
    }

    /// Holds sign-ins back, unless a stronger hold already runs.
    fn set_hold(&mut self, hold: Hold) {
        let running = self.held().cloned();
        self.hold = Some(hold.or_stronger(running));
    }

    fn hold_for(&mut self, left: std::time::Duration, problem: SchoolSignInProblem) {
        self.set_hold(Hold {
            until: app_infra::clock::now() + chrono::Duration::from_std(left).unwrap_or_default(),
            problem,
        });
    }

    /// The school accepted the identity: an ordinary hold is over. Whether
    /// one ran.
    fn accepted(&mut self) -> bool {
        let ran = self.held().is_some_and(|hold| !hold.firm());
        self.hold = self.held_firm().cloned();
        ran
    }

    /// Whether a site may take a new instance from the snapshot without a
    /// password now: there is one the school has not found invalid, and no
    /// anomaly pause runs. During that pause the school has just refused a
    /// session recovered from this identity, so neither SSO nor a sign-in
    /// on Core's own goes again until it ends; the snapshot itself is kept
    /// (a site's refusal says nothing about the identity) and serves after.
    fn silent_sso(&self) -> bool {
        self.snapshot.is_some()
            && self.trust != Trust::Invalid
            && !self
                .held()
                .is_some_and(|hold| hold.problem.kind == Kind::Anomaly)
    }
}

/// The one running sign-in.
struct Flight {
    id: u64,
    done: watch::Receiver<Option<Result<u64, Ended>>>,
    cancel: CancellationToken,
}

pub(super) struct Identity {
    state: Mutex<State>,
}

impl Identity {
    pub(super) fn new(configured: bool) -> Self {
        Self {
            state: Mutex::new(State {
                configured,
                snapshot: None,
                trust: Trust::Unverified,
                generation: 0,
                hold: None,
                failures: Failures::default(),
                flight: None,
                person: None,
                flights: 0,
                connect_intent: 0,
                check: None,
            }),
        }
    }

    pub(super) fn generation(&self) -> u64 {
        guard(&self.state).generation
    }

    /// Whether credentials are saved, as the caller read the status
    /// metadata.
    pub(super) fn configured(&self) -> bool {
        guard(&self.state).configured
    }

    /// The person's Connect begins: in one step, older Connects are
    /// superseded and the running sign-in is cancelled and retired, so its
    /// result applies to nothing (`Identity::apply`) whether or not the
    /// Connect gets as far as its own sign-in. Its intent, which the Connect's
    /// sign-in checks is still the newest; and until that sign-in starts,
    /// sign-ins on Core's own wait for it (`PersonTurn`).
    pub(super) fn begin_connect(&self) -> PersonTurn<'_> {
        let mut state = guard(&self.state);
        state.connect_intent += 1;
        if let Some(replaced) = state.flight.take() {
            replaced.cancel.cancel();
        }
        let intent = state.connect_intent;
        state.person = Some(PersonReading {
            intent,
            closes: watch::channel(None).0,
        });
        PersonTurn {
            identity: self,
            intent,
        }
    }

    pub(super) fn set_configured(&self, configured: bool) {
        guard(&self.state).configured = configured;
    }

    pub(super) fn set_configured_for(&self, intent: u64, configured: bool) -> bool {
        let mut state = guard(&self.state);
        if state.connect_intent != intent {
            return false;
        }
        state.configured = configured;
        true
    }

    /// The snapshot a site may take a new instance from and its generation
    /// (`State::silent_sso`).
    pub(super) fn snapshot(&self) -> Option<(Arc<Snapshot>, u64)> {
        let state = guard(&self.state);
        state
            .snapshot
            .clone()
            .filter(|_| state.silent_sso())
            .map(|snapshot| (snapshot, state.generation))
    }

    /// The snapshot of `generation`, while it is the verified one.
    pub(super) fn verified(&self, generation: u64) -> Option<Arc<Snapshot>> {
        let state = guard(&self.state);
        (state.generation == generation && matches!(state.trust, Trust::Verified(_)))
            .then(|| state.snapshot.clone())
            .flatten()
    }

    /// The generation verified less than `VERIFIED_FRESH` ago.
    pub(super) fn fresh(&self) -> Option<u64> {
        let state = guard(&self.state);
        match state.trust {
            Trust::Verified(at) if state.snapshot.is_some() && at.elapsed() < VERIFIED_FRESH => {
                Some(state.generation)
            }
            _ => None,
        }
    }

    pub(super) fn held_firm(&self) -> Option<Hold> {
        guard(&self.state).held_firm().cloned()
    }

    pub(super) fn held_until(&self) -> Option<DateTime<Utc>> {
        guard(&self.state).held().map(|hold| hold.until)
    }

    pub(super) fn limits(&self) -> (Option<Hold>, Failures) {
        let state = guard(&self.state);
        (state.held().cloned(), state.failures.clone())
    }

    /// The hold and failures read back after a relaunch, kept with what this
    /// process already knows.
    pub(super) fn restore_limits(&self, hold: Option<Hold>, failures: Failures) {
        let mut state = guard(&self.state);
        if let Some(hold) = hold {
            state.set_hold(hold);
        }
        if state.failures.is_empty() {
            state.failures = failures;
        }
    }

    #[cfg(test)]
    pub(super) fn assume_hold(&self, hold: Hold) {
        guard(&self.state).hold = Some(hold);
    }

    /// The school sent `generation` to its sign-in page: it is no identity
    /// any more, and the next use signs in.
    pub(super) fn invalidate(&self, generation: u64) {
        let mut state = guard(&self.state);
        if state.generation == generation {
            state.trust = Trust::Invalid;
        }
    }

    /// The identity and its generation, however far it is trusted.
    pub(super) fn current(&self) -> Option<(Arc<Snapshot>, u64)> {
        let state = guard(&self.state);
        state
            .snapshot
            .clone()
            .map(|snapshot| (snapshot, state.generation))
    }

    /// The identity and its generation unless the school found it invalid,
    /// verified or not: what a cold web view is written
    /// (`approach/school-web-identity-write-gate`).
    pub(super) fn usable(&self) -> Option<(Arc<Snapshot>, u64)> {
        let state = guard(&self.state);
        let snapshot = state.snapshot.clone()?;
        (state.trust != Trust::Invalid).then_some((snapshot, state.generation))
    }

    /// A sign-in by hand ended with the identity of `generation`: the
    /// school confirmed it now, and its generation stays. Whether what
    /// `store` keeps of it changed.
    pub(super) fn confirm(&self, generation: u64) -> bool {
        let mut state = guard(&self.state);
        if state.generation != generation {
            return false;
        }
        let was_invalid = state.trust == Trust::Invalid;
        state.trust = Trust::Verified(Instant::now());
        state.accepted() || was_invalid
    }

    /// A sign-in by hand ended with another identity: it is the
    /// account's from now on, verified.
    pub(super) fn adopt(&self, snapshot: Snapshot) -> u64 {
        let mut state = guard(&self.state);
        state.generation += 1;
        state.snapshot = Some(Arc::new(snapshot));
        state.trust = Trust::Verified(Instant::now());
        state.accepted();
        state.generation
    }

    /// What `store` keeps: the snapshot, and whether the school found it
    /// invalid.
    pub(super) fn persisted(&self) -> Option<(Arc<Snapshot>, bool)> {
        let state = guard(&self.state);
        Some((state.snapshot.clone()?, state.trust == Trust::Invalid))
    }

    /// The state shells render, from the facts: a running sign-in first,
    /// then missing credentials, a hold nobody goes through, the school's
    /// `refusal` of the saved credentials, an ordinary hold, and otherwise
    /// normal.
    pub(super) fn view(
        &self,
        refusal: Option<SchoolSignInProblem>,
    ) -> (
        SchoolSessionState,
        Option<SchoolSignInProblem>,
        Option<DateTime<Utc>>,
    ) {
        let state = guard(&self.state);
        if state.flight.is_some() || state.person.is_some() {
            return (SchoolSessionState::SigningIn, None, None);
        }
        if !state.configured {
            return (SchoolSessionState::NotConfigured, None, None);
        }
        let firm = state.held_firm().is_some();
        if let Some(problem) = refusal.filter(|_| !firm) {
            let shown = if problem.kind.needs_web() {
                SchoolSessionState::NeedsWeb
            } else {
                SchoolSessionState::Refused
            };
            return (shown, Some(problem), None);
        }
        if let Some(hold) = state.held() {
            return (
                SchoolSessionState::Unavailable,
                Some(hold.problem.clone()),
                Some(hold.until),
            );
        }
        (SchoolSessionState::Normal, None, None)
    }

    /// A snapshot read back from the vault, unverified, or still invalid
    /// when the school had found it so. `None` when a sign-in already made a
    /// newer one.
    pub(super) fn restore(&self, snapshot: Snapshot, invalid: bool) -> Option<u64> {
        let mut state = guard(&self.state);
        if state.snapshot.is_some() {
            return None;
        }
        state.generation += 1;
        state.snapshot = Some(Arc::new(snapshot));
        state.trust = if invalid {
            Trust::Invalid
        } else {
            Trust::Unverified
        };
        Some(state.generation)
    }

    /// How many sign-ins started.
    #[cfg(test)]
    pub(super) fn sign_ins_started(&self) -> u64 {
        guard(&self.state).flights
    }

    #[cfg(test)]
    pub(super) fn assume_verified(&self, snapshot: Snapshot) {
        let mut state = guard(&self.state);
        state.generation += 1;
        state.snapshot = Some(Arc::new(snapshot));
        state.trust = Trust::Verified(Instant::now());
        state.configured = true;
    }

    /// When the hold ends, run out or not: the `PlanEngine` lifts it then.
    pub(super) fn hold_end(&self) -> Option<DateTime<Utc>> {
        guard(&self.state).hold.as_ref().map(|hold| hold.until)
    }

    pub(super) fn lift_hold(&self) -> bool {
        let mut state = guard(&self.state);
        let over = state.hold.is_some() && state.held().is_none();
        if over {
            state.hold = None;
        }
        over
    }

    /// Drops the account's identity and what held its sign-ins back (the
    /// barrier).
    pub(super) fn forget(&self) {
        let mut state = guard(&self.state);
        state.snapshot = None;
        state.trust = Trust::Unverified;
        state.hold = None;
        state.failures = Failures::default();
        state.flight = None;
        state.check = None;
        state.generation += 1;
    }

    pub(super) fn cancel_flight(&self) {
        if let Some(flight) = &guard(&self.state).flight {
            flight.cancel.cancel();
        }
    }

    pub(super) async fn wait_flight(&self) {
        let done = guard(&self.state)
            .flight
            .as_ref()
            .map(|flight| flight.done.clone());
        if let Some(mut done) = done {
            let _ = done.wait_for(Option::is_some).await;
        }
    }

    /// The fresh snapshot of `generation` was sent straight back to the
    /// sign-in page: no further sign-in on Core's own until the hold ends.
    pub(super) fn anomaly(&self, generation: u64) {
        let mut state = guard(&self.state);
        if state.generation != generation || state.held().is_some() {
            return;
        }
        state.hold_for(
            RETRY_NOT_BEFORE,
            problem(
                Kind::Anomaly,
                "the school sent a fresh sign-in back to the sign-in page",
            ),
        );
    }

    /// A sign-in submitted credentials and the school did not accept them: it
    /// counts toward a firm hold, whether or not another replaced it.
    fn count_failure(&self) {
        let mut state = guard(&self.state);
        if let Some(hold) = state.failures.record(app_infra::clock::now()) {
            log::warn!(target: "app_school::session", "sign-ins stopped after repeated failures");
            state.set_hold(hold);
        }
    }

    /// Applies sign-in `id`'s end to the identity, while it is still the
    /// account's sign-in; `None` once another replaced it. Only a sign-in
    /// on Core's own (not a Connect) holds the next one after no verdict.
    fn apply(&self, id: u64, connect: bool, end: End) -> Option<Result<u64, Ended>> {
        let mut state = guard(&self.state);
        if !state.current(id) {
            return None;
        }
        Some(match end {
            End::SignedIn(snapshot) => {
                state.generation += 1;
                state.snapshot = Some(Arc::new(snapshot));
                state.trust = Trust::Verified(Instant::now());
                state.hold = None;
                state.failures = Failures::default();
                Ok(state.generation)
            }
            End::Refused { problem, .. } => Err(Ended::Refused(problem)),
            End::Unavailable(problem) => {
                if !connect {
                    state.hold_for(RETRY_NOT_BEFORE, problem.clone());
                }
                Err(Ended::Unavailable(problem))
            }
            End::Maintenance { left } => {
                let problem = problem(Kind::Network, "the school's site is under maintenance");
                if !connect {
                    state.hold_for(left, problem.clone());
                }
                Err(Ended::Unavailable(problem))
            }
            End::RateLimited(until) => Err(Ended::Unavailable(Hold::rate_limited(until).problem)),
            End::NotConfigured => Err(Ended::NotConfigured),
            End::Offline => Err(Ended::Offline),
            End::Stopped => Err(Ended::Stopped),
        })
    }

    /// Sign-in `id` is over: it is the account's no longer.
    fn land(&self, id: u64) {
        let mut state = guard(&self.state);
        if state.current(id) {
            state.flight = None;
        }
    }
}

fn problem(kind: Kind, message: impl Into<String>) -> SchoolSignInProblem {
    SchoolSignInProblem {
        kind,
        message: message.into(),
    }
}

#[cfg(test)]
#[path = "../../tests/school__session__identity.rs"]
pub(super) mod tests;
