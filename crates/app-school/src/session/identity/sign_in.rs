//! The account's one sign-in: who asks for it and waits for it, and the task
//! that runs it, from the credentials to what is kept of its end.

use super::{problem, Ended, Flight, SignInAdmission, State, Trust};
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
    Web { past_pause: bool },
    /// The person's Retry: once through a refusal or an ordinary hold. It runs in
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

    fn lifts_hold(&self) -> bool {
        self.lifts_refusal() || matches!(self, Self::Web { past_pause: true })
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

impl Inner {
    /// Makes sure `profile` has an identity newer than `seen`: one that
    /// appeared meanwhile is used as it is; otherwise this joins the running
    /// sign-in or starts one, unless the facts hold it back (no credentials,
    /// a refusal of them, a hold). The person's Connect never joins: it
    /// replaces the running sign-in with its own at once.
    pub(in crate::session) async fn sign_in(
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
                        // No credentials go out through a firm hold, whoever
                        // asks (d/wkdrtx).
                        if let Some(hold) = state.held_firm() {
                            return Err(Ended::Unavailable(hold.problem.clone()));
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

    /// Why a sign-in on Core's own (or a web operation's) may not start now.
    /// The one rule: `sign_in` asks it before starting one, and sync asks it
    /// for a background sign-in (`identity_facts`).
    fn admission(&self, profile: SchoolAuthProfile, state: &State, how: &How) -> Result<(), Ended> {
        if !state.configured {
            return Err(Ended::NotConfigured);
        }
        if let Some(hold) = state.held_firm() {
            return Err(Ended::Unavailable(hold.problem.clone()));
        }
        if !how.lifts_refusal() {
            if let Some(problem) = self.auth.refusal(profile) {
                return Err(Ended::Refused(problem));
            }
        }
        match state.held() {
            Some(hold) if !how.lifts_hold() => Err(Ended::Unavailable(hold.problem.clone())),
            _ => Ok(()),
        }
    }

    /// Whether a site of `profile` may take a new instance by SSO alone
    /// (the rule `site::ready` follows), and whether a background sign-in
    /// may start now (the rule `sign_in` follows).
    pub(in crate::session) fn identity_facts(
        &self,
        profile: SchoolAuthProfile,
    ) -> (bool, SignInAdmission) {
        let state = guard(&self.account(profile).identity.state);
        let identity = state.silent_sso();
        let admission = match self.admission(profile, &state, &How::Background) {
            Ok(()) => SignInAdmission::Allowed,
            Err(Ended::Unavailable(_)) => SignInAdmission::Paused {
                until: state
                    .held()
                    .map_or_else(app_infra::clock::now, |hold| hold.until),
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
                None => !guard(&self.account(profile).identity.state).current(id),
                Some(None | Some(End::Unavailable(_))) => true,
                // A page the school stops at after accepting the
                // credentials (the LMS's site policies) is not theirs.
                Some(Some(End::Refused { problem, .. })) => !problem.kind.accepted_credentials(),
                Some(Some(_)) => false,
            };
        if failed {
            self.account(profile).identity.count_failure();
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
            .finish_sign_in(profile, id, permit.generation(), &how, used, end)
            .await;
        if failed || limited {
            self.persist(profile, permit.generation()).await;
        }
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
