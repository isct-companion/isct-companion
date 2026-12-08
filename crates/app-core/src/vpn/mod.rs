//! Campus VPN decisions: what state the person sees, what a connect or a
//! disconnect asks of the helper, how the helper's report becomes that
//! state, and when the session's end needs a look ([`VpnDeadlines`], a duty
//! of the `PlanEngine`). The helper socket and the desktop shell live behind
//! `VpnPort` and `VpnListener`; nothing here does IO.

pub mod f5;

use crate::school_session::CampusVpnError;
use chrono::Duration;
use chrono::{DateTime, Utc};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex, MutexGuard,
};
use thiserror::Error;
use vpn_protocol::{Ending, HelperState, SessionCookie, HELPER_REVISION};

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
    #[error("the campus VPN helper sent an unexpected reply: {0}")]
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
        address: Option<String>,
        /// When the APM session behind the tunnel ends, if known.
        expires_at: Option<DateTime<Utc>>,
    },
    Error(VpnError),
}

/// The helper's answer, already parsed from its wire reply by the shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelperReport {
    pub state: HelperState,
    pub address: Option<String>,
    pub detail: Option<String>,
    /// When the tunnel's session ends, as openconnect reported it.
    pub expires_at: Option<DateTime<Utc>>,
    /// The answering helper's revision.
    pub revision: u32,
    /// Why the helper ended the last tunnel itself.
    pub ended: Option<Ending>,
    /// The file the helper runs from, when it says.
    pub program: Option<PathBuf>,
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

/// One check's outcome: at a deadline of the session, or after the network
/// or the helper's standby said the tunnel may have changed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VpnCheck {
    pub state: VpnState,
    pub notice: Option<VpnNotice>,
}

