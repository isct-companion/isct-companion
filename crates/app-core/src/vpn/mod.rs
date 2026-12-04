//! Campus VPN decisions. Core owns every one: what state the person sees,
//! when a tunnel starts and with which idle limits, whether standby holds the
//! campus routes (on-demand, off the campus network), whether a demand signs
//! in, and when the session's end is told ([`VpnDeadlines`], a duty of the
//! `PlanEngine`). The privileged helper only executes and reports; the
//! desktop shell carries its facts here ([`HelperFact`]) and these decisions
//! to it ([`VpnPort`]), and shows what [`VpnListener`] hears. Nothing here
//! does IO.

pub mod f5;

use crate::school_session::CampusVpnError;
use chrono::Duration;
use chrono::{DateTime, Utc};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Condvar, Mutex, MutexGuard, OnceLock, Weak,
};
use thiserror::Error;
pub use vpn_protocol::IdleLimits;
use vpn_protocol::SessionCookie;

/// Failures the person can act on. `code` is the stable name the UI keys its
/// guidance on, e.g. "helper_not_installed" leads to the install step.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum VpnError {
    #[error("the campus VPN helper is not installed")]
    HelperNotInstalled,
    /// The helper is registered but waits for the person to allow it in the
    /// system's own settings (macOS Login Items).
    #[error("the campus VPN helper waits to be allowed in System Settings")]
    HelperNeedsApproval,
    /// The installed helper is older than the one this app bundles.
    #[error("the campus VPN helper needs an update")]
    HelperOutdated,
    /// The helper is registered and allowed, yet the system does not run it.
    /// On macOS this is a daemon bound to a copy of the app that has since
    /// been moved or deleted: launchd cannot find the program and gives up
    /// (EX_CONFIG). Registering it again from this app fixes it.
    #[error("the campus VPN helper is registered but the system does not start it")]
    HelperNotStarting,
    /// The helper that answers runs from another copy of the app, which
    /// this app's updates do not reach and which may be deleted under it.
    #[error("the campus VPN helper runs from another copy of the app: {0}")]
    HelperElsewhere(String),
    /// The system keeps an old registration of the helper that this app can
    /// neither take away nor replace (macOS: a Background Task Management
    /// record whose app copy is gone). Installing again cannot fix it; the
    /// person resets the system's record and restarts.
    #[error("the system keeps an old registration of the campus VPN helper")]
    HelperRegistrationStuck,
    #[error("the campus VPN helper is unreachable: {0}")]
    HelperUnreachable(String),
    #[error("the campus VPN helper did not answer in time")]
    Timeout,
    #[error("the campus VPN helper sent an unexpected message: {0}")]
    Protocol(String),
    #[error("the campus VPN tunnel failed: {0}")]
    Tunnel(String),
    /// Signing in to the APM failed; the helper was not asked.
    #[error("{0}")]
    Login(crate::school_session::CampusVpnError),
}

