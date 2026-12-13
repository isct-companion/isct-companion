//! Site sessions and `run`: the one way reads reach the LMS and 教務Web.
//!
//! A site always has at most one instance: a jar that began as a copy of
//! the identity snapshot, plus its id. A request carries the instance it
//! set out with and its answer is written to that instance only. A session
//! that has expired retires the whole instance; the next one is built from
//! the current snapshot and goes through the site's SSO again, one SSO per
//! site at a time. Only an SSO that reaches the identity provider's sign-in
//! page asks the identity to sign in.
//!
//! An attempt gets the site's instance only when it sends a request that
//! needs cookies: a request that carries its own credentials (the LMS
//! token REST service) goes out with no site session, so it never builds
//! one, never goes through SSO and never signs in.
//!
//! A top-level `run` has one recovery: the operation gets this attempt's
//! handle, never the site session, so it cannot start a nested run with a
//! recovery of its own; a second loss of the session ends the call. Across
//! calls the identity's pause bounds sign-ins.

use super::{
    cookies::RecordState,
    guard,
    jar::{Cookies, Jar},
    login::{self, KYOMU_ENTRY, KYOMU_STUDENT, LMS_HOME},
    walk::{Page, Walk, WalkError},
    Ended, Inner, Permit, Snapshot, RETRY_NOT_BEFORE,
};
use crate::{
    net::{BoxFuture, Host, NetError, NetRequest, Response},
    plan::AccountWait,
    school_auth::SchoolAuthProfile,
};
use adpt_isct::login::SciencePage;
use reqwest::header::COOKIE;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex, PoisonError,
};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use url::Url;

/// A website with its own session.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum Site {
    Lms,
    /// 教務Web in Japanese.
    Kyomu,
    /// 教務Web in English: its own server session, switched to English when
    /// it is set up, so the Japanese one is never touched.
    KyomuEnglish,
}

impl Site {
    pub(crate) fn profile(self) -> SchoolAuthProfile {
        match self {
            Self::Lms => SchoolAuthProfile::Science,
            Self::Kyomu | Self::KyomuEnglish => SchoolAuthProfile::TokyoTech,
        }
    }

    pub(crate) fn host(self) -> Host {
        match self {
            Self::Lms => Host::Moodle,
            Self::Kyomu | Self::KyomuEnglish => Host::Kyomu,
        }
    }

    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Lms => "lms",
            Self::Kyomu => "kyomu",
            Self::KyomuEnglish => "kyomu-en",
        }
    }

    /// The site whose session reads `url`'s files, if any.
    pub(crate) fn for_url(url: &Url) -> Option<Self> {
        match Host::of(url)? {
            Host::Moodle => Some(Self::Lms),
            Host::Kyomu => Some(Self::Kyomu),
            _ => None,
        }
    }
}

/// One instance of a site session.
pub(crate) struct Instance {
    id: u64,
    /// The identity generation its jar was copied from.
    identity: u64,
    /// When its SSO proved it (Unix seconds); `None` for a jar read back
    /// from the vault, unconfirmed until a request uses it.
    confirmed: Option<i64>,
    jar: Mutex<Jar>,
}

impl Cookies for Instance {
    fn header(&self, url: &Url) -> Option<String> {
        self.jar.header(url)
    }

    fn store(&self, url: &Url, set_cookie: &[String]) {
        self.jar.store(url, set_cookie);
    }
}

pub(super) struct SiteState {
    instance: Option<Arc<Instance>>,
    next: u64,
    /// The school's maintenance notice, until a read succeeds again.
    pub(super) notice: Option<String>,
}

pub(super) struct SiteSession {
    pub(super) site: Site,
    pub(super) state: Mutex<SiteState>,
    /// One SSO per site at a time.
    sso: tokio::sync::Mutex<()>,
    /// 教務Web keeps each page's ViewState on the server, so an instance runs
    /// one operation at a time. LMS reads are independent.
    serial: Option<tokio::sync::Mutex<()>>,
}

impl SiteSession {
    pub(super) fn new(site: Site) -> Self {
        Self {
            site,
            state: Mutex::new(SiteState {
                instance: None,
                next: 1,
                notice: None,
            }),
            sso: tokio::sync::Mutex::new(()),
            serial: (site != Site::Lms).then(|| tokio::sync::Mutex::new(())),
        }
    }

