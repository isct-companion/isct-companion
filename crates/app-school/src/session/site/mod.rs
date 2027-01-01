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
//! calls the identity's hold bounds sign-ins.

mod attempt;
mod run;
mod sso;

pub use attempt::Attempt;
pub use run::{Blocked, OpError, Operation, RunError};
pub(super) use sso::{getaccess_sso, lms_sso, SsoError, Walked};

use super::jar::{Cookies, Jar};
use crate::{hosts::Host, session::auth::SchoolAuthProfile};
use app_infra::lock::Guarded;
use std::sync::{Arc, Mutex};
use url::Url;

/// A website with its own session.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Site {
    Lms,
    /// 教務Web in Japanese.
    Kyomu,
    /// 教務Web in English: its own server session, switched to English when
    /// it is set up, so the Japanese one is never touched.
    KyomuEnglish,
}

impl Site {
    pub fn profile(self) -> SchoolAuthProfile {
        match self {
            Self::Lms => SchoolAuthProfile::Science,
            Self::Kyomu | Self::KyomuEnglish => SchoolAuthProfile::TokyoTech,
        }
    }

    pub fn host(self) -> Host {
        match self {
            Self::Lms => Host::Moodle,
            Self::Kyomu | Self::KyomuEnglish => Host::Kyomu,
        }
    }

    pub(in crate::session) fn key(self) -> &'static str {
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

pub(in crate::session) struct SiteState {
    instance: Option<Arc<Instance>>,
    next: u64,
    /// The school's maintenance notice, until the site lets a request through
    /// again (`Inner::recovered`).
    pub(in crate::session) notice: Option<String>,
}

pub(in crate::session) struct SiteSession {
    pub(in crate::session) site: Site,
    pub(in crate::session) state: Mutex<SiteState>,
    /// One SSO per site at a time.
    sso: tokio::sync::Mutex<()>,
    /// 教務Web keeps each page's ViewState on the server, so an instance runs
    /// one operation at a time. LMS reads are independent.
    serial: Option<tokio::sync::Mutex<()>>,
}

impl SiteSession {
    pub(in crate::session) fn new(site: Site) -> Self {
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
        self.state.guard().instance.clone()
    }

    /// Whether the site holds an instance.
    pub(in crate::session) fn present(&self) -> bool {
        self.state.guard().instance.is_some()
    }

    fn build(&self, jar: Jar, identity: u64) -> Arc<Instance> {
        let mut state = self.state.guard();
        let id = state.next;
        state.next += 1;
        Arc::new(Instance {
            id,
            identity,
            jar: Mutex::new(jar),
        })
    }

    fn install(&self, instance: Arc<Instance>) {
        self.state.guard().instance = Some(instance);
    }

    /// A jar read back from the vault, taken as ready until a request finds
    /// otherwise.
    pub(in crate::session) fn install_restored(&self, jar: Jar, identity: u64) {
        let instance = self.build(jar, identity);
        let mut state = self.state.guard();
        if state.instance.is_none() {
            state.instance = Some(instance);
        }
    }

    /// Retires `instance` unless a rebuild already replaced it.
    fn retire(&self, instance: &Instance) {
        let mut state = self.state.guard();
        if state
            .instance
            .as_ref()
            .is_some_and(|current| current.id == instance.id)
        {
            state.instance = None;
        }
    }

    pub(in crate::session) fn forget(&self) {
        let mut state = self.state.guard();
        state.instance = None;
        state.notice = None;
    }

    /// The current instance's jar, as `Jar::load` reads it back.
    pub(in crate::session) fn saved_jar(&self) -> Option<String> {
        self.current()
            .and_then(|instance| instance.jar.lock().ok().and_then(|jar| jar.save()))
    }
}
