use super::policy::{
    bare_path, browsing_url, is_identity_login, is_login_url, is_logout_url, is_sign_in_page,
    navigation_rule, new_window_rule, outside_school, reopen_url, restore_record, signed_out_site,
    DenyReason, Verdict,
};
use super::{
    ActionId, BecameDownload, BrowserAction, BrowserCommand, BrowserError, BrowserId,
    DownloadDisposition, History, LoadFailed, LoadFailure, NavigationDecision, NavigationKind,
    NavigationRequest, NewWindowDecision, NewWindowRequest, PageId, PageLoaded, SchoolBrowser,
    SchoolBrowserError, SchoolBrowserListener, SchoolPageCustomization, SchoolWebAccess,
    SchoolWebAction, SchoolWebEntry, SchoolWebFailure, SchoolWebNotice, SchoolWebPage,
    SchoolWebProblem, SchoolWebResult,
};
use super::{OtpScript, SchoolOtpEnrollment, SchoolOtpIntent, SchoolOtpStage};
use crate::{
    events::CoreEvent,
    lifecycle::SchoolSite,
    ports::EventSink,
    runtime_tasks::RuntimeTasks,
    school_auth::SchoolAuthProfile,
    school_session::{AccountViews, Hold, SchoolSessions, SchoolSignInProblemKind},
};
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
mod operation;
mod otp;
mod presentation;
mod restore;
mod shared;
#[cfg(feature = "isolated-sign-in")]
mod sign_in;

use away::Clock;
#[cfg(test)]
pub(super) use away::REFRESH_AFTER_AWAY;
use operation::{Landing, Start, Visit, WebOp};

/// Popups one view may hold at once, nested ones included.
const MAX_POPUPS: usize = 8;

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
    events: Arc<dyn EventSink>,
    /// The accounts' identities, written into the web view before an
    /// App-initiated navigation.
    sessions: SchoolSessions,
    browser: Arc<dyn SchoolBrowser>,
    state: Mutex<State>,
    tasks: RuntimeTasks,
    runtime: tokio::runtime::Handle,
    next_generation: AtomicU64,
    next_action: AtomicU64,
    listener: Mutex<Option<Arc<dyn SchoolBrowserListener>>>,
    restore_io: Mutex<()>,
    /// Told when the person leaves the 教務 site's page.
    kyomu_left: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    /// Told the LMS activity (cmid) whose hand-in page the person left.
    hand_in_left: Mutex<Option<HandInLeft>>,
    /// The document-start scripts last sent to the views
    /// (`SchoolBrowser::set_look`). Held while sending, so the last change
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
    views: HashMap<SchoolSite, ViewState>,
    /// The surface on screen; only its site's page is published.
    foreground: Option<super::SchoolWebSurface>,
    /// The app is out of the person's sight (the shells' `Hint::Background`),
    /// so the site on screen is not seen either.
    app_away: bool,
    /// When each site's page last left the person's sight, until it comes
    /// back (`State::sight_changed`).
    unseen: HashMap<SchoolSite, DateTime<Utc>>,
    otp: Option<otp::Enrollment>,
    customizations: HashMap<SchoolSite, SchoolPageCustomization>,
    guide: Vec<crate::kyomu_guide::GuideItem>,
    submission: Option<super::submission::PendingSubmission>,
    /// The mobile request whose script may still be waiting in a resident view.
    active_submission: Option<(String, BrowserId)>,
    restore: Option<(std::path::PathBuf, u64)>,
    restore_epoch: u64,
    /// The page last published for each site (`school-web-page`).
    pages: HashMap<SchoolSite, SchoolWebPage>,
    /// The accounts a web operation opened a page of since the store was
    /// last empty: the others' next view is cold (`Inner::write_cold`).
    #[cfg(feature = "web-cookie-records")]
    warm: std::collections::HashSet<SchoolAuthProfile>,
    page_revision: u64,
    /// The accounts the person is signing in by hand.
    #[cfg(feature = "isolated-sign-in")]
    hand_sign_ins: HashMap<SchoolAuthProfile, sign_in::HandSignIn>,
}

struct ViewState {
    id: BrowserId,
    last_page: u64,
    otp_loading: bool,
    url: String,
    navigation: Option<ActionId>,
    actions: HashMap<ActionId, bool>,
    /// The web operation signing the view in (`operation`).
    op: Option<WebOp>,
    /// What the last operation left to say, until the view shows another
    /// page.
    problem: Option<SchoolWebProblem>,
    /// The host was told to cover the view.
    covered: bool,
    visit: Visit,
    /// Windows its pages opened, in opening order: a popup's parent is the
    /// view or a popup before it. They live and close with the view.
    popups: Vec<Popup>,
    /// Nowhere to go until the host reports otherwise.
    history: History,
    failure: Option<SchoolWebFailure>,
    /// The surface that last brought the view on screen (`open`).
    presenter: Option<String>,
}

struct Popup {
    id: BrowserId,
    parent: BrowserId,
    last_page: u64,
    url: Option<String>,
    history: History,
    failure: Option<SchoolWebFailure>,
    visit: Visit,
}

impl State {
    /// Whether the view or popup `browser` still exists.
    fn alive(&self, browser: BrowserId) -> bool {
        #[cfg(feature = "isolated-sign-in")]
        if self.is_hand(browser) {
            return true;
        }
        self.views.get(&browser.site).is_some_and(|view| {
            view.id == browser || view.popups.iter().any(|popup| popup.id == browser)
        })
    }

    /// The visit of the view or popup `browser`.
    fn visit(&self, browser: BrowserId) -> Option<&Visit> {
        let view = self.views.get(&browser.site)?;
        if view.id == browser {
            return Some(&view.visit);
        }
        view.popups
            .iter()
            .find(|popup| popup.id == browser)
            .map(|popup| &popup.visit)
    }

    fn visit_mut(&mut self, browser: BrowserId) -> Option<&mut Visit> {
        let view = self.views.get_mut(&browser.site)?;
        if view.id == browser {
            return Some(&mut view.visit);
        }
        view.popups
            .iter_mut()
            .find(|popup| popup.id == browser)
            .map(|popup| &mut popup.visit)
    }

    /// The address Core last saw in the view or popup `browser`.
    fn known_url(&self, browser: BrowserId) -> Option<String> {
        let view = self.views.get(&browser.site)?;
        if view.id == browser {
            return (view.last_page > 0).then(|| view.url.clone());
        }
        view.popups
            .iter()
            .find(|popup| popup.id == browser)
            .and_then(|popup| popup.url.clone())
    }

    /// The view or popup the app's toolbar acts on for `site`.
    fn front(&self, site: SchoolSite) -> Option<BrowserId> {
        let view = self.views.get(&site)?;
        Some(view.popups.last().map_or(view.id, |popup| popup.id))
    }

    /// Whose styles the page the person sees of `site` takes: a view passes
    /// through other sites' pages (a portal opens 教務Web), and its own when
    /// the page takes none.
    fn styled_site(&self, site: SchoolSite) -> SchoolSite {
        self.views
            .get(&site)
            .and_then(|view| match view.popups.last() {
                Some(popup) => popup.url.as_deref(),
                None => Some(view.url.as_str()),
            })
            .and_then(|url| Url::parse(url).ok())
            .and_then(|url| super::presets::site_of_page(&url))
            .unwrap_or(site)
    }