    fn current(&self) -> Option<Arc<Instance>> {
        guard(&self.state).instance.clone()
    }

    /// Whether the site holds an instance.
    pub(super) fn present(&self) -> bool {
        guard(&self.state).instance.is_some()
    }

    fn build(&self, jar: Jar, identity: u64, confirmed: Option<i64>) -> Arc<Instance> {
        let mut state = guard(&self.state);
        let id = state.next;
        state.next += 1;
        Arc::new(Instance {
            id,
            identity,
            confirmed,
            jar: Mutex::new(jar),
        })
    }

    fn install(&self, instance: Arc<Instance>) {
        guard(&self.state).instance = Some(instance);
    }

    /// A jar read back from the vault, taken as ready until a request finds
    /// otherwise.
    pub(super) fn install_restored(&self, jar: Jar, identity: u64) {
        let instance = self.build(jar, identity, None);
        let mut state = guard(&self.state);
        if state.instance.is_none() {
            state.instance = Some(instance);
        }
    }

    /// Retires `instance` unless a rebuild already replaced it.
    fn retire(&self, instance: &Instance) {
        let mut state = guard(&self.state);
        if state
            .instance
            .as_ref()
            .is_some_and(|current| current.id == instance.id)
        {
            state.instance = None;
        }
    }

    pub(super) fn forget(&self) {
        let mut state = guard(&self.state);
        state.instance = None;
        state.notice = None;
    }

    /// The current instance's jar as saved, with how far it is trusted.
    pub(super) fn saved_jar(&self) -> Option<(String, RecordState)> {
        let instance = self.current()?;
        let jar = instance.jar.lock().ok().and_then(|jar| jar.save())?;
        let state = match instance.confirmed {
            Some(at) => RecordState::Confirmed { at },
            None => RecordState::Unconfirmed,
        };
        Some((jar, state))
    }
}

/// What a read operation's error says about the session.
pub(crate) trait OpError {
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
pub(crate) trait Operation: Send {
    type Output: Send;
    type Error: OpError + Send;

    fn attempt(&mut self, attempt: Attempt) -> BoxFuture<'_, Result<Self::Output, Self::Error>>;
}

/// Why a `run` ended without its data.
#[derive(Debug)]
pub(crate) enum RunError<E> {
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
pub(crate) struct Blocked {
    /// What lets the account's reads go on.
    pub(crate) wait: AccountWait,
    /// `CredentialSignal::version` when the verdict was made, after every
    /// fact the verdict itself changed: a wait is current only while the
    /// facts stay at it (a Connect that lands later moves them on).
    pub(crate) version: u64,
}

/// Why getting a site's instance ended a call.
#[derive(Clone, Debug)]
enum Stop {
    Blocked(Blocked),
    Offline,
    Net(NetError),
    Cancelled,
    Deadline,
}

impl Stop {
    /// What a request that needed the instance answers instead; `run`
    /// returns the stop itself, whatever the operation made of it.
    fn net(&self) -> NetError {
        match self {
            Self::Blocked(Blocked {
                wait: AccountWait::Person,
                ..
            }) => NetError::SignInRequired,
            Self::Blocked(_) | Self::Offline => NetError::Offline,
            Self::Net(error) => error.clone(),
            Self::Cancelled => NetError::Cancelled,
            Self::Deadline => NetError::Deadline,
        }
    }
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

/// One call on a site: its deadline, the cancel of the permit it runs
/// under, and its one sign-in.
struct Call {
    site: Site,
    sessions: Arc<Inner>,
    deadline: Instant,
    /// The account generation of the permit it runs under.
    account: u64,
    cancel: CancellationToken,
    signed_in: AtomicBool,
    /// Why getting the instance ended the call, once it did.
    stopped: Mutex<Option<Stop>>,
}

impl Call {
    fn stopped(&self) -> Option<Stop> {
        guard(&self.stopped).clone()
    }
}

/// One attempt's handle: the call, and the site instance it reads with
/// once a request needed one.
#[derive(Clone)]
pub(crate) struct Attempt(Arc<AttemptInner>);

struct AttemptInner {
    call: Arc<Call>,
    instance: tokio::sync::OnceCell<Arc<Instance>>,
}

impl Attempt {
    fn new(call: Arc<Call>) -> Self {
        Self(Arc::new(AttemptInner {
            call,
            instance: tokio::sync::OnceCell::new(),
        }))
    }

