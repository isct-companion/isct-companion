//! An account's identity: the facts Core keeps about it, the one sign-in
//! and the one verification that may run for it, and the state shells see,
//! derived from those facts.
//!
//! The identity (`state::Known`) is the snapshot of the identity cookies and
//! how far it is trusted. One read back from the vault is unverified; a
//! sign-in makes a verified one, a new generation; a verification (a bounded
//! SSO from a new jar holding the snapshot) turns an unverified or aging one
//! into a new verified generation, or finds it invalid when the school
//! sends it to the sign-in page. A network failure, the device offline or a
//! site's maintenance leaves it unverified. A web page landing on the
//! sign-in page says nothing about the identity, unless that page's view was
//! just written with it unverified (`exchange::cold_refused`); a sign-in by
//! hand that ends with it confirms it; and a read that reused a site's
//! instance verifies nothing.
//!
//! What runs (`state::Activity`) is nothing, the person's turn (their Connect,
//! Retry or OTP confirmation at the vault), or a sign-in. The person's turn
//! replaces whatever runs, and its own sign-in takes its place; a sign-in on
//! Core's own starts only when nothing runs, and otherwise waits for what
//! does. A sign-in's result applies only while it is still the account's: of
//! a replaced one only a password the school saw and a 429 still count
//! (`outcome`). The verification runs beside either.
//!
//! What stands in the way of a sign-in (`state::Obstacle`), and who goes
//! through it:
//!
//! - a firm hold (`hold`): nobody;
//! - no saved credentials: the person, whose Connect brings its own;
//! - the school's refusal of exactly the saved ones, which `auth` keeps with
//!   them: the person;
//! - an ordinary hold: the person, and their Reload on a sign-in page.

mod outcome;
mod sign_in;
mod state;
mod verification;

pub(super) use sign_in::{Action, Asked, How};
pub(super) use verification::Checked;

use self::state::{Activity, Known, Obstacle, State};
use super::{
    hold::{Failures, Hold},
    Inner, SchoolSessionState, SchoolSignInProblem, SchoolSignInProblemKind as Kind, Snapshot,
    RETRY_NOT_BEFORE,
};
use crate::session::auth::SchoolAuthProfile;
use app_infra::lock::Guarded;
use chrono::{DateTime, Utc};
use std::sync::{Arc, Mutex};
use tokio::time::Instant;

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

/// Whether a sign-in on Core's own may start now, as sync reads it
/// (`State::obstacle`).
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

/// The person's Connect, Retry or OTP confirmation from its first step on
/// (`state::Activity::Person`). Dropping it ends the turn, however it ended.
pub(super) struct PersonTurn<'a> {
    identity: &'a Identity,
    /// Its number, which its sign-in runs under (`Asked`).
    pub(super) attempt: u64,
}

impl PersonTurn<'_> {
    /// Whether credentials are saved, as the turn found them; false, and
    /// nothing changes, when a newer turn began.
    pub(super) fn set_configured(&self, configured: bool) -> bool {
        let mut state = self.identity.state.guard();
        let newest = state.in_turn(self.attempt);
        if newest {
            state.configured = configured;
        }
        newest
    }
}

impl Drop for PersonTurn<'_> {
    fn drop(&mut self) {
        self.identity.state.guard().end_turn(self.attempt);
    }
}

pub(super) struct Identity {
    state: Mutex<State>,
}

impl Identity {
    pub(super) fn new(configured: bool) -> Self {
        Self {
            state: Mutex::new(State::new(configured)),
        }
    }

    pub(super) fn generation(&self) -> u64 {
        self.state.guard().generation
    }

    /// Whether credentials are saved, as the caller read the status
    /// metadata.
    pub(super) fn configured(&self) -> bool {
        self.state.guard().configured
    }