impl VpnError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::HelperNotInstalled => "helper_not_installed",
            Self::HelperNeedsApproval => "helper_needs_approval",
            Self::HelperOutdated => "helper_outdated",
            Self::HelperNotStarting => "helper_not_starting",
            Self::HelperElsewhere(_) => "helper_elsewhere",
            Self::HelperRegistrationStuck => "helper_registration_stuck",
            Self::HelperUnreachable(_) => "helper_unreachable",
            Self::Timeout => "helper_timeout",
            Self::Protocol(_) => "helper_protocol",
            Self::Tunnel(_) => "tunnel_failed",
            Self::Login(error) => error.code(),
        }
    }

    /// Whether installing the helper again is the fix: none yet, an older
    /// one, one the system does not start or from another copy of the app,
    /// or one that does not answer. An install registers it afresh.
    pub fn install_fixes(&self) -> bool {
        matches!(
            self,
            Self::HelperNotInstalled
                | Self::HelperOutdated
                | Self::HelperNotStarting
                | Self::HelperElsewhere(_)
                | Self::HelperUnreachable(_)
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VpnState {
    Disconnected,
    Connecting,
    Connected {
        /// When the APM session behind the tunnel ends, if known.
        expires_at: Option<DateTime<Utc>>,
    },
    Error(VpnError),
}

/// What the helper reported, as the shell translated it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HelperFact {
    /// The link to the helper is open: it runs from `program`, and the
    /// tunnel stands as `tunnel`.
    Attached {
        program: Option<PathBuf>,
        tunnel: TunnelFact,
    },
    Tunnel(TunnelFact),
    /// Something used the campus network through standby with no tunnel up.
    Demand,
    /// Standby could not hold the campus routes.
    StandbyFailed(String),
    /// The link closed, or could not open.
    Lost(VpnError),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TunnelFact {
    /// None is up; how the last one ended, if one has.
    Down(Option<TunnelEnd>),
    Connecting,
    Up {
        address: String,
        /// When the APM session behind the tunnel ends, if known.
        expires_at: Option<DateTime<Utc>>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TunnelEnd {
    /// The person's disconnect, or a newer start.
    Stopped,
    /// It was up and ended by itself: its session, or the network under it.
    Exited,
    /// It never came up.
    Failed(String),
    /// Unused past the idle limit Core gave it.
    Idle,
    /// Unused past the unused limit, connections still open.
    Unused,
}

/// What the person is told without asking: once before the session's end,
/// once when the tunnel ends without a disconnect, when the helper ended one
/// left unused with connections still open, and when on-demand connecting
/// gives up.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VpnNotice {
    EndingSoon {
        minutes: i64,
    },
    Ended,
    /// Half an hour without use, ended though connections (a forgotten SSH)
    /// were still open through it. Told even with on-demand on: those
    /// connections are cut.
    Unused,
    /// Signing in again cannot help; `code` is `VpnError::code`.
    DemandStopped {
        code: &'static str,
    },
}

/// A tunnel up this long proves the sign-in works; the counts restart. It
/// must stay shorter than the first idle step, or every tunnel ended for
/// being unused would count as one that did not last.
const STABLE_MINUTES: i64 = 3;
/// Logins the school accepted whose tunnel did not last, in a row, before
/// on-demand connecting gives up rather than keep posting the password.
const MAX_SPENT: u32 = 6;
/// Sign-ins on-demand connecting starts by itself within an hour, at most.
/// Something that touches the campus network every few minutes would
/// otherwise sign in each time the idle tunnel ends, which the school would
/// see as a login storm. A press is never held back.
const HOURLY_LOGINS: usize = 6;

/// How long a tunnel with no use and no open connection is kept, growing a
/// step each time one is wanted again soon after being ended for it, so a
/// person who keeps coming back is not signed in over and over.
const IDLE_STEPS_MINUTES: [i64; 3] = [5, 10, 15];
/// A tunnel started within this of an idle ending was ended too early.
const SOON_AGAIN_MINUTES: i64 = 10;
/// A tunnel without use for this long is ended even with connections open:
/// they are forgotten ones, kept up by keepalives alone.
const UNUSED_MINUTES: i64 = 30;
/// Use is at least this much traffic within `USE_WINDOW_SECS`; less is
/// keepalives (an SSH `ServerAliveInterval` sends some tens of bytes).
const USE_BYTES: u64 = 2 * 1024;
const USE_WINDOW_SECS: u64 = 60;

/// How long standby that could not hold the routes waits before trying
/// again.
const STANDBY_RETRY_SECS: i64 = 30;
/// The waits before opening a link to a helper that went away again: it may
/// be restarting, as after an app update. Past the last, only standby keeps
/// trying, at that wait.
const REOPEN_SECS: [i64; 3] = [2, 10, 30];
/// How long the helper may take to answer a start: its own limit for
/// openconnect (30 s) after ending a tunnel before it (up to 10 s), with
/// room. A helper that keeps the link open past this has hung.
const START_ANSWER: std::time::Duration = std::time::Duration::from_secs(60);
/// The same for a stop: the helper's own limit is 10 s.
const STOP_ANSWER: std::time::Duration = std::time::Duration::from_secs(20);

/// The sign-ins on-demand connecting made on its own,
/// which must not keep posting a password that cannot work.
#[derive(Clone, Debug, Default)]
struct Attempts {
    /// Failed or short-lived reconnects in a row, for the wait between them.
    failures: u32,
    /// Of those, the ones that posted the password and got a session.
    spent: u32,
    retry_at: Option<DateTime<Utc>>,
    up_since: Option<DateTime<Utc>>,
    /// When the sign-ins of the last hour started.
    logins: Vec<DateTime<Utc>>,
}

impl Attempts {
    /// The next attempt waits longer the more have failed: 1, 2, then 5 min.
    fn back_off(&mut self, now: DateTime<Utc>) {
        self.failures += 1;
        let minutes = match self.failures {
            1 => 1,
            2 => 2,
            _ => 5,
        };
        self.retry_at = Some(now + Duration::minutes(minutes));
    }

    fn due(&self, now: DateTime<Utc>) -> bool {
        self.retry_at.is_none_or(|at| now >= at) && self.paused_until(now).is_none()
    }

    /// While the hour's sign-ins are spent, when the next one may start.
    fn paused_until(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        let hour = Duration::hours(1);
        let recent: Vec<_> = self.logins.iter().filter(|at| now - **at < hour).collect();
        (recent.len() >= HOURLY_LOGINS).then(|| *recent[recent.len() - HOURLY_LOGINS] + hour)
    }

    fn login(&mut self, now: DateTime<Utc>) {
        self.logins.retain(|at| now - *at < Duration::hours(1));
        self.logins.push(now);
    }

    /// The tunnel went down at `now`: one that lasted proves the sign-in
    /// works, and the counts restart.
    fn down(&mut self, now: DateTime<Utc>) {
        let lasted = self
            .up_since
            .take()
            .is_some_and(|since| now - since >= Duration::minutes(STABLE_MINUTES));
        if lasted {
            *self = Self {
                logins: std::mem::take(&mut self.logins),
                ..Self::default()
            };
        }
    }

    /// A sign-in of its own finished as `state`. A tunnel that came up still
    /// counts until it lasts: one that dies at once must not loop on the
    /// password. `Err` is the code to stop with.
    fn finished(&mut self, state: &VpnState, now: DateTime<Utc>) -> Result<(), &'static str> {
        match state {
            VpnState::Error(error) if hopeless(error) => return Err(error.code()),
            VpnState::Connected { .. } | VpnState::Error(VpnError::Tunnel(_)) => {
                self.spent += 1;
                if self.spent >= MAX_SPENT {
                    return Err(VpnError::Tunnel(String::new()).code());
                }
            }
            // Offline or the school not answering: no password was accepted,
            // so this only waits.
            _ => {}
        }
        self.back_off(now);
        Ok(())
    }
}

/// Reconnecting cannot fix these: a refused password must not be sent again,
/// and the rest need the person.
fn hopeless(error: &VpnError) -> bool {
    matches!(
        error,
        VpnError::HelperNotInstalled
            | VpnError::HelperNeedsApproval
            | VpnError::HelperOutdated
            | VpnError::HelperNotStarting
            | VpnError::HelperElsewhere(_)
            | VpnError::HelperRegistrationStuck
            | VpnError::Login(
                CampusVpnError::NeedsAccount
                    | CampusVpnError::Rejected
                    | CampusVpnError::NeedsWeb
                    | CampusVpnError::Denied
                    | CampusVpnError::Changed(_)
                    | CampusVpnError::SignIn
            )
    )
}

/// Who asked for a sign-in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Origin {
    Press,
    Demand,
}

/// Held while one sign-in to the APM runs: the sessions are one-time, so a
/// press and a demand must not each spend one. Hand it back with the
/// sign-in's outcome (`VpnService::signed_in`).
pub struct LoginGuard {
    running: Arc<AtomicBool>,
    origin: Origin,
}

impl Drop for LoginGuard {
    fn drop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
    }
}