    /// The account generation it runs in; a cache of an account (the LMS
    /// token) is kept per generation.
    pub(crate) fn account_generation(&self) -> u64 {
        self.0.call.account
    }

    /// A token and a previously established cookie jar have the same local
    /// admission requirement, even though only the latter needs site SSO.
    pub(crate) fn authorize(&self) -> Result<(), NetError> {
        let call = &self.0.call;
        let account = call.sessions.account(call.site.profile());
        if account.owner.sign_out_pending() || !account.identity.configured() {
            let stop = call.sessions.stop(AccountWait::Person);
            let error = stop.net();
            *guard(&call.stopped) = Some(stop);
            return Err(error);
        }
        Ok(())
    }

    /// The site instance this attempt reads with: the current one, or a new
    /// one taken through SSO, signing in once if the SSO reaches the sign-in
    /// page. A failure ends the call (`run` returns it).
    async fn ready(&self) -> Result<&Arc<Instance>, NetError> {
        self.authorize()?;
        let call = &self.0.call;
        self.0
            .instance
            .get_or_try_init(|| async {
                if let Some(stop) = call.stopped() {
                    return Err(stop.net());
                }
                call.sessions.ready(call).await.map_err(|stop| {
                    let net = stop.net();
                    *guard(&call.stopped) = Some(stop);
                    net
                })
            })
            .await
    }

    /// A permit of this attempt's account generation for a vault write, to
    /// hold until the write lands (`owner`): `None` once a sign-out or reset
    /// closed the generation.
    pub(crate) fn write_permit(&self) -> Option<Permit> {
        let call = &self.0.call;
        call.sessions
            .account(call.site.profile())
            .owner
            .permit_of(call.account)
    }

    /// The instance this attempt reads with, got first if needed; a cache
    /// tied to an instance compares it.
    pub(crate) async fn instance(&self) -> Result<u64, NetError> {
        Ok(self.ready().await?.id)
    }

    /// `request` with this instance's cookies; what the school sets is kept
    /// in this instance only. Redirects are returned, never followed.
    pub(crate) async fn send(&self, mut request: NetRequest) -> Result<Response, NetError> {
        let instance = self.ready().await?.clone();
        if let Some(cookie) = instance.header(&request.url) {
            request.headers.push((COOKIE, cookie));
        }
        let url = request.url.clone();
        let response = self.bare(request).await?;
        let set_cookies = response.set_cookies();
        if !set_cookies.is_empty() {
            instance.store(&url, &set_cookies);
        }
        Ok(response)
    }

    /// `request` without cookies (the token REST service), within the
    /// call's deadline. It needs no site session.
    pub(crate) async fn bare(&self, request: NetRequest) -> Result<Response, NetError> {
        self.authorize()?;
        let call = &self.0.call;
        tokio::time::timeout_at(call.deadline, call.sessions.transport.send(request))
            .await
            .map_err(|_| NetError::Deadline)?
    }

    /// The `Cookie` header for a file request the caller streams itself.
    pub(crate) async fn cookie_header(&self, url: &Url) -> Result<Option<String>, NetError> {
        Ok(self.ready().await?.header(url))
    }

    /// Keeps the `Set-Cookie` values of a response the caller streamed.
    pub(crate) fn store_cookies(&self, url: &Url, set_cookie: &[String]) {
        if let Some(instance) = self.0.instance.get() {
            instance.store(url, set_cookie);
        }
    }

    /// The site showed a maintenance page (`notice`, `None` when the answer
    /// carried none): the read ends as a paused host
    /// (`Inner::under_maintenance`).
    pub(crate) fn maintenance(&self, notice: Option<String>) -> NetError {
        let call = &self.0.call;
        call.sessions
            .under_maintenance(call.site, notice.unwrap_or_default())
    }

