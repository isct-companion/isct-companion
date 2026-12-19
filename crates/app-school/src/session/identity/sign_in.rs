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
    problem,
    state::{Activity, Done, Next, State},
    Ended, Identity,
};
use crate::session::{
    auth::{SchoolAuthProfile, SchoolCredentials},
    guard,
    hold::Hold,
    login,
    site::Site,
    Inner, Permit, SchoolSignInProblem, SchoolSignInProblemKind as Kind, Snapshot,
    RETRY_NOT_BEFORE, SIGN_IN_DEADLINE,
};
use chrono::{DateTime, Utc};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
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

/// How a sign-in task's flow ended, before it is applied.
pub(super) enum End {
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
    /// The school answered 429: no sign-in until then (`hold`).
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
    /// applies what it found while still holding the permit.
    async fn signing_in(
        self: Arc<Self>,
        profile: SchoolAuthProfile,
        attempt: u64,
        how: How,
        permit: Permit,
        cancel: CancellationToken,
    ) -> Result<u64, Ended> {
        let submitted = AtomicBool::new(false);
        let mut used = None;
        let end = {
            let flow = self.sign_in_flow(profile, permit.generation(), &how, &submitted, &mut used);
            tokio::select! {
                biased;
                _ = cancel.cancelled() => None,
                end = tokio::time::timeout(SIGN_IN_DEADLINE, flow) => Some(end.ok()),
            }
        };
        // Credentials the school was sent and did not accept count toward a
        // firm hold (d/wkdrtx), and so do those of a sign-in the person's next
        // Retry or Connect replaced: pressing again must not send them any
        // number of times. A sign-in Core or the system stopped, the site's
        // maintenance and a 429, which holds by itself, do not.
        let failed = submitted.load(Ordering::SeqCst)
            && match &end {
                None => !guard(&self.account(profile).identity.state).signing_in(attempt),
                Some(None | Some(End::Unavailable(_))) => true,
                // A page the school stops at after accepting the
                // credentials (the LMS's site policies) is not theirs.
                Some(Some(End::Refused { problem, .. })) => !problem.kind.accepted_credentials(),
                Some(Some(_)) => false,
            };
        if failed {
            guard(&self.account(profile).identity.state).count_failure();
        }
        // The school asked to slow down: nothing lifts it early, a Connect
        // included.
        let limited = match end {
            Some(Some(End::RateLimited(until))) => {
                let hold = Hold::rate_limited(until);
                guard(&self.account(profile).identity.state).set_hold(hold);
                true
            }
            _ => false,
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
        let result = self
            .finish_sign_in(profile, attempt, permit.generation(), &how, used, end)
            .await;
        if failed || limited {
            self.persist(profile, permit.generation()).await;
        }
        guard(&self.account(profile).identity.state).land(attempt);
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
    ) -> End {
        let credentials = match how {
            How::Person(asked) => match &asked.action {
                Action::Connect(credentials) => credentials.clone(),
                Action::Retry(Ok(Some(credentials))) => credentials.clone(),
                Action::Retry(Ok(None)) => return End::NotConfigured,
                Action::Retry(Err(error)) => return unreadable(error),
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
                        if let Some(refusal) = saved.refusal {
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
        log::info!(target: "app_school::session", "signing in profile={profile:?}");
        match self.log_in(profile, &credentials, submitted).await {
            login::LoginEnd::SignedIn(snapshot) => End::SignedIn(snapshot),
            // Only a verdict on a secret the school was sent is about these
            // credentials. A page that stopped a sign-in on Core's own before
            // it sent any is no verdict: it holds, or sync would sign in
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
                // A Tokyo Tech sign-in meets only GetAccess (approach/getaccess-cert-page-redirect): its
                // maintenance pauses the sign-in, never 教務Web.
                let left = match profile {
                    SchoolAuthProfile::Science => match self.under_maintenance(Site::Lms, notice) {
                        crate::hosts::NetError::HostPaused { until_unix, .. } => {
                            u64::try_from(until_unix - app_infra::clock::now().timestamp())
                                .unwrap_or(0)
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

    /// Applies a sign-in's end (`State::apply`), then what is kept of it,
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
        attempt: u64,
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
        let connect = how.connects();
        let sent = matches!(end, End::Refused { sent: true, .. });
        let Some(result) = guard(&identity.state).apply(attempt, connect, end) else {
            log::info!(target: "app_school::session", "a replaced sign-in ended profile={profile:?}");
            return Err(Ended::Stopped);
        };
        let mut result = result;
        match (result.clone(), used) {
            (Ok(generation), Some(credentials)) => {
                log::info!(target: "app_school::session", "signed in profile={profile:?} generation={generation}");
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
                            log::warn!(target: "app_school::session", "verified credentials not saved profile={profile:?}: {error}");
                            if connect {
                                result = Err(Ended::NotSaved { generation });
                            }
                        }
                    }
                    None => {
                        log::info!(target: "app_school::session", "verified credentials not saved profile={profile:?}: a sign-out began");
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
                log::info!(target: "app_school::session", "sign-in refused profile={profile:?} kind={:?}", problem.kind);
                if let Some(permit) = owner.permit_of(account) {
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
            }
            // The account counted as saved, but the vault holds no credentials
            // for it: it is not configured in this process until they are
            // saved again, or sync would admit it and sign in again at once,
            // forever. The saved metadata stays, so the next process reads
            // the vault once more (`SchoolAuthService::status`).
            (Err(Ended::NotConfigured), _) => {
                log::info!(target: "app_school::session", "sign-in found no saved credentials profile={profile:?}");
                identity.set_configured(self.auth.configured(profile));
            }
            (Err(ended), _) => {
                log::info!(target: "app_school::session", "sign-in ended profile={profile:?}: {ended:?}");
            }
            (Ok(_), None) => {}
        }
        result
    }
}
