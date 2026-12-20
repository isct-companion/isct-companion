//! School sign-in and sessions, owned by Core.
//!
//! Two kinds of session. Each school account has one identity: Core signs in
//! to its identity provider over HTTP (Extic for Science Tokyo, GetAccess for
//! Tokyo Tech) and keeps the identity cookies the provider set, the
//! snapshot. Core never writes into a snapshot after the sign-in that made
//! it. Each website (the LMS, 教務Web in Japanese, 教務Web in English) has a
//! site session: an instance is a jar that starts as a copy of the current
//! snapshot and then takes every cookie the school sets, and SSO is the
//! site's own business. A request carries the instance it set out with, and
//! its answer is written back to that instance only, so a late answer can
//! never reach the jar a rebuild put in its place.
//!
//! Reads hand Core an operation (`site::Operation`), never a request: one
//! `run` rebuilds the requests on each attempt, recovers the session at most
//! once and runs the operation again at most once. Writes never run again.
//!
//! The web view gets cookies from a web operation only, through one exit and
//! one queue (`seed`, `web`): a verified generation of the identity, while
//! the account is usable. Where the engine forgets session cookies when the
//! process ends (`volatile-web-sessions`: macOS, Windows, iOS), Core also
//! writes the saved identity before an account's first page. It takes one
//! only from a sign-in by hand (`exchange`). Signing either account out clears
//! every school website of the web view, both accounts' alike, in a fixed order (`clear_web`): the account still signed in has its identity
//! written again by its next web operation, which opens a new view.
//!
//! Every change of an account goes through its owner (`owner`): permits
//! stamped with the account generation, and the barrier that signing out
//! and resetting run, which drains every operation of the account before it
//! deletes anything.
//!
//! Sync reads only what these sessions hold (`account_facts`, the LMS
//! token's `MoodleClient::token_fact`) and is told when any of it changes
//! (`CredentialSignal`); it keeps none of it itself.

pub mod address;
pub mod auth;
mod backup;
mod connect;
mod cookies;
mod ending;
mod exchange;
#[cfg(feature = "campus-vpn")]
pub mod f5;
mod facts;
mod hold;
mod identity;
mod jar;
mod limits;
mod login;
mod owner;
mod presentation;
mod reach;
mod site;
mod snapshot;
mod store;
mod transport;
#[cfg(feature = "campus-vpn")]
mod vpn;
mod walk;
mod web;

#[cfg(not(feature = "volatile-web-sessions"))]
pub(crate) use cookies::identity_pages;
#[cfg(any(test, not(feature = "volatile-web-sessions")))]
pub use cookies::read_cookie_info;
pub(crate) use cookies::Snapshot;
pub use facts::{AccountFacts, CredentialSignal};
pub(crate) use hold::Hold;
pub(crate) use identity::Ended;
pub use identity::SignInAdmission;
pub use limits::KEY_DEADLINE;
pub(crate) use limits::{
    OTP_MARGIN, RETRY_NOT_BEFORE, SIGN_IN_DEADLINE, VERIFIED_FRESH, VERIFY_DEADLINE,
    WEB_OPERATION_DEADLINE,
};
pub(crate) use login::fresh_otp;
pub use owner::Permit;
pub use presentation::SchoolConnectOutcome;
pub use reach::{AccountWait, Network};
pub use site::{Attempt, Blocked, OpError, Operation, RunError, Site};
pub(crate) use transport::Transport;
pub(crate) use web::{AccountViews, WebStop, WebWrite};
pub use {
    presentation::SchoolSessionState, presentation::SchoolSignInProblem,
    presentation::SchoolSignInProblemKind, presentation::SignInPresentation,
    presentation::SignInRecovery,
};
pub use {snapshot::SchoolMaintenance, snapshot::SchoolSessionSnapshot};
pub use {snapshot::SchoolProfileSession, snapshot::SchoolSessionProfiles};
#[cfg(feature = "campus-vpn")]
pub use {vpn::CampusVpnError, vpn::CampusVpnLogin};

#[cfg(test)]
use self::jar::Jar;
use self::{identity::Identity, owner::Owner, site::SiteSession, transport::Offline};
use crate::{
    hosts::Http,
    session::auth::{SchoolAuthProfile, SchoolAuthService},
};
use app_infra::tasks::RuntimeTasks;
use app_infra::web_view::StoreQueue;
#[cfg(not(feature = "demo"))]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{atomic::AtomicU64, Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

/// Takes both accounts' sessions as shells render them, whenever they change.
pub(crate) type SnapshotListener = Arc<dyn Fn(SchoolSessionSnapshot) + Send + Sync>;