/// Publisher sites that serve the library's subscribed papers, sent through
/// the tunnel as well: they grant access by the campus address a request
/// comes from. Each is the host that serves full text; a person can change
/// the list on the card.
pub(crate) const DEFAULT_PUBLISHERS: &[&str] = &[
    "www.sciencedirect.com",
    "link.springer.com",
    "www.nature.com",
    "onlinelibrary.wiley.com",
    "ieeexplore.ieee.org",
    "pubs.acs.org",
    "journals.aps.org",
    "pubs.aip.org",
    "iopscience.iop.org",
    "www.tandfonline.com",
    "academic.oup.com",
    "www.science.org",
    "www.cambridge.org",
    "dl.acm.org",
    "pubs.rsc.org",
    "www.jstor.org",
];

/// A publisher as the person typed it, as the host name to route: a pasted
/// address loses its scheme, path and port, and case. `None` for what cannot
/// be a host name.
pub(crate) fn normalize_publisher(input: &str) -> Option<String> {
    let text = input.trim();
    let host = text
        .split_once("://")
        .map_or(text, |(_, rest)| rest)
        .split(['/', '?', '#'])
        .next()?
        .rsplit('@')
        .next()?;
    let host = host
        .split(':')
        .next()?
        .trim_end_matches('.')
        .to_ascii_lowercase();
    let valid = host.contains('.')
        && host.len() <= 253
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        });
    valid.then_some(host)
}

/// How long before the session's end the reminder comes.
pub(crate) const ENDING_NOTICE_MINUTES: i64 = 10;

/// What Core asks of the helper. Every call returns at once; what follows is
/// reported back as `HelperFact`s.
pub trait VpnPort: Send + Sync {
    /// Opens the link to the helper unless it is open or opening. Every fact
    /// the helper reports reaches `facts` in order, on a thread where it may
    /// block; the first is `Attached` or `Lost`.
    fn open(&self, facts: Arc<dyn Fn(HelperFact) + Send + Sync>);
    /// Starts a tunnel the helper ends once it is unused by `idle`'s
    /// measure, also after the app has gone.
    fn start_tunnel(&self, cookie: &SessionCookie, idle: IdleLimits) -> Result<(), VpnError>;
    fn stop_tunnel(&self) -> Result<(), VpnError>;
    /// Holds the campus routes on standby, past `bypass`, while the link is
    /// open.
    fn hold_standby(&self, bypass: &[Ipv4Addr]) -> Result<(), VpnError>;
    fn release_standby(&self) -> Result<(), VpnError>;
    /// The publisher sites' addresses, routed through the tunnel and standby.
    fn route_publishers(&self, v4: &[Ipv4Addr], v6: &[Ipv6Addr]) -> Result<(), VpnError>;
    /// The addresses `name` resolves to now. Blocks.
    fn resolve(&self, name: &str) -> Vec<IpAddr>;
    /// Closes the link to a helper that stopped answering; it reports
    /// `Lost` as any link that ends.
    fn close(&self);
}

/// The shell's side: it shows each state and notice, and signs in when Core
/// asks.
pub trait VpnListener: Send + Sync {
    fn changed(&self, state: VpnState, notice: Option<VpnNotice>);
    /// An on-demand start wants a fresh APM session: sign in, and hand the
    /// outcome to `VpnService::signed_in` with `login`.
    fn sign_in(&self, login: LoginGuard);
}

/// What Core's planner hears from the service.
pub(crate) struct VpnHooks {
    /// A deadline moved (`VpnService::next_due`).
    pub(crate) duties_changed: Box<dyn Fn() + Send + Sync>,
    /// A tunnel came up: a new way to the school, where a paused school host
    /// may be probed now.
    pub(crate) tunnel_up: Box<dyn Fn() + Send + Sync>,
}