    /// An attempt over `jar`, outside any session, for transport tests.
    #[cfg(test)]
    pub(crate) fn detached(sessions: &super::SchoolSessions, site: Site, jar: Jar) -> Self {
        let attempt = Self::new(Arc::new(Call {
            site,
            sessions: sessions.0.clone(),
            deadline: Instant::now() + std::time::Duration::from_secs(600),
            account: 0,
            cancel: CancellationToken::new(),
            signed_in: AtomicBool::new(false),
            stopped: Mutex::new(None),
        }));
        let _ = attempt.0.instance.set(Arc::new(Instance {
            id: 0,
            identity: 0,
            confirmed: None,
            jar: Mutex::new(jar),
        }));
        attempt
    }
}

/// How the account check of a web identity ended.
pub(super) enum Account {
    /// The page named the saved account: the identity with what the school
    /// set on the way.
    Saved(Snapshot),
    /// The page named another account.
    Other,
    /// The identity is no longer signed in.
    SignedOut,
    /// No page named an account, or no verdict.
    Unknown,
}

/// How a verification's SSO ended.
pub(super) enum Walked {
    /// It reached the site: the snapshot with what the school set on the way.
    Ready(Snapshot),
    /// It reached the identity provider's sign-in page.
    SignIn,
    Failed,
}

enum Sso {
    Ready,
    /// The SSO reached the identity provider's sign-in page.
    SignIn,
    Failed(NetError),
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

