//! The engine over the school's views: what it holds, how it starts and how it
//! stops. Each subject has a module of its own; all of them work on the one
//! `State` behind the one lock.

use super::{
    ActionId, BecameDownload, Browser, BrowserAction, BrowserCommand, BrowserError, BrowserId,
    BrowserListener, DenyReason, DownloadDisposition, History, LoadFailed, LoadFailure,
    NavigationDecision, NavigationKind, NavigationRequest, NewWindowDecision, NewWindowRequest,
    PageId, PageLoaded, PageScript, SchoolBrowserError, SchoolWebAccess, SchoolWebAction,
    SchoolWebEntry, SchoolWebEvent, SchoolWebEvents, SchoolWebFailure, SchoolWebNotice,
    SchoolWebPage, SchoolWebProblem, SchoolWebResult,
};
use super::{SchoolOtpEnrollment, SchoolOtpIntent, SchoolOtpStage};
use crate::{
    session::address::{
        bare_path, browsing_url, is_identity_login, is_login_url, is_sign_in_page, outside_school,
        signed_out_site,
    },
    session::auth::SchoolAuthProfile,
    session::{AccountViews, Hold, SchoolSessions, SchoolSignInProblemKind},
};
use app_infra::{
    tasks::RuntimeTasks,
    web_view::{PageState, Views},
};
use app_rules::school::{site::SchoolSite, styles::SchoolPageCustomization};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, MutexGuard, PoisonError, Weak,
    },
};
use url::Url;

mod away;
mod commands;
mod operation;
mod otp;
mod page;
mod presentation;
mod reports;
mod requests;
mod restore;
mod shared;
mod sign_in;
mod toolbar;
mod uploads;
#[cfg(not(feature = "volatile-web-sessions"))]
pub use sign_in::identity_pages;

use away::Clock;
#[cfg(test)]
pub(super) use away::REFRESH_AFTER_AWAY;
use operation::{Landing, Start, Visit, WebOp};
use presentation::entry_target;
use reports::Listener;
use toolbar::interactive_url;

#[derive(Clone)]
pub struct SchoolBrowserEngine(Arc<Inner>);

/// Engine state is plain data that every critical section leaves consistent,
/// so a panic elsewhere while a lock was held must not turn into a permanent
/// "stopped" browser. Every lock in the engine recovers the guard instead.
trait Guarded<T> {
    fn guard(&self) -> MutexGuard<'_, T>;
    fn with<R>(&self, work: impl FnOnce(&mut T) -> R) -> R {
        work(&mut self.guard())
    }
}

impl<T> Guarded<T> for Mutex<T> {
    fn guard(&self) -> MutexGuard<'_, T> {
        self.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

struct Inner {
    events: SchoolWebEvents,
    /// The accounts' identities, written into the web view before an
    /// App-initiated navigation.
    sessions: SchoolSessions,
    browser: Arc<dyn Browser<SchoolSite>>,
    state: Mutex<State>,
    tasks: RuntimeTasks,
    runtime: tokio::runtime::Handle,
    next_action: AtomicU64,
    listener: Mutex<Option<Arc<dyn BrowserListener<SchoolSite>>>>,
    restore_io: Mutex<()>,
    /// Told when the person leaves the 教務 site's page.
    kyomu_left: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    /// Told the LMS activity (cmid) whose hand-in page the person left.
    hand_in_left: Mutex<Option<HandInLeft>>,
    /// The document-start scripts last sent to the views
    /// (`Browser::set_look`). Held while sending, so the last change
    /// is the last sent.
    look: Mutex<Vec<String>>,
    clock: Clock,
    /// Moves whenever a view's or popup's page arrives or fails
    /// (`shared::reopen_stuck` waits on it).
    page_moves: tokio::sync::watch::Sender<u64>,
    /// One pass of `shared::reopen_stuck` at a time.
    reopen_turn: tokio::sync::Mutex<()>,
}

/// Takes the cmid of the LMS activity whose hand-in page the person left.
type HandInLeft = Arc<dyn Fn(u64) + Send + Sync>;

#[derive(Default)]
struct State {
    /// The resident views with their popups, and the surface on screen; only
    /// its site's page is published.
    views: Views<SchoolSite, Signing, Visit>,
    /// The app is out of the person's sight (the shells' `Hint::Background`),
    /// so the site on screen is not seen either.
    app_away: bool,
    /// When each site's page last left the person's sight, until it comes
    /// back (`State::sight_changed`).
    unseen: HashMap<SchoolSite, DateTime<Utc>>,
    otp: Option<otp::Enrollment>,
    customizations: HashMap<SchoolSite, SchoolPageCustomization>,
    guide: Vec<crate::browser::kyomu_guide::GuideItem>,
    submission: Option<super::submission::PendingSubmission>,
    /// The mobile request whose script may still be waiting in a resident view.
    active_submission: Option<(String, BrowserId)>,
    restore: Option<(std::path::PathBuf, u64)>,
    restore_epoch: u64,
    /// The page last published for each site (`school-web-page`).
    pages: HashMap<SchoolSite, SchoolWebPage>,
    /// The accounts a web operation opened a page of since the store was
    /// last empty: the others' next view is cold (`Inner::write_cold`).
    #[cfg(feature = "volatile-web-sessions")]
    warm: std::collections::HashSet<SchoolAuthProfile>,
    page_revision: u64,
    /// The accounts the person is signing in by hand.
    hand_sign_ins: HashMap<SchoolAuthProfile, sign_in::HandSignIn>,
}

/// What Core does about a view's sign-in.
#[derive(Default)]
struct Signing {
    /// The web operation signing the view in (`operation`).
    op: Option<WebOp>,
    /// What the last operation left to say, until the view shows another
    /// page.
    problem: Option<SchoolWebProblem>,
    /// The host was told to cover the view.
    covered: bool,
    /// A page of the view is loading, which no setup script may run over
    /// (`otp`).
    otp_loading: bool,
}

impl State {
    /// Whether the view or popup `browser` still exists.
    fn alive(&self, browser: BrowserId) -> bool {
        self.is_hand(browser) || self.views.window(browser).is_some()
    }

