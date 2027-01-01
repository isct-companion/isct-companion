//! `run`: a read on a site, its one recovery and its one sign-in.
use super::{
    super::{identity::How, AccountWait, Ended, Inner, Permit, RETRY_NOT_BEFORE},
    attempt::{Attempt, Call, Stop},
    sso::Sso,
    Instance, Site,
};
use crate::{hosts::NetError, session::auth::SchoolAuthProfile};
use app_infra::{http::BoxFuture, lock::Guarded};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

/// What a read operation's error says about the session.
pub trait OpError {
    /// The school answered with its sign-in instead of the data.
    fn signed_out(&self) -> bool;
}

impl OpError for NetError {
    fn signed_out(&self) -> bool {
        matches!(self, NetError::SignInRequired)
    }
}

/// A read: run once, and once more after a recovered session. Each attempt
/// builds its requests again (sesskeys, ViewState and tokens are fetched
/// anew), and nothing is handed out before the operation ends, so a rerun
/// starts clean.
pub trait Operation: Send {
    type Output: Send;
    type Error: OpError + Send;

    fn attempt(&mut self, attempt: Attempt) -> BoxFuture<'_, Result<Self::Output, Self::Error>>;
}

/// Why a `run` ended without its data.
#[derive(Debug)]
pub enum RunError<E> {
    /// The operation's own error.
    Op(E),
    /// The account cannot reach its school now, and what lets its reads go
    /// on.
    Blocked(Blocked),
    /// A sign-in it needed found the shell offline and sent nothing: a wait
    /// for the network, not a failure.
    Offline,
    /// The site's SSO failed on the network or a paused host.
    Net(NetError),
    /// The account's barrier stopped the read.
    Cancelled,
    /// The caller's deadline passed.
    Deadline,
}

/// The sessions' verdict that a read cannot reach its school now.
#[derive(Clone, Debug)]
pub struct Blocked {
    /// What lets the account's reads go on.
    pub wait: AccountWait,
    /// `CredentialSignal::version` when the verdict was made, after every
    /// fact the verdict itself changed: a wait is current only while the
    /// facts stay at it (a Connect that lands later moves them on).
    pub version: u64,
}

impl<E> From<Stop> for RunError<E> {
    fn from(stop: Stop) -> Self {
        match stop {
            Stop::Blocked(blocked) => Self::Blocked(blocked),
            Stop::Offline => Self::Offline,
            Stop::Net(error) => Self::Net(error),
            Stop::Cancelled => Self::Cancelled,
            Stop::Deadline => Self::Deadline,
        }
    }
}

impl Inner {
    fn call(self: &Arc<Self>, site: Site, permit: &Permit, deadline: Instant) -> Arc<Call> {
        Arc::new(Call {
            site,
            sessions: self.clone(),
            deadline,
            account: permit.generation(),
            cancel: permit.cancel().clone(),
            signed_in: AtomicBool::new(false),
            stopped: Mutex::new(None),
        })
    }

    pub(in crate::session) async fn run<O: Operation>(
        self: &Arc<Self>,
        site: Site,
        permit: &Permit,
        deadline: Instant,
        operation: &mut O,
    ) -> Result<O::Output, RunError<O::Error>> {
        let profile = site.profile();
        self.restore(profile).await;
        let session = self.site(site);
        let call = self.call(site, permit, deadline);
        let _serial = match &session.serial {
            Some(serial) => Some(bounded(&call.cancel, deadline, serial.lock()).await?),
            None => None,
        };
        let mut recovered = false;
        loop {
            let attempt = Attempt::new(call.clone());
            let result =
                bounded(&call.cancel, deadline, operation.attempt(attempt.clone())).await?;
            // The instance could not be had: that ends the call, whatever
            // the operation made of it.
            if let Some(stop) = call.stopped() {
                return Err(stop.into());
            }
            match result {
                Ok(value) => {
                    self.recovered(site);
                    return Ok(value);
                }
                Err(error) if error.signed_out() => {
                    let instance = attempt.0.instance.get();
                    if let Some(instance) = instance {
                        session.retire(instance);
                        self.changed();
                    }
                    if recovered || call.signed_in.load(Ordering::SeqCst) {
                        // Only the site refused a session it had just
                        // recovered: the identity is not found invalid.
                        log::warn!(target: "app_school::session", "{site:?} refused a recovered session");
                        let generation = instance.map_or_else(
                            || self.account(profile).identity.generation(),
                            |instance| instance.identity,
                        );
                        return Err(self.stop_after_anomaly(profile, generation).into());
                    }
                    log::info!(target: "app_school::session", "{site:?} session expired; rebuilding it");
                    recovered = true;
                }
                Err(error) => return Err(RunError::Op(error)),
            }
        }
    }

    /// An attempt for a write: nothing has been sent yet, and the site's
    /// session is got only if a request needs it. Never recovered or run
    /// again.
    pub(in crate::session) async fn write_attempt(
        self: &Arc<Self>,
        site: Site,
        permit: &Permit,
        deadline: Instant,
    ) -> Attempt {
        self.restore(site.profile()).await;
        Attempt::new(self.call(site, permit, deadline))
    }