    pub(super) async fn run<O: Operation>(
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
                        log::warn!(target: "app_core::school_session", "{site:?} refused a recovered session");
                        let identity = &self.account(profile).identity;
                        identity.anomaly(
                            instance.map_or_else(
                                || identity.generation(),
                                |instance| instance.identity,
                            ),
                        );
                        self.changed();
                        self.publish();
                        return Err(self.stop(self.paused(profile)).into());
                    }
                    log::info!(target: "app_core::school_session", "{site:?} session expired; rebuilding it");
                    recovered = true;
                }
                Err(error) => return Err(RunError::Op(error)),
            }
        }
    }

    /// An attempt for a write: nothing has been sent yet, and the site's
    /// session is got only if a request needs it. Never recovered or run
    /// again.
    #[cfg(feature = "agent")]
    pub(super) async fn write_attempt(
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
    pub(super) fn under_maintenance(&self, site: Site, notice: String) -> NetError {
        let host = site.host();
        self.transport.report_maintenance(host);
        guard(&self.site(site).state).notice = Some(notice);
        self.publish();
        NetError::HostPaused {
            host,
            until_unix: self
                .transport
                .paused_until(host)
                .unwrap_or_else(|| crate::clock::now().timestamp() + 5 * 60),
        }
    }

    /// A read succeeded: a maintenance notice the site showed is over.
    fn recovered(&self, site: Site) {
        let cleared = self
            .account(site.profile())
            .sites
            .iter()
            .filter(|session| session.site == site)
            .any(|session| guard(&session.state).notice.take().is_some());
        if cleared {
            self.publish();
        }
    }

    /// The site's ready instance for `call`: the current one, or a new one
    /// built from the current snapshot and taken through SSO, signing in
    /// once per call if the SSO reaches the sign-in page.
    async fn ready(self: &Arc<Self>, call: &Call) -> Result<Arc<Instance>, Stop> {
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
                    identity.anomaly(identity.generation());
                    self.changed();
                    self.publish();
                    return Err(self.stop(self.paused(profile)));
                }
                let seen = identity.generation();
                bounded(
                    cancel,
                    deadline,
                    self.sign_in(profile, seen, super::identity::How::Background),
                )
                .await?
                .map_err(|ended| self.blocked(profile, ended))?;
                continue;
            };
            let instance = session.build(
                snapshot.jar(),
                generation,
                Some(crate::clock::now().timestamp()),
            );
            let outcome = bounded(cancel, deadline, self.sso(site, &instance)).await?;
            match outcome {
                Sso::Ready => {
                    log::info!(target: "app_core::school_session", "{site:?} session ready instance={}", instance.id);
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
                        log::warn!(target: "app_core::school_session", "{site:?} sent a fresh sign-in back to the sign-in page");
                        identity.invalidate(generation);
                        identity.anomaly(generation);
                        self.changed();
                        self.publish();
                        return Err(self.stop(self.paused(profile)));
                    }
                    identity.invalidate(generation);
                    self.changed();
                    bounded(
                        cancel,
                        deadline,
                        self.sign_in(profile, generation, super::identity::How::Background),
                    )
                    .await?
                    .map_err(|ended| self.blocked(profile, ended))?;
                }
                Sso::Failed(error) => return Err(Stop::Net(error)),
            }
        }
    }

    /// The verdict that a read waits for `wait`, stamped with the credential
    /// facts' version now: callers make it after the facts it changed moved,
    /// and before anything else is awaited.
    fn stop(&self, wait: AccountWait) -> Stop {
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

    /// The end of `profile`'s pause, as a wait.
    fn paused(&self, profile: SchoolAuthProfile) -> AccountWait {
        let left = self
            .account(profile)
            .identity
            .pause_until()
            .map_or(RETRY_NOT_BEFORE, |until| {
                until.saturating_duration_since(Instant::now())
            });
        AccountWait::paused(
            crate::clock::now() + chrono::Duration::from_std(left).unwrap_or_default(),
        )
    }

    /// One SSO of `profile`'s account from a new jar holding `snapshot`
    /// (the LMS for Science Tokyo, GetAccess's resource list for Tokyo Tech:
    /// `d/jbch5b`), keeping the
    /// identity cookies the school sets on the way: a verification
    /// (`identity::verify`). Nothing of it is installed as a site instance.
    pub(super) async fn check_sso(
        &self,
        profile: SchoolAuthProfile,
        snapshot: &Snapshot,
    ) -> Walked {
        let jar = Mutex::new(snapshot.jar());
        let captured = Mutex::new(snapshot.cookies.clone());
        let hosts: &[Host] = match profile {
            SchoolAuthProfile::Science => &[Host::ScienceAccount],
            SchoolAuthProfile::TokyoTech => &[Host::GetAccess, Host::GetAccessRouter],
        };
        let walk = Walk::new(self.transport.as_ref(), &jar).capturing(hosts, &captured);
        // Tokyo Tech's identity is GetAccess's to judge (d/jbch5b): a
        // maintenance page there pauses no site of the account.
        let (site, ended) = match profile {
            SchoolAuthProfile::Science => (Some(Site::Lms), lms_sso(&walk).await),
            SchoolAuthProfile::TokyoTech => (None, getaccess_sso(&walk).await),
        };
        match ended {
            Ok(None) => {
                let lines = captured
                    .into_inner()
                    .unwrap_or_else(PoisonError::into_inner);
                Walked::Ready(Snapshot::from_responses(lines, crate::clock::now()))
            }
            Err(SsoError::SignIn) => Walked::SignIn,
            Ok(Some(notice)) => {
                if let Some(site) = site {
                    self.under_maintenance(site, notice);
                }
                Walked::Failed
            }
            // The network, an unknown page: no verdict.
            Err(SsoError::Walk(_)) => Walked::Failed,
        }
    }

    /// The local account check of an identity the web brought
    /// (`approach/school-web-manual-sign-in-web-only`): one SSO from a new
    /// jar holding it, then the page that names the signed-in account (the
    /// LMS profile, 教務Web's academic profile), each name compared with
    /// `saved` by device-keyed fingerprint only. Nothing of the jar is
    /// installed. What the school set on the way is kept, as for a
    /// verification.
    pub(super) async fn check_account(
        &self,
        profile: SchoolAuthProfile,
        snapshot: &Snapshot,
        key: &[u8],
        saved: &str,
    ) -> Account {
        let jar = Mutex::new(snapshot.jar());
        let captured = Mutex::new(snapshot.cookies.clone());
        let hosts: &[Host] = match profile {
            SchoolAuthProfile::Science => &[Host::ScienceAccount],
            SchoolAuthProfile::TokyoTech => &[Host::GetAccess, Host::GetAccessRouter],
        };
        let walk = Walk::new(self.transport.as_ref(), &jar).capturing(hosts, &captured);
        let (sso, page) = match profile {
            SchoolAuthProfile::Science => {
                (lms_sso(&walk).await, adpt_isct::lms::LMS_PROFILE.to_owned())
            }
            SchoolAuthProfile::TokyoTech => (
                kyomu_sso(&walk, false).await,
                adpt_isct::kyomu::page_url("profile").unwrap_or_default(),
            ),
        };
        match sso {
            Ok(None) => {}
            Err(SsoError::SignIn) => return Account::SignedOut,
            Ok(Some(_)) | Err(SsoError::Walk(_)) => return Account::Unknown,
        }
        let Ok(url) = Url::parse(&page) else {
            return Account::Unknown;
        };
        let Ok(page) = walk.get(url, None).await else {
            return Account::Unknown;
        };
        let names = match profile {
            SchoolAuthProfile::Science => adpt_isct::lms::account_names(&page.html),
            SchoolAuthProfile::TokyoTech => adpt_isct::kyomu::account_names(&page.html),
        };
        log::info!(target: "app_core::school_session", "account check profile={profile:?} names={}", names.len());
        if names.is_empty() {
            return Account::Unknown;
        }
        if !super::cookies::matches_account(key, saved, &names) {
            return Account::Other;
        }
        let lines = captured
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner);
        Account::Saved(Snapshot::from_responses(lines, crate::clock::now()))
    }

    async fn sso(&self, site: Site, instance: &Arc<Instance>) -> Sso {
        let walk = Walk::new(self.transport.as_ref(), instance.as_ref());
        let ended = match site {
            Site::Lms => lms_sso(&walk).await,
            Site::Kyomu => kyomu_sso(&walk, false).await,
            Site::KyomuEnglish => kyomu_sso(&walk, true).await,
        };
        match ended {
            Ok(Some(notice)) => Sso::Failed(self.under_maintenance(site, notice)),
            Ok(None) => Sso::Ready,
            Err(SsoError::SignIn) => Sso::SignIn,
            Err(SsoError::Walk(WalkError::Net(error))) => Sso::Failed(error),
            Err(SsoError::Walk(WalkError::Http(status))) => Sso::Failed(NetError::Http(status)),
            Err(SsoError::Walk(WalkError::RateLimited(_))) => Sso::Failed(NetError::Http(429)),
            Err(SsoError::Walk(WalkError::Off(what))) => {
                log::warn!(target: "app_core::school_session", "{site:?} SSO: {what}");
                Sso::Failed(NetError::Invalid(what.into()))
            }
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

pub(super) enum SsoError {
    SignIn,
    Walk(WalkError),
}

impl From<WalkError> for SsoError {
    fn from(error: WalkError) -> Self {
        Self::Walk(error)
    }
}

/// The LMS's SSO: the dashboard, through Extic and the SAML hand-off. Only
/// the dashboard with the log-out action proves the session: the first LMS
/// answer already sets a guest `MoodleSession`. `Some` is a maintenance
/// notice.
pub(super) async fn lms_sso(walk: &Walk<'_>) -> Result<Option<String>, SsoError> {
    let home = Url::parse(LMS_HOME).map_err(|_| WalkError::Off("bad LMS address"))?;
    let mut page = walk.get(home, None).await?;
    for _ in 0..4 {
        if let Some(notice) = adpt_isct::maintenance_notice(&page.url, &page.html) {
            return Ok(Some(notice));
        }
        match adpt_isct::login::science(&page.html, page.url.as_str()) {
            SciencePage::Saml(form) => page = login::saml(walk, &form, &page).await?,
            SciencePage::Credentials(_) | SciencePage::Totp(_) | SciencePage::EmailOtp => {
                return Err(SsoError::SignIn)
            }
            SciencePage::Other => break,
        }
    }
    if let Some(notice) = adpt_isct::maintenance_notice(&page.url, &page.html) {
        return Ok(Some(notice));
    }
    if Host::of(&page.url) == Some(Host::Moodle) && page.html.contains("login/logout.php") {
        return Ok(None);
    }
    if Host::of(&page.url) == Some(Host::ScienceAccount) {
        return Err(SsoError::SignIn);
    }
    Err(WalkError::Off("the LMS did not open its dashboard").into())
}

/// 教務Web's SSO: its sign-in entry, through GetAccess, to the student top.
/// The English instance then posts the header's switch to English, so every
/// later page of that server session is English. `Some` is a maintenance
/// notice.
/// The Tokyo Tech identity's check (`d/jbch5b`): GetAccess's resource list
/// opened with it. Its portal menu means the identity holds; `portal.pl` or
/// a GetAccess sign-in step means it is gone; anything else is no verdict.
/// 教務Web plays no part, so its outages leave the account alone. `Some` is
/// a maintenance notice.
pub(super) async fn getaccess_sso(walk: &Walk<'_>) -> Result<Option<String>, SsoError> {
    let list =
        Url::parse(login::GETACCESS_START).map_err(|_| WalkError::Off("bad GetAccess address"))?;
    let page = walk.get(list, None).await?;
    if let Some(notice) = adpt_isct::maintenance_notice(&page.url, &page.html) {
        return Ok(Some(notice));
    }
    match adpt_isct::login::resource_list(&page.html, page.url.as_str()) {
        adpt_isct::login::ResourceList::SignedIn => Ok(None),
        adpt_isct::login::ResourceList::SignedOut => Err(SsoError::SignIn),
        adpt_isct::login::ResourceList::Unknown => {
            Err(WalkError::Off("GetAccess did not show the portal menu").into())
        }
    }
}

pub(super) async fn kyomu_sso(walk: &Walk<'_>, english: bool) -> Result<Option<String>, SsoError> {
    let entry = Url::parse(KYOMU_ENTRY).map_err(|_| WalkError::Off("bad 教務Web address"))?;
    let page = walk.get(entry, None).await?;
    if let Some(notice) = adpt_isct::maintenance_notice(&page.url, &page.html) {
        return Ok(Some(notice));
    }
    if Host::of(&page.url) != Some(Host::Kyomu) || !page.url.path().starts_with(KYOMU_STUDENT) {
        return match adpt_isct::login::resource_list(&page.html, page.url.as_str()) {
            adpt_isct::login::ResourceList::SignedOut => Err(SsoError::SignIn),
            // The portal menu: the identity holds and 教務Web did not take
            // it, which is 教務Web's failure, not the account's (d/jbch5b).
            adpt_isct::login::ResourceList::SignedIn => {
                Err(WalkError::Off("教務Web sent the sign-in to the portal menu").into())
            }
            adpt_isct::login::ResourceList::Unknown => {
                match adpt_isct::login::tokyo(&page.html, page.url.as_str()) {
                    adpt_isct::login::TokyoPage::Other
                        if matches!(
                            Host::of(&page.url),
                            Some(Host::Kyomu | Host::GetAccess | Host::GetAccessRouter)
                        ) =>
                    {
                        Err(WalkError::Off("教務Web did not open the student top").into())
                    }
                    _ => Err(SsoError::SignIn),
                }
            }
        };
    }
    if english {
        return to_english(walk, &page).await;
    }
    Ok(None)
}

/// Posts the course search page's language link, the switch the English
/// catalog reads were proven on. The student top offers the same link, but
/// switching there left the search page in Japanese (every English
/// department read refused its columns).
async fn to_english(walk: &Walk<'_>, page: &Page) -> Result<Option<String>, SsoError> {
    let search = page
        .url
        .join(crate::catalog::KYOMU_SEARCH_PATH)
        .map_err(|_| WalkError::Off("bad 教務Web search address"))?;
    let page = walk.get(search, Some(page.url.clone())).await?;
    if let Some(notice) = adpt_isct::maintenance_notice(&page.url, &page.html) {
        return Ok(Some(notice));
    }
    let (url, html) = (page.url, page.html);
    let fields =
        adpt_isct::kyomu::form::language_postback(&html, adpt_isct::kyomu::form::TO_ENGLISH)
            .ok_or(WalkError::Off("the 教務Web language links changed"))?;
    log::info!(target: "app_core::school_session", "step: 教務Web in English");
    match walk.post(&url, &fields, &url, false).await? {
        super::walk::Step::Page(page) => Ok(adpt_isct::maintenance_notice(&page.url, &page.html)),
        super::walk::Step::Redirect(to) if Host::of(&to) == Some(Host::Kyomu) => {
            let page = walk.get(to, Some(url)).await?;
            Ok(adpt_isct::maintenance_notice(&page.url, &page.html))
        }
        super::walk::Step::Redirect(_) => Err(SsoError::SignIn),
    }
}
