//! An account's identity: the facts Core keeps about it, the one sign-in
//! and the one verification that may run for it, and the state shells see,
//! derived from those facts.
//!
//! The facts: whether credentials are saved (and the school's refusal of
//! exact credentials, which `school_auth` keeps with them); a pause after a
//! sign-in that got no verdict; the identity cookie snapshot, whether the
//! school found it invalid and when it last confirmed it; and the running
//! sign-in. No state is stored and moved from one value to another: `view`
//! derives what shells render.
//!
//! A snapshot is trusted in generations. One read back from the vault is
//! unverified; a sign-in makes a verified one; a verification (a bounded
//! SSO from a new jar holding the snapshot) turns an unverified or aging one
//! into a new verified generation, or finds it invalid when the school
//! sends it to the sign-in page. A network failure, the device offline or a
//! site's maintenance leaves it unverified; a verification that gets the
//! same values back only renews when it was confirmed. A web page landing on
//! the sign-in page says nothing about the identity, unless that page's view
//! was just written with it unverified (`exchange::cold_refused`); a web page
//! landing signed in with it confirms it; and a read that reused a site's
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

use super::{
    cookies::{same_identity, Origin, RecordState},
    cooldown::{Cooldown, Failures},
    guard, login,
    site::{Site, Walked},
    Inner, Permit, SchoolSessionState, SchoolSignInProblem, SchoolSignInProblemKind as Kind,
    Snapshot, RETRY_NOT_BEFORE, SIGN_IN_DEADLINE, VERIFIED_FRESH, VERIFY_DEADLINE,
};
use crate::school_auth::{SchoolAuthProfile, SchoolCredentials};
use chrono::{DateTime, Utc};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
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

/// Who asked for a sign-in.
#[derive(Clone)]
pub(super) enum How {
    /// A read or a download found the identity gone.
    Background,
    /// A web operation's one sign-in. `past_pause`: the person's Reload on
    /// the sign-in page, which may go through a pause, never through a
    /// refusal.
    Web { past_pause: bool },
    /// The person's Retry: once through a refusal or a pause. It runs in
    /// account generation `account`, whose permit the Retry took first.
    Retry {
        account: u64,
        intent: u64,
        /// What its read of the vault gave; `Err` says why it gave nothing.
        credentials: Result<Option<SchoolCredentials>, String>,
    },
    /// The person's Connect with these credentials, in account generation
    /// `account`, whose permit the Connect took before it read the vault.
    Connect {
        credentials: SchoolCredentials,
        account: u64,
        intent: u64,
    },
}

impl How {
    fn lifts_refusal(&self) -> bool {
        matches!(self, Self::Retry { .. } | Self::Connect { .. })
    }

    /// The account generation the person's action is bound to: its sign-in
    /// runs only in it, and a sign-out or reset begun since stops it.
    fn bound(&self) -> Option<u64> {
        match self {
            Self::Retry { account, .. } | Self::Connect { account, .. } => Some(*account),
            Self::Background | Self::Web { .. } => None,
        }
    }

    fn lifts_pause(&self) -> bool {
        self.lifts_refusal() || matches!(self, Self::Web { past_pause: true })
    }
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
    /// sign-in other than a Connect then pauses (`Identity::pause_until`).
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
pub(crate) enum SignInAdmission {
    Allowed,
    /// No credentials, or the school refused them or wants its own page:
    /// until they change or the person retries.
    Person,
    /// A pause after a sign-in without a verdict, until `until`.
    Paused {
        until: DateTime<Utc>,
    },
}

/// How a verification ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Checked {
    /// The school accepted the identity: the verified generation.
    Verified(u64),
    /// The identity is gone (the school sent it to its sign-in page, or there
    /// is none to verify).
    Expired,
    /// No verdict: offline, the network, maintenance, out of time, stopped.
    Unconfirmed,
}

/// No sign-in on Core's own before `until`, and why.
#[derive(Clone)]
struct Pause {
    until: Instant,
    problem: SchoolSignInProblem,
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
    pause: Option<Pause>,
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
    /// The running sign-in waits for the next one-time password window after
    /// Extic answered its code with 401 (`login::science`): when it begins.
    otp_waiting: Option<DateTime<Utc>>,
    /// No sign-in of any kind until it ends (`cooldown`).
    cooldown: Option<Cooldown>,
    /// Sign-ins that submitted credentials and failed, lately.
    failures: Failures,
}

impl State {
    fn current(&self, flight: u64) -> bool {
        self.flight
            .as_ref()
            .is_some_and(|running| running.id == flight)
    }

    /// The cooldown no action lifts, while it runs.
    fn cooled(&self) -> Option<Cooldown> {
        self.cooldown
            .filter(|cooldown| cooldown.active(crate::clock::now()))
    }