    /// `site` showed its maintenance page: the site session's fact. Its host
    /// pauses, the notice shows until a read gets through, and what met it
    /// (a read, an SSO, a verification, a sign-in) ends with no verdict, as
    /// the paused host this returns.
    pub(in crate::session) fn under_maintenance(&self, site: Site, notice: String) -> NetError {
        let host = site.host();
        self.transport.report_maintenance(host);
        self.site(site).state.guard().notice = Some(notice);
        self.publish();
        NetError::HostPaused {
            host: host.name(),
            until_unix: self
                .transport
                .paused_until(host)
                .unwrap_or_else(|| app_infra::clock::now().timestamp() + 5 * 60),
        }
    }

    /// The site did its own work again, in a read or an SSO: the maintenance
    /// notice its host showed is over.
    pub(super) fn recovered(&self, site: Site) {
        let mut cleared = false;
        for session in &self.account(site.profile()).sites {
            if session.site.host() == site.host() {
                cleared |= session.state.guard().notice.take().is_some();
            }
        }
        if cleared {
            self.publish();
        }
    }

    /// The site's ready instance for `call`: the current one, or a new one
    /// built from the current snapshot and taken through SSO, signing in
    /// once per call if the SSO reaches the sign-in page.
    pub(super) async fn ready(self: &Arc<Self>, call: &Call) -> Result<Arc<Instance>, Stop> {
        let site = call.site;
        let profile = site.profile();
        let session = self.site(site);
        let (cancel, deadline) = (&call.cancel, call.deadline);
        loop {
            if let Some(instance) = session.current() {
                return Ok(instance);
            }
            let _sso = bounded(cancel, deadline, session.sso.lock()).await?;
            // Another call finished the SSO while this one waited.
            if let Some(instance) = session.current() {
                return Ok(instance);
            }
            let identity = &self.account(profile).identity;
            let Some((snapshot, generation)) = identity.snapshot() else {
                if call.signed_in.swap(true, Ordering::SeqCst) {
                    return Err(self.stop_after_anomaly(profile, identity.generation()));
                }
                self.sign_in_for(call, identity.generation()).await?;
                continue;
            };

            let instance = session.build(snapshot.jar(), generation);
            let outcome = bounded(cancel, deadline, self.sso(site, &instance)).await?;
            match outcome {
                Sso::Ready => {
                    log::info!(target: "app_school::session", "{site:?} session ready instance={}", instance.id);
                    session.install(instance.clone());
                    self.changed();
                    self.persist(profile, call.account).await;
                    return Ok(instance);
                }
                Sso::SignIn => {
                    if call.signed_in.swap(true, Ordering::SeqCst) {
                        // The snapshot this call's own sign-in made is no
                        // identity either: no site may take an instance
                        // from it, and the pause bounds the next sign-in.
                        log::warn!(target: "app_school::session", "{site:?} sent a fresh sign-in back to the sign-in page");
                        identity.invalidate(generation);
                        return Err(self.stop_after_anomaly(profile, generation));
                    }
                    identity.invalidate(generation);
                    self.changed();
                    self.sign_in_for(call, generation).await?;
                }
                Sso::Failed(error) => return Err(Stop::Net(error)),
            }
        }
    }

    /// `call`'s one sign-in, for an identity newer than `seen`.
    async fn sign_in_for(self: &Arc<Self>, call: &Call, seen: u64) -> Result<(), Stop> {
        let profile = call.site.profile();
        let sign_in = self.sign_in(profile, seen, How::Background);
        bounded(&call.cancel, call.deadline, sign_in)
            .await?
            .map_err(|ended| self.blocked(profile, ended))?;
        Ok(())
    }

    /// The school refused what a sign-in had just made or recovered, from
    /// identity `generation`: sign-ins on Core's own pause, and the call ends.
    fn stop_after_anomaly(&self, profile: SchoolAuthProfile, generation: u64) -> Stop {
        self.account(profile).identity.anomaly(generation);
        self.changed();
        self.publish();
        self.stop(self.paused(profile))
    }

    /// The verdict that a read waits for `wait`, stamped with the credential
    /// facts' version now: callers make it after the facts it changed moved,
    /// and before anything else is awaited.
    pub(super) fn stop(&self, wait: AccountWait) -> Stop {
        Stop::Blocked(Blocked {
            wait,
            version: self.credentials.version(),
        })
    }

    /// What lets `profile`'s reads go on after a sign-in ended without an
    /// identity. The sign-in bumped the facts before its waiters hear it.
    fn blocked(&self, profile: SchoolAuthProfile, ended: Ended) -> Stop {
        match ended {
            Ended::NotConfigured | Ended::Refused(_) => self.stop(AccountWait::Person),
            Ended::Offline => Stop::Offline,
            Ended::Unavailable(_) => self.stop(self.paused(profile)),
            // Only a Connect ends so; a read joins it as the identity it made.
            Ended::NotSaved { .. } | Ended::Stopped => Stop::Cancelled,
        }
    }

    /// The end of what holds `profile`'s sign-ins back, as a wait.
    fn paused(&self, profile: SchoolAuthProfile) -> AccountWait {
        AccountWait::Paused {
            until: self
                .account(profile)
                .identity
                .held_until()
                .unwrap_or_else(|| {
                    app_infra::clock::now()
                        + chrono::Duration::from_std(RETRY_NOT_BEFORE).unwrap_or_default()
                }),
        }
    }
}

/// Races `work` against the barrier's cancel and the call's deadline.
async fn bounded<T>(
    cancel: &CancellationToken,
    deadline: Instant,
    work: impl std::future::Future<Output = T>,
) -> Result<T, Stop> {
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(Stop::Cancelled),
        done = tokio::time::timeout_at(deadline, work) => done.map_err(|_| Stop::Deadline),
    }
}
