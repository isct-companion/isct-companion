//! The account's one sign-in: who asks for it and waits for it, and the task
//! that runs it, from the credentials to what is kept of its end.
//!
//! The sign-in belongs to the identity, not to whoever asked: a caller that
//! stops waiting leaves it running for the others; signing out, a reset,
//! Core's shutdown and the system taking the background time back end it,
//! and the person's Connect or Retry replaces it. It holds its permit from
//! its start until its vault writes landed, so signing out deletes only
//! after them. Passwords go out only when the identity provider shows its
//! sign-in page, and a refusal is kept with the credentials it is about, so
//! Core does not send them again on its own until they change or the person
//! retries.

use super::{
    outcome::{End, Outcome},
    problem,
    state::{Activity, Done, Next, State},
    Ended, Identity,
};
use crate::hosts::NetError;
use crate::session::{
    auth::{SchoolAuthProfile, SchoolCredentials},
    guard, login,
    site::Site,
    Inner, Permit, SchoolSignInProblemKind as Kind, RETRY_NOT_BEFORE, SIGN_IN_DEADLINE,
};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// Who asked for a sign-in.
#[derive(Clone)]
pub(in crate::session) enum How {
    /// A read or a download found the identity gone.
    Background,
    /// A web operation's one sign-in. `past_pause`: the person's Reload on
    /// the sign-in page, which may go through an ordinary hold, never
    /// through a refusal.
    Web {
        past_pause: bool,
    },
    Person(Asked),
}

/// The person's Connect or Retry, at the end of its turn (`PersonTurn`).
#[derive(Clone)]
pub(in crate::session) struct Asked {
    pub(in crate::session) attempt: u64,
    /// The account generation it is bound to, whose permit it took before it
    /// read the vault: a sign-out or reset begun since stops it.
    pub(in crate::session) account: u64,
    pub(in crate::session) action: Action,
}

#[derive(Clone)]
pub(in crate::session) enum Action {
    /// With these credentials.
    Connect(SchoolCredentials),
    /// With what its read of the vault gave; `Err` says why it gave nothing.
    Retry(Result<Option<SchoolCredentials>, String>),
}

impl How {
    pub(super) fn connects(&self) -> bool {
        matches!(
            self,
            Self::Person(Asked {
                action: Action::Connect(_),
                ..
            })
        )
    }
}

impl Identity {
    pub(in crate::session) fn cancel_flight(&self) {
        if let Activity::SignIn { cancel, .. } = &guard(&self.state).activity {
            cancel.cancel();
        }
    }

    pub(in crate::session) async fn wait_flight(&self) {
        let running = match &guard(&self.state).activity {
            Activity::SignIn { done, .. } => Some(done.clone()),
            Activity::Idle | Activity::Person { .. } => None,
        };
        if let Some(mut done) = running {
            let _ = done.wait_for(Option::is_some).await;
        }
    }
}

impl Inner {
    /// Makes sure `profile` has an identity newer than `seen`: one that
    /// appeared meanwhile is used as it is; otherwise this joins the running
    /// sign-in or starts one, unless something stands in the way
    /// (`State::next`). The person's Connect or Retry never joins: it
    /// replaced the running sign-in when its turn began.
    pub(in crate::session) async fn sign_in(
        self: &Arc<Self>,
        profile: SchoolAuthProfile,
        seen: u64,
        how: How,
    ) -> Result<u64, Ended> {
        let state = &self.account(profile).identity.state;
        let person = matches!(how, How::Person(_));
        loop {
            // Decided and started under one hold of the state.
            let waits = {
                let mut state = guard(state);
                match state.next(seen, &how, || self.auth.refusal(profile)) {
                    Next::Ends(result) => return result,
                    Next::Joins(done) => Ok(done),
                    Next::AwaitsPerson(over) => Err(over),
                    Next::Starts => Ok(self
                        .start(profile, &mut state, &how)
                        .ok_or(Ended::Stopped)?),
                }
            };
            self.publish();
            let mut done = match waits {
                Ok(done) => done,
                Err(mut over) => {
                    let _ = over.changed().await;
                    continue;
                }
            };
            let ended = match done.wait_for(Option::is_some).await {
                Ok(result) => result.clone(),
                Err(_) => None,
            };
            match ended.unwrap_or(Err(Ended::Stopped)) {
                // The person replaced the sign-in this waited for: theirs
                // comes next.
                Err(Ended::Stopped)
                    if !person && !matches!(guard(state).activity, Activity::Idle) => {}
                Err(Ended::NotSaved { generation }) if !person => return Ok(generation),
                result => return result,
            }
        }
    }