    fn paused(&self) -> Option<&Pause> {
        self.pause
            .as_ref()
            .filter(|pause| Instant::now() < pause.until)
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
                .paused()
                .is_some_and(|pause| pause.problem.kind == Kind::Anomaly)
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
                pause: None,
                flight: None,
                person: None,
                flights: 0,
                connect_intent: 0,
                check: None,
                otp_waiting: None,
                cooldown: None,
                failures: Failures::default(),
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

    /// Whether the running sign-in waits for the next one-time password
    /// window after a 401.
    pub(super) fn otp_waiting(&self) -> bool {
        guard(&self.state).otp_waiting.is_some()
    }

    /// Sets when that window begins, or that it waits no more; whether it
    /// changed.
    fn set_otp_waiting(&self, waiting: Option<DateTime<Utc>>) -> bool {
        let mut state = guard(&self.state);
        std::mem::replace(&mut state.otp_waiting, waiting) != waiting
    }

    /// What the account's web views say beyond their plain state.
    pub(super) fn web_notes(&self) -> super::WebNotes {
        let state = guard(&self.state);
        super::WebNotes {
            next_code: state.otp_waiting.filter(|_| state.flight.is_some()),
            cooldown: state.cooled(),
        }
    }

    /// The cooldown and recent failures, as the saved records keep them.
    pub(super) fn limits(&self) -> (Option<Cooldown>, Failures) {
        let state = guard(&self.state);
        (state.cooled(), state.failures.clone())
    }

    /// The cooldown and failures read back after a relaunch, kept with what
    /// this process already knows.
    pub(super) fn restore_limits(&self, cooldown: Option<Cooldown>, failures: Failures) {
        let mut state = guard(&self.state);
        if let Some(cooldown) = cooldown {
            state.cooldown = Some(cooldown.longer(state.cooldown));
        }
        if state.failures.is_empty() {
            state.failures = failures;
        }
    }

    /// A sign-in that submitted credentials failed; whether that started a
    /// cooldown (`cooldown::Failures::record`).
    fn record_failure(&self) -> bool {
        let mut state = guard(&self.state);
        let Some(cooldown) = state.failures.record(crate::clock::now()) else {
            return false;
        };
        state.cooldown = Some(cooldown.longer(state.cooldown));
        true
    }

    /// When the running cooldown ends.
    pub(super) fn cooldown_end(&self) -> Option<DateTime<Utc>> {
        guard(&self.state).cooled().map(Cooldown::until)
    }

    #[cfg(test)]
    pub(super) fn assume_cooldown(&self, cooldown: Cooldown) {
        guard(&self.state).cooldown = Some(cooldown);
    }

    /// When a pause still running ends.
    pub(super) fn pause_until(&self) -> Option<Instant> {
        guard(&self.state).paused().map(|pause| pause.until)
    }

    /// The school sent `generation` to its sign-in page: it is no identity
    /// any more, and the next use signs in.
    pub(super) fn invalidate(&self, generation: u64) {
        let mut state = guard(&self.state);
        if state.generation == generation {
            state.trust = Trust::Invalid;
        }
    }

    /// What `store` keeps: the snapshot, how far it is trusted and who
    /// brought it.
    pub(super) fn persisted(&self) -> Option<(Arc<Snapshot>, RecordState, Origin)> {
        let state = guard(&self.state);
        let snapshot = state.snapshot.clone()?;
        let origin = Origin::here(snapshot.shell);
        Some((snapshot, record_state(state.trust), origin))
    }

    /// The shared snapshot and its generation, however far it is trusted.
    pub(super) fn current(&self) -> Option<(Arc<Snapshot>, u64)> {
        let state = guard(&self.state);
        state
            .snapshot
            .clone()
            .map(|snapshot| (snapshot, state.generation))
    }

    /// The shared identity's generation and state, for choosing what a cold
    /// web view gets (`cookies::choose`).
    pub(super) fn shared(&self) -> Option<(u64, RecordState)> {
        let state = guard(&self.state);
        state
            .snapshot
            .as_ref()
            .map(|_| (state.generation, record_state(state.trust)))
    }

    /// The snapshot of `generation` while the school has not found it
    /// invalid, verified or not: what a cold web view is written without a
    /// verification (`approach/school-web-identity-write-gate`).
    pub(super) fn latest(&self, generation: u64) -> Option<Arc<Snapshot>> {
        let state = guard(&self.state);
        (state.generation == generation && state.trust != Trust::Invalid)
            .then(|| state.snapshot.clone())
            .flatten()
    }

    /// A web page landed signed in with the identity of `generation`: the
    /// school confirmed it now. Its generation stays.
    pub(super) fn confirm(&self, generation: u64) -> bool {
        let mut state = guard(&self.state);
        if state.generation != generation || state.snapshot.is_none() {
            return false;
        }
        state.trust = Trust::Verified(Instant::now());
        true
    }

    /// An identity the web brought and the account check matched to the
    /// saved account, which the school just accepted: the shared identity's
    /// next generation, verified.
    pub(super) fn adopt(&self, snapshot: Snapshot) -> u64 {
        let mut state = guard(&self.state);
        state.generation += 1;
        state.snapshot = Some(Arc::new(snapshot));
        state.trust = Trust::Verified(Instant::now());
        state.generation
    }

    /// The state shells render, from the facts: a running sign-in first,
    /// then missing credentials, the school's `refusal` of the saved ones,
    /// a pause still running, and otherwise normal.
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
            let next_code = state.otp_waiting.filter(|_| state.flight.is_some());
            return (SchoolSessionState::SigningIn, None, next_code);
        }
        if !state.configured {
            return (SchoolSessionState::NotConfigured, None, None);
        }
        if let Some(problem) = refusal {
            let shown = if problem.kind.needs_web() {
                SchoolSessionState::NeedsWeb
            } else {
                SchoolSessionState::Refused
            };
            return (shown, Some(problem), None);
        }
        if let Some(cooldown) = state.cooled() {
            return (
                SchoolSessionState::Unavailable,
                Some(cooled(cooldown)),
                Some(cooldown.until()),
            );
        }
        if let Some(pause) = state.paused() {
            let left = pause.until.saturating_duration_since(Instant::now());
            let retry_at =
                crate::clock::now() + chrono::Duration::from_std(left).unwrap_or_default();
            return (
                SchoolSessionState::Unavailable,
                Some(pause.problem.clone()),
                Some(retry_at),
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

    /// Drops a pause that ran out. `true` when it did.
    /// When the pause ends, run out or not: the `PlanEngine` lifts it then.
    pub(super) fn pause_end(&self) -> Option<Instant> {
        guard(&self.state).pause.as_ref().map(|pause| pause.until)
    }

    pub(super) fn expire_pause(&self, now: Instant) -> bool {
        let mut state = guard(&self.state);
        let mut changed = false;
        if state.pause.as_ref().is_some_and(|pause| now >= pause.until) {
            state.pause = None;
            changed = true;
        }
        if state
            .cooldown
            .is_some_and(|cooldown| !cooldown.active(crate::clock::now()))
        {
            state.cooldown = None;
            changed = true;
        }
        changed
    }

    /// Drops the account's identity (the barrier).
    pub(super) fn forget(&self) {
        let mut state = guard(&self.state);
        state.snapshot = None;
        state.trust = Trust::Unverified;
        state.pause = None;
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
    /// sign-in page: no further sign-in on Core's own until the pause ends.
    pub(super) fn anomaly(&self, generation: u64) {
        let mut state = guard(&self.state);
        if state.generation != generation || state.paused().is_some() {
            return;
        }
        state.pause = Some(Pause {
            until: Instant::now() + RETRY_NOT_BEFORE,
            problem: problem(
                Kind::Anomaly,
                "the school sent a fresh sign-in back to the sign-in page",
            ),
        });
    }

    /// Applies sign-in `id`'s end to the identity, while it is still the
    /// account's sign-in; `None` once another replaced it. Only a sign-in
    /// on Core's own (not a Connect) pauses after no verdict.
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
                state.pause = None;
                Ok(state.generation)
            }
            End::Refused { problem, .. } => Err(Ended::Refused(problem)),
            End::Unavailable(problem) => {
                if !connect {
                    state.pause = Some(Pause {
                        until: Instant::now() + RETRY_NOT_BEFORE,
                        problem: problem.clone(),
                    });
                }
                Err(Ended::Unavailable(problem))
            }
            End::Maintenance { left } => {
                let problem = problem(Kind::Network, "the school's site is under maintenance");
                if !connect {
                    state.pause = Some(Pause {
                        until: Instant::now() + left,
                        problem: problem.clone(),
                    });
                }
                Err(Ended::Unavailable(problem))
            }
            // The school asked to slow down: nothing lifts it early, a
            // Connect included.
            End::RateLimited(until) => {
                let cooldown = Cooldown::RateLimited { until };
                state.cooldown = Some(cooldown.longer(state.cooldown));
                Err(Ended::Unavailable(cooled(cooldown)))
            }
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

/// A trust as the cookie manager records it: a verification instant
/// becomes the wall-clock time it happened.
fn record_state(trust: Trust) -> RecordState {
    match trust {
        Trust::Unverified => RecordState::Unconfirmed,
        Trust::Verified(at) => RecordState::Confirmed {
            at: crate::clock::now().timestamp()
                - i64::try_from(at.elapsed().as_secs()).unwrap_or(i64::MAX),
        },
        Trust::Invalid => RecordState::Invalid,
    }
}

/// The problem a cooldown shows as.
fn cooled(cooldown: Cooldown) -> SchoolSignInProblem {
    match cooldown {
        Cooldown::RateLimited { .. } => {
            problem(Kind::RateLimited, "the school limits sign-ins (HTTP 429)")
        }
        Cooldown::TooManyAttempts { .. } => problem(
            Kind::TooManyAttempts,
            "sign-ins that submitted credentials failed too often",
        ),
    }
}

fn problem(kind: Kind, message: impl Into<String>) -> SchoolSignInProblem {
    SchoolSignInProblem {
        kind,
        message: message.into(),
    }
}

/// How a sign-in task's flow ended, before it is applied.
enum End {
    SignedIn(Snapshot),
    /// No credentials are saved.
    NotConfigured,
    /// The school refused the credentials or wants the person on its page;
    /// `sent`: a secret of them went out in this sign-in (false when a
    /// refusal kept with them held them back, or the flow stopped before
    /// submitting anything). Only a refusal of what was sent is kept.
    Refused {
        problem: SchoolSignInProblem,
        sent: bool,
    },
    Unavailable(SchoolSignInProblem),
    /// The target site showed its maintenance page (already its session's
    /// fact): no verdict. A sign-in on Core's own pauses for as long as the
    /// site's host is paused, `left` from now.
    Maintenance {
        left: std::time::Duration,
    },
    Offline,
    /// Stopped before the school's verdict, the password not yet sent.
    Stopped,
    /// The school answered 429: no sign-in until then (`cooldown`).
    RateLimited(DateTime<Utc>),
}

/// The vault would not give the saved credentials: no verdict, and nothing
/// was sent. The account says so and tries again after a pause.
fn unreadable(error: &str) -> End {
    End::Unavailable(problem(
        Kind::CredentialStore,
        format!("the saved credentials could not be read: {error}"),
    ))
}

impl Inner {
    /// Makes sure `profile` has an identity newer than `seen`: one that
    /// appeared meanwhile is used as it is; otherwise this joins the running
    /// sign-in or starts one, unless the facts hold it back (no credentials,
    /// a refusal of them, a pause). The person's Connect never joins: it
    /// replaces the running sign-in with its own at once.
    pub(super) async fn sign_in(
        self: &Arc<Self>,
        profile: SchoolAuthProfile,
        seen: u64,
        how: How,
    ) -> Result<u64, Ended> {
        let account = self.account(profile);
        let identity = &account.identity;
        let joins = !matches!(how, How::Connect { .. } | How::Retry { .. });
        loop {
            // A person's Connect or Retry is reading the vault: its sign-in
            // comes next, and this looks again when it took over.
            let mut held = false;
            let mut done = {
                let mut state = guard(&identity.state);
                if matches!(&how, How::Connect { intent, .. } | How::Retry { intent, .. } if state.connect_intent != *intent)
                {
                    return Err(Ended::Stopped);
                }
                let newer = state.generation > seen
                    && state.snapshot.is_some()
                    && state.trust != Trust::Invalid;
                if newer && !how.lifts_refusal() {
                    return Ok(state.generation);
                }
                let running = state
                    .flight
                    .as_ref()
                    .filter(|_| joins)
                    .map(|flight| flight.done.clone())
                    .or_else(|| {
                        let person = state.person.as_ref().filter(|_| joins)?;
                        held = true;
                        Some(person.closes.subscribe())
                    });
                match running {
                    Some(done) => done,
                    None => {
                        // Nothing lifts a cooldown: no credentials go out,
                        // whoever asks (d/wkdrtx).
                        if let Some(cooldown) = state.cooled() {
                            return Err(Ended::Unavailable(cooled(cooldown)));
                        }
                        match &state.flight {
                            Some(replaced) => replaced.cancel.cancel(),
                            None if joins => self.admission(profile, &state, &how)?,
                            None => {}
                        }
                        let permit = match how.bound() {
                            Some(generation) => account.owner.permit_of(generation),
                            None => account.owner.permit(),
                        };
                        let Some(permit) = permit else {
                            return Err(Ended::Stopped);
                        };
                        state.flights += 1;
                        let id = state.flights;
                        let (sender, done) = watch::channel(None);
                        let cancel = permit.cancel().child_token();
                        let previous = state.flight.replace(Flight {
                            id,
                            done: done.clone(),
                            cancel: cancel.clone(),
                        });
                        let inner = self.clone();
                        let how = how.clone();
                        let started = self.tasks.spawn(async move {
                            let result = inner.signing_in(profile, id, how, permit, cancel).await;
                            let _ = sender.send(Some(result));
                        });
                        if !started {
                            state.flight = previous;
                            return Err(Ended::Stopped);
                        }
                        // The person's own sign-in took over from its read.
                        state.person = None;
                        done
                    }
                }
            };
            self.publish();
            let ended = match done.wait_for(Option::is_some).await {
                Ok(result) => result.clone(),
                Err(_) => None,
            };
            if held {
                continue;
            }
            match ended.unwrap_or(Err(Ended::Stopped)) {
                // A Connect replaced the sign-in this waited for: wait for
                // the Connect's.
                Err(Ended::Stopped)
                    if joins && {
                        let state = guard(&identity.state);
                        state.flight.is_some() || state.person.is_some()
                    } => {}
                Err(Ended::NotSaved { generation }) if joins => return Ok(generation),
                result => return result,
            }
        }
    }

    /// The sign-in of `profile` waits for the next one-time password window
    /// after a 401, or no longer: shells show it in the account status and
    /// over the account's covered web views.
    pub(super) fn otp_waiting(&self, profile: SchoolAuthProfile, waiting: Option<DateTime<Utc>>) {
        if self.account(profile).identity.set_otp_waiting(waiting) {
            self.publish();
        }
    }

    /// Why a sign-in on Core's own (or a web operation's) may not start now.
    /// The one rule: `sign_in` asks it before starting one, and sync asks it
    /// for a background sign-in (`identity_facts`).
    fn admission(&self, profile: SchoolAuthProfile, state: &State, how: &How) -> Result<(), Ended> {
        if !state.configured {
            return Err(Ended::NotConfigured);
        }
        if let Some(cooldown) = state.cooled() {
            return Err(Ended::Unavailable(cooled(cooldown)));
        }
        if !how.lifts_refusal() {
            if let Some(problem) = self.auth.refusal(profile) {
                return Err(Ended::Refused(problem));
            }
        }
        match state.paused() {
            Some(pause) if !how.lifts_pause() => Err(Ended::Unavailable(pause.problem.clone())),
            _ => Ok(()),
        }
    }

    /// Whether a site of `profile` may take a new instance by SSO alone
    /// (the rule `site::ready` follows), and whether a background sign-in
    /// may start now (the rule `sign_in` follows).
    pub(super) fn identity_facts(&self, profile: SchoolAuthProfile) -> (bool, SignInAdmission) {
        let state = guard(&self.account(profile).identity.state);
        let identity = state.silent_sso();
        let admission = match self.admission(profile, &state, &How::Background) {
            Ok(()) => SignInAdmission::Allowed,
            Err(Ended::Unavailable(_)) => match state.cooled() {
                Some(cooldown) => SignInAdmission::Paused {
                    until: cooldown.until(),
                },
                None => {
                    let left = state
                        .paused()
                        .map(|pause| pause.until.saturating_duration_since(Instant::now()))
                        .unwrap_or_default();
                    SignInAdmission::Paused {
                        until: crate::clock::now()
                            + chrono::Duration::from_std(left).unwrap_or_default(),
                    }
                }
            },
            Err(_) => SignInAdmission::Person,
        };
        (identity, admission)
    }

    /// The sign-in task: runs the flow within `SIGN_IN_DEADLINE`, then
    /// applies what it found while still holding the permit.
    async fn signing_in(
        self: Arc<Self>,
        profile: SchoolAuthProfile,
        id: u64,
        how: How,
        permit: Permit,
        cancel: CancellationToken,
    ) -> Result<u64, Ended> {
        let submitted = AtomicBool::new(false);
        let mut used = None;
        let deadline = Instant::now() + SIGN_IN_DEADLINE;
        let end = {
            let flow = self.sign_in_flow(
                profile,
                permit.generation(),
                &how,
                &submitted,
                &mut used,
                deadline,
            );
            tokio::select! {
                biased;
                _ = cancel.cancelled() => None,
                end = tokio::time::timeout(SIGN_IN_DEADLINE, flow) => Some(end.ok()),
            }
        };
        let end = match end {
            Some(Some(end)) => end,
            // Stopped (cancelled or out of time) before the verdict. A
            // password already sent is the school's to judge: wait, and
            // never resend it at once.
            stopped => {
                if submitted.load(Ordering::SeqCst) {
                    End::Unavailable(problem(
                        Kind::Unanswered,
                        "the sign-in ended before the school answered",
                    ))
                } else if stopped.is_some() {
                    End::Unavailable(problem(Kind::Network, "the sign-in took too long"))
                } else {
                    End::Stopped
                }
            }
        };
        // A failure after credentials went out counts toward the cooldown; a
        // network failure before that does not (d/wkdrtx).
        let failed =
            submitted.load(Ordering::SeqCst) && !matches!(end, End::SignedIn(_) | End::Stopped);
        let limited = matches!(end, End::RateLimited(_));
        let result = self
            .finish_sign_in(profile, id, permit.generation(), &how, used, end)
            .await;
        if failed && self.account(profile).identity.record_failure() {
            log::warn!(target: "app_core::school_session", "sign-ins stopped after repeated failures profile={profile:?}");
        }
        if failed || limited {
            self.persist(profile, permit.generation()).await;
        }
        self.otp_waiting(profile, None);
        self.account(profile).identity.land(id);
        drop(permit);
        self.changed();
        self.publish();
        result
    }

    /// Reads the credentials `how` signs in with (into `used`) and signs in.
    /// The vault read holds a permit of account generation `account` to its
    /// end: the sign-in is cancelled without waiting for it, and a vault
    /// read may write.
    async fn sign_in_flow(
        &self,
        profile: SchoolAuthProfile,
        account: u64,
        how: &How,
        submitted: &AtomicBool,
        used: &mut Option<SchoolCredentials>,
        deadline: Instant,
    ) -> End {
        let credentials = match how {
            How::Connect { credentials, .. } => credentials.clone(),
            How::Retry { credentials, .. } => match credentials {
                Ok(Some(credentials)) => credentials.clone(),
                Ok(None) => return End::NotConfigured,
                Err(error) => return unreadable(error),
            },
            How::Background | How::Web { .. } => {
                let Some(permit) = self.account(profile).owner.permit_of(account) else {
                    return End::Stopped;
                };
                let auth = self.auth.clone();
                match tokio::task::spawn_blocking(move || {
                    let _permit = permit;
                    auth.sign_in_credentials(profile)
                })
                .await
                {
                    Ok(Ok(Some(saved))) => {
                        // A refusal kept with exactly these credentials holds
                        // them back.
                        if let Some(refusal) = saved.refusal.filter(|_| !how.lifts_refusal()) {
                            return End::Refused {
                                problem: refusal,
                                sent: false,
                            };
                        }
                        saved.credentials
                    }
                    Ok(Ok(None)) => return End::NotConfigured,
                    Ok(Err(error)) => return unreadable(&error.to_string()),
                    Err(_) => return End::Stopped,
                }
            }
        };
        *used = Some(credentials.clone());
        if self.is_offline() {
            return End::Offline;
        }
        log::info!(target: "app_core::school_session", "signing in profile={profile:?}");
        let end = match profile {
            SchoolAuthProfile::Science => {
                let code = login::Code {
                    used: &self.account(profile).otp_used,
                    deadline,
                    waiting: &|next| {
                        let at = next.and_then(|from| DateTime::from_timestamp(from, 0));
                        self.otp_waiting(profile, at);
                    },
                };
                login::science(self.transport.as_ref(), &credentials, submitted, code).await
            }
            SchoolAuthProfile::TokyoTech => {
                login::tokyo(self.transport.as_ref(), &credentials, submitted).await
            }
        };
        match end {
            login::LoginEnd::SignedIn(snapshot) => End::SignedIn(snapshot),
            // Only a verdict on a secret the school was sent is about these
            // credentials. A page that stopped a sign-in on Core's own before
            // it sent any is no verdict: it pauses, or sync would sign in
            // again at once, forever, since nothing it holds on would change.
            login::LoginEnd::Rejected(kind, message) | login::LoginEnd::NeedsWeb(kind, message)
                if matches!(how, How::Background) && !submitted.load(Ordering::SeqCst) =>
            {
                End::Unavailable(problem(kind, message))
            }
            login::LoginEnd::Rejected(kind, message) | login::LoginEnd::NeedsWeb(kind, message) => {
                End::Refused {
                    problem: problem(kind, message),
                    sent: submitted.load(Ordering::SeqCst),
                }
            }
            login::LoginEnd::Unavailable(kind, message) => End::Unavailable(problem(kind, message)),
            login::LoginEnd::RateLimited(until) => End::RateLimited(until),
            // The site's maintenance is its session's fact, not the
            // credentials': no verdict, and the host's pause bounds the next
            // sign-in.
            login::LoginEnd::Maintenance(notice) => {
                // A Tokyo Tech sign-in meets only GetAccess (d/jbch5b): its
                // maintenance pauses the sign-in, never 教務Web.
                let left = match profile {
                    SchoolAuthProfile::Science => match self.under_maintenance(Site::Lms, notice) {
                        crate::net::NetError::HostPaused { until_unix, .. } => {
                            u64::try_from(until_unix - crate::clock::now().timestamp()).unwrap_or(0)
                        }
                        _ => 0,
                    },
                    SchoolAuthProfile::TokyoTech => 0,
                };
                End::Maintenance {
                    left: std::time::Duration::from_secs(left).max(RETRY_NOT_BEFORE),
                }
            }
        }
    }

    /// Applies a sign-in's end (`Identity::apply`), then what is kept of it,
    /// only for the credentials it `used`: the person's Connect input becomes
    /// the verified credentials once the school accepts it, a sign-in with
    /// the saved ones that the school accepts drops their refusal, and a
    /// refusal is kept only for credentials that are the verified ones. Each
    /// vault write takes a permit of the sign-in's account generation
    /// `account` (`Owner::permit_of`), atomically with the barrier: one
    /// begun is waited for by a sign-out, and none begins once a sign-out
    /// started. A Connect whose credentials the vault did not save ends
    /// `NotSaved`, and one a sign-out overtook before they were saved ends
    /// `Stopped`. A Connect keeps no page that needs the person; one that
    /// fails leaves every fact as it was.
    async fn finish_sign_in(
        &self,
        profile: SchoolAuthProfile,
        id: u64,
        account: u64,
        how: &How,
        used: Option<SchoolCredentials>,
        end: End,
    ) -> Result<u64, Ended> {
        // A replacement may sign in while an accepted result is being saved.
        // It commits after the earlier write, or wins this lock first and
        // makes the earlier attempt stale at apply(). No vault IO in the state lock.
        let _commit = self.account(profile).commit.lock().await;
        let owner = &self.account(profile).owner;
        let identity = &self.account(profile).identity;
        let connect = matches!(how, How::Connect { .. });
        let sent = matches!(end, End::Refused { sent: true, .. });
        let Some(result) = identity.apply(id, connect, end) else {
            log::info!(target: "app_core::school_session", "a replaced sign-in ended profile={profile:?}");
            return Err(Ended::Stopped);
        };
        let mut result = result;
        match (result.clone(), used) {
            (Ok(generation), Some(credentials)) => {
                log::info!(target: "app_core::school_session", "signed in profile={profile:?} generation={generation}");
                // The school saw every secret these credentials hold. The
                // write holds a permit of the generation until it lands: a
                // sign-out begun meanwhile deletes after it, and one begun
                // before leaves it none.
                match owner.permit_of(account) {
                    Some(permit) => {
                        let auth = self.auth.clone();
                        let saved = tokio::task::spawn_blocking(move || {
                            let _permit = permit;
                            if connect {
                                auth.promote(profile, &credentials)
                            } else {
                                auth.clear_refusal(profile, &credentials)
                            }
                        })
                        .await;
                        let failure = match saved {
                            Ok(Ok(())) => None,
                            Ok(Err(error)) => Some(error.to_string()),
                            Err(_) => Some("the vault write did not finish".to_owned()),
                        };
                        if let Some(error) = failure {
                            log::warn!(target: "app_core::school_session", "verified credentials not saved profile={profile:?}: {error}");
                            if connect {
                                result = Err(Ended::NotSaved { generation });
                            }
                        }
                    }
                    None => {
                        log::info!(target: "app_core::school_session", "verified credentials not saved profile={profile:?}: a sign-out began");
                        if connect {
                            result = Err(Ended::Stopped);
                        }
                    }
                }
                identity.set_configured(self.auth.configured(profile));
                self.persist(profile, account).await;
            }
            (Err(Ended::Refused(problem)), Some(credentials))
                if sent && !(connect && problem.kind.needs_web()) =>
            {
                log::info!(target: "app_core::school_session", "sign-in refused profile={profile:?} kind={:?}", problem.kind);
                if let Some(permit) = owner.permit_of(account) {
                    let auth = self.auth.clone();
                    let kept = problem.clone();
                    let recorded = tokio::task::spawn_blocking(move || {
                        let _permit = permit;
                        auth.record_refusal(profile, &credentials, &kept)
                    })
                    .await;
                    if let Ok(Err(error)) = recorded {
                        log::error!(target: "app_core::school_session", "refusal held but not saved profile={profile:?}: {error}");
                    }
                }
            }
            // The account counted as saved, but the vault holds no credentials
            // for it: it is not configured in this process until they are
            // saved again, or sync would admit it and sign in again at once,
            // forever. The saved metadata stays, so the next process reads
            // the vault once more (`SchoolAuthService::status`).
            (Err(Ended::NotConfigured), _) => {
                log::info!(target: "app_core::school_session", "sign-in found no saved credentials profile={profile:?}");
                identity.set_configured(self.auth.configured(profile));
            }
            (Err(ended), _) => {
                log::info!(target: "app_core::school_session", "sign-in ended profile={profile:?}: {ended:?}");
            }
            (Ok(_), None) => {}
        }
        result
    }
}

impl Inner {
    /// Makes sure `profile`'s identity is verified: one verified less than
    /// `VERIFIED_FRESH` ago is used as it is; otherwise this joins the running
    /// verification or starts one. A verification is one SSO from a new jar
    /// holding the snapshot, within `VERIFY_DEADLINE` for everything (the
    /// wait for a permit, the redirects, the new cookies); the identity
    /// cookies the school sets on the way are kept, and the snapshot they
    /// make is committed, as a new verified generation, only at the SSO's
    /// successful end. It sends no password.
    pub(super) async fn verify(self: &Arc<Self>, profile: SchoolAuthProfile) -> Checked {
        let account = self.account(profile);
        let identity = &account.identity;
        let mut done = {
            let mut state = guard(&identity.state);
            if let Trust::Verified(at) = state.trust {
                if state.snapshot.is_some() && at.elapsed() < VERIFIED_FRESH {
                    return Checked::Verified(state.generation);
                }
            }
            if let Some(check) = &state.check {
                check.clone()
            } else {
                let Some(snapshot) = state
                    .snapshot
                    .clone()
                    .filter(|_| state.trust != Trust::Invalid)
                else {
                    return Checked::Expired;
                };
                let Some(permit) = account.owner.permit() else {
                    return Checked::Unconfirmed;
                };
                let generation = state.generation;
                let (sender, done) = watch::channel(None);
                state.check = Some(done.clone());
                let inner = self.clone();
                let started = self.tasks.spawn(async move {
                    let checked = inner.checking(profile, snapshot, generation, permit).await;
                    let _ = sender.send(Some(checked));
                });
                if !started {
                    state.check = None;
                    return Checked::Unconfirmed;
                }
                done
            }
        };
        let checked = match done.wait_for(Option::is_some).await {
            Ok(checked) => checked.unwrap_or(Checked::Unconfirmed),
            Err(_) => Checked::Unconfirmed,
        };
        checked
    }

    /// The verification task: the SSO, then its verdict recorded while the
    /// permit is still held.
    async fn checking(
        self: Arc<Self>,
        profile: SchoolAuthProfile,
        snapshot: Arc<Snapshot>,
        generation: u64,
        permit: Permit,
    ) -> Checked {
        let walked = if self.is_offline() {
            None
        } else {
            let cancel = permit.cancel().clone();
            tokio::select! {
                biased;
                _ = cancel.cancelled() => None,
                walked = tokio::time::timeout(VERIFY_DEADLINE, self.check_sso(profile, &snapshot)) => walked.ok(),
            }
        };
        let account = permit.generation();
        let identity = &self.account(profile).identity;
        let checked = {
            let mut state = guard(&identity.state);
            state.check = None;
            if state.generation != generation {
                // A sign-in made a newer identity meanwhile: it decides.
                match state.trust {
                    Trust::Verified(_) if state.snapshot.is_some() => {
                        Checked::Verified(state.generation)
                    }
                    _ => Checked::Unconfirmed,
                }
            } else {
                match walked {
                    // The school sent back the same identity values: only
                    // when it was confirmed moves.
                    Some(Walked::Ready(fresh))
                        if state.snapshot.as_ref().is_some_and(|current| {
                            same_identity(&current.cookies, &fresh.cookies)
                        }) =>
                    {
                        state.trust = Trust::Verified(Instant::now());
                        state.pause = None;
                        Checked::Verified(state.generation)
                    }
                    Some(Walked::Ready(fresh)) => {
                        state.generation += 1;
                        state.snapshot = Some(Arc::new(fresh));
                        state.trust = Trust::Verified(Instant::now());
                        // The school answered: a pause after a failure is over.
                        state.pause = None;
                        Checked::Verified(state.generation)
                    }
                    Some(Walked::SignIn) => {
                        state.trust = Trust::Invalid;
                        Checked::Expired
                    }
                    Some(Walked::Failed) | None => Checked::Unconfirmed,
                }
            }
        };
        log::info!(target: "app_core::school_session", "identity checked profile={profile:?} {checked:?}");
        if matches!(checked, Checked::Verified(verified) if verified > generation) {
            self.persist(profile, account).await;
        }
        drop(permit);
        if checked != Checked::Unconfirmed {
            self.changed();
        }
        self.publish();
        checked
    }
}