    fn shown(&self, browser: BrowserId) -> bool {
        #[cfg(feature = "isolated-sign-in")]
        if self.hand(browser.site).is_some() {
            return self.hand_shown(browser);
        }
        self.browsing() == Some(browser.site) && self.front(browser.site) == Some(browser)
    }

    /// Whether `browser` belongs to what is on screen: the site in front, or
    /// the sign-in by hand in its place.
    fn in_front(&self, browser: BrowserId) -> bool {
        #[cfg(feature = "isolated-sign-in")]
        if self.is_hand(browser) {
            return self.hand_shown(browser);
        }
        self.browsing() == Some(browser.site)
    }

    /// The page the person sees of `site`, with the revision left for the
    /// caller to stamp; `hold` is the one nobody goes through on the sign-ins
    /// of its account (`Inner::held_firm`).
    fn page(&self, site: SchoolSite, hold: Option<&Hold>) -> SchoolWebPage {
        let mut page = SchoolWebPage {
            site,
            revision: 0,
            url: None,
            popups: 0,
            back: false,
            forward: false,
            notice: None,
            access: None,
            sign_in: false,
            by_hand: false,
            account: site_profile(site),
            otp: (site == SchoolSite::SciencePortal)
                .then(|| self.otp.as_ref().map(|otp| otp.view.clone()))
                .flatten(),
            styles: self
                .customizations
                .get(&self.styled_site(site))
                .and_then(|customization| customization.styles),
        };
        #[cfg(feature = "isolated-sign-in")]
        if let Some(hand) = self.hand(site) {
            hand.show(&mut page);
            return page;
        }
        let Some(view) = self.views.get(&site) else {
            return page;
        };
        page.access = if view.signing_in() {
            Some(SchoolWebAccess::SigningIn)
        } else {
            view.problem.map(|problem| problem.panel(hold))
        };
        match view.popups.last() {
            Some(popup) => {
                page.url = popup.url.clone();
                page.popups = view.popups.len();
                // Back closes a popup at the start of its history.
                page.back = true;
                page.forward = popup.history.forward;
                page.notice = popup.failure.clone();
                page.sign_in = view.op.is_none() && popup.visit.offer;
            }
            None => {
                page.url = (view.last_page > 0).then(|| view.url.clone());
                page.back = view.history.back;
                page.forward = view.history.forward;
                page.notice = view.failure.clone();
                page.sign_in = view.op.is_none() && view.visit.offer;
            }
        }
        if page
            .otp
            .as_ref()
            .is_some_and(|_| self.otp.as_ref().is_some_and(otp::Enrollment::active))
        {
            page.sign_in = false;
            page.access = None;
        }
        page
    }

    /// The page of `site` under the revision it was last stamped with, or a
    /// new revision when it changed since; true when it changed.
    fn stamp_page(&mut self, site: SchoolSite, hold: Option<&Hold>) -> (SchoolWebPage, bool) {
        let mut page = self.page(site, hold);
        if let Some(last) = self.pages.get(&site) {
            page.revision = last.revision;
            if *last == page {
                return (page, false);
            }
        }
        self.page_revision += 1;
        page.revision = self.page_revision;
        self.pages.insert(site, page.clone());
        (page, true)
    }