/// One school account: its owner, identity and sites.
struct Account {
    profile: SchoolAuthProfile,
    owner: Owner,
    /// Order the identity verdict and all its vault writes as one commit.
    commit: tokio::sync::Mutex<()>,
    /// Orders the writes of the account's saved session (`store`).
    saving: Arc<tokio::sync::Mutex<()>>,
    identity: Identity,
    sites: Vec<SiteSession>,
    /// The vault item, read once, at the account's first use.
    restored: tokio::sync::OnceCell<()>,
    /// The start (Unix seconds) of the last one-time password window whose
    /// code a sign-in of the account submitted: a code goes out once, across
    /// sign-ins (Extic answers the same code twice with 401).
    otp_used: AtomicU64,
}

struct Inner {
    transport: Arc<dyn Transport>,
    auth: Arc<SchoolAuthService>,
    listener: OnceLock<SnapshotListener>,
    accounts: [Account; 2],
    web: StoreQueue,
    /// The web views a sign-out stops (the school browser engine).
    views: Mutex<Option<Weak<dyn AccountViews>>>,
    tasks: RuntimeTasks,
    /// What shells render, with its revision: built and numbered under this
    /// one lock, so a revision always carries the view it was taken with.
    published: Mutex<Option<SchoolSessionSnapshot>>,
    /// The shell reports no network: a sign-in sends nothing.
    #[cfg(not(feature = "demo"))]
    offline: AtomicBool,
    credentials: Arc<CredentialSignal>,
    /// What the school answers whole sign-ins in a test, which plays none of
    /// its pages (AGENTS.md §5).
    #[cfg(test)]
    logins: identity::tests::Logins,
}

fn guard<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The school sessions of both accounts. Cheap to clone.
#[derive(Clone)]
pub struct SchoolSessions(Arc<Inner>);

impl SchoolSessions {
    /// Sessions over `http`; without one (it could not be built) every
    /// request fails as offline.
    pub fn new(http: Option<Http>, auth: Arc<SchoolAuthService>) -> Self {
        let transport: Arc<dyn Transport> = match http {
            Some(http) => Arc::new(http),
            None => Arc::new(Offline),
        };
        Self::with_transport(transport, auth)
    }

    pub(crate) fn with_transport(
        transport: Arc<dyn Transport>,
        auth: Arc<SchoolAuthService>,
    ) -> Self {
        let configured = PROFILES.map(|profile| auth.configured(profile));
        let pending = PROFILES.map(|profile| auth.sign_out_pending(profile));
        let account = |profile: SchoolAuthProfile, sites: Vec<SiteSession>| Account {
            profile,
            owner: {
                let owner = Owner::new();
                owner.set_sign_out_pending(pending[slot(profile)]);
                owner
            },
            commit: tokio::sync::Mutex::new(()),
            saving: Arc::default(),
            identity: Identity::new(configured[slot(profile)]),
            sites,
            restored: tokio::sync::OnceCell::new(),
            otp_used: AtomicU64::new(0),
        };
        Self(Arc::new(Inner {
            transport,
            auth,
            listener: OnceLock::new(),
            accounts: [
                account(
                    SchoolAuthProfile::Science,
                    vec![SiteSession::new(Site::Lms)],
                ),
                account(
                    SchoolAuthProfile::TokyoTech,
                    vec![
                        SiteSession::new(Site::Kyomu),
                        SiteSession::new(Site::KyomuEnglish),
                    ],
                ),
            ],
            web: StoreQueue::default(),
            views: Mutex::new(None),
            tasks: RuntimeTasks::default(),
            published: Mutex::new(None),
            #[cfg(not(feature = "demo"))]
            offline: AtomicBool::new(false),
            credentials: Arc::new(CredentialSignal::default()),
            #[cfg(test)]
            logins: identity::tests::Logins::default(),
        }))
    }

    /// Sessions whose accounts are admitted and whose every site already
    /// holds an instance with an empty jar, for tests of what runs on a
    /// session (`http` for the live probes that send real requests).
    #[cfg(test)]
    pub(crate) fn ready(http: Option<Http>, auth: Arc<SchoolAuthService>) -> Self {
        let sessions = Self::new(http, auth);
        for account in &sessions.0.accounts {
            account.identity.set_configured(true);
            for site in &account.sites {
                site.install_restored(Jar::default(), 0);
            }
        }
        sessions
    }

    /// Who hears each change of what shells render. Set once, by the facade.
    pub fn listen(&self, listener: SnapshotListener) {
        let _ = self.0.listener.set(listener);
    }

    /// Lets a test act as if credentials were saved, with none to send.
    #[cfg(test)]
    pub(crate) fn assume_configured(&self, profile: SchoolAuthProfile) {
        self.0.account(profile).identity.set_configured(true);
    }