    /// Starts the sign-in of `how`; `None` when a barrier or Core's shutdown
    /// admits none.
    fn start(
        self: &Arc<Self>,
        profile: SchoolAuthProfile,
        state: &mut State,
        how: &How,
    ) -> Option<Done> {
        let owner = &self.account(profile).owner;
        let permit = match how {
            How::Person(asked) => owner.permit_of(asked.account),
            How::Background | How::Web { .. } => owner.permit(),
        }?;
        let (sender, done) = watch::channel(None);
        let cancel = permit.cancel().child_token();
        let (attempt, before) = state.begin_sign_in(how, done.clone(), cancel.clone());
        let inner = self.clone();
        let how = how.clone();
        let started = self.tasks.spawn(async move {
            let result = inner
                .signing_in(profile, attempt, how, permit, cancel)
                .await;
            let _ = sender.send(Some(result));
        });
        if !started {
            state.activity = before;
            return None;
        }
        Some(done)
    }

    /// The sign-in task: runs the flow within `SIGN_IN_DEADLINE`, then
    /// carries out what its end does while still holding the permit.
    async fn signing_in(
        self: Arc<Self>,
        profile: SchoolAuthProfile,
        attempt: u64,
        how: How,
        permit: Permit,
        cancel: CancellationToken,
    ) -> Result<u64, Ended> {
        let submitted = AtomicBool::new(false);
        let end = {
            let flow = self.sign_in_flow(profile, permit.generation(), &how, &submitted);
            tokio::select! {
                biased;
                _ = cancel.cancelled() => End::Stopped,
                end = tokio::time::timeout(SIGN_IN_DEADLINE, flow) => end.unwrap_or(End::TimedOut),
            }
        };
        let submitted = submitted.load(Ordering::SeqCst);
        let identity = &self.account(profile).identity;
        // What also holds a Connect that replaced this one is there before
        // the wait for the commit.
        let outcome = {
            let mut state = guard(&identity.state);
            let outcome = Outcome::of(end, submitted, &how, !state.signing_in(attempt));
            if outcome.counts {
                state.count_failure();
            }
            if let Some(limit) = &outcome.limit {
                state.set_hold(limit.clone());
            }
            outcome
        };
        let lasts = outcome.counts || outcome.limit.is_some();
        let result = self
            .commit(profile, attempt, permit.generation(), &how, outcome)
            .await;
        if lasts {
            self.persist(profile, permit.generation()).await;
        }
        guard(&identity.state).land(attempt);
        drop(permit);
        self.changed();
        self.publish();
        result
    }

    /// Gets the credentials of `how` and signs in with them.
    async fn sign_in_flow(
        &self,
        profile: SchoolAuthProfile,
        account: u64,
        how: &How,
        submitted: &AtomicBool,
    ) -> End {
        let credentials = match how {
            How::Person(asked) => match &asked.action {
                Action::Connect(credentials) => credentials.clone(),
                Action::Retry(Ok(Some(credentials))) => credentials.clone(),
                Action::Retry(Ok(None)) => return End::NothingSaved,
                Action::Retry(Err(error)) => return unreadable(error),
            },
            How::Background | How::Web { .. } => match self.saved(profile, account).await {
                Ok(credentials) => credentials,
                Err(end) => return end,
            },
        };
        if self.is_offline() {
            return End::Offline;
        }
        log::info!(target: "app_school::session", "signing in profile={profile:?}");
        match self.log_in(profile, &credentials, submitted).await {
            login::LoginEnd::SignedIn(snapshot) => End::SignedIn(snapshot, credentials),
            login::LoginEnd::Rejected(kind, message) | login::LoginEnd::NeedsWeb(kind, message) => {
                End::Refused(problem(kind, message), credentials)
            }
            login::LoginEnd::Unavailable(kind, message) => End::Unavailable(problem(kind, message)),
            login::LoginEnd::RateLimited(until) => End::RateLimited(until),
            login::LoginEnd::Maintenance(notice) => End::Maintenance {
                left: self.closed_for(profile, notice),
            },
        }
    }