/// A tunnel up this long proves the sign-in works; the counts restart. It
/// must stay shorter than the helper's idle disconnect (5 minutes), or every
/// tunnel ended for being unused would count as one that did not last.
const STABLE_MINUTES: i64 = 3;
/// Logins the school accepted whose tunnel did not last, in a row, before
/// on-demand connecting gives up rather than keep posting the password.
const MAX_SPENT: u32 = 6;
/// Sign-ins on-demand connecting starts by itself within an hour, at most.
/// Something that touches the campus network every few minutes would
/// otherwise sign in each time the idle tunnel ends, which the school would
/// see as a login storm. A press is never held back.
const HOURLY_LOGINS: usize = 6;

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

    /// A tunnel seen up at `now`: one up this long proves the sign-in works.
    fn up(&mut self, now: DateTime<Utc>) {
        let since = *self.up_since.get_or_insert(now);
        if now - since >= Duration::minutes(STABLE_MINUTES) {
            *self = Self {
                up_since: Some(since),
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
        if matches!(state, VpnState::Connected { .. }) {
            self.up_since = Some(now);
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

/// Held while one sign-in to the APM runs: the sessions are one-time, so a
/// press and a reconnect must not each spend one.
pub struct LoginGuard(Arc<AtomicBool>);

impl Drop for LoginGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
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

/// The helper's socket. Implementations block; the shell calls them off the
/// UI thread.
pub trait VpnPort: Send + Sync {
    fn status(&self) -> Result<HelperReport, VpnError>;
    fn start(&self, cookie: &SessionCookie) -> Result<HelperReport, VpnError>;
    fn stop(&self) -> Result<HelperReport, VpnError>;
    /// Hands the helper the publisher sites' addresses (`Request::Routes`).
    fn routes(&self, v4: &[Ipv4Addr], v6: &[Ipv6Addr]) -> Result<HelperReport, VpnError>;
}

/// The state a helper report means to the person. The helper keeps the last
/// tunnel failure until the next start or stop, so a disconnected helper
/// that still carries a detail has failed rather than stopped cleanly. An
/// outdated helper keeps a tunnel it has up; with none up it is updated
/// before the next connect. So does a helper running from another file than
/// `own_helper`, the one this app registers (`None` where the helper is a
/// copy installed elsewhere, as on Windows).
pub fn project(report: HelperReport, own_helper: Option<&Path>) -> VpnState {
    if report.state != HelperState::Connected {
        if report.revision < HELPER_REVISION {
            return VpnState::Error(VpnError::HelperOutdated);
        }
        if let (Some(own), Some(program)) = (own_helper, &report.program) {
            if program != own {
                return VpnState::Error(VpnError::HelperElsewhere(program.display().to_string()));
            }
        }
    }
    match report.state {
        HelperState::Connected => VpnState::Connected {
            address: report.address,
            expires_at: report.expires_at,
        },
        HelperState::Connecting => VpnState::Connecting,
        HelperState::Disconnected => match report.detail {
            Some(detail) => VpnState::Error(VpnError::Tunnel(detail)),
            None => VpnState::Disconnected,
        },
        HelperState::Error => VpnState::Error(VpnError::Tunnel(
            report.detail.unwrap_or_else(|| "unknown".into()),
        )),
    }
}

pub struct VpnService {
    port: Arc<dyn VpnPort>,
    state: Mutex<VpnState>,
    // A split tunnel can end at the helper without changing the Mac's default network path.
    #[cfg(target_os = "macos")]
    status_due: Mutex<Option<DateTime<Utc>>>,
    /// The end the ending reminder was given for, so it comes once.
    warned: Mutex<Option<DateTime<Utc>>>,
    /// The end a check at or after it already looked at: a tunnel the helper
    /// still reports up past it is left to the network's events.
    end_checked: Mutex<Option<DateTime<Utc>>>,
    /// Told after every change of state, so Core's duty sees the next
    /// deadline (`Core::attach_vpn`).
    changed: std::sync::OnceLock<Box<dyn Fn() + Send + Sync>>,
    /// On while on-demand connecting is: a standby demand may sign in.
    on_demand: Mutex<Option<Attempts>>,
    logging_in: Arc<AtomicBool>,
    /// On the campus network, as `network` last read it: the VPN is not
    /// needed there.
    on_campus: AtomicBool,
    /// The publisher sites the person chose; `None` is the default list.
    publishers: Mutex<Option<Vec<String>>>,
    /// The helper file this app registers, links resolved (`project`).
    own_helper: Option<PathBuf>,
}

impl VpnService {
    pub fn new(port: Arc<dyn VpnPort>) -> Self {
        Self {
            port,
            state: Mutex::new(VpnState::Disconnected),
            #[cfg(target_os = "macos")]
            status_due: Mutex::new(None),
            warned: Mutex::new(None),
            end_checked: Mutex::new(None),
            changed: std::sync::OnceLock::new(),
            on_demand: Mutex::new(None),
            logging_in: Arc::new(AtomicBool::new(false)),
            on_campus: AtomicBool::new(false),
            publishers: Mutex::new(None),
            own_helper: None,
        }
    }

    /// The helper file this app registers with the system, links resolved.
    /// A helper answering from any other file is not this app's.
    pub fn with_own_helper(mut self, own_helper: PathBuf) -> Self {
        self.own_helper = Some(own_helper);
        self
    }

    /// The one sign-in in progress, or `None` when another holds it.
    pub fn begin_login(&self) -> Option<LoginGuard> {
        (!self.logging_in.swap(true, Ordering::SeqCst)).then(|| LoginGuard(self.logging_in.clone()))
    }

    pub fn state(&self) -> VpnState {
        self.lock().clone()
    }

    /// Ask the helper what it is doing, for example after the app starts.
    pub fn refresh(&self) -> VpnState {
        let next = self.settle(self.port.status());
        self.store(next)
    }

    /// Whether a connect would start a tunnel: not while one is up, so a
    /// second press spends no new login and starts no second openconnect.
    pub fn needs_login(&self) -> bool {
        !matches!(self.state(), VpnState::Connected { .. })
    }

    /// Connect with a fresh session cookie. The helper ends any tunnel, this
    /// one included, once it carries nothing for a while.
    pub fn connect(&self, cookie: &SessionCookie) -> VpnState {
        if !self.needs_login() {
            return self.state();
        }
        self.store(VpnState::Connecting);
        let next = self.settle(self.port.start(cookie));
        self.store(next)
    }

    /// Turns on-demand connecting on or off. While on, the shell keeps the
    /// helper's standby open and passes its demands to `demanded`.
    pub fn set_on_demand(&self, on: bool) {
        let mut current = lock(&self.on_demand);
        match (on, current.is_some()) {
            (true, false) => *current = Some(Attempts::default()),
            (false, _) => *current = None,
            (true, true) => {}
        }
    }

    pub fn on_demand(&self) -> bool {
        lock(&self.on_demand).is_some()
    }

    /// The device's addresses now; whether it is on the campus network.
    /// While a sign-in runs or a tunnel is up the last answer stands: the
    /// tunnel's own campus address appears before Core knows it, and would
    /// read as the campus network and tear standby down mid-sign-in.
    pub fn network(&self, addresses: impl IntoIterator<Item = IpAddr>) -> bool {
        if self.logging_in.load(Ordering::SeqCst)
            || matches!(
                self.state(),
                VpnState::Connected { .. } | VpnState::Connecting
            )
        {
            return self.on_campus();
        }
        let on = crate::campus_network::on_campus(addresses, None);
        self.on_campus.store(on, Ordering::SeqCst);
        on
    }

    pub fn on_campus(&self) -> bool {
        self.on_campus.load(Ordering::SeqCst)
    }

    /// Whether the helper's standby should hold the campus routes: on-demand
    /// is on and campus hosts are not reached directly anyway.
    pub fn wants_standby(&self) -> bool {
        self.on_demand() && !self.on_campus()
    }

    /// Whether a standby demand at `now` should sign in: standby is wanted,
    /// no tunnel is up, the wait after a failed attempt is over, and the
    /// hour's sign-ins are not spent. A yes counts as one of them.
    pub fn demanded(&self, now: DateTime<Utc>) -> bool {
        if !self.needs_login() || self.on_campus() {
            return false;
        }
        let mut current = lock(&self.on_demand);
        let Some(attempts) = current.as_mut().filter(|attempts| attempts.due(now)) else {
            return false;
        };
        attempts.login(now);
        true
    }

    /// While on-demand connecting has spent the hour's sign-ins, when it may
    /// sign in again; the card says so.
    pub fn demand_paused_until(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        lock(&self.on_demand).as_ref()?.paused_until(now)
    }

    /// A demand's sign-in finished as `state`. What signing in again cannot
    /// fix turns on-demand off.
    pub fn demand_finished(&self, state: &VpnState, now: DateTime<Utc>) -> Option<VpnNotice> {
        let mut current = lock(&self.on_demand);
        let code = current.as_mut()?.finished(state, now).err()?;
        *current = None;
        Some(VpnNotice::DemandStopped { code })
    }

    /// The person's publisher list as stored; `None` restores the default.
    /// Entries are normalized and deduplicated, and ones that cannot be host
    /// names are dropped.
    pub fn set_publishers(&self, list: Option<Vec<String>>) {
        *lock(&self.publishers) = list.map(|list| {
            let mut hosts: Vec<String> = Vec::new();
            for host in list.iter().filter_map(|entry| normalize_publisher(entry)) {
                if !hosts.contains(&host) {
                    hosts.push(host);
                }
            }
            hosts
        });
    }

    /// The publisher sites sent through the tunnel now.
    pub fn publishers(&self) -> Vec<String> {
        lock(&self.publishers).clone().unwrap_or_else(|| {
            DEFAULT_PUBLISHERS
                .iter()
                .map(|host| host.to_string())
                .collect()
        })
    }

    /// Whether the list is the default one, so the card offers no reset.
    pub fn publishers_are_default(&self) -> bool {
        lock(&self.publishers).is_none()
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

    /// Hands the helper the publisher sites' addresses now, as `resolve` (the
    /// shell's DNS) finds each name: before a connect and when standby
    /// starts, so a publisher's changing CDN addresses are followed, and when
    /// the list changes. An address the campus network covers already, or a
    /// name that does not resolve, is left out.
    pub fn send_publisher_routes(
        &self,
        resolve: impl Fn(&str) -> Vec<IpAddr>,
    ) -> Result<(), VpnError> {
        let mut v4: Vec<Ipv4Addr> = Vec::new();
        let mut v6: Vec<Ipv6Addr> = Vec::new();
        for host in self.publishers() {
            for name in Self::publisher_names(&host) {
                for ip in resolve(&name) {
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
        self.port.routes(&v4, &v6).map(|_| ())
    }

    /// Campus hosts standby must leave to the physical network: the hosts
    /// Core itself signs in to and reads, so neither the sign-in a demand
    /// starts nor the app's own refreshes wait on a tunnel.
    pub fn standby_bypass_hosts() -> impl Iterator<Item = &'static str> {
        crate::net::Host::ALL
            .iter()
            .copied()
            .map(crate::net::Host::name)
    }

    pub fn next_due(&self) -> Option<DateTime<Utc>> {
        let session = match self.state() {
            VpnState::Connected {
                expires_at: Some(end),
                ..
            } => {
                if *lock(&self.warned) != Some(end) && crate::clock::now() < end {
                    Some(end - Duration::minutes(ENDING_NOTICE_MINUTES))
                } else {
                    (*lock(&self.end_checked) != Some(end)).then_some(end)
                }
            }
            _ => None,
        };
        #[cfg(target_os = "macos")]
        let session = session.into_iter().chain(*lock(&self.status_due)).min();
        session
    }

    pub(crate) fn on_change(&self, changed: Box<dyn Fn() + Send + Sync>) {
        let _ = self.changed.set(changed);
    }

    pub fn watch(&self, now: DateTime<Utc>) -> VpnCheck {
        let before = self.state();
        if let VpnState::Connected {
            expires_at: Some(end),
            ..
        } = before
        {
            if now >= end {
                *lock(&self.end_checked) = Some(end);
            }
        }
        let report = self.port.status();
        let ended = report.as_ref().ok().and_then(|report| report.ended);
        let state = self.store(self.settle(report));
        if matches!(state, VpnState::Connected { .. }) {
            if let Some(attempts) = lock(&self.on_demand).as_mut() {
                attempts.up(now);
            }
        }
        // With on-demand on, an ending is not news: the next use brings the
        // tunnel back, and an unused one is ended on purpose.
        let notice = self
            .notice(&before, &state, now)
            .map(|notice| match (notice, ended) {
                (VpnNotice::Ended, Some(Ending::Unused)) => VpnNotice::Unused,
                (notice, _) => notice,
            })
            .filter(|notice| *notice != VpnNotice::Ended || !self.on_demand());
        VpnCheck { state, notice }
    }

    /// A tunnel that was up and now is not, without a disconnect (which
    /// stores `Disconnected` before any check sees it), ended on its own. A
    /// helper that does not answer is not an ending.
    fn notice(&self, before: &VpnState, after: &VpnState, now: DateTime<Utc>) -> Option<VpnNotice> {
        match (before, after) {
            (
                VpnState::Connected { .. },
                VpnState::Disconnected | VpnState::Error(VpnError::Tunnel(_)),
            ) => Some(VpnNotice::Ended),
            (
                _,
                VpnState::Connected {
                    expires_at: Some(end),
                    ..
                },
            ) => self.ending(*end, now),
            _ => None,
        }
    }

    /// The reminder for `end`, once, in the last minutes before it.
    fn ending(&self, end: DateTime<Utc>, now: DateTime<Utc>) -> Option<VpnNotice> {
        let left = (end - now).num_seconds();
        let mut warned = lock(&self.warned);
        if left <= 0 || left > ENDING_NOTICE_MINUTES * 60 || *warned == Some(end) {
            return None;
        }
        *warned = Some(end);
        Some(VpnNotice::EndingSoon {
            minutes: (left + 59) / 60,
        })
    }

    /// The login step failed before the helper was asked: the error is the
    /// state the person sees.
    pub fn failed(&self, error: VpnError) -> VpnState {
        self.store(VpnState::Error(error))
    }

    /// The person's disconnect.
    pub fn disconnect(&self) -> VpnState {
        let next = self.settle(self.port.stop());
        self.store(next)
    }

    fn settle(&self, result: Result<HelperReport, VpnError>) -> VpnState {
        match result {
            Ok(report) => project(report, self.own_helper.as_deref()),
            Err(error) => VpnState::Error(error),
        }
    }

    fn store(&self, next: VpnState) -> VpnState {
        {
            let mut state = self.lock();
            #[cfg(target_os = "macos")]
            {
                *lock(&self.status_due) = matches!(next, VpnState::Connected { .. })
                    .then(|| crate::clock::now() + Duration::seconds(15));
            }
            *state = next.clone();
        }
        if let Some(changed) = self.changed.get() {
            changed();
        }
        next
    }

    fn lock(&self) -> MutexGuard<'_, VpnState> {
        lock(&self.state)
    }
}

pub trait VpnListener: Send + Sync {
    fn checked(&self, check: VpnCheck);
}

pub(crate) struct VpnDeadlines {
    pub(crate) service: Arc<VpnService>,
    pub(crate) listener: Arc<dyn VpnListener>,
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
            // The helper's socket blocks.
            match tokio::task::spawn_blocking(move || service.watch(crate::clock::now())).await {
                Ok(check) => self.listener.checked(check),
                Err(error) => crate::diagnostics::report("campus-vpn", &error),
            }
        })
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
#[path = "../tests/vpn.rs"]
mod tests;