    /// Lets a test act as if nobody may sign the account in for now.
    #[cfg(test)]
    pub(crate) fn assume_hold(&self, profile: SchoolAuthProfile, hold: Hold) {
        self.0.account(profile).identity.assume_hold(hold);
    }

    /// Lets a test act as if the school just verified an identity.
    #[cfg(test)]
    pub(crate) fn assume_verified(&self, profile: SchoolAuthProfile, snapshot: Snapshot) {
        self.0.account(profile).identity.assume_verified(snapshot);
    }

    /// Both accounts as shells render them: the published snapshot,
    /// brought up to date first (`Inner::publish`).
    pub fn snapshot(&self) -> SchoolSessionSnapshot {
        self.0.publish()
    }

    /// The network the shell reports (`Hint::Network`). While it is
    /// offline a sign-in ends without sending anything.
    #[cfg(not(feature = "demo"))]
    pub fn network(&self, network: Network) {
        self.0
            .offline
            .store(network == Network::Offline, Ordering::SeqCst);
    }

    /// A permit for one operation on `profile`'s account.
    pub fn permit(&self, profile: SchoolAuthProfile) -> Option<Permit> {
        self.0.account(profile).owner.permit()
    }

    /// Lets a paused school host's next request be its probe now, for a
    /// refresh the person asked for or a network that came back.
    pub fn probe_early(&self, host: &'static str) -> bool {
        self.0.transport.probe_early(host)
    }

    /// Reads with `operation` on `site` by `deadline`, counted from the
    /// call's start (`site::run`).
    pub async fn run<O: Operation>(
        &self,
        site: Site,
        permit: &Permit,
        deadline: tokio::time::Instant,
        operation: &mut O,
    ) -> Result<O::Output, RunError<O::Error>> {
        self.0.run(site, permit, deadline, operation).await
    }

    /// An attempt for a write: nothing has been sent yet, and the site's
    /// session is got (signing in if needed) only when a request needs
    /// cookies. Never recovered or run again.
    #[cfg(feature = "agent")]
    pub(crate) async fn write_attempt(
        &self,
        site: Site,
        permit: &Permit,
        deadline: tokio::time::Instant,
    ) -> Attempt {
        self.0.write_attempt(site, permit, deadline).await
    }

    /// The account generation of `profile`, which a web operation checks
    /// did not move.
    pub fn account_generation(&self, profile: SchoolAuthProfile) -> u64 {
        self.0.account(profile).owner.generation()
    }

    /// Grows with every identity `profile` gets: another one than before means
    /// the school signed the account in since.
    pub(crate) fn identity_generation(&self, profile: SchoolAuthProfile) -> u64 {
        self.0.account(profile).identity.generation()
    }
}

const PROFILES: [SchoolAuthProfile; 2] = [SchoolAuthProfile::Science, SchoolAuthProfile::TokyoTech];

fn slot(profile: SchoolAuthProfile) -> usize {
    match profile {
        SchoolAuthProfile::Science => 0,
        SchoolAuthProfile::TokyoTech => 1,
    }
}

impl Inner {
    #[cfg(not(feature = "demo"))]
    fn is_offline(&self) -> bool {
        self.offline.load(Ordering::SeqCst)
    }

    // The demo scene stays offline whatever the shell reports.
    #[cfg(feature = "demo")]
    fn is_offline(&self) -> bool {
        true
    }

    fn account(&self, profile: SchoolAuthProfile) -> &Account {
        match profile {
            SchoolAuthProfile::Science => &self.accounts[0],
            SchoolAuthProfile::TokyoTech => &self.accounts[1],
        }
    }

    fn site(&self, site: Site) -> &SiteSession {
        let account = self.account(site.profile());
        account
            .sites
            .iter()
            .find(|session| session.site == site)
            .unwrap_or(&account.sites[0])
    }

    /// A credential fact changed (`CredentialSignal`).
    fn changed(&self) {
        self.credentials.changed();
    }
}

#[cfg(feature = "ts")]
pub fn declarations(cfg: &ts_rs::Config) -> Vec<String> {
    use ts_rs::TS;
    vec![
        SchoolSessionState::decl(cfg),
        SchoolSignInProblemKind::decl(cfg),
        SignInRecovery::decl(cfg),
        SignInPresentation::decl(cfg),
        SchoolSignInProblem::decl(cfg),
        SchoolConnectOutcome::decl(cfg),
        SchoolMaintenance::decl(cfg),
        SchoolProfileSession::decl(cfg),
        SchoolSessionProfiles::decl(cfg),
        SchoolSessionSnapshot::decl(cfg),
    ]
}

#[cfg(test)]
#[path = "../tests/school__session__one_answer.rs"]
pub(crate) mod one_answer;

#[cfg(test)]
#[path = "../tests/school__session.rs"]
pub(crate) mod tests;