    /// Removes `popup` and every popup opened from it, returning their ids.
    fn remove_popup(&mut self, popup: BrowserId) -> Vec<BrowserId> {
        let Some(view) = self.views.get_mut(&popup.site) else {
            return Vec::new();
        };
        let mut removed = Vec::new();
        if view.popups.iter().any(|open| open.id == popup) {
            removed.push(popup);
        }
        // Opening order puts every descendant after its parent.
        view.popups.retain(|open| {
            let gone = open.id == popup || removed.contains(&open.parent);
            if gone && open.id != popup {
                removed.push(open.id);
            }
            !gone
        });
        removed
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

struct Listener(Weak<Inner>);

/// The target `entry` sends `site`'s view to when `surface` opens it, and
/// `presenter` showed it last; `None` keeps the page as it is
/// (`approach/school-web-front-page`). Only the entry and the presenter
/// decide, never the address the view shows: Resume and a Return to the
/// surface that presented it keep the page, while Go, a Return from another
/// surface (taken as a Go) and an unsigned entry always navigate, so an
/// explicit Go to the page already shown still opens it and may start the
/// identity's recovery.
pub(super) fn entry_target(
    entry: SchoolWebEntry,
    presenter: Option<&str>,
    surface: &str,
    site: SchoolSite,
) -> Option<String> {
    match entry {
        SchoolWebEntry::Resume => None,
        SchoolWebEntry::Return { .. } if presenter == Some(surface) => None,
        SchoolWebEntry::Go { url } | SchoolWebEntry::Return { url } => Some(url),
        SchoolWebEntry::Unsigned => Some(site.start_url().to_string()),
        SchoolWebEntry::OtpSetup { .. } => Some(otp::ENTRY.into()),
    }
}

impl SchoolBrowserEngine {
    pub fn new(
        sessions: SchoolSessions,
        events: Arc<dyn EventSink>,
        browser: Arc<dyn SchoolBrowser>,
    ) -> Result<Arc<Self>, SchoolBrowserError> {
        Self::with_clock(sessions, events, browser, Arc::new(crate::clock::now))
    }

    pub(super) fn with_clock(
        sessions: SchoolSessions,
        events: Arc<dyn EventSink>,
        browser: Arc<dyn SchoolBrowser>,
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
            next_generation: AtomicU64::new(1),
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
        let listener: Arc<dyn SchoolBrowserListener> = Arc::new(Listener(Arc::downgrade(&inner)));
        browser.attach(Arc::downgrade(&listener))?;
        inner.listener.guard().replace(listener);
        let views: std::sync::Weak<dyn AccountViews> = Arc::downgrade(&inner) as _;
        inner.sessions.attach_views(views);
        Ok(Arc::new(Self(inner)))
    }

    /// Who to tell when the person leaves the 教務 site's page.
    pub(crate) fn on_kyomu_left(&self, hook: Arc<dyn Fn() + Send + Sync>) {
        self.0.kyomu_left.guard().replace(hook);
    }

    /// Who to tell when the person leaves a page that hands in LMS work. Runs
    /// off the platform's thread, so it may read the store.
    pub(crate) fn on_hand_in_left(&self, hook: HandInLeft) {
        self.0.hand_in_left.guard().replace(hook);
    }

    /// Brings `site`'s view on screen for `surface`, an opaque id of the app
    /// page showing it, which becomes the site's presenter.
    pub fn open(
        &self,
        site: SchoolSite,
        surface: &str,
        entry: SchoolWebEntry,
    ) -> Result<SchoolWebResult, SchoolBrowserError> {
        let _entered = self.0.runtime.enter();
        let (view, current, presenter) = {
            let state = self.0.state.guard();
            let view = state.views.get(&site);
            (
                view.map(|v| v.id),
                view.filter(|v| v.last_page > 0).map(|v| v.url.clone()),
                view.and_then(|v| v.presenter.clone()),
            )
        };
        let already_open = view.is_some();
        let enrollment = match &entry {
            SchoolWebEntry::OtpSetup { username } if site == SchoolSite::SciencePortal => {
                Some(username.clone())
            }
            SchoolWebEntry::OtpSetup { .. } => {
                return Err(SchoolBrowserError::InvalidInput(
                    "OTP setup requires the Science Tokyo portal.".into(),
                ))
            }
            _ => None,
        };
        let unsigned = entry == SchoolWebEntry::Unsigned;
        let unsigned = unsigned || enrollment.is_some();
        #[cfg(feature = "isolated-sign-in")]
        if enrollment.is_some() {
            // App OTP setup has the person sign in on the portal itself.
            self.close_by_hand(site);
        } else if let Some(opened) = self.open_by_hand(site, surface, &entry)? {
            return Ok(opened);
        }
        let target = entry_target(entry, presenter.as_deref(), surface, site);
        if enrollment.is_none() && site == SchoolSite::SciencePortal && target.is_some() {
            self.0.leave_otp();
        }
        if unsigned {
            self.stop_sign_in(site, false);
        }
        let explicit_target = target.is_some();
        let target = target
            .or(current)
            .or_else(|| self.restored_target(site))
            .unwrap_or_else(|| site.start_url().to_string());
        let url = interactive_url(&target)?;
        // A view the App sends somewhere: a new one, or one an entry gives
        // a target, whatever page it shows now. Revealing a view as it is
        // navigates nothing, and keeps its exact native URL.
        let navigates = view.is_none() || explicit_target;
        // Where the account's identity can be written, a web operation opens
        // the target (`operation`); an unsigned entry never does.
        let operation =
            site_profile(site).filter(|_| navigates && !unsigned && self.0.sessions.seeds_web());
        // A new view that gets the account's identity starts blank: its
        // store exists before the cookies are written, and its first page
        // loads after.
        let starts_blank = operation.is_some();
        let starts_blank = starts_blank || enrollment.is_some();
        let created = match view {
            Some(browser) => Ok(browser),
            None if starts_blank => Url::parse("about:blank")
                .map_err(|_| SchoolBrowserError::InvalidInput("Web URL is invalid.".into()))
                .and_then(|initial| self.ensure_browser(site, initial)),
            None => self.ensure_browser(site, url.clone()),
        };
        let opened = (|| {
            let browser = created?;
            // A page the entry opens anyway needs no reopening after time away.
            let back = self.present(site, surface)?;
            if unsigned {
                self.0.state.with(|state| {
                    if let Some(visit) = state.visit_mut(browser) {
                        visit.leave();
                        if enrollment.is_none() {
                            visit.ask(&url);
                        }
                    }
                });
            } else if navigates {
                // Where a sign-in on the way comes back to, whoever opens it.
                self.0.state.with(|state| {
                    if let Some(visit) = state.visit_mut(browser) {
                        visit.ask(&url);
                    }
                });
            }
            // An app link lands in the view itself, never under a popup.
            if already_open && explicit_target {
                self.0.close_popups(site);
            }
            if let Some(username) = enrollment.as_ref() {
                if self.start_otp(browser, username)? {
                    self.dispatch(browser, BrowserAction::Navigate(url.clone()))?;
                }
                return Ok(());
            }
            match operation {
                Some(profile) => self.0.start(site, browser, profile, Start::Go(url.clone())),
                None if already_open && navigates => {
                    self.dispatch(browser, BrowserAction::Navigate(url.clone()))?;
                }
                // A view coming back on the sign-in page it reached while
                // hidden.
                None => {
                    let front = self.0.state.with(|state| {
                        let front = state.front(site)?;
                        let url = Url::parse(&state.known_url(front)?).ok()?;
                        is_sign_in_page(&url).then_some(front)
                    });
                    if let Some(front) = front {
                        self.0.sign_in_page(front);
                    } else if back.is_some() {
                        self.refresh_after_away(site);
                    }
                }
            }
            Ok::<_, SchoolBrowserError>(())
        })();
        if let Err(error) = opened {
            let _ = self.leave(surface);
            return Err(error);
        }
        self.0.publish_page(site);
        Ok(SchoolWebResult {
            site,
            url: self.page(site).url.unwrap_or(target),
            phase: "navigationDispatched",
        })
    }

    /// The page the person sees of `site` now. A surface subscribes to
    /// `school-web-page` first and then reads this, keeping the higher
    /// revision.
    pub fn page(&self, site: SchoolSite) -> SchoolWebPage {
        let hold = self.0.held_firm(site);
        self.0
            .state
            .with(|state| state.stamp_page(site, hold.as_ref()).0)
    }

    /// What `site`'s pages take from now on, in every view. A page already
    /// open was styled as before, so a change reloads it (`reload`), wherever
    /// the person made the change; the same customization again leaves it
    /// alone.
    pub fn set_customization(
        &self,
        site: SchoolSite,
        customization: SchoolPageCustomization,
    ) -> Result<(), SchoolBrowserError> {
        if customization.css.len() > 256 * 1024 || customization.javascript.len() > 256 * 1024 {
            return Err(SchoolBrowserError::InvalidInput(
                "School customization exceeds the safe size.".into(),
            ));
        }
        let (changed, showing) = self.0.state.with(|state| {
            let previous = state.customizations.insert(site, customization.clone());
            let showing: Vec<_> = state
                .views
                .iter()
                .filter(|(view, _)| state.styled_site(**view) == site)
                .map(|(view, open)| (*view, open.last_page > 0))
                .collect();
            (
                previous.is_some_and(|previous| previous != customization),
                showing,
            )
        });
        self.0.send_look()?;
        // The page's styles switch follows at once.
        self.0.publish_page(site);
        for (view, loaded) in showing {
            self.0.publish_page(view);
            if changed && loaded {
                self.reload_view(view)?;
            }
        }
        Ok(())
    }

    /// Whose styles switch the page the person sees of `site` shows
    /// (`SchoolWebPage::styles`).
    pub(crate) fn styled_site(&self, site: SchoolSite) -> SchoolSite {
        self.0.state.with(|state| state.styled_site(site))
    }

    /// Loads an address the person typed, or a failed page's Retry, in the
    /// frontmost view or popup of the site in front. It changes no surface's
    /// claim on the foreground: for any other site it answers `false` and the
    /// surface opens that site (`open`) as itself.
    pub fn navigate(&self, site: SchoolSite, raw: &str) -> Result<bool, SchoolBrowserError> {
        let url = interactive_url(raw)?;
        if self.0.state.with(|state| state.browsing()) != Some(site) {
            return Ok(false);
        }
        if site == SchoolSite::SciencePortal {
            self.0.leave_otp();
        }
        #[cfg(feature = "isolated-sign-in")]
        if self.navigate_by_hand(site, &url)? {
            return Ok(true);
        }
        self.ensure_browser(site, url.clone())?;
        let browser = self.front(site)?;
        self.dispatch(browser, BrowserAction::Navigate(url))?;
        Ok(true)
    }

    /// The app's Reload, the same on every platform: it opens the last
    /// school page of the view or popup in front again with a GET
    /// (`Visit::reopen`), never the engine's reload, so no form is sent
    /// twice. On a known sign-in page of a site with an account it starts a
    /// web operation that signs in first and then opens that same page
    /// (`operation`), and a Reload while one signs the view in joins it. The
    /// page's `sign_in` button calls this too: the way out when the automatic
    /// recovery got stuck.
    pub fn reload(&self, site: SchoolSite) -> Result<bool, SchoolBrowserError> {
        #[cfg(feature = "isolated-sign-in")]
        if self.reload_by_hand(site)? {
            return Ok(true);
        }
        self.reload_view(site)
    }

    /// Reload of the resident view or its popup in front.
    fn reload_view(&self, site: SchoolSite) -> Result<bool, SchoolBrowserError> {
        if site == SchoolSite::SciencePortal {
            self.0.leave_otp();
        }
        let Ok(browser) = self.front(site) else {
            return Ok(false);
        };
        let (joins, on_sign_in, reopen) = self.0.state.with(|state| {
            let on_sign_in = state
                .known_url(browser)
                .and_then(|url| Url::parse(&url).ok())
                .is_some_and(|url| is_sign_in_page(&url));
            // An operation signing the view in, or one whose page is the
            // sign-in page, takes the Reload in; one only loading its target
            // gives way to it.
            let joins = state
                .views
                .get(&site)
                .and_then(|view| view.op.as_ref())
                .is_some_and(|op| op.covering || on_sign_in);
            let reopen = state
                .visit(browser)
                .cloned()
                .unwrap_or_default()
                .reopen(site);
            (joins, on_sign_in, reopen)
        });
        if joins {
            return Ok(true);
        }
        if let Some(profile) =
            site_profile(site).filter(|_| on_sign_in && self.0.sessions.seeds_web())
        {
            self.0.start(site, browser, profile, Start::Reload);
            return Ok(true);
        }
        let Some(url) = reopen else {
            return Ok(false);
        };
        self.dispatch(browser, BrowserAction::Navigate(url))?;
        Ok(true)
    }

    /// The app's Back, through the engine's own history. A popup at the
    /// start of its history closes instead, as a browser closes a tab a page
    /// opened, and the page under it is in front again.
    pub fn back(&self, site: SchoolSite) -> Result<bool, SchoolBrowserError> {
        if site == SchoolSite::SciencePortal {
            self.0.leave_otp();
        }
        #[cfg(feature = "isolated-sign-in")]
        if let Some(stepped) = self.step_by_hand(site, true)? {
            return Ok(stepped);
        }
        let Some((browser, popup, history)) = self.front_history(site) else {
            return Ok(false);
        };
        if history.back {
            self.dispatch(browser, BrowserAction::GoBack)?;
            return Ok(true);
        }
        if popup {
            self.0.popup_closed(browser, true);
        }
        Ok(popup)
    }

    /// The app's Forward, the counterpart of Back.
    pub fn forward(&self, site: SchoolSite) -> Result<bool, SchoolBrowserError> {
        if site == SchoolSite::SciencePortal {
            self.0.leave_otp();
        }
        #[cfg(feature = "isolated-sign-in")]
        if let Some(stepped) = self.step_by_hand(site, false)? {
            return Ok(stepped);
        }
        let Some((browser, _, history)) = self.front_history(site) else {
            return Ok(false);
        };
        if !history.forward {
            return Ok(false);
        }
        self.dispatch(browser, BrowserAction::GoForward)?;
        Ok(true)
    }

    /// The view or popup in front of `site`, whether it is a popup, and its
    /// history.
    fn front_history(&self, site: SchoolSite) -> Option<(BrowserId, bool, History)> {
        self.0.state.with(|state| {
            let view = state.views.get(&site)?;
            Some(match view.popups.last() {
                Some(popup) => (popup.id, true, popup.history),
                None => (view.id, false, view.history),
            })
        })
    }

    /// Closes the frontmost popup over `site`'s view, and any it opened, or
    /// leaves the sign-in by hand in its place.
    pub fn close_popup(&self, site: SchoolSite) -> Result<bool, SchoolBrowserError> {
        #[cfg(feature = "isolated-sign-in")]
        if self.close_by_hand(site) {
            return Ok(true);
        }
        let popup = self.0.state.with(|state| {
            state
                .views
                .get(&site)
                .and_then(|view| view.popups.last().map(|popup| popup.id))
        });
        let Some(popup) = popup else {
            return Ok(false);
        };
        self.0.popup_closed(popup, true);
        Ok(true)
    }

    pub fn set_guide(
        &self,
        items: Vec<crate::kyomu_guide::GuideItem>,
    ) -> Result<bool, SchoolBrowserError> {
        let items = crate::kyomu_guide::validate(items)
            .map_err(|error| SchoolBrowserError::InvalidInput(error.to_string()))?;
        self.0.state.guard().guide = items;
        Ok(true)
    }

    #[cfg(any(feature = "desktop-workspaces", test))]
    pub fn prepare_submission(
        &self,
        raw: &str,
        files: Vec<super::SubmissionFile>,
        messages: super::SubmissionMessages,
    ) -> Result<String, super::SubmissionError> {
        let pending = super::submission::PendingSubmission::new(raw, files, messages)?;
        let url = pending.url.clone();
        let browser = {
            let mut state = self.0.state.guard();
            let browser = state
                .views
                .get(&SchoolSite::ScienceLms)
                .filter(|view| view.navigation.is_none() && pending.matches(&view.url))
                .map(|view| view.id);
            state.submission = Some(pending);
            browser
        };
        if let Some(browser) = browser {
            self.0.inject_submission(browser, &url)?;
        }
        Ok(url)
    }

    /// Re-read the assignment before any file is opened and once more before
    /// queuing it for the LMS page. No workspace is needed for this selection.
    pub fn prepare_assignment_submission(
        &self,
        store: &crate::data::DataStore,
        assignment: &str,
        paths: Vec<(std::path::PathBuf, String)>,
        messages: super::SubmissionMessages,
    ) -> Result<super::DraftUpload, super::SubmissionError> {
        use super::submission::{current_draft_page, selected_files, PendingSubmission};
        let page = current_draft_page(store, assignment)?;
        let files = selected_files(paths)?;
        if current_draft_page(store, assignment)? != page {
            return Err(super::SubmissionError::AssignmentUnavailable);
        }
        let mut pending = PendingSubmission::new(&page, files, messages)?;
        let upload = pending.scope_to_request()?;
        let expiry = upload.wait_for_expiry();
        let id = upload.id.clone();
        let browser = Arc::downgrade(&self.0);
        self.0.state.guard().submission = Some(pending);
        if !self.0.tasks.spawn_on(&self.0.runtime, async move {
            if expiry.await {
                if let Some(browser) = browser.upgrade() {
                    browser.state.with(|state| {
                        if state
                            .submission
                            .as_ref()
                            .is_some_and(|pending| pending.request == id)
                        {
                            state.submission = None;
                        }
                    });
                }
            }
        }) {
            self.cancel_submission(&upload.id);
            return Err(super::SubmissionError::Browser(
                "School browser has stopped".into(),
            ));
        }
        Ok(upload)
    }

    /// A departing page cancels its pending payload or its resident script.
    pub fn cancel_submission(&self, id: &str) {
        let browser = self.0.state.with(|state| {
            if state
                .submission
                .as_ref()
                .is_some_and(|pending| pending.request == id)
            {
                state.submission = None;
            }
            if state
                .active_submission
                .as_ref()
                .is_some_and(|(active, _)| active == id)
            {
                state.active_submission.take().map(|(_, browser)| browser)
            } else {
                None
            }
        });
        if let Some(browser) = browser {
            let _ = self
                .0
                .dispatch_eval(browser, super::submission::cancel_script(id), false);
        }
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

    // Every way to a school page creates its view here first.
    #[cfg(feature = "demo")]
    fn ensure_browser(
        &self,
        _site: SchoolSite,
        _initial: Url,
    ) -> Result<BrowserId, SchoolBrowserError> {
        Err(SchoolBrowserError::Platform(
            "The demo has no school web.".into(),
        ))
    }

    #[cfg(not(feature = "demo"))]
    fn ensure_browser(
        &self,
        site: SchoolSite,
        initial: Url,
    ) -> Result<BrowserId, SchoolBrowserError> {
        let created = {
            let mut state = self.0.state.guard();
            if self.0.sessions.web_cleanup_pending() {
                return Err(SchoolBrowserError::SignOutIncomplete);
            }
            if let Some(view) = state.views.get(&site) {
                return Ok(view.id);
            }
            let id = BrowserId {
                site,
                generation: self.0.next_generation.fetch_add(1, Ordering::Relaxed),
            };
            state.views.insert(
                site,
                ViewState {
                    id,
                    last_page: 0,
                    otp_loading: false,
                    url: initial.to_string(),
                    navigation: None,
                    actions: HashMap::new(),
                    op: None,
                    problem: None,
                    covered: false,
                    visit: Visit::default(),
                    popups: Vec::new(),
                    history: History::default(),
                    failure: None,
                    presenter: None,
                },
            );
            id
        };
        if let Err(error) = self.0.browser.ensure(created, initial) {
            {
                let mut state = self.0.state.guard();
                state.views.remove(&site);
            }
            return Err(error.into());
        }
        Ok(created)
    }

    fn front(&self, site: SchoolSite) -> Result<BrowserId, SchoolBrowserError> {
        self.0
            .state
            .guard()
            .front(site)
            .ok_or_else(|| SchoolBrowserError::InvalidInput("School view is not open.".into()))
    }

    fn dispatch(
        &self,
        browser: BrowserId,
        command: BrowserAction,
    ) -> Result<ActionId, SchoolBrowserError> {
        self.0.dispatch(browser, command)
    }
}

impl SchoolBrowserListener for Listener {
    fn can_present_ui(&self, browser: BrowserId) -> bool {
        self.0.upgrade().is_some_and(|inner| {
            !inner.tasks.is_closed()
                && inner.state.with(|state| {
                    #[cfg(feature = "isolated-sign-in")]
                    if state.is_hand(browser) {
                        return state.hand_shown(browser);
                    }
                    state.shown(browser)
                        && state
                            .views
                            .get(&browser.site)
                            .is_some_and(|view| !view.covered)
                })
        })
    }

    fn page_loaded(&self, event: PageLoaded) {
        if let Some(inner) = self.0.upgrade() {
            let owner = inner.clone();
            let _entered = inner.runtime.enter();
            inner.tasks.spawn(async move {
                owner.page_loaded(event);
            });
        }
    }
    fn otp_script_allowed(&self, page: PageId, action: ActionId, url: &Url) -> bool {
        self.0
            .upgrade()
            .is_some_and(|inner| inner.otp_script_allowed(page, action, url))
    }
    fn otp_script_result(&self, page: PageId, action: ActionId, result: Option<String>) {
        if let Some(inner) = self.0.upgrade() {
            inner.otp_result(page, action, result);
        }
    }
    fn load_failed(&self, event: LoadFailed) {
        if let Some(inner) = self.0.upgrade() {
            inner.load_failed(event);
        }
    }
    fn history_changed(&self, browser: BrowserId, history: History) {
        if let Some(inner) = self.0.upgrade() {
            inner.history_changed(browser, history);
        }
    }
    fn decide_navigation(&self, request: NavigationRequest) -> NavigationDecision {
        self.0
            .upgrade()
            .map_or(NavigationDecision::Deny(DenyReason::Closed), |inner| {
                inner.decide_navigation(request)
            })
    }
    fn new_window(&self, request: NewWindowRequest) -> NewWindowDecision {
        self.0
            .upgrade()
            .map_or(NewWindowDecision::Deny(DenyReason::Closed), |inner| {
                inner.new_window(request)
            })
    }
    fn became_download(&self, event: BecameDownload) {
        if let Some(inner) = self.0.upgrade() {
            inner.became_download(event);
        }
    }
    fn closed(&self, browser: BrowserId) {
        if let Some(inner) = self.0.upgrade() {
            #[cfg(feature = "isolated-sign-in")]
            if inner.state.with(|state| state.is_hand(browser)) {
                SchoolBrowserEngine(inner).cancel_hand(browser, false);
                return;
            }
            inner.closed(browser);
        }
    }
}

impl Inner {
    fn current(&self, browser: BrowserId) -> bool {
        if self.tasks.is_closed() {
            return false;
        }
        self.state
            .with(|state| {
                state
                    .views
                    .get(&browser.site)
                    .map(|view| view.id == browser)
            })
            .unwrap_or(false)
    }

    fn page_loaded(self: &Arc<Self>, event: PageLoaded) {
        #[cfg(feature = "isolated-sign-in")]
        if self.state.with(|state| state.is_hand(event.page.browser)) {
            self.hand_loaded(event);
            return;
        }
        if !self.current(event.page.browser) {
            self.popup_loaded(event);
            return;
        }
        self.page_available(event);
    }

    fn send_look(&self) -> Result<(), BrowserError> {
        let mut sent = self.look.guard();
        let scripts = self
            .state
            .with(|state| super::presets::document_scripts(&state.customizations));
        if *sent != scripts {
            self.browser.set_look(scripts.clone())?;
            *sent = scripts;
        }
        Ok(())
    }

    fn left_hand_in(&self, activity: Option<u64>) {
        let Some((activity, hook)) = activity.zip(self.hand_in_left.guard().clone()) else {
            return;
        };
        let _entered = self.runtime.enter();
        self.tasks.spawn(async move {
            let _ = tokio::task::spawn_blocking(move || hook(activity)).await;
        });
    }

    /// A popup's page moves the address the person sees (its look came with
    /// the document, `send_look`); Core runs nothing else in it, keeps no
    /// restore record, and only recovers its sign-in page.
    fn popup_loaded(self: &Arc<Self>, event: PageLoaded) {
        if self.tasks.is_closed() {
            return;
        }
        let browser = event.page.browser;
        let Some(url) = browsing_url(event.url.as_str()) else {
            return;
        };
        let moved = self.state.with(|state| {
            let popup = state
                .views
                .get_mut(&browser.site)?
                .popups
                .iter_mut()
                .find(|popup| popup.id == browser)?;
            if event.page.sequence <= popup.last_page {
                return None;
            }
            popup.last_page = event.page.sequence;
            popup.url = Some(url);
            popup.failure = None;
            if let Some(own) = popup.visit.landed(browser.site, &event.url) {
                return Some((None, false, Some(own)));
            }
            let signed_in = popup.visit.signs_in(browser.site, &event.url);
            Some((popup.visit.arrived(&event.url), signed_in, None))
        });
        if let Some((left, signed_in, own)) = moved {
            self.page_moved();
            if let Some(own) = own {
                self.publish_page(browser.site);
                self.return_to(browser, own);
                return;
            }
            self.left_hand_in(left);
            if signed_in {
                self.signed_in(browser);
            }
            self.publish_page(browser.site);
            self.arrived(browser, &event.url);
            if let Some(landing) = Landing::of(browser.site, &event.url) {
                self.landed(browser, event.cause, landing);
                if matches!(landing, Landing::SignIn | Landing::SignedOut) {
                    self.sign_in_page(browser);
                }
            }
        }
    }

    fn page_available(self: &Arc<Self>, event: PageLoaded) {
        if !self.current(event.page.browser) {
            return;
        }
        let official_loaded = restore_record(event.url.as_str());
        let Some(safe_loaded) = browsing_url(event.url.as_str()) else {
            return;
        };
        let (guide, restore, foreground, left, signed_in, own) = {
            let mut state = self.state.guard();
            let foreground = state.browsing() == Some(event.page.browser.site);
            let Some(view) = state.views.get_mut(&event.page.browser.site) else {
                return;
            };
            if event
                .cause
                .is_some_and(|cause| view.navigation != Some(cause))
            {
                return;
            }
            if event.page.sequence <= view.last_page {
                return;
            }
            view.last_page = event.page.sequence;
            {
                view.otp_loading = false;
            }
            if let Some(cause) = event.cause {
                view.actions.remove(&cause);
            } else if let Some(action) = view.navigation {
                view.actions.remove(&action);
            }
            view.navigation = None;
            view.url = safe_loaded.clone();
            view.failure = None;
            // A finished sign-in opens the view's own page, and that page is
            // the landing.
            let site = event.page.browser.site;
            if let Some(own) = view.visit.landed(site, &event.url) {
                (None, None, foreground, None, false, Some(own))
            } else {
                let signed_in = view.visit.signs_in(site, &event.url);
                let left = view.visit.arrived(&event.url);
                // Another page: what an operation left to say is over.
                if view.op.is_none() {
                    view.problem = None;
                }
                (
                    (SchoolSite::for_url(&safe_loaded) == Some(SchoolSite::Kyomu))
                        .then(|| crate::kyomu_guide::script(&state.guide))
                        .flatten(),
                    foreground.then(|| state.restore.clone()).flatten(),
                    foreground,
                    left,
                    signed_in,
                    None,
                )
            }
        };
        if let Some(own) = own {
            self.page_moved();
            if foreground {
                self.publish_page(event.page.browser.site);
            }
            self.return_to(event.page.browser, own);
            return;
        }
        self.left_hand_in(left);
        self.page_moved();
        if signed_in {
            self.signed_in(event.page.browser);
        }
        self.arrived(event.page.browser, &event.url);
        if event.page.browser.site == SchoolSite::SciencePortal
            && self
                .state
                .with(|state| state.otp.as_ref().is_some_and(otp::Enrollment::active))
        {
            self.otp_page(&event);
            return;
        }
        // The opener behind a popup does not move the page on screen.
        if foreground {
            self.publish_page(event.page.browser.site);
        }
        // A sign-in page is nowhere to come back to.
        let restore = restore.filter(|_| !is_sign_in_page(&event.url));
        if let (Some((path, epoch)), Some(official)) = (restore, official_loaded.as_ref()) {
            self.write_restore(path, epoch, event.page.browser.site, official.clone());
        }
        if let Some(landing) = Landing::of(event.page.browser.site, &event.url) {
            self.landed(event.page.browser, event.cause, landing);
            if matches!(landing, Landing::SignIn | Landing::SignedOut) {
                self.sign_in_page(event.page.browser);
            }
        }
        // External browsing gets history/address updates, never school
        // scripts, customizations or a pending submission.
        if official_loaded.is_none() {
            return;
        }
        let _ = self.inject_submission(event.page.browser, event.url.as_str());
        if let Some(guide) = guide {
            let _ = self.dispatch_eval(event.page.browser, guide, false);
        }
    }

    fn load_failed(&self, event: LoadFailed) {
        // A load the engine gave up for another one, or one the rule table
        // cancelled, is not a failure of the page.
        if event.reason == LoadFailure::Cancelled {
            return;
        }
        let browser = event.page.browser;
        log::info!(
            target: "app_core::school_browser",
            "load failed site={:?} reason={:?} host={} path={}: {}",
            browser.site,
            event.reason,
            event.url.as_ref().and_then(Url::host_str).unwrap_or("-"),
            event.url.as_ref().map_or("-", bare_path),
            event.message
        );
        let failure = SchoolWebFailure {
            url: event
                .url
                .as_ref()
                .and_then(|url| browsing_url(url.as_str())),
            reason: event.reason,
        };
        #[cfg(feature = "isolated-sign-in")]
        if self.state.with(|state| state.is_hand(browser)) {
            self.hand_failed(event.page, failure);
            return;
        }
        self.state.with(|state| {
            let Some(view) = state.views.get_mut(&browser.site) else {
                return;
            };
            if view.id != browser {
                if let Some(popup) = view.popups.iter_mut().find(|popup| popup.id == browser) {
                    if event.page.sequence > popup.last_page {
                        popup.last_page = event.page.sequence;
                        popup.failure = Some(failure);
                    }
                }
                return;
            }
            if let Some(cause) = event.cause {
                if view.actions.remove(&cause) != Some(true) {
                    return;
                }
            } else if event.page.sequence <= view.last_page {
                return;
            }
            view.last_page = view.last_page.max(event.page.sequence);
            view.navigation = None;
            view.failure = Some(failure);
            if browser.site == SchoolSite::SciencePortal {
                if let Some(otp) = state.otp.as_mut() {
                    otp.stop();
                }
            }
        });
        self.page_moved();
        self.publish_page(browser.site);
        self.landed(browser, event.cause, Landing::Failed);
    }

    fn notice(&self, site: SchoolSite, notice: SchoolWebNotice) {
        let _ = self
            .events
            .emit(CoreEvent::SchoolWebNotice { site, notice });
    }

    /// Records a load of `page` the rule table refused as its view's or
    /// popup's failure.
    fn refused(&self, page: PageId, failure: SchoolWebFailure) {
        let browser = page.browser;
        let recorded = self.state.with(|state| {
            let view = state.views.get_mut(&browser.site)?;
            if view.id == browser {
                view.failure = Some(failure);
            } else {
                view.popups
                    .iter_mut()
                    .find(|popup| popup.id == browser)?
                    .failure = Some(failure);
            }
            Some(())
        });
        if recorded.is_some() {
            self.publish_page(browser.site);
        }
    }

    fn alive(&self, browser: BrowserId) -> bool {
        !self.tasks.is_closed() && self.state.with(|state| state.alive(browser))
    }

    fn decide_navigation(&self, request: NavigationRequest) -> NavigationDecision {
        let browser = request.page.browser;
        if !self.alive(browser) {
            denied(browser.site, DenyReason::Closed, &request.url);
            return NavigationDecision::Deny(DenyReason::Closed);
        }
        match navigation_rule(&request) {
            Verdict::External if !self.state.guard().in_front(browser) => {
                denied(browser.site, DenyReason::Background, &request.url);
                NavigationDecision::Deny(DenyReason::Background)
            }
            Verdict::Allow | Verdict::Popup => {
                self.state.with(|state| {
                    if request.main_frame && browser.site == SchoolSite::SciencePortal {
                        if let Some(view) = state
                            .views
                            .get_mut(&browser.site)
                            .filter(|view| view.id == browser)
                        {
                            view.otp_loading = true;
                        }
                    }
                    if let Some(visit) = state.visit_mut(browser) {
                        visit.requested(&request);
                    }
                });
                NavigationDecision::Allow
            }
            Verdict::External => {
                log::info!(target: "app_core::school_browser", "to system browser site={:?} host={} path={}", browser.site, request.url.host_str().unwrap_or("-"), bare_path(&request.url));
                NavigationDecision::External(request.url)
            }
            Verdict::Deny(reason) => {
                denied(browser.site, reason, &request.url);
                if reason == DenyReason::Cleartext && request.main_frame {
                    self.refused(
                        request.page,
                        SchoolWebFailure {
                            url: browsing_url(request.url.as_str()),
                            reason: LoadFailure::Cleartext,
                        },
                    );
                }
                NavigationDecision::Deny(reason)
            }
            Verdict::SkipEntry => {
                denied(browser.site, DenyReason::Resubmission, &request.url);
                NavigationDecision::SkipEntry
            }
            Verdict::ReloadAsGet => {
                denied(browser.site, DenyReason::Resubmission, &request.url);
                let mut url = request.url.clone();
                url.set_fragment(None);
                let shown = self.state.guard().shown(browser);
                if self
                    .dispatch(browser, BrowserAction::Navigate(url.clone()))
                    .is_ok()
                    && shown
                {
                    if let Some(url) = browsing_url(url.as_str()) {
                        self.notice(browser.site, SchoolWebNotice::Reopened { url });
                    }
                }
                NavigationDecision::Deny(DenyReason::Resubmission)
            }
        }
    }

    fn new_window(&self, request: NewWindowRequest) -> NewWindowDecision {
        let opener = request.opener.browser;
        if !self.alive(opener) {
            denied(opener.site, DenyReason::Closed, &request.url);
            return NewWindowDecision::Deny(DenyReason::Closed);
        }
        if !self.state.guard().in_front(opener) {
            denied(opener.site, DenyReason::Background, &request.url);
            return NewWindowDecision::Deny(DenyReason::Background);
        }
        match new_window_rule(&request) {
            // A window of the sign-in's page opens in its place.
            #[cfg(feature = "isolated-sign-in")]
            Verdict::Popup if self.state.guard().is_hand(opener) => {
                let _ = self.dispatch(opener, BrowserAction::Navigate(request.url));
                NewWindowDecision::Deny(DenyReason::TooManyPopups)
            }
            Verdict::Popup => {
                let id = BrowserId {
                    site: opener.site,
                    generation: self.next_generation.fetch_add(1, Ordering::Relaxed),
                };
                let open = self.state.with(|state| {
                    let view = state.views.get_mut(&opener.site)?;
                    if view.popups.len() >= MAX_POPUPS {
                        return None;
                    }
                    view.popups.push(Popup {
                        id,
                        parent: opener,
                        last_page: 0,
                        url: None,
                        history: History::default(),
                        failure: None,
                        visit: Visit::default(),
                    });
                    Some(())
                });
                let Some(()) = open else {
                    denied(opener.site, DenyReason::TooManyPopups, &request.url);
                    return NewWindowDecision::Deny(DenyReason::TooManyPopups);
                };
                self.publish_page(opener.site);
                NewWindowDecision::Popup(id)
            }
            Verdict::External => {
                log::info!(target: "app_core::school_browser", "window to system browser site={:?} host={} path={}", opener.site, request.url.host_str().unwrap_or("-"), bare_path(&request.url));
                NewWindowDecision::External(request.url)
            }
            Verdict::Deny(reason) => {
                denied(opener.site, reason, &request.url);
                NewWindowDecision::Deny(reason)
            }
            Verdict::Allow | Verdict::SkipEntry | Verdict::ReloadAsGet => {
                denied(opener.site, DenyReason::Scheme, &request.url);
                NewWindowDecision::Deny(DenyReason::Scheme)
            }
        }
    }

    /// A popup opened only for a file that is saved has nothing left to
    /// show, so it closes, as a browser closes an empty download tab. A file
    /// shown in place, or a popup that already had a page, stays.
    fn became_download(&self, event: BecameDownload) {
        let popup = event.page.browser;
        let is_popup = self.state.with(|state| {
            if let Some(visit) = state.visit_mut(popup) {
                visit.stayed();
            }
            state
                .views
                .get(&popup.site)
                .is_some_and(|view| view.popups.iter().any(|open| open.id == popup))
        });
        if is_popup && !event.had_page && event.disposition == DownloadDisposition::Saved {
            log::info!(target: "app_core::school_browser", "closing a popup that became a download site={:?}", popup.site);
            self.popup_closed(popup, true);
        }
    }

    /// Forgets a popup and the ones it opened. `dispose` also asks the host to
    /// close it; a host that reported the close itself has done so.
    fn popup_closed(&self, popup: BrowserId, dispose: bool) {
        let removed = self.state.with(|state| {
            let removed = state.remove_popup(popup);
            // An operation on a popup that closed ends with it.
            if let Some(op) = state
                .views
                .get(&popup.site)
                .and_then(|view| view.op.as_ref())
                .filter(|op| removed.contains(&op.browser))
            {
                op.cancel();
            }
            removed
        });
        if removed.is_empty() {
            return;
        }
        for id in &removed {
            if dispose || *id != popup {
                let _ = self.browser.dispose(*id);
            }
        }
        self.publish_page(popup.site);
    }

    /// Closes every popup over `site`'s view.
    fn close_popups(&self, site: SchoolSite) {
        let opened = self.state.with(|state| {
            state
                .views
                .get(&site)
                .map(|view| {
                    view.popups
                        .iter()
                        .filter(|popup| popup.parent == view.id)
                        .map(|popup| popup.id)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        });
        for popup in opened {
            self.popup_closed(popup, true);
        }
    }

    fn history_changed(&self, browser: BrowserId, history: History) {
        #[cfg(feature = "isolated-sign-in")]
        if self.state.with(|state| state.is_hand(browser)) {
            self.hand_history(browser, history);
            return;
        }
        let known = self.state.with(|state| {
            let view = state.views.get_mut(&browser.site)?;
            if view.id == browser {
                view.history = history;
                return Some(());
            }
            view.popups
                .iter_mut()
                .find(|popup| popup.id == browser)?
                .history = history;
            Some(())
        });
        if known.is_some() {
            self.publish_page(browser.site);
        }
    }

    /// The hold nobody goes through on the sign-ins of `site`'s account,
    /// which its stopped views name.
    fn held_firm(&self, site: SchoolSite) -> Option<Hold> {
        site_profile(site).and_then(|profile| self.sessions.held_firm(profile))
    }

    /// Tells the app the page the person sees of `site` changed. Only the
    /// site on screen is told; `open` and `page` stamp the others.
    fn publish_page(&self, site: SchoolSite) {
        self.sync_cover(site);
        let hold = self.held_firm(site);
        let page = self.state.with(|state| {
            if state.browsing() != Some(site) {
                return None;
            }
            let (page, changed) = state.stamp_page(site, hold.as_ref());
            changed.then_some(page)
        });
        if let Some(page) = page {
            let _ = self.events.emit(CoreEvent::SchoolWebPage(page));
        }
    }

    /// Forgets a view generation the shell closed or could not create, so the
    /// next request creates a new view instead of dispatching into nothing.
    fn closed(&self, browser: BrowserId) {
        let view = {
            let mut state = self.state.guard();
            match state.views.get(&browser.site) {
                Some(view) if view.id == browser => {
                    if state
                        .active_submission
                        .as_ref()
                        .is_some_and(|(_, owner)| *owner == browser)
                    {
                        state.active_submission = None;
                    }
                    if browser.site == SchoolSite::SciencePortal {
                        if let Some(otp) = state.otp.as_mut() {
                            otp.stop();
                        }
                    }
                    state.views.remove(&browser.site)
                }
                _ => None,
            }
        };
        let Some(view) = view else {
            self.popup_closed(browser, false);
            return;
        };
        if let Some(op) = &view.op {
            op.cancel();
        }
        // The host closes a view's popups with it.
        self.publish_page(browser.site);
    }

    fn sent(
        &self,
        browser: BrowserId,
        result: Result<(), BrowserError>,
    ) -> Result<(), BrowserError> {
        if let Err(BrowserError::Unavailable(_)) = &result {
            self.closed(browser);
        }
        result
    }

    fn dispatch(
        &self,
        browser: BrowserId,
        command: BrowserAction,
    ) -> Result<ActionId, SchoolBrowserError> {
        self.dispatch_for(browser, command, None)
    }

    /// Sends `command` to `browser`. A navigation that is not operation
    /// `op`'s own supersedes the view's operation.
    fn dispatch_for(
        &self,
        browser: BrowserId,
        command: BrowserAction,
        op: Option<u64>,
    ) -> Result<ActionId, SchoolBrowserError> {
        let action = ActionId(self.next_action.fetch_add(1, Ordering::Relaxed));
        #[cfg(feature = "isolated-sign-in")]
        if self.state.with(|state| state.is_hand(browser)) {
            self.browser.dispatch(BrowserCommand {
                browser,
                action,
                command,
            })?;
            return Ok(action);
        }
        let navigation = matches!(
            command,
            BrowserAction::Navigate(_) | BrowserAction::GoBack | BrowserAction::GoForward
        );
        let mut superseded = None;
        // A navigation Core sends leaves the failure it may fix behind.
        let cleared = navigation
            && self.state.with(|state| {
                let Some(view) = state.views.get_mut(&browser.site) else {
                    return false;
                };
                if op.is_none() {
                    superseded = view.op.take();
                    view.problem = None;
                }
                let failure = if view.id == browser {
                    view.navigation = Some(action);
                    if view.actions.len() >= 64 {
                        view.actions.clear();
                    }
                    view.actions.insert(action, true);
                    view.visit.sent();
                    &mut view.failure
                } else if let Some(popup) = view.popups.iter_mut().find(|popup| popup.id == browser)
                {
                    popup.visit.sent();
                    &mut popup.failure
                } else {
                    return false;
                };
                failure.take().is_some()
            });
        if let Some(superseded) = &superseded {
            superseded.cancel();
            self.sync_cover(browser.site);
        }
        if cleared || superseded.is_some() {
            self.publish_page(browser.site);
        }
        self.sent(
            browser,
            self.browser.dispatch(BrowserCommand {
                browser,
                action,
                command,
            }),
        )?;
        Ok(action)
    }

    fn inject_submission(
        &self,
        browser: BrowserId,
        url: &str,
    ) -> Result<(), super::SubmissionError> {
        if browser.site != SchoolSite::ScienceLms {
            return Ok(());
        }
        let pending = {
            let mut state = self.state.guard();
            if state
                .submission
                .as_ref()
                .is_some_and(|pending| pending.expired())
            {
                state.submission = None;
            }
            if state
                .submission
                .as_ref()
                .is_some_and(|pending| pending.matches(url))
            {
                let pending = state.submission.take();
                if let Some(scoped) = pending.as_ref().filter(|pending| pending.scoped()) {
                    state.active_submission = Some((scoped.request.clone(), browser));
                }
                pending
            } else {
                None
            }
        };
        if let Some(pending) = pending {
            let result = pending.script().and_then(|script| {
                self.dispatch_eval(browser, script, false)
                    .map_err(|error| super::SubmissionError::Browser(error.to_string()))
            });
            pending.report_dispatch(result.is_ok());
            result?;
        }
        Ok(())
    }

    fn dispatch_eval(
        &self,
        browser: BrowserId,
        script: String,
        critical: bool,
    ) -> Result<(), BrowserError> {
        let action = ActionId(self.next_action.fetch_add(1, Ordering::Relaxed));
        {
            let mut state = self.state.guard();
            if let Some(view) = state.views.get_mut(&browser.site) {
                if view.id == browser {
                    if view.actions.len() >= 64 {
                        view.actions.retain(|_, critical| *critical);
                    }
                    view.actions.insert(action, critical);
                }
            }
        }
        self.sent(
            browser,
            self.browser.dispatch(BrowserCommand {
                browser,
                action,
                command: BrowserAction::Eval(script),
            }),
        )
    }
}

/// Logs a refusal with the URL's scheme, host and bare path only: queries
/// and path parameters carry SSO tokens and personal data.
fn denied(site: SchoolSite, reason: DenyReason, url: &Url) {
    log::info!(
        target: "app_core::school_browser",
        "denied site={site:?} reason={reason:?} url={}://{}{}",
        url.scheme(),
        url.host_str().unwrap_or(""),
        bare_path(url)
    );
}
fn interactive_url(raw: &str) -> Result<Url, SchoolBrowserError> {
    let safe = browsing_url(raw).ok_or_else(|| {
        SchoolBrowserError::InvalidInput(
            "Enter an HTTP or HTTPS URL without embedded credentials.".into(),
        )
    })?;
    Url::parse(&safe).map_err(|_| SchoolBrowserError::InvalidInput("Web URL is invalid.".into()))
}