    /// The saved credentials, for a sign-in on Core's own; `Err` is its end
    /// without them. The read holds a permit of account generation `account`
    /// to its end: the sign-in is cancelled without waiting for it, and a
    /// vault read may write.
    #[allow(clippy::result_large_err)] // Read once per sign-in.
    async fn saved(
        &self,
        profile: SchoolAuthProfile,
        account: u64,
    ) -> Result<SchoolCredentials, End> {
        let Some(permit) = self.account(profile).owner.permit_of(account) else {
            return Err(End::Stopped);
        };
        let auth = self.auth.clone();
        let read = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            auth.sign_in_credentials(profile)
        })
        .await;
        match read {
            Ok(Ok(Some(saved))) => match saved.refusal {
                Some(refusal) => Err(End::HeldBack(refusal)),
                None => Ok(saved.credentials),
            },
            Ok(Ok(None)) => Err(End::NothingSaved),
            Ok(Err(error)) => Err(unreadable(&error.to_string())),
            Err(_) => Err(End::Stopped),
        }
    }

    /// Signs in at `profile`'s identity provider. `submitted` turns true just
    /// before a secret leaves the device.
    async fn log_in(
        &self,
        profile: SchoolAuthProfile,
        credentials: &SchoolCredentials,
        submitted: &AtomicBool,
    ) -> login::LoginEnd {
        #[cfg(test)]
        if let Some(scripted) = self.logins.next() {
            return scripted.run(credentials, submitted).await;
        }
        match profile {
            SchoolAuthProfile::Science => {
                let used = &self.account(profile).otp_used;
                login::science(self.transport.as_ref(), credentials, submitted, used).await
            }
            SchoolAuthProfile::TokyoTech => {
                login::tokyo(self.transport.as_ref(), credentials, submitted).await
            }
        }
    }

    /// How long the maintenance a sign-in met with `notice` holds the next
    /// one: for as long as the site's host is paused. It is the site
    /// session's fact, not the credentials'. A Tokyo Tech sign-in meets only
    /// GetAccess (approach/getaccess-cert-page-redirect): its maintenance
    /// pauses the sign-in, never 教務Web.
    fn closed_for(&self, profile: SchoolAuthProfile, notice: String) -> Duration {
        let left = match profile {
            SchoolAuthProfile::Science => match self.under_maintenance(Site::Lms, notice) {
                NetError::HostPaused { until_unix, .. } => {
                    u64::try_from(until_unix - app_infra::clock::now().timestamp()).unwrap_or(0)
                }
                _ => 0,
            },
            SchoolAuthProfile::TokyoTech => 0,
        };
        Duration::from_secs(left).max(RETRY_NOT_BEFORE)
    }

    /// Applies what sign-in `attempt` found, while it is still the account's,
    /// together with what the vault keeps of it. Each vault write takes a
    /// permit of the sign-in's account generation `account`
    /// (`Owner::permit_of`), atomically with the barrier: one begun is waited
    /// for by a sign-out, and none begins once a sign-out started.
    async fn commit(
        &self,
        profile: SchoolAuthProfile,
        attempt: u64,
        account: u64,
        how: &How,
        outcome: Outcome,
    ) -> Result<u64, Ended> {
        // A replacement may sign in while an accepted result is being saved.
        // It commits after the earlier write, or wins this lock first and
        // makes the earlier attempt stale. No vault IO in the state lock.
        let _commit = self.account(profile).commit.lock().await;
        let state = &self.account(profile).identity.state;
        match outcome.result {
            Ok((snapshot, credentials)) => {
                let generation = guard(state).signed_in(attempt, snapshot);
                if let Some(generation) = generation {
                    return self
                        .save_accepted(profile, account, how.connects(), credentials, generation)
                        .await;
                }
            }
            Err(ended) => {
                let current = guard(state).gave_none(attempt, outcome.pause);
                if current {
                    self.note_end(profile, account, &ended, outcome.refused)
                        .await;
                    return Err(ended);
                }
            }
        }
        log::info!(target: "app_school::session", "a replaced sign-in ended profile={profile:?}");
        Err(Ended::Stopped)
    }

    /// The school accepted `credentials`, every secret they hold: a Connect's
    /// become the verified ones, and the saved ones lose their refusal. A
    /// Connect whose credentials the vault did not save ends `NotSaved`, and
    /// one a sign-out overtook before they were saved ends `Stopped`.
    async fn save_accepted(
        &self,
        profile: SchoolAuthProfile,
        account: u64,
        connects: bool,
        credentials: SchoolCredentials,
        generation: u64,
    ) -> Result<u64, Ended> {
        log::info!(target: "app_school::session", "signed in profile={profile:?} generation={generation}");
        let owner = &self.account(profile).owner;
        // The write holds its permit until it lands: a sign-out begun
        // meanwhile deletes after it, and one begun before leaves it none.
        let saved = if let Some(permit) = owner.permit_of(account) {
            let auth = self.auth.clone();
            let written = tokio::task::spawn_blocking(move || {
                let _permit = permit;
                if connects {
                    auth.promote(profile, &credentials)
                } else {
                    auth.clear_refusal(profile, &credentials)
                }
            })
            .await;
            let failure = match written {
                Ok(Ok(())) => None,
                Ok(Err(error)) => Some(error.to_string()),
                Err(_) => Some("the vault write did not finish".to_owned()),
            };
            match failure {
                None => Ok(()),
                Some(error) => {
                    log::warn!(target: "app_school::session", "verified credentials not saved profile={profile:?}: {error}");
                    Err(Ended::NotSaved { generation })
                }
            }
        } else {
            log::info!(target: "app_school::session", "verified credentials not saved profile={profile:?}: a sign-out began");
            Err(Ended::Stopped)
        };
        let identity = &self.account(profile).identity;
        identity.set_configured(self.auth.configured(profile));
        self.persist(profile, account).await;
        match saved {
            // Only a Connect was to save them.
            Err(ended) if connects => Err(ended),
            _ => Ok(generation),
        }
    }

    /// A sign-in `ended` without an identity; `refused`: the credentials the
    /// school's refusal is kept with, while they are the verified ones.
    async fn note_end(
        &self,
        profile: SchoolAuthProfile,
        account: u64,
        ended: &Ended,
        refused: Option<SchoolCredentials>,
    ) {
        match (ended, refused) {
            (Ended::Refused(problem), Some(credentials)) => {
                log::info!(target: "app_school::session", "sign-in refused profile={profile:?} kind={:?}", problem.kind);
                let Some(permit) = self.account(profile).owner.permit_of(account) else {
                    return;
                };
                let auth = self.auth.clone();
                let kept = problem.clone();
                let recorded = tokio::task::spawn_blocking(move || {
                    let _permit = permit;
                    auth.record_refusal(profile, &credentials, &kept)
                })
                .await;
                if let Ok(Err(error)) = recorded {
                    log::error!(target: "app_school::session", "refusal held but not saved profile={profile:?}: {error}");
                }
            }
            // The account counted as saved, but the vault holds no credentials
            // for it: it is not configured in this process until they are
            // saved again, or sync would admit it and sign in again at once,
            // forever. The saved metadata stays, so the next process reads
            // the vault once more (`SchoolAuthService::status`).
            (Ended::NotConfigured, _) => {
                log::info!(target: "app_school::session", "sign-in found no saved credentials profile={profile:?}");
                let identity = &self.account(profile).identity;
                identity.set_configured(self.auth.configured(profile));
            }
            (ended, _) => {
                log::info!(target: "app_school::session", "sign-in ended profile={profile:?}: {ended:?}");
            }
        }
    }
}

/// The vault would not give the saved credentials: no verdict, and nothing
/// was sent. The account says so and tries again after a pause.
fn unreadable(error: &str) -> End {
    End::Unavailable(problem(
        Kind::CredentialStore,
        format!("the saved credentials could not be read: {error}"),
    ))
}