    /// The visit of the view or popup `browser`.
    fn visit(&self, browser: BrowserId) -> Option<&Visit> {
        self.views.window(browser).map(|window| &window.own)
    }

    fn visit_mut(&mut self, browser: BrowserId) -> Option<&mut Visit> {
        self.views.window_mut(browser).map(|window| &mut window.own)
    }

    /// The web operation running for `site`'s view.
    fn op(&self, site: SchoolSite) -> Option<&WebOp> {
        self.views.get(site)?.own.op.as_ref()
    }

    /// The view or popup the app's toolbar acts on for `site`.
    fn front(&self, site: SchoolSite) -> Option<BrowserId> {
        self.views.get(site).map(|view| view.front().id())
    }

    /// The address of the page in the view or popup `browser`, once it has
    /// one.
    fn url_of(&self, browser: BrowserId) -> Option<Url> {
        Url::parse(self.views.window(browser)?.page().url()?).ok()
    }

    fn shown(&self, browser: BrowserId) -> bool {
        if self.hand(browser.site).is_some() {
            return self.hand_shown(browser);
        }
        self.views.shown(browser)
    }

    /// Whether `browser` belongs to what is on screen: the site in front, or
    /// the sign-in by hand in its place.
    fn in_front(&self, browser: BrowserId) -> bool {
        if self.is_hand(browser) {
            return self.hand_shown(browser);
        }
        self.views.on_screen() == Some(browser.site)
    }
}

/// The account whose identity the web view needs for `site`: the sites
/// signed in through Extic and through GetAccess. Public sites need none.
fn site_profile(site: SchoolSite) -> Option<SchoolAuthProfile> {
    match site {
        SchoolSite::SciencePortal | SchoolSite::ScienceLms => Some(SchoolAuthProfile::Science),
        SchoolSite::TokyoPortal
        | SchoolSite::TokyoMail
        | SchoolSite::Kyomu
        | SchoolSite::Library
        | SchoolSite::Tsubame => Some(SchoolAuthProfile::TokyoTech),
        SchoolSite::Syllabus | SchoolSite::StudyGuide => None,
    }
}

impl SchoolBrowserEngine {
    pub fn new(
        sessions: SchoolSessions,
        events: SchoolWebEvents,
        browser: Arc<dyn Browser<SchoolSite>>,
    ) -> Result<Arc<Self>, SchoolBrowserError> {
        Self::with_clock(sessions, events, browser, Arc::new(app_infra::clock::now))
    }

    pub(super) fn with_clock(
        sessions: SchoolSessions,
        events: SchoolWebEvents,
        browser: Arc<dyn Browser<SchoolSite>>,
        clock: Clock,
    ) -> Result<Arc<Self>, SchoolBrowserError> {
        let runtime = tokio::runtime::Handle::try_current().map_err(|_| {
            SchoolBrowserError::Platform("School browser requires an async runtime.".into())
        })?;
        let inner = Arc::new(Inner {
            events,
            sessions,
            browser: browser.clone(),
            state: Mutex::new(State::default()),
            tasks: RuntimeTasks::default(),
            runtime,
            next_action: AtomicU64::new(1),
            listener: Mutex::new(None),
            restore_io: Mutex::new(()),
            kyomu_left: Mutex::new(None),
            hand_in_left: Mutex::new(None),
            look: Mutex::new(Vec::new()),
            clock,
            page_moves: tokio::sync::watch::channel(0).0,
            reopen_turn: tokio::sync::Mutex::new(()),
        });
        let listener: Arc<dyn BrowserListener<SchoolSite>> =
            Arc::new(Listener(Arc::downgrade(&inner)));
        browser.attach(Arc::downgrade(&listener))?;
        inner.listener.guard().replace(listener);
        let views: std::sync::Weak<dyn AccountViews> = Arc::downgrade(&inner) as _;
        inner.sessions.attach_views(views);
        Ok(Arc::new(Self(inner)))
    }

    /// Who to tell when the person leaves the 教務 site's page.
    pub fn on_kyomu_left(&self, hook: Arc<dyn Fn() + Send + Sync>) {
        self.0.kyomu_left.guard().replace(hook);
    }

    /// Who to tell when the person leaves a page that hands in LMS work. Runs
    /// off the platform's thread, so it may read the store.
    pub fn on_hand_in_left(&self, hook: HandInLeft) {
        self.0.hand_in_left.guard().replace(hook);
    }

    pub fn set_guide(
        &self,
        items: Vec<crate::browser::kyomu_guide::GuideItem>,
    ) -> Result<bool, SchoolBrowserError> {
        let items = crate::browser::kyomu_guide::validate(items)
            .map_err(|error| SchoolBrowserError::InvalidInput(error.to_string()))?;
        self.0.state.guard().guide = items;
        Ok(true)
    }

    #[cfg(test)]
    pub(super) fn poison_state_for_test(&self) {
        let _state = self.0.state.guard();
        panic!("simulated panic while the school state was locked");
    }

    pub async fn shutdown(&self) {
        self.0.state.with(|state| {
            state.submission = None;
            state.active_submission = None;
        });
        self.0.tasks.close();
        self.0.tasks.wait().await;
        let _ = self.0.browser.shutdown().await;
        self.0.listener.guard().take();
    }
}