/// The link to the helper as Core sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Closed(Option<VpnError>),
    Opening,
    Open { program: Option<PathBuf> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Standby {
    Released,
    Held,
    Failed { retry_at: DateTime<Utc> },
}

struct Inner {
    link: Link,
    tunnel: TunnelFact,
    state: VpnState,
    /// The end the ending reminder was given for, so it comes once.
    warned: Option<DateTime<Utc>>,
    /// On while on-demand connecting is: a standby demand may sign in.
    on_demand: Option<Attempts>,
    /// On the campus network, as last read from `addresses`: the VPN is not
    /// needed there.
    on_campus: bool,
    /// The device's addresses as `network` last reported them, read again
    /// once a sign-in or tunnel no longer holds the answer.
    addresses: Vec<IpAddr>,
    /// The last tunnel's own address, left out of that reading: a closed
    /// tunnel's interface may still be listed.
    tunnel_address: Option<IpAddr>,
    standby: Standby,
    /// Counts every change of `standby`, so that a hold a change overtook
    /// while it looked its hosts up is not sent after it.
    standby_turn: u64,
    /// The publisher sites the person chose; `None` is the default list.
    publishers: Option<Vec<String>>,
    /// The current idle step, and when an idle ending last happened.
    idle_step: usize,
    idle_ended: Option<DateTime<Utc>>,
    /// Links lost in a row, and when to open the next.
    reopen: (usize, Option<DateTime<Utc>>),
}

impl Inner {
    fn set_standby(&mut self, standby: Standby) {
        self.standby = standby;
        self.standby_turn += 1;
    }
}

pub struct VpnService {
    port: Arc<dyn VpnPort>,
    me: Weak<VpnService>,
    inner: Mutex<Inner>,
    /// Held while a standby hold or release is sent, so that they reach the
    /// helper in the order they were decided.
    standby_order: Mutex<()>,
    /// Signalled on every change, for the calls that wait on the helper.
    settled: Condvar,
    listener: OnceLock<Arc<dyn VpnListener>>,
    hooks: OnceLock<VpnHooks>,
    logging_in: Arc<AtomicBool>,
    /// The helper file this app registers, links resolved. A helper running
    /// from any other file is another copy's (`None` where the helper is a
    /// copy installed elsewhere, as on Windows).
    own_helper: Option<PathBuf>,
}

impl VpnService {
    pub fn new(port: Arc<dyn VpnPort>, own_helper: Option<PathBuf>) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            port,
            me: me.clone(),
            inner: Mutex::new(Inner {
                link: Link::Closed(None),
                tunnel: TunnelFact::Down(None),
                state: VpnState::Disconnected,
                warned: None,
                on_demand: None,
                on_campus: false,
                addresses: Vec::new(),
                tunnel_address: None,
                standby: Standby::Released,
                standby_turn: 0,
                publishers: None,
                idle_step: 0,
                idle_ended: None,
                reopen: (0, None),
            }),
            standby_order: Mutex::new(()),
            settled: Condvar::new(),
            listener: OnceLock::new(),
            hooks: OnceLock::new(),
            logging_in: Arc::new(AtomicBool::new(false)),
            own_helper,
        })
    }

    /// The shell's listener and the planner's hooks, attached once.
    pub(crate) fn attach(&self, listener: Arc<dyn VpnListener>, hooks: VpnHooks) {
        let _ = self.listener.set(listener);
        let _ = self.hooks.set(hooks);
    }

    pub fn state(&self) -> VpnState {
        self.lock().state.clone()
    }

    /// Where the VPN stands, opening the link to the helper first if it is
    /// closed (at launch, or after the helper went away).
    pub fn refresh(&self) -> VpnState {
        self.open_link();
        let inner = self.wait_while(self.lock(), |inner| inner.link == Link::Opening);
        inner.state.clone()
    }

    /// A press of Connect: the sign-in to spend, or the state to show
    /// instead. The helper is asked first: a login is one-time, so none is
    /// spent on a helper that cannot start the tunnel or a tunnel already up.
    pub fn press(&self) -> Result<LoginGuard, VpnState> {
        let state = self.refresh();
        let usable = match &state {
            VpnState::Error(error) => {
                !error.install_fixes() && *error != VpnError::HelperNeedsApproval
            }
            VpnState::Disconnected => true,
            VpnState::Connecting | VpnState::Connected { .. } => false,
        };
        if !usable {
            return Err(state);
        }
        // A demand's sign-in is doing this already.
        self.begin_login(Origin::Press).ok_or(VpnState::Connecting)
    }

    /// The sign-in `login` stood for finished: with a session, the tunnel
    /// starts and this returns once it is up or has failed.
    pub fn signed_in(
        &self,
        login: LoginGuard,
        session: Result<SessionCookie, CampusVpnError>,
    ) -> VpnState {
        self.signed_in_at(login, session, crate::clock::now())
    }

    fn signed_in_at(
        &self,
        login: LoginGuard,
        session: Result<SessionCookie, CampusVpnError>,
        now: DateTime<Utc>,
    ) -> VpnState {
        let state = match session {
            Err(error) => self.failed(VpnError::Login(error)),
            // Turned off, or reached the campus network, while signing in:
            // no tunnel behind the person's back.
            Ok(_) if login.origin == Origin::Demand && !self.wants_standby() => self.state(),
            Ok(cookie) => self.start(&cookie, now),
        };
        if login.origin == Origin::Demand {
            let notice = self.demand_finished(&state, now);
            self.tell(state.clone(), notice);
        }
        drop(login);
        self.wait_ended(now);
        state
    }

    fn start(&self, cookie: &SessionCookie, now: DateTime<Utc>) -> VpnState {
        if let Err(error) = self.send_publisher_routes() {
            log::warn!(target: "app_core::vpn", "publisher routes: {error}");
        }
        let idle = self.idle_limits(now);
        self.store(VpnState::Connecting, None);
        if let Err(error) = self.port.start_tunnel(cookie, idle) {
            return self.failed(error);
        }
        self.await_helper(START_ANSWER, |inner| inner.state == VpnState::Connecting)
    }

    /// The limits the next tunnel is ended by. Wanted again soon after an
    /// idle ending, the quiet time grows a step; otherwise it is the first.
    fn idle_limits(&self, now: DateTime<Utc>) -> IdleLimits {
        let mut inner = self.lock();
        let again = inner
            .idle_ended
            .take()
            .is_some_and(|ended| now - ended <= Duration::minutes(SOON_AGAIN_MINUTES));
        inner.idle_step = if again {
            (inner.idle_step + 1).min(IDLE_STEPS_MINUTES.len() - 1)
        } else {
            0
        };
        let secs = |minutes: i64| minutes as u64 * 60;
        IdleLimits {
            quiet_secs: secs(IDLE_STEPS_MINUTES[inner.idle_step]),
            unused_secs: secs(UNUSED_MINUTES),
            use_bytes: USE_BYTES,
            use_window_secs: USE_WINDOW_SECS,
        }
    }

    /// The person's disconnect; returns once the tunnel is down.
    pub fn disconnect(&self) -> VpnState {
        if let Err(error) = self.port.stop_tunnel() {
            return self.failed(error);
        }
        self.await_helper(STOP_ANSWER, |inner| {
            !matches!(inner.tunnel, TunnelFact::Down(_))
        })
    }

    /// A failure outside the helper (the sign-in, the helper's install):
    /// the error is the state the person sees until the next change.
    pub fn failed(&self, error: VpnError) -> VpnState {
        self.store(VpnState::Error(error), None)
    }

    /// Turns on-demand connecting on or off.
    pub fn set_on_demand(&self, on: bool) {
        {
            let mut inner = self.lock();
            match (on, inner.on_demand.is_some()) {
                (true, false) => inner.on_demand = Some(Attempts::default()),
                (false, _) => inner.on_demand = None,
                (true, true) => {}
            }
        }
        self.reconcile(crate::clock::now());
    }

    pub fn on_demand(&self) -> bool {
        self.lock().on_demand.is_some()
    }

    /// The device's addresses changed.
    pub fn network(&self, addresses: impl IntoIterator<Item = IpAddr>) {
        self.lock().addresses = addresses.into_iter().collect();
        let changed = self.read_campus();
        self.reconcile(crate::clock::now());
        // The card says why nothing is held.
        if changed {
            self.tell(self.state(), None);
        }
    }

    /// Reads "on campus?" from the last addresses; returns whether it
    /// changed. While a sign-in runs or a tunnel is up the last answer
    /// stands: the tunnel's own campus address appears before Core knows
    /// it, and would read as the campus network and tear standby down
    /// mid-sign-in. Each end of that wait reads again, so a network change
    /// it held back is not lost.
    fn read_campus(&self) -> bool {
        let mut inner = self.lock();
        if self.logging_in.load(Ordering::SeqCst)
            || matches!(inner.tunnel, TunnelFact::Up { .. } | TunnelFact::Connecting)
        {
            return false;
        }
        let on =
            crate::campus_network::on_campus(inner.addresses.iter().copied(), inner.tunnel_address);
        std::mem::replace(&mut inner.on_campus, on) != on
    }

    /// A sign-in or tunnel that held the campus answer ended at `now`.
    fn wait_ended(&self, now: DateTime<Utc>) {
        if self.read_campus() {
            self.reconcile(now);
            self.tell(self.state(), None);
        }
    }

    pub fn on_campus(&self) -> bool {
        self.lock().on_campus
    }

    /// Whether standby should hold the campus routes: on-demand is on and
    /// campus hosts are not reached directly anyway.
    fn wants_standby(&self) -> bool {
        let inner = self.lock();
        inner.on_demand.is_some() && !inner.on_campus
    }

    /// While on-demand connecting has spent the hour's sign-ins, when it may
    /// sign in again; the card says so.
    pub fn demand_paused_until(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        self.lock().on_demand.as_ref()?.paused_until(now)
    }

    /// A demand at `now`: the sign-in to start, when standby is wanted, no
    /// tunnel is up or coming, no sign-in runs, the wait after a failed
    /// attempt is over and the hour's sign-ins are not spent. A yes counts
    /// as one of them.
    fn demand(&self, now: DateTime<Utc>) -> Option<LoginGuard> {
        if !self.wants_standby() || !matches!(self.lock().tunnel, TunnelFact::Down(_)) {
            return None;
        }
        if !self.lock().on_demand.as_ref()?.due(now) {
            return None;
        }
        let login = self.begin_login(Origin::Demand)?;
        self.lock().on_demand.as_mut()?.login(now);
        Some(login)
    }

    /// A demand's sign-in finished as `state`. What signing in again cannot
    /// fix turns on-demand off.
    fn demand_finished(&self, state: &VpnState, now: DateTime<Utc>) -> Option<VpnNotice> {
        let stopped = {
            let mut inner = self.lock();
            let code = inner.on_demand.as_mut()?.finished(state, now).err()?;
            inner.on_demand = None;
            code
        };
        self.reconcile(now);
        Some(VpnNotice::DemandStopped { code: stopped })
    }

    fn begin_login(&self, origin: Origin) -> Option<LoginGuard> {
        (!self.logging_in.swap(true, Ordering::SeqCst)).then(|| LoginGuard {
            running: self.logging_in.clone(),
            origin,
        })
    }

    /// The person's publisher list as stored; `None` restores the default.
    /// Entries are normalized and deduplicated, and ones that cannot be host
    /// names are dropped. The helper gets the new list at once.
    pub fn set_publishers(&self, list: Option<Vec<String>>) {
        self.lock().publishers = list.map(|list| {
            let mut hosts: Vec<String> = Vec::new();
            for host in list.iter().filter_map(|entry| normalize_publisher(entry)) {
                if !hosts.contains(&host) {
                    hosts.push(host);
                }
            }
            hosts
        });
        if matches!(self.lock().link, Link::Open { .. }) {
            if let Err(error) = self.send_publisher_routes() {
                log::warn!(target: "app_core::vpn", "publisher routes: {error}");
            }
        }
    }

    /// The publisher sites sent through the tunnel now.
    pub fn publishers(&self) -> Vec<String> {
        self.lock().publishers.clone().unwrap_or_else(|| {
            DEFAULT_PUBLISHERS
                .iter()
                .map(|host| host.to_string())
                .collect()
        })
    }

    /// Whether the list is the default one, so the card offers no reset.
    pub fn publishers_are_default(&self) -> bool {
        self.lock().publishers.is_none()
    }

    /// The names a publisher is reached by: a bare domain (`nature.com`) is
    /// usually served from its `www.` host too.
    pub(crate) fn publisher_names(host: &str) -> Vec<String> {
        let mut names = vec![host.to_owned()];
        if host.matches('.').count() == 1 {
            names.push(format!("www.{host}"));
        }
        names
    }

    /// Hands the helper the publisher sites' addresses as they resolve now:
    /// before a start and when standby starts, so a publisher's changing CDN
    /// addresses are followed, and when the list changes. An address the
    /// campus network covers already, or a name that does not resolve, is
    /// left out.
    fn send_publisher_routes(&self) -> Result<(), VpnError> {
        let mut v4: Vec<Ipv4Addr> = Vec::new();
        let mut v6: Vec<Ipv6Addr> = Vec::new();
        for host in self.publishers() {
            for name in Self::publisher_names(&host) {
                for ip in self.port.resolve(&name) {
                    match ip {
                        IpAddr::V4(ip) if !crate::campus_network::on_campus([ip.into()], None) => {
                            v4.push(ip)
                        }
                        IpAddr::V6(ip) => v6.push(ip),
                        IpAddr::V4(_) => {}
                    }
                }
            }
        }
        v4.sort();
        v4.dedup();
        v6.sort();
        v6.dedup();
        self.port.route_publishers(&v4, &v6)
    }

    /// Campus hosts standby must leave to the physical network: the hosts
    /// Core itself signs in to and reads, so neither the sign-in a demand
    /// starts nor the app's own refreshes wait on a tunnel.
    pub(crate) fn standby_bypass_hosts() -> impl Iterator<Item = &'static str> {
        crate::net::Host::ALL
            .iter()
            .copied()
            .map(crate::net::Host::name)
    }

    /// Their campus addresses, looked up now: the routes are set from
    /// addresses, not names.
    fn standby_bypass(&self) -> Vec<Ipv4Addr> {
        let mut addresses: Vec<Ipv4Addr> = Self::standby_bypass_hosts()
            .flat_map(|host| self.port.resolve(host))
            .filter_map(|address| match address {
                IpAddr::V4(address) => Some(address),
                IpAddr::V6(_) => None,
            })
            .collect();
        addresses.sort();
        addresses.dedup();
        addresses
    }

    /// Brings the helper in line with what Core wants now: the link open
    /// while standby is wanted, and standby held exactly while it is.
    fn reconcile(&self, now: DateTime<Utc>) {
        let wants = self.wants_standby();
        let (link_open, standby) = {
            let inner = self.lock();
            (
                matches!(inner.link, Link::Open { .. }),
                inner.standby.clone(),
            )
        };
        if !link_open {
            if wants {
                self.open_link();
            }
            return;
        }
        match (wants, standby) {
            (true, Standby::Released) => self.hold(now),
            (true, Standby::Failed { retry_at }) if now >= retry_at => self.hold(now),
            (false, Standby::Held) => self.release(),
            (false, Standby::Failed { .. }) => self.lock().set_standby(Standby::Released),
            _ => {}
        }
    }

    /// Holds standby. Its hosts are looked up first, which blocks: a release
    /// decided meanwhile goes out first and this hold not at all.
    fn hold(&self, now: DateTime<Utc>) {
        let turn = {
            let mut inner = self.lock();
            inner.set_standby(Standby::Held);
            inner.standby_turn
        };
        // Reaching a publisher wakes standby too, at the addresses it has now.
        let routed = self.send_publisher_routes();
        let bypass = self.standby_bypass();
        let _order = self.order();
        if self.lock().standby_turn != turn {
            return;
        }
        if let Err(error) = routed.and_then(|()| self.port.hold_standby(&bypass)) {
            self.standby_failed(error.to_string(), now);
        }
    }

    fn release(&self) {
        let _order = self.order();
        self.lock().set_standby(Standby::Released);
        if let Err(error) = self.port.release_standby() {
            log::warn!(target: "app_core::vpn", "standby release: {error}");
        }
    }

    fn standby_failed(&self, detail: String, now: DateTime<Utc>) {
        log::warn!(target: "app_core::vpn", "standby: {detail}");
        self.lock().set_standby(Standby::Failed {
            retry_at: now + Duration::seconds(STANDBY_RETRY_SECS),
        });
        self.duties_changed();
    }

    fn open_link(&self) {
        {
            let mut inner = self.lock();
            if !matches!(inner.link, Link::Closed(_)) {
                return;
            }
            inner.link = Link::Opening;
            inner.reopen.1 = None;
        }
        let me = self.me.clone();
        self.port.open(Arc::new(move |fact| {
            if let Some(service) = me.upgrade() {
                service.observe(fact, crate::clock::now());
            }
        }));
    }

    /// One fact from the helper.
    fn observe(&self, fact: HelperFact, now: DateTime<Utc>) {
        match fact {
            HelperFact::Attached { program, tunnel } => {
                {
                    let mut inner = self.lock();
                    inner.link = Link::Open { program };
                    inner.reopen = (0, None);
                    // A new helper holds no standby of this app's.
                    inner.set_standby(Standby::Released);
                }
                self.tunnel_changed(tunnel, now);
                self.reconcile(now);
            }
            HelperFact::Tunnel(tunnel) => self.tunnel_changed(tunnel, now),
            HelperFact::Demand => {
                if let Some(login) = self.demand(now) {
                    match self.listener.get() {
                        Some(listener) => listener.sign_in(login),
                        None => drop(login),
                    }
                }
            }
            HelperFact::StandbyFailed(detail) => self.standby_failed(detail, now),
            HelperFact::Lost(error) => {
                {
                    let mut inner = self.lock();
                    // It may be restarting (an app update hands over to the
                    // new helper this way); others need the person.
                    let passing = matches!(
                        error,
                        VpnError::HelperUnreachable(_)
                            | VpnError::HelperNotStarting
                            | VpnError::Timeout
                            | VpnError::Protocol(_)
                    );
                    let wants = inner.on_demand.is_some() && !inner.on_campus;
                    let tries = inner.reopen.0;
                    inner.reopen = (
                        tries + 1,
                        (passing && (tries < REOPEN_SECS.len() || wants)).then(|| {
                            now + Duration::seconds(REOPEN_SECS[tries.min(REOPEN_SECS.len() - 1)])
                        }),
                    );
                    inner.link = Link::Closed(Some(error));
                    inner.set_standby(Standby::Released);
                    inner.tunnel = TunnelFact::Down(None);
                }
                // A helper that went away is not an ending: no notice.
                let state = self.project();
                self.store(state, None);
                self.duties_changed();
            }
        }
    }

    fn tunnel_changed(&self, tunnel: TunnelFact, now: DateTime<Utc>) {
        let came_up = {
            let mut inner = self.lock();
            let was_up = matches!(inner.tunnel, TunnelFact::Up { .. });
            match &tunnel {
                TunnelFact::Up { address, .. } => {
                    inner.tunnel_address = address.parse().ok();
                    if let Some(attempts) = inner.on_demand.as_mut() {
                        attempts.up_since.get_or_insert(now);
                    }
                }
                TunnelFact::Down(end) => {
                    if let Some(attempts) = inner.on_demand.as_mut() {
                        attempts.down(now);
                    }
                    if was_up {
                        match end {
                            Some(TunnelEnd::Idle) => inner.idle_ended = Some(now),
                            // Forgotten rather than paused: the next tunnel
                            // starts afresh.
                            Some(TunnelEnd::Unused) => inner.idle_ended = None,
                            _ => {}
                        }
                    }
                }
                TunnelFact::Connecting => {}
            }
            inner.tunnel = tunnel.clone();
            !was_up && matches!(tunnel, TunnelFact::Up { .. })
        };
        let before = self.state();
        let after = self.project();
        let notice = self.ending_notice(&before, &after, &tunnel);
        self.store(after, notice);
        if matches!(tunnel, TunnelFact::Down(_)) {
            self.wait_ended(now);
        }
        if came_up {
            if let Some(hooks) = self.hooks.get() {
                (hooks.tunnel_up)();
            }
        }
    }

    /// The state the link and the tunnel mean to the person.
    fn project(&self) -> VpnState {
        let inner = self.lock();
        let program = match &inner.link {
            Link::Closed(Some(error)) => return VpnState::Error(error.clone()),
            Link::Closed(None) | Link::Opening => return inner.state.clone(),
            Link::Open { program } => program,
        };
        // A helper from another copy of the app is not updated with this
        // one and stops for good once that copy is deleted; it is
        // registered again from here, but a tunnel it has up is left alone.
        if let (Some(own), Some(program)) = (&self.own_helper, program) {
            if program != own && !matches!(inner.tunnel, TunnelFact::Up { .. }) {
                return VpnState::Error(VpnError::HelperElsewhere(program.display().to_string()));
            }
        }
        match &inner.tunnel {
            TunnelFact::Up { expires_at, .. } => VpnState::Connected {
                expires_at: *expires_at,
            },
            TunnelFact::Connecting => VpnState::Connecting,
            TunnelFact::Down(Some(TunnelEnd::Failed(detail))) => {
                VpnState::Error(VpnError::Tunnel(detail.clone()))
            }
            TunnelFact::Down(_) => VpnState::Disconnected,
        }
    }

    /// A tunnel that was up and is not, other than by a disconnect or a new
    /// start, ended on its own. With on-demand on that is not news: the next
    /// use brings it back. One ended though connections were still open
    /// through it (a forgotten SSH) is told even then: they are cut.
    fn ending_notice(
        &self,
        before: &VpnState,
        after: &VpnState,
        tunnel: &TunnelFact,
    ) -> Option<VpnNotice> {
        if !matches!(before, VpnState::Connected { .. })
            || matches!(after, VpnState::Connected { .. })
        {
            return None;
        }
        match tunnel {
            TunnelFact::Down(Some(TunnelEnd::Unused)) => Some(VpnNotice::Unused),
            TunnelFact::Down(Some(TunnelEnd::Stopped)) => None,
            TunnelFact::Down(_) if !self.on_demand() => Some(VpnNotice::Ended),
            _ => None,
        }
    }

    /// When the service next needs a look: the reminder before the session's
    /// end, standby trying again, or a link reopened.
    pub fn next_due(&self) -> Option<DateTime<Utc>> {
        let inner = self.lock();
        let reminder = match &inner.state {
            VpnState::Connected {
                expires_at: Some(end),
            } if inner.warned != Some(*end) => {
                Some(*end - Duration::minutes(ENDING_NOTICE_MINUTES))
            }
            _ => None,
        };
        let standby = match inner.standby {
            Standby::Failed { retry_at } => Some(retry_at),
            _ => None,
        };
        [reminder, standby, inner.reopen.1]
            .into_iter()
            .flatten()
            .min()
    }

    /// The service's deadlines at `now`.
    fn due(&self, now: DateTime<Utc>) {
        let reminder = {
            let mut inner = self.lock();
            match inner.state.clone() {
                VpnState::Connected {
                    expires_at: Some(end),
                } if inner.warned != Some(end)
                    && now >= end - Duration::minutes(ENDING_NOTICE_MINUTES) =>
                {
                    inner.warned = Some(end);
                    let left = (end - now).num_seconds();
                    (left > 0).then(|| VpnNotice::EndingSoon {
                        minutes: (left + 59) / 60,
                    })
                }
                _ => None,
            }
        };
        if reminder.is_some() {
            self.tell(self.state(), reminder);
        }
        let reopen = {
            let mut inner = self.lock();
            let due = inner.reopen.1.is_some_and(|at| now >= at);
            if due {
                inner.reopen.1 = None;
            }
            due
        };
        if reopen {
            self.open_link();
        }
        self.reconcile(now);
        self.duties_changed();
    }

    fn store(&self, next: VpnState, notice: Option<VpnNotice>) -> VpnState {
        self.lock().state = next.clone();
        self.settled.notify_all();
        self.tell(next.clone(), notice);
        self.duties_changed();
        next
    }

    fn tell(&self, state: VpnState, notice: Option<VpnNotice>) {
        if let Some(listener) = self.listener.get() {
            listener.changed(state, notice);
        }
    }

    fn duties_changed(&self) {
        if let Some(hooks) = self.hooks.get() {
            (hooks.duties_changed)();
        }
    }

    /// Waits while `waiting` holds and the link is open: until the helper
    /// answered a command, at most `limit`. A helper that keeps the link open
    /// without answering has hung; its link is closed, which reports `Lost`
    /// and has a new one opened.
    fn await_helper(
        &self,
        limit: std::time::Duration,
        mut waiting: impl FnMut(&mut Inner) -> bool,
    ) -> VpnState {
        let open = |inner: &Inner| matches!(inner.link, Link::Open { .. });
        let (inner, wait) = self
            .settled
            .wait_timeout_while(self.lock(), limit, |inner| open(inner) && waiting(inner))
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !wait.timed_out() {
            return inner.state.clone();
        }
        drop(inner);
        log::warn!(target: "app_core::vpn", "the helper did not answer in {limit:?}");
        self.port.close();
        self.wait_while(self.lock(), |inner| open(inner))
            .state
            .clone()
    }

    fn order(&self) -> MutexGuard<'_, ()> {
        self.standby_order
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn wait_while<'a>(
        &self,
        inner: MutexGuard<'a, Inner>,
        waiting: impl FnMut(&mut Inner) -> bool,
    ) -> MutexGuard<'a, Inner> {
        self.settled
            .wait_while(inner, waiting)
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// The service's deadlines as a duty of the planner: the reminder before
/// the session's end, standby trying again and a link reopened. Every other
/// change is a fact the helper reports.
pub(crate) struct VpnDeadlines {
    pub(crate) service: Arc<VpnService>,
}

impl crate::plan::Duty for VpnDeadlines {
    fn name(&self) -> &'static str {
        "campus-vpn"
    }
    fn work(&self) -> crate::plan::BackgroundWork {
        crate::plan::BackgroundWork::Local
    }
    fn next_due(&self) -> Option<DateTime<Utc>> {
        self.service.next_due()
    }
    fn run(self: Arc<Self>) -> crate::net::BoxFuture<'static, ()> {
        Box::pin(async move {
            let service = self.service.clone();
            // Name lookups for standby block.
            if let Err(error) =
                tokio::task::spawn_blocking(move || service.due(crate::clock::now())).await
            {
                crate::diagnostics::report("campus-vpn", &error);
            }
        })
    }
}

#[cfg(test)]
#[path = "../tests/vpn.rs"]
mod tests;