    /// The person's Connect, Retry or OTP confirmation begins
    /// (`State::begin_turn`). Until its sign-in starts, others wait for it.
    pub(super) fn begin_turn(&self) -> PersonTurn<'_> {
        PersonTurn {
            identity: self,
            attempt: self.state.guard().begin_turn(),
        }
    }

    pub(super) fn set_configured(&self, configured: bool) {
        self.state.guard().configured = configured;
    }

    /// The snapshot a site may take a new instance from and its generation
    /// (`State::silent_sso`).
    pub(super) fn snapshot(&self) -> Option<(Arc<Snapshot>, u64)> {
        let state = self.state.guard();
        let snapshot = state.known.snapshot().filter(|_| state.silent_sso());
        snapshot.map(|snapshot| (snapshot.clone(), state.generation))
    }

    /// The snapshot of `generation`, while it is the verified one.
    pub(super) fn verified(&self, generation: u64) -> Option<Arc<Snapshot>> {
        let state = self.state.guard();
        match &state.known {
            Known::Verified(snapshot, _) if state.generation == generation => {
                Some(snapshot.clone())
            }
            _ => None,
        }
    }

    /// The generation verified less than `VERIFIED_FRESH` ago.
    pub(super) fn fresh(&self) -> Option<u64> {
        self.state.guard().fresh()
    }

    pub(super) fn held_firm(&self) -> Option<Hold> {
        self.state.guard().held_firm().cloned()
    }

    pub(super) fn held_until(&self) -> Option<DateTime<Utc>> {
        self.state.guard().held().map(|hold| hold.until)
    }

    pub(super) fn limits(&self) -> (Option<Hold>, Failures) {
        let state = self.state.guard();
        (state.held().cloned(), state.failures.clone())
    }

    /// The hold and failures read back after a relaunch, kept with what this
    /// process already knows.
    pub(super) fn restore_limits(&self, hold: Option<Hold>, failures: Failures) {
        let mut state = self.state.guard();
        if let Some(hold) = hold {
            state.set_hold(hold);
        }
        if state.failures.is_empty() {
            state.failures = failures;
        }
    }

    #[cfg(test)]
    pub(super) fn assume_hold(&self, hold: Hold) {
        self.state.guard().hold = Some(hold);
    }

    /// The school sent `generation` to its sign-in page: it is no identity
    /// any more, and the next use signs in.
    pub(super) fn invalidate(&self, generation: u64) {
        self.state.guard().invalidate(generation);
    }

    /// The identity and its generation, however far it is trusted.
    pub(super) fn current(&self) -> Option<(Arc<Snapshot>, u64)> {
        let state = self.state.guard();
        let snapshot = state.known.snapshot();
        snapshot.map(|snapshot| (snapshot.clone(), state.generation))
    }

    /// The identity and its generation unless the school found it invalid,
    /// verified or not: what a cold web view is written
    /// (`approach/school-web-identity-write-gate`).
    pub(super) fn usable(&self) -> Option<(Arc<Snapshot>, u64)> {
        let state = self.state.guard();
        let snapshot = state.known.usable();
        snapshot.map(|snapshot| (snapshot.clone(), state.generation))
    }

    /// A sign-in by hand ended with the identity of `generation`: the
    /// school confirmed it now, and its generation stays. Whether what
    /// `store` keeps of it changed.
    pub(super) fn confirm(&self, generation: u64) -> bool {
        let mut state = self.state.guard();
        if state.generation != generation {
            return false;
        }
        let Some(snapshot) = state.known.snapshot().cloned() else {
            return false;
        };
        let was_invalid = state.known.invalid();
        state.known = Known::Verified(snapshot, Instant::now());
        state.accepted() || was_invalid
    }

    /// A sign-in by hand ended with another identity: it is the
    /// account's from now on, verified.
    pub(super) fn adopt(&self, snapshot: Snapshot) -> u64 {
        let mut state = self.state.guard();
        state.accepted();
        state.renew(snapshot)
    }

    /// What `store` keeps: the snapshot, and whether the school found it
    /// invalid.
    pub(super) fn persisted(&self) -> Option<(Arc<Snapshot>, bool)> {
        let state = self.state.guard();
        let snapshot = state.known.snapshot()?;
        Some((snapshot.clone(), state.known.invalid()))
    }

    /// The state shells render, from the facts: signing in while a sign-in
    /// or the person's turn runs, and otherwise what stands in the way, the
    /// school's `refusal` of the saved credentials among it.
    pub(super) fn view(
        &self,
        refusal: Option<SchoolSignInProblem>,
    ) -> (
        SchoolSessionState,
        Option<SchoolSignInProblem>,
        Option<DateTime<Utc>>,
    ) {
        let state = self.state.guard();
        if !matches!(state.activity, Activity::Idle) {
            return (SchoolSessionState::SigningIn, None, None);
        }
        match state.obstacle(|| refusal) {
            None => (SchoolSessionState::Normal, None, None),
            Some(Obstacle::NothingSaved) => (SchoolSessionState::NotConfigured, None, None),
            Some(Obstacle::Refused(problem)) => {
                let shown = if problem.kind.needs_web() {
                    SchoolSessionState::NeedsWeb
                } else {
                    SchoolSessionState::Refused
                };
                (shown, Some(problem), None)
            }
            Some(Obstacle::Held(hold)) => (
                SchoolSessionState::Unavailable,
                Some(hold.problem),
                Some(hold.until),
            ),
        }
    }

    /// A snapshot read back from the vault, unverified, or still invalid
    /// when the school had found it so. `None` when a sign-in already made a
    /// newer one.
    pub(super) fn restore(&self, snapshot: Snapshot, invalid: bool) -> Option<u64> {
        let mut state = self.state.guard();
        if state.known.snapshot().is_some() {
            return None;
        }
        state.generation += 1;
        let snapshot = Arc::new(snapshot);
        state.known = if invalid {
            Known::Invalid(snapshot)
        } else {
            Known::Unverified(snapshot)
        };
        Some(state.generation)
    }

    /// How many sign-ins started.
    #[cfg(test)]
    pub(super) fn sign_ins_started(&self) -> u64 {
        self.state.guard().started
    }

    #[cfg(test)]
    pub(super) fn assume_verified(&self, snapshot: Snapshot) {
        let mut state = self.state.guard();
        state.renew(snapshot);
        state.configured = true;
    }

    /// When the hold ends, run out or not: the `PlanEngine` lifts it then.
    pub(super) fn hold_end(&self) -> Option<DateTime<Utc>> {
        self.state.guard().hold.as_ref().map(|hold| hold.until)
    }

    pub(super) fn lift_hold(&self) -> bool {
        let mut state = self.state.guard();
        let over = state.hold.is_some() && state.held().is_none();
        if over {
            state.hold = None;
        }
        over
    }

    /// Drops the account's identity and what held its sign-ins back (the
    /// barrier).
    pub(super) fn forget(&self) {
        self.state.guard().forget();
    }

    /// The fresh snapshot of `generation` was sent straight back to the
    /// sign-in page: no further sign-in on Core's own until the hold ends.
    pub(super) fn anomaly(&self, generation: u64) {
        let mut state = self.state.guard();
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
}

impl Inner {
    /// Whether a site of `profile` may take a new instance by SSO alone
    /// (the rule `site::ready` follows), and whether a background sign-in
    /// may start now (the rule `sign_in` follows).
    pub(super) fn identity_facts(&self, profile: SchoolAuthProfile) -> (bool, SignInAdmission) {
        let state = self.account(profile).identity.state.guard();
        let obstacle = state.obstacle(|| self.auth.refusal(profile));
        (state.silent_sso(), obstacle.into())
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
